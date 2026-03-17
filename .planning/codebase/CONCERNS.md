# Codebase Concerns

**Analysis Date:** 2026-03-17

## Tech Debt

**Incomplete Agent Backend Implementations:**
- Issue: `CursorBackend` and `CodexBackend` are skeleton implementations with all methods marked TODO pending external CLI documentation
- Files: `src-tauri/src/agent_backend/cursor.rs`, `src-tauri/src/agent_backend/codex.rs`
- Impact: These agent backends cannot be used until implemented; feature is incomplete
- Fix approach: Implement methods as Cursor/Codex CLI interfaces become available

**Diff Generation Not Implemented:**
- Issue: `diff_content` field returns `None` instead of actual diff
- Files: `src-tauri/src/commands/claude.rs:2015`
- Impact: Git diff functionality incomplete
- Fix approach: Implement diff generation logic

**Environment Variable Parsing Not Implemented:**
- Issue: MCP server environment variables are not parsed from configuration
- Files: `src-tauri/src/commands/mcp.rs:374`
- Impact: MCP servers may not receive required environment variables
- Fix approach: Implement environment variable parsing from server config

**MCP Status Checking Not Implemented:**
- Issue: Actual MCP server status checking is not implemented
- Files: `src-tauri/src/commands/mcp.rs:676`
- Impact: Cannot verify if MCP servers are running
- Fix approach: Implement health check for MCP servers

**Webview Preview Incomplete:**
- Issue: Navigation and webview features disabled with TODO comments
- Files: `src/components/WebviewPreview.tsx:69,73,248,257`
- Impact: Webview navigation features not functional
- Fix approach: Implement actual Tauri webview navigation

**Agent Execution Data Not Passed:**
- Issue: `agent_type`, `agent_name`, `agent_success` fields are undefined in usage tracking
- Files: `src/components/ClaudeCodeSession.tsx:889-890,1193-1195`
- Impact: Incomplete analytics for agent execution
- Fix approach: Pass agent metadata through execution pipeline

**File Modification Tracking:**
- Issue: `files_modified` count is hardcoded to 0
- Files: `src/components/ClaudeCodeSession.tsx:1360`
- Impact: Cannot track actual file modifications
- Fix approach: Implement file change detection

**Toast Notifications Missing:**
- Issue: Error/success notifications not implemented in useApiCall hook
- Files: `src/hooks/useApiCall.ts:65,84`
- Impact: Poor user feedback on API calls
- Fix approach: Integrate toast notification system

**Import Agent Component:**
- Issue: Import agent functionality not implemented
- Files: `src/components/TabContent.tsx:368`
- Impact: Cannot import agents
- Fix approach: Implement agent import UI and logic

**MCP Export Functionality:**
- Issue: MCP server export not implemented
- Files: `src/components/MCPImportExport.tsx:146`
- Impact: Cannot export MCP configurations
- Fix approach: Implement export functionality

## Known Bugs

**Incomplete Error Handling in Rust Backend:**
- Symptoms: Multiple `unwrap()` and `expect()` calls throughout codebase that will panic on error
- Files: Many files in `src-tauri/src/commands/` and `src-tauri/src/process/`
- Trigger: Any unexpected None value or error condition
- Workaround: None - these are crash points

**Deprecated API Usage:**
- Symptoms: Deprecated API warnings in Rust code
- Files: `src-tauri/src/main.rs:196`, `src-tauri/src/commands/claude.rs:1122,1262`
- Trigger: Code compiles but uses deprecated APIs
- Workaround: Update to current API versions

## Security Considerations

**Unsafe Code in Proxy Module:**
- Risk: `unsafe` blocks used in proxy command handling
- Files: `src-tauri/src/commands/proxy.rs:110,135`
- Current mitigation: Limited to specific operations
- Recommendations: Review unsafe boundaries, minimize usage

**Process Spawning with User Input:**
- Risk: Multiple locations spawn external processes with potentially unsanitized input
- Files: `src-tauri/src/commands/storage.rs:1110,1309,1605,1643`, `src-tauri/src/commands/teammate.rs:289`, `src-tauri/src/commands/agents.rs:1614`, `src-tauri/src/web_server.rs:654,768`
- Current mitigation: None visible
- Recommendations: Validate and sanitize all user-provided command arguments before spawning

**Hardcoded Paths:**
- Risk: Hardcoded paths in web server could be exploited
- Files: `src-tauri/src/web_server.rs:28` (bundled binary path)
- Current mitigation: None
- Recommendations: Use configuration or environment variables

