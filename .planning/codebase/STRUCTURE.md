# Codebase Structure

**Analysis Date:** 2026-03-31

## Directory Layout

```
/Users/admin/Workspace/vibe-agent-team/main/
├── src/                              # Frontend (React + TypeScript)
│   ├── main.tsx                      # React entry point
│   ├── App.tsx                       # Root component with routing
│   ├── components/                   # React components
│   ├── stores/                       # Zustand state stores
│   ├── lib/                          # API client and utilities
│   ├── hooks/                        # Custom React hooks
│   ├── contexts/                     # React contexts
│   ├── types/                        # TypeScript type definitions
│   ├── services/                     # Service modules
│   └── styles.css                    # Global styles
├── src-tauri/                        # Backend (Rust + Tauri)
│   ├── src/
│   │   ├── main.rs                   # Desktop app entry point
│   │   ├── lib.rs                    # Library root (mobile entry)
│   │   ├── web_main.rs               # Web server entry point
│   │   ├── web_server.rs             # Axum web server implementation
│   │   ├── commands/                 # Tauri command handlers
│   │   ├── agent_backend/            # Agent tool abstraction
│   │   ├── checkpoint/               # Session checkpoint/timeline
│   │   ├── process/                 # Process registry
│   │   ├── protocol/                # Claude CLI control protocol
│   │   ├── approvals/               # Tool approval system
│   │   └── claude_binary.rs         # Claude binary discovery
│   ├── Cargo.toml                    # Rust dependencies
│   └── tauri.conf.json               # Tauri configuration
├── .planning/                        # Project planning docs
└── docs/                             # Additional documentation
```

## Directory Purposes

### Frontend Source (`src/`)

**Purpose:** React 18 + TypeScript + Vite frontend application

**Key Files:**
- `src/main.tsx` - React entry point, renders App
- `src/App.tsx` - Root component with view state management
- `src/styles.css` - Global styles (Tailwind + custom)

**Subdirectories:**

| Directory | Purpose | Key Files |
|-----------|---------|-----------|
| `components/` | React UI components (74 total) | `CCAgents.tsx`, `Settings.tsx`, `SessionList.tsx`, `MCPManager.tsx`, etc. |
| `components/ui/` | shadcn/ui base components | `button.tsx`, `dialog.tsx`, `input.tsx`, `toast.tsx`, etc. |
| `components/claude-code-session/` | Claude session UI logic | `MessageList.tsx`, `useCheckpoints.ts` |
| `components/widgets/` | Reusable widget components | `BashWidget.tsx`, `LSWidget.tsx`, `TodoWidget.tsx` |
| `stores/` | Zustand state management | `agentStore.ts`, `sessionStore.ts` |
| `lib/` | API client and utilities | `api.ts` (2700+ lines), `apiAdapter.ts`, `analytics/` |
| `hooks/` | Custom React hooks | `useApiCall.ts`, `useLoadingState.ts`, `useTheme.ts` |
| `contexts/` | React context providers | `ThemeContext.tsx` |
| `types/` | TypeScript type definitions | `hooks.ts` |
| `services/` | Service modules | `tabPersistence.ts` |
| `assets/` | Static assets | fonts, images, audio |

---

### Backend Source (`src-tauri/src/`)

**Purpose:** Rust backend with Tauri 2 framework

**Entry Points:**
- `src-tauri/src/main.rs` - Desktop app with macOS vibrancy and tray icon
- `src-tauri/src/web_main.rs` - HTTP server for phone/remote access
- `src-tauri/src/lib.rs` - Mobile entry point and module declarations

**Subdirectories:**

| Directory | Purpose | Key Types/Files |
|-----------|---------|----------------|
| `commands/` | Tauri command handlers (18 modules) | `agents.rs`, `claude.rs`, `storage.rs`, `tasks.rs`, etc. |
| `commands/templates/` | SKILL.md templates for project/team creation | `create-project-team/SKILL.md`, `task-execution/SKILL.md`, etc. |
| `agent_backend/` | Agent tool abstraction layer | `mod.rs` (AgentBackend trait), `claude.rs`, `cursor.rs`, `codex.rs` |
| `checkpoint/` | Session checkpoint and timeline | `mod.rs`, `state.rs`, `storage.rs`, `manager.rs` |
| `process/` | Process registry for tracking running processes | `registry.rs` (ProcessRegistry, ProcessRegistryState) |
| `protocol/` | Claude CLI control protocol | `client.rs`, `peer.rs`, `types.rs` |
| `approvals/` | Tool approval system | `manager.rs`, `service.rs` |

