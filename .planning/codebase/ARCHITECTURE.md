# Architecture

**Analysis Date:** 2026-03-17

## Pattern Overview

**Overall:** Tauri 2 Desktop Application with React Frontend and Rust Backend

**Key Characteristics:**
- Tauri 2 provides native desktop shell with WebView frontend
- Frontend communicates with backend via Tauri invoke commands (IPC)
- State management via Zustand stores on frontend
- SQLite database via rusqlite for persistent storage
- Process spawning and management for Claude Code sessions and agents

## Layers

**Frontend (`src/`):**
- Purpose: React UI layer with TypeScript
- Location: `/Users/admin/Workspace/vibe-agent-team/main/src/`
- Contains: React components, hooks, stores, styles
- Depends on: `@tauri-apps/api` for backend communication, `zustand` for state, `react` for UI

**Backend (`src-tauri/src/`):**
- Purpose: Rust Tauri commands and system integration
- Location: `/Users/admin/Workspace/vibe-agent-team/main/src-tauri/src/`
- Contains: Tauri command handlers, process management, checkpoint system
- Depends on: `rusqlite`, `tokio`, `tauri`

**Database Layer:**
- Purpose: SQLite via rusqlite for persistent storage
- Location: `AgentDb` state in `main.rs`
- Tables: agents, agent_runs, projects, tasks, messages, checkpoints, settings
- Connection managed via `Mutex<Connection>` wrapped in `AgentDb` struct

**Commands Layer (`commands/`):**
- Purpose: Tauri command handlers grouped by domain
- Location: `/Users/admin/Workspace/vibe-agent-team/main/src-tauri/src/commands/`
- Modules: agents, claude, gsd, gsd_evaluation, mcp, message, requirements, storage, tasks, teammate, usage
- Pattern: Each module exports functions registered in `main.rs` `invoke_handler`

## Data Flow

**Frontend to Backend:**

1. User action in React component
2. Component calls `api.*` function from `src/lib/api.ts`
3. `api.ts` wraps `invoke` from `@tauri-apps/api/core`
4. Tauri IPC invokes Rust command handler
5. Command executes and returns serialized response

**Agent Execution Flow:**

1. User clicks "Execute Agent" in frontend
2. `api.executeAgent()` calls `invoke("execute_agent", {...})`
3. `execute_agent` in `commands/agents.rs` creates database record
4. Spawns Claude Code process via `tokio::process::Command`
5. Captures stdout/stderr and streams to frontend via `stream_session_output`
6. Frontend polls or listens for updates

**Project/Task Management Flow:**

1. Project created via `storage_create_project`
2. Backend creates workspace directory, initializes SQLite
3. Emits `project-initialized` event to frontend
4. Frontend updates state and shows project in ThreeLevelLayout

## Key Abstractions

**AgentDb:**
- Purpose: Database connection wrapper
- Examples: `src-tauri/src/commands/agents.rs` - `init_database()`
- Pattern: `std::sync::Arc<Mutex<Connection>>` for thread-safe access

**CheckpointState:**
- Purpose: Session checkpoint management
- Location: `src-tauri/src/checkpoint/state.rs`
- Pattern: Cloneable state managed by Tauri app

**ProcessRegistryState:**
- Purpose: Track running processes (agents, Claude sessions)
- Location: `src-tauri/src/process/registry.rs`
- Pattern: Global state for process lifecycle management

**Zustand Stores:**
- Purpose: Frontend state management
- Examples: `src/stores/agentStore.ts`, `src/stores/sessionStore.ts`
- Pattern: `create<State>()` with actions and selectors

## Entry Points

**Frontend Entry:**
- Location: `src/main.tsx`
- Triggers: Tauri WebView loads
- Responsibilities: Initialize React, analytics, providers, render `App`

**Backend Entry:**
- Location: `src-tauri/src/main.rs`
- Triggers: Application launch
- Responsibilities: Initialize database, proxy settings, checkpoint state, process registry, register all Tauri commands, setup window vibrancy (macOS)

**Web Server Entry (Optional):**
- Location: `src-tauri/src/web_main.rs`
- Triggers: Running with `cargo run --bin VibeAgentTeamWeb`
- Responsibilities: Alternative entry point for web-based access

## Error Handling

**Strategy:** Rust `Result` types with `anyhow` for error propagation

**Patterns:**
- Commands return `Result<T, String>` or `Result<T, anyhow::Error>`
- Frontend catches errors and displays via Toast component
- Database errors logged via `log` crate
- Process errors handled with try-catch in async contexts

## Cross-Cutting Concerns

**Logging:** `env_logger` crate initialized in `main()`

**Validation:** Input validation in command handlers before database operations

**Authentication:** Not applicable (local desktop app)

**Proxy Settings:**
- Location: `commands/proxy.rs`
- Loaded at startup from SQLite, applied via `apply_proxy_settings()`

---

*Architecture analysis: 2026-03-17*
