# Coding Conventions

**Analysis Date:** 2026-03-31

## Project Overview

Tauri 2 desktop app (Rust + React/TypeScript). Two separate codebases:
- **Backend:** `src-tauri/` — Rust with Tokio async runtime
- **Frontend:** `src/` — React 18 + TypeScript + Vite

## Rust Conventions (Backend)

### Style & Formatting

**Tool:** `cargo fmt` (no explicit config file, uses default Rust style)

**Key conventions:**
- 4-space indentation
- Pub structs/types use `PascalCase`
- Functions use `snake_case`
- Modules use `snake_case`
- Constants use `SCREAMING_SNAKE_CASE`

### Naming Patterns

```rust
// Structs — PascalCase
pub struct Agent { ... }
pub struct AgentRun { ... }
pub struct AgentDb(pub Arc<Mutex<Connection>>);  // Tuple struct for state wrappers

// Functions — snake_case
pub async fn storage_list_tables(...) -> Result<Vec<TableInfo>, String> { ... }
fn find_claude_binary(app_handle: &AppHandle) -> Result<String, String> { ... }

// Enums — PascalCase variants
pub type TaskStatus = 'draft' | 'open' | 'in_progress' | 'testing' | 'completed' | 'interrupted';

// Traits — PascalCase
impl AgentRunMetrics {
    pub fn from_jsonl(jsonl_content: &str) -> Self { ... }
}
```

### Import Organization

**Order:**
1. Standard library (`std::`, `core::`)
2. Crate dependencies (`tokio::`, `rusqlite::`, `serde::`, etc.)
3. Local modules (`crate::`, `super::`)

```rust
use anyhow::Result;
use chrono;
use dirs;
use log::{debug, error, info, warn};
use rusqlite::{params, Connection, Result as SqliteResult};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;
```

### Error Handling

**Pattern 1 — `Result<T, String>` for Tauri commands:**
```rust
#[tauri::command]
pub async fn storage_list_tables(db: State<'_, AgentDb>) -> Result<Vec<TableInfo>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    // ...
    Ok(tables)
}
```

**Pattern 2 — `anyhow::Result` for internal functions:**
```rust
fn get_claude_dir() -> Result<PathBuf> {
    dirs::home_dir()
        .context("Could not find home directory")?
        .join(".claude")
        .canonicalize()
        .context("Could not find ~/.claude directory")
}
```

**Pattern 3 — `thiserror` for structured errors:**
```rust
// Used in protocol/approvals modules
```

**Deprecated annotations:**
```rust
#[deprecated(since = "0.2.0", note = "使用 ProcessRegistry 替代")]
pub struct ClaudeProcessState { ... }
```

### Async Patterns

**All Tauri command handlers are `async`:**
```rust
#[tauri::command]
pub async fn storage_create_project(
    app: AppHandle,
    db: State<'_, AgentDb>,
    name: String,
    // ...
) -> Result<ProjectInfo, String> { ... }
```

**State access via `State<T>`:**
```rust
pub async fn storage_list_tables(db: State<'_, AgentDb>) -> Result<Vec<TableInfo>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    // ...
}
```

### Struct Derives

```rust
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Agent { ... }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project { ... }

#[derive(Debug, Deserialize)]
struct JsonlEntry { ... }
```

### Module Organization

**Command handlers in `src-tauri/src/commands/`:**
- `agents.rs` — Agent CRUD, execution, runs
- `claude.rs` — Session management, checkpoints
- `storage.rs` — SQLite wrapper, project/workspace CRUD
- `tasks.rs` — Kanban board task management
- `mcp.rs` — MCP server registry
- `gsd.rs`, `gsd_evaluation.rs`, `requirements.rs` — GSD workflow
- `message.rs`, `message_middleware.rs` — Inter-agent messaging
- `templates/` — Project/agent templates (SKILL.md files)

**State wrappers:**
```rust
// Database state
pub struct AgentDb(pub std::sync::Arc<std::sync::Mutex<Connection>>);

// Process tracking
pub struct ProcessRegistryState { ... }

// Checkpoint state
pub struct CheckpointState { ... }
```

## TypeScript Conventions (Frontend)

### Style & Formatting

**Tool:** Not explicitly configured (no .prettierrc, no eslint.config.mjs found in project root)

**tsconfig.json settings:**
```json
{
  "compilerOptions": {
    "strict": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "noFallthroughCasesInSwitch": true
  }
}
```

### Naming Patterns

**Files:**
- Components: `PascalCase.tsx` (e.g., `ProjectList.tsx`, `AgentRunView.tsx`)
- Utilities/hooks: `camelCase.ts` (e.g., `useDebounce.ts`, `useApiCall.ts`)
- Stores: `camelCase.ts` (e.g., `agentStore.ts`, `sessionStore.ts`)
- Types/interfaces: Co-located or in `src/lib/api.ts`

**Functions and Variables:**
- camelCase (e.g., `fetchAgentRuns`, `sessionOutputs`)

**Types and Interfaces:**
```typescript
// Interfaces — PascalCase with descriptive names
interface ProjectListProps {
  projects: Project[];
  onProjectClick: (project: Project) => void;
}

// Type aliases — PascalCase
type TaskStatus = 'draft' | 'open' | 'in_progress' | 'testing' | 'completed' | 'interrupted';
type TaskType = 'task' | 'bug';

// Exported types from api.ts
export interface AgentRunWithMetrics { ... }
```