---

### Commands Directory (`src-tauri/src/commands/`)

| File | Purpose | Key Functions |
|------|---------|---------------|
| `mod.rs` | Module declarations | Lists all command submodules |
| `agents.rs` (106KB) | Agent CRUD and execution | `create_agent`, `execute_agent`, `list_agent_runs`, `init_database` |
| `claude.rs` (89KB) | Session and checkpoint management | `create_checkpoint`, `execute_claude_code`, `get_session_timeline` |
| `storage.rs` (92KB) | SQLite wrapper, project management | `storage_list_tables`, `storage_execute_sql`, `storage_create_project` |
| `message_middleware.rs` (168KB) | Inter-agent messaging pipeline | `send_message`, `get_messages`, broadcast/synthesis logic |
| `message.rs` | Message storage and retrieval | `save_message_response`, `get_preset_project_token_usage` |
| `tasks.rs` | Kanban board task management | `list_tasks`, `create_task`, `update_task`, `move_task` |
| `task_scheduler.rs` | Task assignment and scheduling | `trigger_parse_tasks`, `assign_task` |
| `task_parser.rs` | Task parsing from text | Task extraction and parsing |
| `gsd.rs` | GSD workflow execution | `gsd_execute_phase`, `list_gsd_plans` |
| `gsd_evaluation.rs` | GSD option evaluation | `start_gsd_evaluation`, `add_gsd_evaluation_review` |
| `requirements.rs` | Requirements gathering workflow | `create_requirement_state`, `finalize_requirements` |
| `mcp.rs` | MCP server registry | `mcp_add`, `mcp_list`, `mcp_serve`, `mcp_test_connection` |
| `teammate.rs` | Teammate agent management | `start_teammate_agent`, `send_to_teammate`, `stop_teammate_agent` |
| `usage.rs` | API usage tracking | `get_usage_stats`, `get_session_stats` |
| `slash_commands.rs` | Slash command management | `slash_commands_list`, `slash_command_save` |
| `name_generator.rs` | Random name generation | `random_english_name`, `get_random_color` |
| `proxy.rs` | Proxy settings management | `get_proxy_settings`, `save_proxy_settings` |
| `templates/` | Project/agent templates (SKILL.md files) | See Templates section below |

---

## Key File Locations

### Entry Points

| File | Purpose |
|------|---------|
| `src/main.tsx` | React application entry point |
| `src/App.tsx` | Root React component with view state |
| `src-tauri/src/main.rs` | Desktop app entry point (macOS vibrancy, tray) |
| `src-tauri/src/web_main.rs` | Web server entry point |
| `src-tauri/src/lib.rs` | Mobile entry point and module declarations |

### Configuration

| File | Purpose |
|------|---------|
| `src-tauri/tauri.conf.json` | Tauri app configuration |
| `src-tauri/Cargo.toml` | Rust dependencies |
| `package.json` | Node dependencies |
| `vite.config.ts` | Vite build configuration |
| `tsconfig.json` | TypeScript configuration |

### Core Logic

| File | Purpose |
|------|---------|
| `src/lib/api.ts` | TypeScript API client (2700+ lines) |
| `src-tauri/src/commands/agents.rs` | Agent CRUD and execution |
| `src-tauri/src/commands/claude.rs` | Session management |
| `src-tauri/src/commands/storage.rs` | SQLite operations |
| `src-tauri/src/process/registry.rs` | Process lifecycle |

### State Management

| File | Purpose |
|------|---------|
| `src/stores/agentStore.ts` | Agent runs and outputs state |
| `src/stores/sessionStore.ts` | Projects and sessions state |
| `src-tauri/src/commands/storage.rs` | Server-side AgentDb state |

### Testing

| File | Purpose |
|------|---------|
| `src-tauri/src/process/registry.rs` (tests) | ProcessRegistry unit tests |

---

## Naming Conventions

### Files