**Debug Logging in Production:**
- Risk: Extensive `println!` statements in web_server.rs could leak sensitive data in production
- Files: `src-tauri/src/web_server.rs` (50+ println statements)
- Current mitigation: None
- Recommendations: Replace with proper logging framework (log crate already present)

## Performance Bottlenecks

**Large Monolithic Files:**
- Problem: Multiple command files exceed 1000+ lines
- Files: `src-tauri/src/commands/agents.rs` (2902 lines), `src-tauri/src/commands/claude.rs` (2523 lines), `src-tauri/src/commands/storage.rs` (1995 lines), `src-tauri/src/commands/message_middleware.rs` (1611 lines)
- Cause: All functionality in single files, no module separation
- Improvement path: Split into smaller modules by functionality

**Excessive Mutex Locking:**
- Problem: Process registry uses blocking mutex locks extensively
- Files: `src-tauri/src/process/registry.rs`
- Cause: 20+ `.lock()` calls on process mutex
- Improvement path: Consider tokio async locks or RwLock for read-heavy workloads

**Web Server Tracing Overhead:**
- Problem: Each WebSocket message triggers multiple println! calls
- Files: `src-tauri/src/web_server.rs`
- Cause: Verbose debug logging on hot path
- Improvement path: Use proper log levels, reduce tracing verbosity

## Fragile Areas

**Message Middleware with Panic:**
- Why fragile: Contains panic! statements for unmatched pattern cases
- Files: `src-tauri/src/commands/message_middleware.rs:1538,1554`
- Safe modification: Add proper error handling instead of panics
- Test coverage: Unknown

**Process Registry Error Handling:**
- Why fragile: Uses `.lock().map_err()` pattern that converts lock errors to strings
- Files: `src-tauri/src/process/registry.rs:328,334,394`
- Safe modification: Consider returning Result types properly
- Test coverage: Limited unit tests present

**Frontend API Error Handling:**
- Why fragile: Many catch blocks silently log errors without user notification
- Files: `src/lib/api.ts` (70+ catch blocks), multiple component files
- Safe modification: Implement consistent error user feedback
- Test coverage: Not tested

## Scaling Limits

**SQLite Single Writer:**
- Current capacity: Single concurrent write, multiple readers
- Limit: Database locking under high write concurrency
- Scaling path: Implement connection pooling or migrate to PostgreSQL for high-load scenarios

**WebSocket Session Memory:**
- Current capacity: Each session stores message channel in memory
- Limit: Memory grows with concurrent sessions
- Scaling path: Implement session cleanup and message pagination

## Dependencies at Risk

**Local Path Dependencies:**
- Risk: Project depends on local libraries not on crates.io
- Impact: Build reproducibility issues
- Files: `src-tauri/Cargo.toml:73-74` (git-tools, workspace path dependencies)
- Migration plan: Publish to crates.io or use git submodules

**Image Crate Pinned:**
- Risk: Pinned to specific version to avoid edition2024 issue
- Impact: Cannot update to latest version
- Files: `src-tauri/Cargo.toml:70` (image = "=0.25.1")
- Migration plan: Monitor for edition2024 compatibility

**SQLite Version:**
- Risk: Using bundled SQLite which may not have latest security patches
- Impact: Potential security vulnerabilities
- Files: `src-tauri/Cargo.toml:41`
- Migration plan: Use system SQLite or update to latest bundled version

## Missing Critical Features

**Comprehensive Test Suite:**
- Problem: Only integration tests exist in `src-tauri/tests/integration/`
- Blocks: Cannot verify correctness of many components

**Frontend Test Coverage:**
- Problem: No frontend unit or integration tests detected
- Blocks: Cannot refactor React components safely

**Error Recovery:**
- Problem: Most errors result in crashes rather than graceful degradation
- Blocks: Production reliability

## Test Coverage Gaps

**Rust Backend Unit Tests:**
- What's not tested: Most command handlers, process registry, checkpoint system
- Files: Most files in `src-tauri/src/`
- Risk: Silent failures in critical paths
- Priority: High

**Frontend Components:**
- What's not tested: No Jest/Vitest tests found
- Files: All React components in `src/components/`
- Risk: UI bugs not caught before deployment
- Priority: High

**Integration Test Coverage:**
- What's not tested: Web server, WebSocket handling, real CLI execution paths
- Files: `src-tauri/tests/integration/`
- Risk: End-to-end failures in production
- Priority: Medium

---

*Concerns audit: 2026-03-17*