### Import Organization

**Order:**
1. React/core imports (`react`, `react-dom`)
2. Third-party libraries (`framer-motion`, `lucide-react`, `zustand`)
3. Tauri API (`@tauri-apps/api/core`, `@tauri-apps/api/event`)
4. Internal modules (`@/lib/api`, `@/components/...`, `@/stores/...`)

```typescript
import React, { useState } from "react";
import { motion } from "framer-motion";
import { FolderOpen, ChevronLeft } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api, type Project } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
```

**Path aliases:**
- `@/*` maps to `./src/*` (configured in tsconfig.json)

### Component Patterns

**Functional components with explicit typing:**
```typescript
interface ProjectListProps {
  projects: Project[];
  onProjectClick: (project: Project) => void;
  onOpenProject?: () => void | Promise<void>;
  loading?: boolean;
  className?: string;
}

export const ProjectList: React.FC<ProjectListProps> = ({
  projects,
  onProjectClick,
  onOpenProject,
  className,
}) => { ... }
```

**JSDoc for complex functions:**
```typescript
/**
 * Extracts the project name from the full path
 */
const getProjectName = (path: string): string => { ... }

/**
 * Formats path to be more readable - shows full path relative to home
 * Truncates long paths with ellipsis in the middle
 */
const getDisplayPath = (path: string, maxLength: number = 30): string => { ... }
```

### State Management (Zustand)

**Store pattern with `StateCreator`:**
```typescript
import { create } from 'zustand';
import { subscribeWithSelector } from 'zustand/middleware';
import type { StateCreator } from 'zustand';

interface AgentState {
  agentRuns: AgentRunWithMetrics[];
  isLoadingRuns: boolean;
  error: string | null;
  fetchAgentRuns: (forceRefresh?: boolean) => Promise<void>;
}

const agentStore: StateCreator<
  AgentState,
  [],
  [['zustand/subscribeWithSelector', never]],
  AgentState
> = (set, get) => ({
  agentRuns: [],
  isLoadingRuns: false,
  error: null,

  fetchAgentRuns: async (forceRefresh = false) => {
    set({ isLoadingRuns: true, error: null });
    try {
      const runs = await api.listAgentRuns();
      set({ agentRuns: runs, isLoadingRuns: false });
    } catch (error) {
      set({
        error: error instanceof Error ? error.message : 'Failed to fetch agent runs',
        isLoadingRuns: false
      });
    }
  },
});
```

### Error Handling

```typescript
// In stores
set({
  error: error instanceof Error ? error.message : 'Failed to fetch agent runs',
  isLoadingRuns: false
});

// In components
try {
  await api.listAgentRuns();
} catch (error) {
  console.error('Failed to list agent runs:', error);
}
```

## API Layer (Frontend-Backend)

### Tauri Invoke Pattern

**Frontend calls via `api` object (`src/lib/api.ts`):**
```typescript
// The api object wraps all invoke calls
export const api = {
  async listAgentRuns(): Promise<AgentRunWithMetrics[]> { ... },
  async getAgentRunWithRealTimeMetrics(runId: number): Promise<AgentRunWithMetrics> { ... },
  // ... 2700+ lines of API methods
};
```

**Backend handlers:**
```rust
#[tauri::command]
pub async fn list_agent_runs(db: State<'_, AgentDb>) -> Result<Vec<AgentRun>, String> { ... }
```

### Event System (Frontend-Backend)

**Backend emits events:**
```rust
app.emit("project-progress", ProgressPayload { ... })?;
app.emit("task-changed", TaskChangedPayload { ... })?;
```

**Frontend listens:**
```typescript
import { listen } from "@tauri-apps/api/event";

listen<ProjectProgressPayload>('project-progress', (event) => {
  // Handle progress update
});
```

## Git Workflow

**Branch naming:** Not explicitly defined, but recent commits show:
- `main-v2` — Current working branch
- `feat/*`, `fix/*`, `docs/*` patterns implied by conventional commits

**Commit style (from git log):**
```
feat(frontend): add preset project UI and token usage tracking panel
feat(templates): add analyser role prompts and remove legacy gsd-next-step-guide
feat(backend): add preset agent resident process mode with token tracking
docs: update CHANGELOG and add preset-resident-process design doc
feat(ui): add developer role badges (frontend, backend, mobile, uiux)
```

**Format:** `type(scope): description` (conventional commits style)

## File Organization Summary

| Directory | Purpose |
|-----------|---------|
| `src-tauri/src/commands/` | Tauri command handlers |
| `src-tauri/src/checkpoint/` | Session checkpoint management |
| `src-tauri/src/process/` | Process registry |
| `src-tauri/tests/integration/` | Integration tests |
| `src/components/` | React components |
| `src/lib/` | API client, utilities |
| `src/stores/` | Zustand state stores |
| `src/hooks/` | Custom React hooks |
| `src/contexts/` | React contexts |
| `src/types/` | TypeScript type definitions |

---

*Convention analysis: 2026-03-31*
