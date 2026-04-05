# Codebase Concerns

**Analysis Date:** 2026-03-31

## Critical Bug: Async Blocking in Project Creation

### Issue: Synchronous Process Execution in Tokio Runtime

**Status:** FIX IN PROGRESS (uncommitted changes in `src-tauri/src/commands/storage.rs`)

**Original Bug Location:** `src-tauri/src/commands/storage.rs:1364` (before fix)

**Root Cause:**
The `execute_project_team_skill` and `create_project_team_skill` functions used `std::process::Command::output()` synchronously within async Tauri command handlers. In a tokio async runtime, blocking the thread with synchronous process execution causes:
1. Thread pool starvation if many requests arrive
2. The UI freezing when Claude Code hangs on stdin
3. Random progress updates (sent via `spawn_blocking`) would complete and end the task prematurely while the actual Claude invocation was still blocking

**Original Problematic Code Pattern:**
```rust
// WRONG: Blocking call in async context
let mut cmd = std::process::Command::new(&claude_path);
cmd.arg("--print")...
let output = cmd.output()  // BLOCKS THE THREAD
```

**Fix Applied (per git diff):**
```rust
// CORRECT: Async tokio Command with timeout
let mut cmd = tokio::process::Command::new(&claude_path);
cmd.arg("--print")...
let output = tokio::time::timeout(
    std::time::Duration::from_secs(120),
    cmd.output()
).await
    .map_err(|_| "Claude Code execution timed out (120s)".to_string())?
```

**Files Affected (before fix):**
- `src-tauri/src/commands/storage.rs:1117-1134` - `create_project_team_skill`
- `src-tauri/src/commands/storage.rs:1304-1370` - `execute_project_team_skill`
- `src-tauri/src/commands/storage.rs` - `install_gsdt_in_workspace` (still uses sync `std::process::Command` for npx/node)

**Remaining Sync Blocking Issues:**

The following locations still use `std::process::Command` synchronously:

| File | Line | Function | Severity |
|------|------|----------|----------|
| `src-tauri/src/commands/storage.rs` | ~1720 | `install_gsdt_in_workspace` | HIGH |
| `src-tauri/src/commands/mcp.rs` | 109 | `execute_claude_mcp_command` | MEDIUM |
| `src-tauri/src/claude_binary.rs` | 230 | `try_which_command` (Unix) | LOW (called at startup) |
| `src-tauri/src/claude_binary.rs` | 274 | `try_where_command` (Windows) | LOW (called at startup) |
| `src-tauri/src/claude_binary.rs` | 472 | `get_claude_version` | LOW (called at startup) |
| `src-tauri/src/claude_binary.rs` | 560 | `verify_claude_binary` | LOW (called at startup) |
| `src-tauri/src/commands/agents.rs` | 861 | `git_clone` | MEDIUM |
| `src-tauri/src/commands/agents.rs` | 1834-1848 | Process killing | LOW |
| `src-tauri/src/commands/claude.rs` | 688 | Session output | MEDIUM |

---

## Tech Debt: Large Monolithic Files

### message_middleware.rs (3817 lines)
**Location:** `src-tauri/src/commands/message_middleware.rs`

**Issues:**
- Single 3817-line file handling multiple concerns:
  - Message routing between agents
  - Round tracking for preset projects
  - Synthesis and challenge logic
  - Static global state via `OnceLock<Mutex<HashSet<...>>>`
- `unsafe impl Send for PresetRoundTracker {}` and `unsafe impl Sync for PresetRoundTracker {}` at lines 36-37 indicate potential thread-safety concerns

**Impact:** Extremely difficult to test, understand, and modify safely.

**Recommended Approach:** Split into smaller modules by concern:
- `message_router.rs` - Message routing logic
- `round_tracker.rs` - Round tracking state machine
- `synthesis.rs` - Synthesis/challenge logic

### agents.rs (2903 lines)
**Location:** `src-tauri/src/commands/agents.rs`

**Issues:**
- Handles: agent CRUD, execution, session management, process management, project agents
- Multiple command handlers (>20 `#[tauri::command]` functions)
- Mix of sync and async patterns

**Recommended Approach:** Split by feature:
- `agent CRUD commands` -> `agent_commands.rs`
- `execution/spawning` -> `agent_execution.rs`
- `process management` -> separate module

### claude.rs (2523 lines)
**Location:** `src-tauri/src/commands/claude.rs`

**Issues:**
- Handles: session management, checkpoint management, execution
- Contains both low-level process handling and high-level business logic
- Multiple `Arc<Mutex<Option<...>>>` patterns for state sharing

### storage.rs (2319 lines)
**Location:** `src-tauri/src/commands/storage.rs`

**Issues:**
- Handles: SQLite operations, project creation, team skill execution, task parsing
- Multiple concerns mixed together
- Project creation functions have been modified (async fix) but other functions still use sync patterns

---

## Security Concerns

### 1. --dangerously-skip-permissions Flag Usage

