# External Integrations

## PostHog Analytics

- **Package:** `posthog-js` 1.258.3
- **Config:** API key hardcoded in `src/lib/analytics/index.ts`
- **Endpoint:** `https://us.i.posthog.com`
- **Consent:** Opt-in only, requires user consent before tracking

## Claude Code Integration

- **Method:** Subprocess spawned via tokio
- **Binaries:** Bundled in `src-tauri/binaries/`
- **Web Mode:** WebSocket bridge between browser and Claude Code subprocess
- **Version:** v1.0.41

## MCP Servers

- **Transports:** stdio and SSE
- **Scopes:** project-level, user-level, and local MCP servers
- **Implementation:** `commands/mcp.rs`

## Database

- **Engine:** SQLite (local, bundled)
- **Extensions:** `sqlite-vec` for vector search
- **Bindings:** `rusqlite` 0.32
- **Used in:** `commands/storage.rs`, `commands/requirements.rs`

## HTTP Client

- **Library:** `reqwest` 0.12
- **Used in:** `commands/agents.rs` for external API calls

## Web Server

- **Binary:** `VibeAgentTeamWeb`
- **Framework:** `axum` 0.8 with `tower-http`
- **Features:** CORS, WebSocket support
- **Purpose:** Remote browser access to desktop app
- **Config:** `web_server.rs`, `web_main.rs`

## Tauri Plugins (v2)

| Plugin | Purpose |
|--------|---------|
| `shell` | Execute shell commands |
| `dialog` | Native file/folder dialogs |
| `fs` | Filesystem access |
| `process` | Process management |
| `notification` | System notifications |
| `clipboard-manager` | Clipboard read/write |
| `global-shortcut` | Global keyboard shortcuts |
| `http` | HTTP requests from frontend |
| `updater` | Auto-update functionality |

## macOS Integration

- **Window Vibrancy:** `window-vibrancy` plugin for translucent windows
- **Cocoa:** Direct macOS API access via `cocoa` and `objc` crates
- **Private APIs:** Uses macOS private API for window effects

## Executable Fetching

- **Script:** `scripts/fetch-and-build.js`
- **Platforms:** Downloads Claude Code binaries for Linux/macOS/Windows
- **Version:** v1.0.41

## No External Auth Provider

- Session management is custom-built
- No OAuth, no external identity providers

## No External Database Service

- All data stored locally in SQLite
- No cloud database integrations

## No External File Storage

- File operations via Tauri fs plugin
- Local filesystem only

## No CDN/Cloud Hosting

- Static assets served locally
- No external CDN dependencies
