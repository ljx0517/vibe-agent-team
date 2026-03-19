# Testing Practices

## Frontend Testing

### Test Framework
- **Status:** No test framework detected
- **Test Files:** None in `src/` directory
- **Coverage:** 0%

The frontend currently has **no automated tests**. This is a significant gap.

### What Should Exist
- Unit tests for Zustand stores
- Component tests for React components
- Integration tests for API service calls
- E2E tests for critical user flows

## Backend Testing (Rust)

### Framework
- **Rust built-in test harness** (`#[test]`, `#[tokio::test]`)
- **Integration test binaries** in `src-tauri/tests/integration/`

### Integration Tests

**Location:** `src-tauri/tests/integration/`

**Test Binaries:**
- `integration_test.rs` — General integration tests
- `pipeline_test.rs` — Pipeline-specific tests

**Run Commands:**
```bash
cd src-tauri && cargo test --test integration
cd src-tauri && cargo test --test pipeline
```

### Test Patterns

**Database Testing:**
```rust
// In-memory SQLite + tempdir
let db = Connection::open_in_memory().unwrap();
// or
let temp_dir = TempDir::new().unwrap();
let db = Connection::open(temp_dir.path().join("test.db")).unwrap();
```

**E2E Tests:**
```rust
#[tokio::test]
#[ignore] // Requires Claude Code binary
async fn test_end_to_end() {
    // Graceful skip when dependencies unavailable
}
```

**Cleanup Pattern:**
```rust
struct TestGuard {
    // RAII cleanup
}
impl Drop for TestGuard {
    fn drop(&mut self) {
        // cleanup
    }
}
```

### Test Coverage

| Area | Coverage |
|------|----------|
| Command Handlers | Mostly untested |
| Message Middleware | Minimal |
| Checkpoint System | Minimal |
| Process Management | Minimal |

**Command:** `cd src-tauri && cargo llvm-cov` (requires `cargo-llvm-cov`)

### Mock Framework
- **None** — No mock framework in use
- Tests use real SQLite connections with temp directories

## CI/CD

### Cargo.lock Management
- `.cargo-lock.vendored` exists suggesting vendored dependencies
- No GitHub Actions workflow files detected in recent commits

## Testing Gaps

### Critical Missing Coverage
1. **Frontend:** Zero tests for React components and stores
2. **Backend:** Most command handlers untested
3. **Integration:** Only 2 integration test files
4. **E2E:** Claude Code subprocess interaction untested

### Recommendations
- Add Vitest for frontend unit tests
- Add Playwright for frontend E2E tests
- Increase backend command handler test coverage
- Add integration tests for message middleware
- Test checkpoint save/restore cycle
