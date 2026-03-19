# Architecture

## Overall Pattern

- **Frontend:** React + TypeScript SPA with Zustand state management
- **Backend:** Rust Tauri 2 desktop application with SQLite persistence
- **Communication:** Tauri invoke commands (IPC) + optional WebSocket bridge for web mode

## Architecture Layers

### Frontend Layers (`src/`)

```
UI Components → Hooks → Zustand Stores → Tauri Invoke
```

- **UI Components** (`src/components/`, `src/components/ui/`)
  - React components with Tailwind CSS v4 styling
  - shadcn/ui component library
  - Framer Motion for animations

- **Hooks** (`src/hooks/`)
  - Custom React hooks for data fetching and business logic

- **Contexts** (`src/contexts/`)
  - React context providers (e.g., TabContext)

- **Stores** (`src/stores/`)
  - Zustand stores for global state management
  - Pattern: `subscribeWithSelector` middleware

- **Services** (`src/services/`)
  - API service modules (`ApiService.ts`, `ClaudeCodeService.ts`, `UsageService.ts`)

- **Analytics** (`src/lib/analytics/`)
  - PostHog integration with consent-gated initialization

### Backend Layers (`src-tauri/src/`)

```
Tauri Commands → Business Logic → Data Access → SQLite
```

- **Commands** (`commands/`)
  - `agents.rs` — Agent CRUD and lifecycle
  - `message_middleware.rs` — Message routing and transformation
  - `storage.rs` — General storage operations
  - `task_parser.rs` — Task parsing from natural language
  - `task_scheduler.rs` — Task scheduling logic
  - `tasks.rs` — Task CRUD
  - `teammate.rs` — Teammate management
  - `claude.rs`, `mcp.rs`, `usage.rs`, `checkpoint.rs`

- **Agent Backend Trait** (`agent_backend.rs`)
  - `AgentBackend` trait defines interface for agent execution
  - Implementations: Claude Code, Cursor, Codex (stub)

- **Checkpoint** (`checkpoint/`)
  - Session state persistence
  - zstd compression for state snapshots
  - Timeline management

- **Process** (`process/`)
  - `ProcessRegistry` — tracks spawned processes
  - Process lifecycle management
  - PTY support for interactive terminals

- **Protocol** (`protocol/`)
  - JSON message serialization
  - Peer communication with error handling

- **Database** (`db.rs`)
  - SQLite connection wrapper
  - Schema management
  - `AgentDb` wrapper for agent-specific queries

- **Web Server** (`web_server.rs`, `web_main.rs`)
  - axum-based web server for remote access
  - WebSocket bridge to Claude Code subprocess

## Data Flow

### Tauri Invoke Flow
1. Frontend calls `invoke("command_name", payload)`
2. Tauri routes to Rust command handler
3. Handler validates input, executes business logic
4. Results returned via `Result<T, String>` or `Result<T, anyhow::Error>`

### Agent Execution Flow
1. User requests agent creation/execution
2. Backend spawns Claude Code subprocess via tokio
3. Messages routed through `message_middleware.rs`
4. Checkpoint saved periodically via `checkpoint/` module

### Web Mode Flow
1. Browser connects to `VibeAgentTeamWeb` server
2. WebSocket bridge established
3. Commands proxied to desktop backend
4. Responses streamed back via WebSocket

## Key Abstractions

- **`AgentBackend` trait** — Interface for all agent execution backends
- **`AgentDb` wrapper** — Type-safe SQLite queries for agent data
- **`ProcessRegistry`** — Global process tracking and lifecycle management
- **`CheckpointState`** — Session state snapshot with compression

## Entry Points

- **Desktop:** `src-tauri/src/main.rs` → `lib.rs` → Tauri app builder
- **Web Server:** `src-tauri/src/web_main.rs` → `web_server.rs`
- **Frontend:** `src/main.tsx` → React app with Tauri integration
