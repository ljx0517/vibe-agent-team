# Codebase Structure

**Analysis Date:** 2026-03-17

## Directory Layout

```
vibe-agent-team/main/
├── src/                      # Frontend (React + TypeScript)
├── src-tauri/                # Backend (Rust + Tauri)
├── src-libs/                 # External libraries
├── docs/                     # Documentation
├── reference/                # Reference materials
├── scripts/                  # Build/utility scripts
├── .github/                  # GitHub workflows
├── package.json              # Frontend dependencies
├── tsconfig.json             # TypeScript config
├── vite.config.ts            # Vite config
├── Cargo.toml                # Rust dependencies
└── .planning/                # Planning documents (generated)
```

## Directory Purposes

**Frontend (`src/`):**
- Purpose: React UI layer
- Contains: Components, hooks, stores, lib utilities, styles
- Key files: `App.tsx`, `main.tsx`

**Backend (`src-tauri/`):**
- Purpose: Rust Tauri application
- Contains: Command handlers, database, process management, checkpoints
- Key files: `main.rs`, `lib.rs`, `commands/*.rs`

**Tauri Config:**
- Location: `src-tauri/tauri.conf.json`
- Purpose: Window config, permissions, capabilities

## Key File Locations

**Entry Points:**
- `src/main.tsx`: Frontend React entry
- `src-tauri/src/main.rs`: Backend Tauri entry (desktop mode)
- `src-tauri/src/web_main.rs`: Web server entry (optional)

**Configuration:**
- `package.json`: Frontend dependencies and scripts
- `tsconfig.json`: TypeScript configuration
- `vite.config.ts`: Vite bundler configuration
- `src-tauri/Cargo.toml`: Rust dependencies
- `src-tauri/tauri.conf.json`: Tauri app configuration

**Core Logic - Frontend:**
- `src/App.tsx`: Main app component with view routing
- `src/lib/api.ts`: Tauri invoke wrappers
- `src/stores/*.ts`: Zustand state stores
- `src/components/*.tsx`: React components
- `src/hooks/*.ts`: Custom React hooks

**Core Logic - Backend:**
- `src-tauri/src/commands/agents.rs`: Agent CRUD and execution
- `src-tauri/src/commands/claude.rs`: Claude Code session management
- `src-tauri/src/commands/storage.rs`: Project and database operations
- `src-tauri/src/commands/tasks.rs`: Task kanban board
- `src-tauri/src/commands/gsd.rs`: Get-Shit-Done workflow
- `src-tauri/src/process/`: Process spawning and registry

**Testing:**
- `src-tauri/tests/integration/`: Rust integration tests

## Naming Conventions

**Files:**
- Components: `PascalCase.tsx` (e.g., `AgentRunView.tsx`, `SessionList.tsx`)
- Hooks: `camelCase.ts` (e.g., `useAnalytics.ts`, `useDebounce.ts`)
- Stores: `camelCase.ts` (e.g., `agentStore.ts`, `sessionStore.ts`)
- Rust modules: `snake_case.rs` (e.g., `agents.rs`, `task_scheduler.rs`)

**Directories:**
- General: `kebab-case/` or `camelCase/` depending on context
- React: Often flat with semantic grouping
- Rust: `snake_case/`

**Functions/Variables:**
- TypeScript: `camelCase` (functions), `PascalCase` (components/types)
- Rust: `snake_case` (functions/variables), `PascalCase` (types)

**Types/Interfaces:**
- TypeScript: `PascalCase` (e.g., `AgentRun`, `Project`)
- Rust: `PascalCase` structs (e.g., `Agent`, `AgentRun`)

## Where to Add New Code

**New Feature (Frontend):**
- Implementation: `src/components/`
- Tests: Not present (frontend tests minimal)
- Store updates: `src/stores/`

**New Command (Backend):**
- Implementation: Add to `src-tauri/src/commands/`
- Register: Add to `invoke_handler` in `main.rs`
- Database: Update `init_database()` in `commands/agents.rs`

**New Component/Module:**
- React component: `src/components/`
- Rust module: `src-tauri/src/commands/` or new module in `src-tauri/src/`

**Utilities:**
- Frontend: `src/lib/` or `src/hooks/`
- Backend: New file in appropriate module

## Special Directories

**`.planning/codebase/`:**
- Purpose: Generated architecture/structure documents
- Generated: Yes (by this analysis)
- Committed: Yes

**`src/components/ui/`:**
- Purpose: shadcn/ui base components
- Contains: Button, Dialog, Select, etc.

**`src/components/claude-code-session/`:**
- Purpose: Claude Code session-specific components
- Contains: `MessageList.tsx`, `PromptQueue.tsx`, `useCheckpoints.ts`

**`src-tauri/src/checkpoint/`:**
- Purpose: Session checkpoint and timeline management
- Contains: State management, storage, diff computation

**`src-tauri/src/agent_backend/`:**
- Purpose: Abstraction for different AI backends
- Contains: `claude.rs`, `codex.rs`, `cursor.rs`

---

*Structure analysis: 2026-03-17*
