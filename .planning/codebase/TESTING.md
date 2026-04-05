# Testing Patterns

**Analysis Date:** 2026-03-31

## Test Framework

### Rust Backend

**Test Runner:** `cargo test` (built-in)

**Test Types:**
1. **Unit tests** — Within `.rs` files using `#[test]`
2. **Integration tests** — In `src-tauri/tests/integration/` using `#[tokio::test]` and `#[test]`

**Configuration:**
- `src-tauri/Cargo.toml` defines integration test paths:
```toml
[[test]]
name = "integration"
path = "tests/integration/project_creation_test.rs"

[[test]]
name = "pipeline"
path = "tests/integration/pipeline_test.rs"
```

**Run Commands:**
```bash
# Run all tests (unit + integration)
cd src-tauri && cargo test

# Run specific integration test
cd src-tauri && cargo test --test integration -- --nocapture

# Run integration tests (including ignored)
cd src-tauri && cargo test --test integration -- --ignored --nocapture

# Run pipeline tests
cd src-tauri && cargo test --test pipeline -- --nocapture

# Run with coverage
cd src-tauri && cargo llvm-cov test --lib --test integration
```

### Frontend

**Status:** No frontend test framework detected (no Jest, Vitest, or React Testing Library configuration found)

## Test File Organization

### Rust Backend

```
src-tauri/
├── src/
│   ├── lib.rs
│   ├── main.rs
│   └── commands/
│       ├── agents.rs        # AgentDb init, tests inline
│       ├── storage.rs       # storage_create_project, etc.
│       └── ...
└── tests/
    └── integration/
        ├── project_creation_test.rs   # Project creation flow tests
        └── pipeline_test.rs           # Task pipeline tests
```

**Note:** Unit tests are often embedded within source files alongside the code they test.

### Frontend

No test directory structure found. No `.test.ts`, `.spec.ts`, `*.test.tsx`, or `*.spec.tsx` files detected in `src/`.

## Integration Test Patterns (Rust)

### Test File Structure

```rust
//! Project creation functionality integration tests
//!
//! Two layers:
//! 1. Fast tests - DB write logic only (seconds)
//! 2. Full tests - Full flow including skill execution (minutes)

use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use uuid::Uuid;

// Import modules under test
use vibe_agent_team_lib::commands::agents::{init_database_with_path, AgentDb};
use vibe_agent_team_lib::commands::storage::TeamMember;

/// Test cleanup guard
struct TestRunCleanupGuard(TempDir, Option<String>);
impl Drop for TestRunCleanupGuard {
    fn drop(&mut self) {
        // Restore environment on drop
    }
}
```

### Test Database Setup

```rust
/// Create in-memory database for testing
/// Uses independent :memory: to avoid parallel test lock conflicts
fn create_test_db() -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory()
        .expect("Failed to create in-memory database");

    conn.execute_batch("PRAGMA foreign_keys = ON;").ok();
    init_tables(&conn).expect("Failed to initialize test database");

    conn
}

/// Initialize all table structures
fn init_tables(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS agents (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            ...
        )",
        [],
    )?;
    // ... more tables
    Ok(())
}
```

### Fast Unit Tests

```rust
/// Test 1: Verify database schema created correctly
#[test]
fn test_database_schema() {
    let conn = create_test_db();

    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='projects'",
        [],
        |row| row.get(0),
    ).unwrap();

    assert_eq!(count, 1, "projects table should exist");
    println!("✓ Database schema validated");
}

/// Test 2: Verify project record creation logic
#[test]
fn test_create_project_record_logic() {
    let temp_dir = create_test_workspace();
    let conn = create_test_db();
    let db = AgentDb(Arc::new(Mutex::new(conn)));

    let project_id = Uuid::new_v4().to_string();

    // Simulate DB insert
    {
        let conn = db.0.lock().unwrap();
        conn.execute(
            "INSERT INTO projects (id, name, ...) VALUES (?1, ?2, ...)",
            rusqlite::params![project_id, project_name, ...],
        ).expect("Failed to insert project");
    }

    // Verify
    assert_project_exists(&db.0.lock().unwrap(), &project_id, project_name);
}
```

### Async Tests with `#[tokio::test]`

