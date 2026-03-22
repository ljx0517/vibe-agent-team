# Technical Concerns

## Technical Debt

### Large Command Files
- `src-tauri/src/commands/agents.rs` — 2000+ lines
- `src-tauri/src/commands/message_middleware.rs` — 2000+ lines
- `src-tauri/src/commands/storage.rs` — 2000+ lines
- `src-tauri/src/commands/task_parser.rs` — 2000+ lines

### Large Frontend Components
- Multiple React components exceed 1500 lines
- `src/CCAgents.tsx`
- `src/UsageDashboard.tsx`
- Other tab components

### Stub Implementations
- Cursor agent backend: `src-tauri/src/agent_backends/cursor.rs` — stub only
- Codex agent backend: `src-tauri/src/agent_backends/codex.rs` — stub only
- Only Claude Code backend is functional

### UI TODO Stubs
- Multiple `TODO` stubs present in frontend UI components

## Security Issues

### Web Server Security (CRITICAL)
- `web_server.rs` binds to `0.0.0.0` (exposed to network)
- CORS configured with `allow_origin(Any)`
- **No authentication** on web server endpoints
- **Anyone with network access can control the app**

### Type Safety Workarounds
- Heavy `as any` casting in TypeScript (`src/` and `src-tauri/`)
- Bypasses TypeScript strict mode protections

### Shell Command Injection Risk
- User input flows through shell command construction in `commands/`
- Commands appear to use parameterized queries for DB, but shell commands may not

## Performance Issues

### Untracked Async Tasks
- `tokio::spawn` calls without `AbortHandle` tracking
- Spawned tasks cannot be cancelled or monitored
- Potential for orphaned background tasks

### Regex Recompilation
- Regular expressions compiled on every function call
- No caching of compiled regex patterns

### Checkpoint Throttling
- No throttling on checkpoint saves
- Large sessions could cause frequent disk I/O

## Unsafe Code Patterns

### Unsafe Rust Implementations
- `message_middleware.rs` — contains `unsafe impl` blocks
- `proxy.rs` — unsafe FFI blocks for external process communication
- Unsafe code requires additional review and testing

### Panic Risk in Production
- Multiple `unwrap()` and `expect()` calls in production code paths
- `protocol.rs` JSON serialization will panic on malformed data
- No graceful error recovery for unexpected states

## Uncommitted Changes (Warning)

### Large Uncommitted Modifications
- `message_middleware.rs` — +2391 lines of uncommitted changes
- `src-tauri/src/commands/message.rs` — modified
- `src-tauri/src/commands/storage.rs` — modified
- `src-tauri/src/commands/agents.rs` — modified
- `src-tauri/src/main.rs` — modified

**Warning:** These files have significant uncommitted work. Ensure changes are reviewed before committing.

## Fragile Areas

### Message Middleware Complexity
- `message_middleware.rs` — 2000+ lines of complex routing logic
- Static global state management
- Difficult to test and maintain

### Manual Process Lifecycle
- Process management in `process.rs` uses manual tracking
- No automatic cleanup on crash
- Process registry could become inconsistent

### JSON Serialization
- `protocol.rs` uses `unwrap()` on JSON serialization
- Will panic on malformed data instead of graceful error handling

### Static Global State
- `message_middleware.rs` uses `static mut` or similar patterns
- Not thread-safe by default
- Potential for data races

## Test Coverage Gaps

### Zero Frontend Tests
- No test files in `src/` directory
- No test framework configured for frontend
- All React components and Zustand stores untested

### Minimal Backend Tests
- Only 2 integration test files
- Most critical command handlers entirely untested:
  - `agents.rs`
  - `tasks.rs`
  - `teammate.rs`
  - `checkpoint.rs`
  - `message_middleware.rs`

### No E2E Tests
- No tests for actual Claude Code subprocess interaction
- No tests for web server functionality

## API Design Issues

### Error Handling Inconsistency
- Some commands return `Result<T, String>`
- Some return `Result<T, anyhow::Error>`
- Frontend must handle both error formats

### Missing Validation
- Input validation appears minimal
- User-provided data not always sanitized

## Dependency Concerns

### Hardcoded Secrets
- PostHog API key hardcoded in `src/lib/analytics/index.ts`
- Should be moved to environment variables or user config

### Outdated Claude Code Version
- References Claude Code v1.0.41
- May need updating for newer Claude Code releases

## Recommendations

### Immediate
1. Add authentication to web server or disable by default
2. Remove `allow_origin(Any)` CORS configuration
3. Add frontend test framework (Vitest)
4. Increase command handler test coverage

### Short-term
1. Split large command files into smaller modules
2. Add `AbortHandle` tracking for spawned tasks
3. Cache compiled regex patterns
4. Replace `unwrap()` with proper error handling

### Long-term
1. Implement proper frontend E2E testing
2. Refactor message middleware to reduce complexity
3. Add comprehensive integration test suite
4. Remove `as any` casts with proper typing
