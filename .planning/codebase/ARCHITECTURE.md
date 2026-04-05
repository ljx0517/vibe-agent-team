# Architecture

**Analysis Date:** 2026-03-31

## Pattern Overview

**Overall:** Multi-layered desktop application with event-driven IPC communication

**Key Characteristics:**
- **Tauri 2 + React** hybrid architecture with Rust backend and TypeScript frontend
- **Two entry points**: Desktop app (macOS vibrancy, tray icon) and HTTP web server (phone/remote access)
- **Agent-centric design**: Spawns Claude Code as subprocesses, manages their lifecycle, tracks execution
- **Event-driven real-time updates**: Backend pushes events to frontend via `app.emit()`
- **SQLite persistence** with rusqlite for structured data and sqlite-vec for vector search

## Layers

### Frontend Layer (`src/`)

**Purpose:** React UI rendering and user interaction handling

**Location:** `src/`

**Contains:**
- React 18 components with TypeScript
- Zustand stores for state management
- Tailwind CSS v4 styling with shadcn/ui components
- API client wrapper (`src/lib/api.ts`) for Tauri invoke calls

**Depends on:** Tauri JavaScript API (`@tauri-apps/api/core`, `@tauri-apps/api/event`)

**Used by:** End user via desktop window or web browser

---

### API Client Layer (`src/lib/api.ts`)

**Purpose:** Centralized wrapper for all Tauri invoke calls, providing TypeScript-friendly interface

**Location:** `src/lib/api.ts` (2700+ lines)

**Contains:**
- Type definitions for all data structures (Agent, AgentRun, Project, Session, Task, etc.)
- Methods for every backend command (listAgents, executeAgent, createCheckpoint, etc.)
- Unified error handling and response transformation

**Key Pattern:**
```typescript
// Example from src/lib/api.ts
export async function listAgentRuns(): Promise<AgentRunWithMetrics[]> {
  return invoke<AgentRunWithMetrics[]>("list_agent_runs");
}
```

---

### State Management Layer (`src/stores/`)

**Purpose:** Client-side reactive state management using Zustand

**Location:** `src/stores/`

**Stores:**
- `agentStore.ts` - Agent runs, session outputs, polling management
- `sessionStore.ts` - Projects, sessions, current session state

**Pattern:**
```typescript
// From src/stores/agentStore.ts
const agentStore: StateCreator<AgentState, ...> = (set, get) => ({
  agentRuns: [],
  runningAgents: new Set(),
  fetchAgentRuns: async (forceRefresh = false) => { ... }
});
```

**Used by:** React components via Zustand hooks

---

### Tauri Command Handler Layer (`src-tauri/src/commands/`)

**Purpose:** Rust command handlers registered with Tauri, implementing business logic

**Location:** `src-tauri/src/commands/`

**Key Files:**
- `agents.rs` (106KB) - Agent CRUD, execution, subprocess spawning
- `claude.rs` (89KB) - Session management, checkpoints, hooks
- `storage.rs` (92KB) - SQLite wrapper, project management
- `message_middleware.rs` (168KB) - Inter-agent messaging pipeline
- `tasks.rs` - Kanban board task management
- `mcp.rs` - MCP server registry and lifecycle
- `gsd.rs` / `gsd_evaluation.rs` / `requirements.rs` - GSD workflow

**State Types:**
- `AgentDb` - SQLite connection wrapped in `Arc<Mutex<Connection>>`
- `CheckpointState` - Per-session checkpoint/timeline state
- `ProcessRegistryState` - Tracks running agent/claude processes by PID

---

### Agent Backend Abstraction Layer (`src-tauri/src/agent_backend/`)

**Purpose:** Unified interface for different CLI agent tools

**Location:** `src-tauri/src/agent_backend/`

**Pattern:**
```rust
// From src-tauri/src/agent_backend/mod.rs
pub trait AgentBackend: Send + Sync {
    fn tool_name(&self) -> &str;
    fn find_binary(&self) -> Result<String, String>;
    fn build_command(&self, binary_path: &str, opts: &SpawnOptions) -> Result<tokio::process::Command, String>;
    fn parse_output_line(&self, line: &str) -> Option<AgentEvent>;
    fn sessions_dir(&self) -> Option<PathBuf>;
    fn skills_dir(&self, project_path: &str) -> PathBuf;
}
```

**Implementations:**
- `claude.rs` - Claude CLI backend (default, full implementation)
- `cursor.rs` - Cursor CLI backend (skeleton)
- `codex.rs` - Codex CLI backend (skeleton)

---

### Process Registry Layer (`src-tauri/src/process/`)

**Purpose:** Central tracking of all running agent/session processes

**Location:** `src-tauri/src/process/registry.rs`

