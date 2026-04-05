# External Integrations

**Analysis Date:** 2026-03-31

## Claude Code CLI (Subprocess Execution)

**Purpose:** Core agent execution - spawning Claude Code as a subprocess for agent runs

**Implementation:**
- `src-tauri/src/claude_binary.rs` - Binary detection and path resolution
- `src-tauri/src/commands/agents.rs` - Agent CRUD and execution
- `src-tauri/src/process/registry.rs` - Process lifecycle management

**How it works:**
1. Claude Code binary is discovered via `find_claude_binary()` (checks common paths, NVM, etc.)
2. Agents spawn Claude Code using `tokio::process::Command` (async)
3. Process stdin/stdout are managed via `ProcessRegistry`
4. Output is streamed to frontend via `app.emit()` events

**Command patterns:**
```rust
// Claude Code execution (from agents.rs)
tokio::process::Command::new("claude")
    .arg("--print")
    .arg("--init")
    .arg("--dangerously-skip-permissions")
    .arg(project_path)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
```

**Environment:**
- PATH enrichment via `create_command_with_env()` to ensure Claude can find Node.js
- Support for `--input-format stream-json` for multimodal input

## SQLite with Vector Search

**Database:** SQLite via `rusqlite` (bundled) + `sqlite-vec` extension

**Connection:** `src-tauri/src/commands/storage.rs` - Direct SQL execution and table inspection

**Tables managed via `storage_*` commands:**
- `agents` - Custom agent definitions
- `agent_runs` - Execution history with metrics
- `tasks` - Kanban board tasks
- `messages` - Inter-agent messages
- `gsd_assignments` - GSD workflow assignments
- `requirements` - Requirements tracking
- `app_settings` - Application configuration

**Usage tracking (`src-tauri/src/commands/usage.rs`):**
- Reads Claude Code session JSONL files from `~/.claude/projects/`
- Calculates token usage and cost from `usage` blocks in JSONL
- Pricing constants for Claude 4 models (Opus 4, Sonnet 4)

**Vector search:** `sqlite-vec` 0.1.6 (available in Cargo.toml but appears not actively used in current implementation)

## MCP Servers (Model Context Protocol)

**Implementation:** `src-tauri/src/commands/mcp.rs`

**Commands:**
- `mcp_add` - Add new MCP server via `claude mcp add`
- `mcp_list` - List configured servers via `claude mcp list`
- `mcp_remove` - Remove server via `claude mcp remove`
- `mcp_serve` - Start MCP server
- `mcp_test_connection` - Test server connectivity
- `mcp_get_server_status` - Get runtime status

**Transport types:**
- `stdio` - Standard IO (default for local tools)
- `SSE` - Server-Sent Events (for remote servers)

**Scope levels:**
- `local` - Per-installation
- `project` - Per-project (.mcp.json)
- `user` - User-wide configuration

**Configuration:** Project MCP settings stored in `.mcp.json` format

## GitHub Integration

**Purpose:** Fetching CC Agents from a GitHub repository

**Implementation:** `src-tauri/src/commands/agents.rs`

**Endpoints:**
- `fetch_github_agents()` - Lists agent files from `https://api.github.com/repos/ljx0517/vibe-agent-team/contents/cc_agents`
- `fetch_github_agent_content(download_url)` - Downloads agent JSON export
- `import_agent_from_github(download_url)` - Imports downloaded agent

**Client:** `reqwest::Client` (HTTP/JSON)

## HTTP/WebSocket Communication

### Web Mode (Phone/Remote Access)

**Implementation:** `src-tauri/src/web_server.rs` + `src-tauri/src/web_main.rs`

**Server:** Axum 0.8 with tokio runtime

**Endpoints (REST):**
```
GET  /api/projects              - List projects
GET  /api/projects/:id/sessions - List sessions for project
GET  /api/agents               - List agents
GET  /api/teamleads            - List teamlead agents
GET  /api/usage                - Usage statistics
GET  /api/claude-settings      - Claude settings
GET  /api/claude-version       - Version check
GET  /api/system-prompt        - Get system prompt
POST /api/sessions             - Open new session
```

**WebSocket (`/ws`):**
- Bidirectional communication for Claude execution
- `ClaudeWebSocketMessage` enum:
  - `Execute` - Start new process
  - `Send` - Send input to running process
  - `Exit` - Terminate process
  - `Continue` - Continue conversation
  - `Resume` - Resume existing session

**Frontend adapter:** `src/lib/apiAdapter.ts` - Auto-detects Tauri vs browser environment

### Frontend-Backend Events (Tauri)

**Implementation:** `app.emit()` / `app.listen()` in Tauri commands

**Event types:**
- `project-progress` - Project creation progress updates
- `task-changed` - Task state changes
- `agent-output` - Streaming agent output
- `session-output` - Session streaming output

## Analytics (PostHog)

**Implementation:** `src/lib/analytics/` - PostHog JS client

**Configuration:**
```typescript
apiKey: 'phc_6seRe1SJkFckJU2qQWeeIy62kaSoaUbCsdVCm1TQZg8'
apiHost: 'https://us.i.posthog.com'
```

**Features:**
- Consent-based tracking (GDPR compliant)
- Automatic PII sanitization
- Performance percentile tracking
- Screen/view tracking
- Session recording disabled

**Consent manager:** `src/lib/analytics/consent.ts` - User consent management

## Git Operations (Local Libraries)

**Implementation:**
- `src-libs/git-tools/` - Pure Rust git operations via `git2`
- `src-libs/workspace/` - Git worktree management

**Features:**
- Git worktree creation and management
- Multi-repository workspace support
- Branch-aware agent work directories

## Local File System

**Tauri FS Plugin:** `tauri-plugin-fs`

**Scope:** `$HOME/**` (full home directory access on macOS)

**Operations via `storage_*` commands:**
- `storage_read_table` - Paginated table data
- `storage_execute_sql` - Direct SQL (read-only recommended)
- `storage_insert_row`, `storage_update_row`, `storage_delete_row`
- `storage_list_tables` - Schema introspection

**Workspace markers:** `create_workspace_marker` - Create `.vibe-workspace` marker files

## Shell Integration

**Tauri Shell Plugin:** `tauri-plugin-shell`

**Configured:** `open: true` (open URLs in default browser only)

**Agent execution uses direct subprocess spawning, not shell plugin**

## Environment Configuration

**Frontend env vars (Vite):**
```
VITE_*           - Exposed to frontend
TAURI_ENV_*      - Build-time Tauri variables
```

**Backend (Rust):**
- `TAURI_DEV` - Development mode flag
- `RUST_DEV` - Rust dev mode flag
- `HOME` - User home directory (for Claude config paths)

**No secrets stored in code** - All credentials via environment or user input

---

*Integration audit: 2026-03-31*
