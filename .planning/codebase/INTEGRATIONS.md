# External Integrations

**Analysis Date:** 2026-03-17

## APIs & External Services

**Code Intelligence:**
- Claude Code (claude CLI) - AI coding assistant integration
  - Binary: `claude` or `claude.exe`
  - Detection: `which claude` (Unix) / `where claude` (Windows)
  - Version check: `claude --version`
  - Spawned via: `std::process::Command`

**GitHub API:**
- GitHub REST API - Custom agent import from GitHub
  - Endpoint: `https://api.github.com/repos/ljx0517/vibe-agent-team/contents/cc_agents`
  - Auth: None (public repo)
  - Client: `reqwest::Client`
  - Used by: `src-tauri/src/commands/agents.rs`

**Local HTTP:**
- Internal Tauri dev server - Frontend development
  - URL: `http://localhost:1420`
  - Health check: `reqwest::get("http://localhost:1420")`

## Data Storage

**Database:**
- SQLite (bundled via rusqlite 0.32)
  - Connection: File-based, stored in app data directory
  - Path: `~/.vibe-agent-team/` (via `dirs` crate)
  - Tables: Projects, sessions, agents, tasks, requirements, usage metrics
  - Features: Bundled SQLite with vector search support (sqlite-vec)

**File Storage:**
- Local filesystem only
  - Projects stored in user-specified directories
  - Checkpoints stored as compressed files (zstd)
  - Agent configurations stored as YAML/JSON

**Caching:**
- None (no Redis or memcached)

## Authentication & Identity

**Auth Provider:**
- None (local-only application)
  - No OAuth or external identity providers
  - User identification for analytics via anonymous UUID

## Monitoring & Observability

**Error Tracking:**
- None (no Sentry, Rollbar, etc.)

**Analytics:**
- PostHog - Product analytics
  - API Key: `phc_6seRe1SJkFckJU2qQWeeIy62kaSoaUbCsdVCm1TQZg8`
  - API Host: `https://us.i.posthog.com`
  - SDK: posthog-js
  - Features:
    - Manual event tracking (no autocapture)
    - No session recording (privacy-first)
    - User consent management
    - PII sanitization (file paths, error messages)
  - Frontend: `src/lib/analytics/index.ts`
  - Events: Screen views, performance metrics, user actions

**Logs:**
- Rust `log` and `env_logger` crates
- Console logging in development
- File logging for production

## CI/CD & Deployment

**Hosting:**
- None (desktop application)
  - Distributed as executables (DMG, AppImage, DEB, RPM)

**CI Pipeline:**
- Not detected in current codebase
  - Manual build process via `bun run tauri build`

## Environment Configuration

**Required env vars:**
- `VITE_*` - Frontend environment variables
- `TAURI_ENV_*` - Tauri build environment
- `TAURI_DEV_HOST` - Optional, for remote Tauri development

**Secrets location:**
- PostHog API key: Hardcoded in `src/lib/analytics/index.ts`
- Other secrets: Not stored (no external API keys required)

## Webhooks & Callbacks

**Incoming:**
- None (no webhooks received)

**Outgoing:**
- PostHog events (analytics)
  - Endpoint: `https://us.i.posthog.com`
  - HTTPS only

**Web Server Mode (Optional):**
- Axum-based HTTP server
- WebSocket support via `ws` feature
- CORS enabled via tower-http
- Endpoints:
  - `/api/projects` - List projects
  - `/api/projects/{project_id}/sessions` - Get sessions
  - `/api/agents` - List agents
  - `/api/agents/teamleads` - Get team leads
  - `/ws` - WebSocket for real-time updates
- Activated via: `cargo run --bin VibeAgentTeamWeb`

---

*Integration audit: 2026-03-17*