| Pattern | Example | Location |
|---------|---------|----------|
| PascalCase for components | `AgentRunView.tsx`, `SessionList.tsx` | `src/components/` |
| camelCase for utilities | `useApiCall.ts`, `useDebounce.ts` | `src/hooks/` |
| camelCase for stores | `agentStore.ts`, `sessionStore.ts` | `src/stores/` |
| camelCase for services | `api.ts`, `apiAdapter.ts` | `src/lib/` |
| snake_case for Rust | `storage.rs`, `message_middleware.rs` | `src-tauri/src/` |
| kebab-case for templates | `create-project-team/` | `src-tauri/src/commands/templates/` |

### Directories

| Pattern | Example | Location |
|---------|---------|----------|
| kebab-case for components | `claude-code-session/`, `widgets/` | `src/components/` |
| lowercase for utilities | `hooks/`, `lib/`, `stores/` | `src/` |
| snake_case for Rust | `agent_backend/`, `checkpoint/` | `src-tauri/src/` |

### TypeScript/JavaScript

| Pattern | Example |
|---------|---------|
| PascalCase for types/interfaces | `AgentRunWithMetrics`, `Project` |
| camelCase for functions/variables | `fetchAgentRuns`, `sessionOutputs` |
| UPPER_SNAKE_CASE for constants | `BROADCAST_MAX_ROUNDS` |

### Rust

| Pattern | Example |
|---------|---------|
| PascalCase for structs/enums | `ProcessRegistry`, `ProcessType` |
| snake_case for functions/fields | `register_process`, `run_id` |
| SCREAMING_SNAKE_CASE for consts | `BROADCAST_SYNTHESIS_DONE` |

---

## Where to Add New Code

### New Feature (Frontend)

**Primary code:** `src/components/`
- Create new component file (PascalCase.tsx)
- Co-locate tests if any: `src/components/__tests__/`

**State management:** `src/stores/`
- Add to existing store or create new store file
- Use Zustand with `subscribeWithSelector` middleware

**API integration:** `src/lib/api.ts`
- Add new function wrapping Tauri invoke call

**Type definitions:** `src/lib/api.ts` (types section at top)
- Add TypeScript interface for new data structure

### New Command Handler (Backend)

**Implementation:** `src-tauri/src/commands/{feature}.rs`
- Create new file with command functions
- Use `#[tauri::command]` attribute for exported functions

**Registration:** `src-tauri/src/main.rs`
- Import the new module in `commands` module
- Add function imports to top of main.rs
- Add to `invoke_handler(tauri::generate_handler![...])` macro

**State management:**
- If new state needed, create new State struct
- Register with `app.manage(StateType::new())` in setup

### New Component Type

**Base components:** `src/components/ui/`
- For reusable UI primitives (shadcn/ui style)

**Feature components:** `src/components/`
- For feature-specific components

**Page-level components:** `src/App.tsx` or new route
- For major view changes

### New Store (Zustand)

**File:** `src/stores/{feature}Store.ts`

**Pattern:**
```typescript
import { create } from 'zustand';
import { subscribeWithSelector } from 'zustand/middleware';
import type { StateCreator } from 'zustand';

interface FeatureState {
  data: any[];
  isLoading: boolean;
  error: string | null;
  fetchData: () => Promise<void>;
}

const featureStore: StateCreator<FeatureState, ...> = (set, get) => ({
  data: [],
  isLoading: false,
  error: null,
  fetchData: async () => { ... }
});

export const useFeatureStore = create(featureStore);
```

### New Agent Backend

**File:** `src-tauri/src/agent_backend/{tool}.rs`

**Pattern:**
```rust
pub struct {Tool}Backend { ... }

impl AgentBackend for {Tool}Backend {
    fn tool_name(&self) -> &str { "{tool}" }
    fn find_binary(&self) -> Result<String, String> { ... }
    fn build_command(&self, ...) -> Result<tokio::process::Command, String> { ... }
    fn parse_output_line(&self, line: &str) -> Option<AgentEvent> { ... }
    fn sessions_dir(&self) -> Option<PathBuf> { ... }
    fn skills_dir(&self, project_path: &str) -> PathBuf { ... }
}
```

**Registration:** `src-tauri/src/agent_backend/mod.rs`
- Add module declaration
- Add case to `create_backend()` match statement

---

## Special Directories

### Templates (`src-tauri/src/commands/templates/`)

**Purpose:** SKILL.md files that define prompts for project/team creation