**Key Types:**
```rust
pub enum ProcessType {
    AgentRun { agent_id: String, agent_name: String },
    ClaudeSession { session_id: String },
    TeammateAgent { agent_id: String, agent_name: String },
}

pub struct ProcessInfo {
    pub run_id: String,
    pub process_type: ProcessType,
    pub pid: u32,
    pub started_at: DateTime<Utc>,
    pub project_path: String,
    pub task: String,
    pub model: String,
}
```

**Capabilities:**
- Process registration/deregistration
- Graceful shutdown with SIGTERM, fallback to SIGKILL
- Live output accumulation
- Async stdin message sending via `send_to_process_async()`
- SIGINT double-tap for Claude interrupt

---

### Checkpoint Layer (`src-tauri/src/checkpoint/`)

**Purpose:** Session timeline and state snapshots with branching support

**Location:** `src-tauri/src/checkpoint/`

**Modules:**
- `mod.rs` - Core types (Checkpoint, TimelineNode, SessionTimeline, CheckpointStrategy)
- `state.rs` - CheckpointState management
- `storage.rs` - File persistence with zstd compression
- `manager.rs` - Checkpoint operations

**Key Types:**
```rust
pub struct Checkpoint {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub message_index: usize,
    pub timestamp: DateTime<Utc>,
    pub description: Option<String>,
    pub parent_checkpoint_id: Option<String>,
    pub metadata: CheckpointMetadata,
}

pub enum CheckpointStrategy {
    Manual,
    PerPrompt,
    PerToolUse,
    Smart,  // Default
}
```

---

### Protocol Layer (`src-tauri/src/protocol/`)

**Purpose:** Claude CLI control protocol for tool approval and permission modes

**Location:** `src-tauri/src/protocol/`

**Modules:**
- `client.rs` - ApprovalClient, RuleBasedApprovalClient
- `peer.rs` - ControlRequestHandler, ProtocolPeer
- `types.rs` - ApprovalStatus, ControlRequestType, PermissionMode

---

### Web Server Layer (`src-tauri/src/web_server.rs`)

**Purpose:** HTTP server for phone/remote access to the application

**Location:** `src-tauri/src/web_server.rs`

**Framework:** Axum (Rust HTTP framework)

**Features:**
- WebSocket support for real-time Claude execution
- REST endpoints for commands
- CORS handling for cross-origin requests

---

## Data Flow

### Frontend to Backend Communication

**Pattern:** Request-response via Tauri invoke

```
React Component
    │
    ▼
src/lib/api.ts  (invoke wrapper)
    │
    ▼
Tauri invoke()  ──────────────────►  Rust Command Handler
    │                                        │
    │                                        ▼
    │                               Commands Module
    │                                        │
    │                                        ▼
    │                               Business Logic
    │                                        │
    │                                        ▼
    │                               SQLite / Process Registry
    │                                        │
◄────┘                                        │
Response                               Return Result
```

**Example:**
```typescript
// From src/lib/api.ts
export async function listAgentRuns(): Promise<AgentRunWithMetrics[]> {
  return invoke<AgentRunWithMetrics[]>("list_agent_runs");
}
```

### Backend to Frontend Communication

**Pattern:** Event emission via `app.emit()`

```
Rust Backend                              React Frontend
      │                                        │
      ▼                                        │
app.emit("claude-output:{sessionId}", payload) │
      │                                        │
      ▼                                        │
Tauri Event System ───────────────────────────►
      │                                        │
      ▼                                        │
listen("claude-output:{sessionId}", handler)   │
      │                                        │
      ▼                                        │
Update Zustand Store ◄─────────────────────────┘
```

**Key Events:**
- `claude-output:{sessionId}` - Streaming output
- `claude-error:{sessionId}` - Error messages
- `claude-complete:{sessionId}` - Session completion
- `project-progress` - Project creation progress
- `task-changed` - Kanban board updates
- `agent-run-update` - Agent execution updates

**Example from `src/components/ClaudeCodeSession.tsx`:**
```typescript
const outputUnlisten = await listen(`claude-output:${sessionId}`, async (event: any) => {
  handleStreamMessage(evt.payload);
});
```

### Agent Execution Flow

```
Frontend                                    Backend
   │                                            │
   ▼                                            │
execute_agent { agentId, projectPath, task }   │
   │                                            │
   ▼                                            │
                                              ┌─► create_backend(AgentTool::Claude)
                                              │
                                              ▼
                                              Spawn `claude --print --init` subprocess
                                              │
                                              ▼
                                              Register in ProcessRegistry
                                              │
                                              ▼
                    Stream stdout via app.emit ◄───┘
```

---

## State Management

### Rust Backend State (Tauri State)

**AgentDb:**
```rust
pub struct AgentDb(pub std::sync::Arc<std::sync::Mutex<Connection>>);
```
- Initialized in `main.rs` setup via `init_database()`
- Managed via `app.manage(AgentDb(...))`
- All command handlers receive `State<'_, AgentDb>`