```rust
/// Full integration test with skill execution
///
/// Execute with:
/// ```bash
/// cd src-tauri && cargo test --test integration -- --ignored
/// ```
#[tokio::test]
#[ignore] // Default skip, run manually or configure CI
async fn test_full_project_creation_with_skill_execution() {
    let temp_dir = create_test_workspace();
    let work_dir = temp_dir.path().to_str().unwrap().to_string();

    // Create skill file
    let skill_dir = std::path::Path::new(&work_dir)
        .join(".claude")
        .join("skills")
        .join("create-project-team");
    std::fs::create_dir_all(&skill_dir).expect("Failed to create skill directory");

    // Write SKILL.md
    let skill_content = include_str!("../../src/commands/templates/create-project-team/SKILL.md");
    std::fs::write(skill_dir.join("SKILL.md"), skill_content).expect("Failed to write SKILL.md");

    // Run assertions
    assert!(verify_skill_file_created(&work_dir), "Skill file should be created");
    println!("✓ Skill file verification passed");
}
```

### Real CLI Integration Tests

```rust
/// Test real Claude CLI execution
///
/// Requires:
/// 1. Claude CLI installed
/// 2. ANTHROPIC_API_KEY or ANTHROPIC_AUTH_TOKEN environment variable
/// 3. Network connection
///
/// Execute with:
/// ```bash
/// cd src-tauri && cargo test --test integration test_real_claude_skill_execution -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore]
async fn test_real_claude_skill_execution() {
    // 1. Create temp workspace
    let temp_dir = create_test_workspace();

    // 2. Set test DB path
    let prev_db_env = std::env::var("VIBE_AGENT_TEAM_TEST_DB").ok();
    let test_db_path = temp_dir.path().join("VibeAgentTeam_test.db");
    unsafe { std::env::set_var("VIBE_AGENT_TEAM_TEST_DB", test_db_path.to_str().unwrap()); }
    let _guard = TestRunCleanupGuard(temp_dir, prev_db_env);

    // 3. Check Claude CLI availability
    let claude_check = Command::new("claude").arg("--version").output();
    match claude_check {
        Ok(output) if output.status.success() => { ... }
        _ => { println!("SKIP: Claude CLI not available"); return; }
    }

    // 4. Execute Claude CLI
    let output = Command::new("claude")
        .arg("--print")
        .arg("--init")
        .arg("--dangerously-skip-permissions")
        .arg(&skill_invocation)
        .current_dir(work_dir)
        .env("ANTHROPIC_API_KEY", api_key.unwrap())
        .output();

    // 5. Verify output
    match output {
        Ok(result) if result.status.success() => { ... }
        _ => { ... }
    }
}
```

### Helper Functions

```rust
/// Verify project record exists
fn assert_project_exists(conn: &rusqlite::Connection, project_id: &str, name: &str) {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM projects WHERE id = ?1 AND name = ?2",
        rusqlite::params![project_id, name],
        |row| row.get(0),
    ).expect("Failed to query project");

    assert_eq!(count, 1, "Project {} should exist", name);
}

/// Verify skill file created
fn verify_skill_file_created(workspace_path: &str) -> bool {
    let skill_path = std::path::Path::new(workspace_path)
        .join(".claude")
        .join("skills")
        .join("create-project-team")
        .join("SKILL.md");
    skill_path.exists()
}
```

## Pipeline Test Patterns

```rust
/// Test: Task lifecycle state transitions
#[test]
fn test_task_lifecycle_state_transitions() {
    let conn = create_pipeline_test_db();

    // draft → open (confirm)
    conn.execute("UPDATE tasks SET status = 'open' WHERE id = ?1", params![task_id]).unwrap();
    let status: String = conn.query_row(
        "SELECT status FROM tasks WHERE id = ?1", params![task_id], |r| r.get(0)
    ).unwrap();
    assert_eq!(status, "open");

    // open → in_progress
    conn.execute(
        "UPDATE tasks SET status = 'in_progress', assignee_project_agent_id = 'pa-1', ... WHERE id = ?1",
        params![task_id],
    ).unwrap();

    // in_progress → testing
    conn.execute(
        "UPDATE tasks SET status = 'testing', touches_files = '[\"src/api.rs\"]' WHERE id = ?1",
        params![task_id],
    ).unwrap();

    // testing → completed
    conn.execute(
        "UPDATE tasks SET status = 'completed', completed_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![task_id],
    ).unwrap();

    println!("✓ Task state transitions verified: draft → open → in_progress → testing → completed");
}
```

## Test Naming Conventions

**Rust tests:**
- `test_<what_is_being_tested>` — descriptive snake_case
- `test_<scenario>_<expected_behavior>`

Examples:
```rust
#[test]
fn test_database_schema() { ... }

#[test]
fn test_create_project_record_logic() { ... }

#[test]
fn test_uuid_uniqueness() { ... }

#[test]
fn test_initializing_flag() { ... }

#[test]
fn test_invalid_work_directory() { ... }

#[test]
fn test_task_lifecycle_state_transitions() { ... }
```

## Mocking Patterns

**No formal mocking framework detected.** Tests use:
- In-memory SQLite databases
- Direct table creation for test isolation
- Temporary directories via `tempfile`

```rust
fn create_test_workspace() -> TempDir {
    tempfile::tempdir().expect("Failed to create temp directory")
}

fn create_test_db() -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory()
        .expect("Failed to create in-memory database");
    conn.execute_batch("PRAGMA foreign_keys = ON;").ok();
    init_tables(&conn).expect("Failed to initialize test database");
    conn
}
```

## Ignored Tests

Tests that require external resources use `#[ignore]`:

```rust
#[tokio::test]
#[ignore] // Default skip, run manually or configure CI
async fn test_real_claude_skill_execution() { ... }
```

**To run ignored tests:**
```bash
cd src-tauri && cargo test -- --ignored --nocapture
```

## Coverage

**Tool:** `cargo llvm-cov`

**Commands:**
```bash
# Coverage for lib + integration tests
cd src-tauri && cargo llvm-cov test --lib --test integration

# With ignored tests
cd src-tauri && cargo llvm-cov test --lib --test integration -- --ignored

# Generate report
cd src-tauri && cargo llvm-cov report
```

## Frontend Testing

**Status:** Not detected

No test framework configured for:
- Jest
- Vitest
- React Testing Library
- Cypress (e2e)

If tests are added in the future, they should follow:
- Co-located with components: `ComponentName.test.tsx`
- Or in `src/__tests__/` directory
- Use Vitest (matches Vite build tool)

## Summary

| Aspect | Backend (Rust) | Frontend (TypeScript) |
|--------|---------------|---------------------|
| Test Runner | `cargo test` | Not configured |
| Test Location | `tests/integration/*.rs` + inline | N/A |
| Test Types | Unit + Integration | N/A |
| Async Tests | `#[tokio::test]` | N/A |
| DB for Tests | In-memory SQLite | N/A |
| Mocking | Manual (temp dirs, in-mem DB) | N/A |
| Coverage | `cargo llvm-cov` | N/A |
| Ignored Tests | `#[ignore]` | N/A |

---

*Testing analysis: 2026-03-31*