**Structure:**
```
templates/
├── create-project-team/
│   └── SKILL.md          # Team creation prompt
├── agent-team-comms/
│   └── SKILL.md          # Agent communication prompts
├── task-execution/
│   └── SKILL.md          # Task execution prompts
├── message-humanizer/
│   └── SKILL.md          # Message enhancement prompts
└── plan-to-tasks-bridge/
    └── SKILL.md          # Planning to task conversion
```

**Usage:** `create_project_team_skill` function in `storage.rs` invokes Claude with SKILL.md content

### Checkpoint Data (`~/.claude/projects/{projectId}/.timelines/`)

**Generated:** Yes

**Committed:** No (stored in user's Claude directory)

**Structure:**
```
.timelines/{sessionId}/
├── timeline.json              # SessionTimeline structure
├── checkpoints/
│   └── {checkpointId}/
│       ├── metadata.json      # Checkpoint metadata
│       └── messages.jsonl     # Message history
└── files/                     # Content-addressable storage
    ├── content_pool/         # File snapshots by hash
    └── refs/                 # Per-checkpoint file references
```

### Database

**Location:** App data directory (`~/Library/Application Support/com.vibe-agent-team/` on macOS)

**Generated:** Yes, on first run via `init_database()`

**Committed:** No

**Tables:** See Database Schema section

---

## Database Schema Overview

### Key Tables

| Table | Purpose | Key Columns |
|-------|---------|-------------|
| `agents` | CC Agent definitions | id, name, icon, system_prompt, model, tools, role_type |
| `agent_runs` | Execution history | id, agent_id, task, status, pid, session_id, created_at |
| `projects` | Database projects | id, name, project_code, workspace_id |
| `tasks` | Kanban board | id, project_id, title, status, assignee_agent_id, session_id |
| `messages` | Inter-agent messages | id, project_id, sender_id, content, response |
| `gsd_assignments` | GSD plan assignments | project_id, plan_id, phase_dir, assignee_project_agent_id |
| `requirement_states` | Requirements workflow | id, project_id, state (init/collecting/reviewing/finalized) |
| `gsd_evaluations` | GSD evaluation workflow | id, project_id, status (pending/evaluating/completed) |
| `app_settings` | Key-value config | key, value |
| `workspaces` | Workspace directories | id, path, name |
| `project_agents` | Project-member assignments | id, project_id, agent_id, git_repo, work_dir |

### Schema Creation

Schema created in `commands/agents.rs` via `init_database()` function:

```rust
// Create agents table
conn.execute("CREATE TABLE IF NOT EXISTS agents (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    icon TEXT NOT NULL,
    ...
)", []);

// Create agent_runs table
conn.execute("CREATE TABLE IF NOT EXISTS agent_runs (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    ...
)", []);
```

---

## Frontend Component Organization

### Main Views (`src/components/`)

| Component | Purpose |
|-----------|---------|
| `App.tsx` | Root component with view state machine |
| `CCAgents.tsx` | CC Agent management UI |
| `SessionList.tsx` | Session browser |
| `Settings.tsx` | Application settings |
| `MCPManager.tsx` | MCP server management |
| `UsageDashboard.tsx` | API usage tracking |
| `CheckpointSettings.tsx` | Checkpoint/timeline settings |
| `CreateProjectDialog.tsx` | Project creation UI |

### UI Primitives (`src/components/ui/`)

Base components from shadcn/ui (Radix primitives):
- `button.tsx`, `input.tsx`, `textarea.tsx`
- `dialog.tsx`, `popover.tsx`, `dropdown-menu.tsx`
- `card.tsx`, `tabs.tsx`, `switch.tsx`
- `select.tsx`, `radio-group.tsx`, `tooltip.tsx`
- `label.tsx`, `toast.tsx`, `pagination.tsx`
- `scroll-area.tsx`, `split-pane.tsx`

### Session Components (`src/components/claude-code-session/`)

| Component | Purpose |
|-----------|---------|
| `MessageList.tsx` | Chat message display |
| `PromptQueue.tsx` | Pending prompts queue |
| `useCheckpoints.ts` | Checkpoint hooks |

### Widget Components (`src/components/widgets/`)

| Component | Purpose |
|-----------|---------|
| `BashWidget.tsx` | Terminal output widget |
| `LSWidget.tsx` | File listing widget |
| `TodoWidget.tsx` | Todo display widget |

---

*Structure analysis: 2026-03-31*