**CheckpointState:**
```rust
pub struct CheckpointState { ... }
```
- Initialized in `main.rs` setup
- Manages session timelines and file snapshots
- Async operations via tokio runtime

**ProcessRegistryState:**
```rust
pub struct ProcessRegistryState(pub Arc<ProcessRegistry>);
```
- Default initialized
- Tracks all running processes across agent types

### React Frontend State (Zustand)

**agentStore:**
- `agentRuns: AgentRunWithMetrics[]`
- `runningAgents: Set<string>`
- `sessionOutputs: Record<string, string>`

**sessionStore:**
- `projects: Project[]`
- `sessions: Record<string, Session[]>`
- `currentSessionId: string | null`

---

## Key Architectural Decisions

### 1. Process Model

**Decision:** Spawn Claude Code as subprocess, not sidecar/service

**Rationale:**
- Claude Code is the primary execution environment
- Each agent/session gets its own subprocess
- ProcessRegistry tracks lifecycle, not the CLI itself

**Process Types:**
- `AgentRun` - Custom CC Agent execution
- `ClaudeSession` - Direct Claude Code session
- `TeammateAgent` - Team member agent with resident process mode

### 2. Communication Protocol

**Decision:** Use stream-json format for Claude CLI communication

**Rationale:**
- Claude Code supports `--input-format stream-json`
- Allows structured message passing with role/content
- Supports multimodal input (text + images)

**Message Format:**
```json
{"type":"user","message":{"role":"user","content":"Hello"}}
```

### 3. Database Strategy

**Decision:** SQLite with rusqlite (bundled), not separate database server

**Rationale:**
- Desktop app needs self-contained storage
- SQLite is file-based, easy to backup/sync
- rusqlite provides synchronous and async (via spawn_blocking) access

**Key Tables:**
- `agents` - CC Agent definitions
- `agent_runs` - Execution history
- `tasks` - Kanban board
- `messages` - Inter-agent messages
- `gsd_assignments` - GSD workflow state
- `requirement_states` / `requirement_reviews` - Requirements workflow
- `gsd_evaluations` / `gsd_evaluation_reviews` - GSD evaluation workflow
- `app_settings` - Key-value configuration
- `workspaces` / `projects` / `repos` - Project structure

### 4. Checkpoint/Timeline Design

**Decision:** Per-session branching timeline with content-addressable file storage

**Rationale:**
- Supports fork/branch metaphor like Git
- File snapshots enable full restore
- Compressed storage (zstd) keeps size manageable

### 5. Two Entry Points

**Desktop App (`main.rs`):**
- Full Tauri functionality
- macOS vibrancy, tray icon
- Native window management

**Web Server (`web_main.rs`):**
- Standalone HTTP server
- Uses same command modules
- Different state initialization (no app.handle())

---

## Error Handling

### Frontend

**Pattern:** try-catch with Zustand error state

```typescript
// From src/stores/agentStore.ts
try {
  const runs = await api.listAgentRuns();
  set({ agentRuns: runs, isLoadingRuns: false });
} catch (error) {
  set({ error: error.message, isLoadingRuns: false });
}
```

### Backend

**Pattern:** Result type with String error messages

```rust
// Most commands return Result<T, String>
pub async fn list_agent_runs(db: State<'_, AgentDb>) -> Result<Vec<AgentRun>, String> {
  // ... implementation
  Ok(runs)
}
```

### Process Failures

**Strategy:** SIGINT twice (simulating double-ESC) for graceful interrupt

```rust
// From process/registry.rs
pub async fn send_interrupt(&self, run_id: &str) -> Result<bool, String> {
    // Send SIGINT twice
    std::process::Command::new("kill").arg("-2").arg(pid.to_string()).output()?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::process::Command::new("kill").arg("-2").arg(pid.to_string()).output()?;
}
```

---

## Cross-Cutting Concerns

### Logging

**Backend:** `env_logger` crate, initialized in main

```rust
env_logger::init();
log::info!("Starting application");
log::error!("Failed to connect: {}", e);
```

### Authentication

**Approach:** Proxy settings management via `commands/proxy.rs`

```rust
pub struct ProxySettings {
    pub enabled: bool,
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub no_proxy: Option<String>,
    pub all_proxy: Option<String>,
}
```

### Event-Driven Architecture

**Pattern:** Session-scoped event listeners in frontend

```typescript
// From ClaudeCodeSession.tsx
await listen(`claude-output:${sessionId}`, handler);
await listen(`claude-error:${sessionId}`, handler);
await listen(`claude-complete:${sessionId}`, handler);
```

### Validation

**Approach:** Hook validation via `validate_hook_command`

```rust
// From commands/claude.rs
pub async fn validate_hook_command(cmd: String) -> Result<bool, String>
```

---

*Architecture analysis: 2026-03-31*