**Risk:** Running Claude Code without permission prompts in production could allow:
- Unauthorized file system access
- Execution of dangerous commands
- Data exfiltration

**Locations where `--dangerously-skip-permissions` is used:
- `src-tauri/src/commands/storage.rs:1123, 1310` - Project team skill execution
- `src-tauri/src/commands/teammate.rs:525, 1022` - Teammate agent spawning
- `src-tauri/src/commands/message_middleware.rs:2399, 3396` - Message middleware
- `src-tauri/src/commands/agents.rs:1555` - Agent execution
- `src-tauri/src/commands/claude.rs:993, 1027, 1064` - Claude command execution
- `src-tauri/src/web_server.rs:665, 778, 868` - Web mode execution
- `src-tauri/src/agent_backend/claude.rs:101` - Agent backend

**Mitigation in Place:**
- Some calls added `Stdio::null()` for stdin to prevent interactive prompts
- Timeout of 120s added for project creation

**Recommendation:** Consider making this configurable or gated behind a development-mode flag.

### 2. Static Mutable Global State

**Location:** `src-tauri/src/commands/message_middleware.rs:12-40`

```rust
static BROADCAST_SYNTHESIS_DONE: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();
static CROSS_CHALLENGE_TRIGGERED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
static PRESET_ROUND_TRACKER: OnceLock<Mutex<HashMap<String, PresetRoundTracker>>> = OnceLock::new();
static AWAITING_SYNTHESIS: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();
```

**Risk:**
- Process-wide global state that never gets cleaned up
- Potential memory leaks if projects are created/destroyed frequently
- State persists across different projects/sessions incorrectly
- Difficult to test and debug

**Recommendation:** Move to proper state management via Tauri state or per-project state.

---

## Performance Concerns

### 1. Mutex Contention in Process Registry

**Location:** `src-tauri/src/process/registry.rs`

The `ProcessRegistry` uses `Arc<Mutex<HashMap<...>>>` with synchronous mutex locking:

```rust
pub struct ProcessRegistry {
    processes: Arc<Mutex<HashMap<String, ProcessHandle>>>,
}
```

**Issues:**
- All process operations (register, unregister, find, send_to_process) contend on single mutex
- Operations like `get_running_teammate_agents()` and `get_all_running_processes()` iterate while holding the lock
- `live_output: Arc<Mutex<String>>` adds additional locking per-process

**Impact:** Under high concurrency, this becomes a bottleneck.

**Recommendation:** Consider using `tokio::sync::RwLock` or `DashMap` for better concurrent read access.

### 2. Synchronous Mutex Locks in Async Context

**Locations:**
- `src-tauri/src/process/registry.rs` - All functions use `self.processes.lock()` (sync)
- `src-tauri/src/commands/teammate.rs:47` - Static `MEMBER_STATUS: Arc<Mutex<HashMap...>>`
- `src-tauri/src/commands/message_middleware.rs` - Multiple static Mutexes

**Issue:** Using `std::sync::Mutex` (blocking) instead of `tokio::sync::Mutex` in async contexts:
- If a lock is held and an async operation is attempted, it can cause deadlocks
- Though currently not happening, the pattern is risky

**Recommendation:** Replace `std::sync::Mutex` with `tokio::sync::Mutex` where async code runs.

### 3. Spawn Blocking for Random Progress Updates

**Location:** `src-tauri/src/commands/storage.rs:1333`

```rust
let handle = tokio::task::spawn_blocking(move || {
    use std::time::Duration;
    use rand::Rng;
    // ... random progress updates
});
```

**Issue:** This spawns a blocking thread to send fake progress updates to make the UI feel responsive. This is wasteful and the progress values (40%->90%) are artificial.

**Recommendation:** Either:
- Use real progress callbacks from Claude Code
- Use a timer-based approach that doesn't spawn threads

---

## Error Handling Issues

### 1. Panicking on Expect/Unwrap

**High-Risk Locations:**
- `src-tauri/src/commands/storage.rs:2194, 2220` - `parse_team_members_from_output(...).expect(...)`
- `src-tauri/src/commands/storage.rs:2257, 2282` - `.find(...).unwrap()` after parsing
- `src-tauri/src/commands/claude.rs:1293-1444` - Multiple `.lock().unwrap()` calls

**Issue:** Using `expect()` or `unwrap()` on operations that can fail (mutex poisoning, Option being None) causes panics.

**Example:**
```rust
let pm = members.iter().find(|m| m.role_type == "pm").unwrap();
// If no PM found, this panics
```

### 2. Inconsistent Error Handling

**Pattern Issues:**
- Some functions return `Result<String, String>`
- Some return `Result<T, anyhow::Error>`
- Some return `Option<T>` and unwrap later
- Mix of `?` operator and `.map_err()` chaining

---

## Known Bugs/Limitations

### 1. Project Creation Progress Gets Stuck at 90%

**Bug:** When creating a custom project, the progress bar randomly progresses to ~90% then the operation hangs.

