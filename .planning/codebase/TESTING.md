# Testing Patterns

**Analysis Date:** 2026-03-17

## Test Framework

**Backend (Rust):**
- Test framework: Built-in Rust test with `#[test]` and `#[tokio::test]` attributes
- Config: Cargo.toml test definitions
- Test command:
  ```bash
  # Run integration tests
  cd src-tauri && cargo test --test integration -- --nocapture

  # Run with ignored tests (real Claude CLI)
  cd src-tauri && cargo test --test pipeline test_real_claude -- --ignored --nocapture

  # Run with coverage
  cd src-tauri && cargo llvm-cov test --lib --test integration
  ```

**Frontend (TypeScript/React):**
- No test framework detected
- No `*.test.ts` or `*.spec.ts` files in `src/`
- Integration only via Tauri commands

## Test File Organization

**Location:**
- Backend: `src-tauri/tests/integration/`
- Test files:
  - `src-tauri/tests/integration/project_creation_test.rs`
  - `src-tauri/tests/integration/pipeline_test.rs`

**Naming:**
- Rust: `*_test.rs` pattern with `#[test]` functions

**Structure:**
```
src-tauri/tests/integration/
├── project_creation_test.rs   # Project creation logic tests
└── pipeline_test.rs           # Task pipeline/workflow tests
```

## Test Structure

**Rust Test Patterns:**
- In-memory SQLite database for isolation
- Helper functions for setup/teardown
- Direct database operations for verification
- Example from `src-tauri/tests/integration/pipeline_test.rs`:

```rust
// Setup helper
fn create_pipeline_test_db() -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory()
        .expect("Failed to create in-memory database");
    conn.execute_batch("PRAGMA foreign_keys = ON;").ok();
    init_pipeline_tables(&conn).expect("Failed to init tables");
    conn
}

// Test function
#[test]
fn test_parse_tasks_creates_draft_records() {
    let conn = create_pipeline_test_db();
    // Test logic...
}
```

**Async Tests:**
```rust
#[tokio::test]
async fn test_real_claude_task_execution() {
    // Async test logic...
}
```

**Ignored Tests:**
- Heavy integration tests marked with `#[ignore]`
- Real Claude CLI execution tests
- Executed manually in CI or local dev

## Mocking

**Framework:**
- No external mocking framework (mockall, etc.)
- Manual mocking via in-memory databases
- Test-specific setup functions

**Patterns:**
- SQLite in-memory database for database tests
- Temp directories for file system tests
- No external HTTP mocking (real reqwest calls when needed)

**Test Fixtures:**
- Helper functions for common setups:
  ```rust
  fn insert_test_project(conn: &rusqlite::Connection, project_id: &str, name: &str, work_dir: &str)
  fn insert_test_agent(conn: &rusqlite::Connection, agent_id: &str, name: &str, role_type: &str)
  fn insert_project_agent(conn: &rusqlite::Connection, project_id: &str, agent_id: &str) -> String
  ```

**Location:**
- Inline in test files (not separate fixture files)

## Test Types

**Unit Tests:**
- Not extensively used
- Focus on database logic verification
- SQL-based assertions

**Integration Tests:**
- Primary test type
- Two-layer approach:
  1. Fast: DB-only verification (seconds)
  2. Slow: Real Claude CLI execution (minutes, marked `#[ignore]`)

**Test Categories in pipeline_test.rs:**
- `test_parse_tasks_creates_draft_records` - Task parsing
- `test_confirm_and_wave_scheduling_logic` - Wave scheduling
- `test_task_lifecycle_state_transitions` - State machine
- `test_qa_fail_reopens_task` - Error handling flow
- `test_real_claude_task_execution` - E2E with real CLI
- `test_same_wave_tasks_all_eligible` - Parallel scheduling
- `test_null_wave_always_eligible` - Edge cases

## Common Patterns

**Async Testing:**
```rust
#[tokio::test]
#[ignore]
async fn test_real_claude_task_execution() {
    // Async operations with tokio
    let output = Command::new("claude")
        .arg("--print")
        .arg("--dangerously-skip-permissions")
        .arg(&task_content)
        .current_dir(work_dir)
        .env("ANTHROPIC_API_KEY", api_key.unwrap())
        .output();
}
```

**Error Testing:**
```rust
#[test]
fn test_invalid_work_directory() {
    // Using catch_unwind for panic detection
    let result = std::panic::catch_unwind(|| {
        // Test logic...
    });
    assert!(result.is_ok(), "Database layer should accept any path");
}
```

**Database State Verification:**
```rust
fn assert_project_exists(conn: &rusqlite::Connection, project_id: &str, name: &str) {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM projects WHERE id = ?1 AND name = ?2",
        rusqlite::params![project_id, name],
        |row| row.get(0),
    ).expect("Failed to query project");
    assert_eq!(count, 1, "Project {} should exist", name);
}
```

## Coverage

**Requirements:** None enforced

**View Coverage:**
```bash
cd src-tauri && cargo llvm-cov test --lib --test integration
```

**Current State:**
- No explicit coverage target
- Tests focus on critical paths (project creation, task pipeline)
- Database logic well-covered
- UI/frontend not tested

## Test Database Setup

**Pattern:**
- In-memory SQLite (`:memory:`)
- Fresh database per test function
- Schema initialization via helper functions

```rust
fn init_pipeline_tables(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS agents (...)",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS projects (...)",
        [],
    )?;
    // ... more tables
    Ok(())
}
```

---

*Testing analysis: 2026-03-17*