**Root Cause:** The bug was a combination of:
1. Using `std::process::Command::output()` (blocking) in async context
2. Stdin being piped (`Stdio::piped()`) when Claude Code waited for input
3. The random progress task completing while the actual Claude call was still blocking

**Fix Status:** Partially fixed in uncommitted changes - changed to `tokio::process::Command` with timeout and `Stdio::null()`.

### 2. No Cleanup of Static Global State

**Bug:** Static `OnceLock` collections in `message_middleware.rs` grow unbounded:
- `BROADCAST_SYNTHESIS_DONE`
- `CROSS_CHALLENGE_TRIGGERED`
- `PRESET_ROUND_TRACKER`
- `AWAITING_SYNTHESIS`

**Impact:** Memory grows over time as projects are created.

### 3. MCP Server Commands Block Event Loop

**Location:** `src-tauri/src/commands/mcp.rs:109`

The `execute_claude_mcp_command` function uses synchronous `Command::output()` and is called from:
- `mcp_add` (async command handler)
- `mcp_list` (async command handler)
- `mcp_get` (async command handler)
- `mcp_remove` (async command handler)

**Impact:** MCP operations can block the Tauri event loop.

---

## Scalability Limitations

### 1. Single SQLite Connection per Database

**Location:** `src-tauri/src/commands/agents.rs:119`

```rust
pub struct AgentDb(pub std::sync::Arc<std::sync::Mutex<Connection>>);
```

**Limitation:** All database operations share a single SQLite connection via a mutex. SQLite has limitations on concurrent writers.

**Impact:** High concurrency database operations will serialize and potentially timeout.

### 2. Process Registry in Memory

**Location:** `src-tauri/src/process/registry.rs`

All running processes are tracked in memory. If the app runs for a long time with many process creations/destructions:
- HashMap grows but doesn't shrink (without explicit cleanup)
- Each `ProcessHandle` holds `Arc<Mutex<Option<Child>>>` and `Arc<Mutex<String>>`

**Recommendation:** Add periodic cleanup of finished processes and consider using a more efficient data structure.

### 3. No Connection Pooling for External Services

The app makes direct CLI calls to Claude Code (`claude --print`) rather than using API access. This:
- Requires Claude Code to be installed
- Each invocation is a new process (expensive)
- No connection reuse or pooling

---

## API Design Issues

### 1. Monolithic Frontend API Client

**Location:** `src/lib/api.ts` (2700+ lines)

**Issue:** Single 2700+ line file contains all Tauri invoke wrappers:
- Makes debugging difficult
- Hard to tree-shake unused functions
- Single point of failure

**Recommendation:** Split by domain (agent API, session API, storage API, etc.)

### 2. Stringly-Typed Error Messages

**Pattern:**
```rust
.map_err(|e| e.to_string())?
.map_err(|e| format!("Failed to execute Claude Code: {}", e))?
```

**Issue:** Error messages are strings, making programmatic error handling difficult.

### 3. Inconsistent Command Return Types

- Some commands return `Result<T, String>`
- Some return `Result<T, anyhow::Error>`
- Some return the type directly (expecting frontend to handle via Result)

**Recommendation:** Standardize on `Result<T, String>` for Tauri commands for consistency with frontend.

---

## Missing Critical Features

### 1. No Retry Logic for Transient Failures

Network/disk failures are not retried. Any transient failure immediately returns an error.

### 2. No Circuit Breaker for External Dependencies

If Claude Code binary is broken or hangs, there's no circuit breaker pattern to fail fast.

### 3. No Request Timeout at Frontend Level

The frontend (`src/lib/api.ts`) calls `invoke()` with no default timeout. Long-running operations can hang indefinitely.

---

## Test Coverage Gaps

Based on TODO comments found:

| File | TODO Description | Priority |
|------|------------------|----------|
| `src-tauri/src/commands/mcp.rs:374` | Parse environment variables | MEDIUM |
| `src-tauri/src/commands/mcp.rs:676` | Implement actual status checking | HIGH |
| `src-tauri/src/agent_backend/cursor.rs:44-67` | Full Cursor CLI implementation stubs | HIGH |
| `src-tauri/src/agent_backend/codex.rs:44-67` | Full Codex CLI implementation stubs | HIGH |
| `src/components/ClaudeCodeSession.tsx:889-1195` | Pass agent_type and agent_name properly | MEDIUM |

---

## Recommendations Priority Order

1. **CRITICAL:** Complete the async fix for remaining `std::process::Command` usages in `storage.rs`
2. **HIGH:** Remove or properly manage static global state in `message_middleware.rs`
3. **HIGH:** Replace `unwrap()`/`expect()` with proper error handling
4. **MEDIUM:** Split large monolithic files into smaller modules
5. **MEDIUM:** Add frontend request timeouts
6. **MEDIUM:** Standardize error handling across backend commands
7. **LOW:** Implement proper circuit breaker for external dependencies

---

*Concerns audit: 2026-03-31*
