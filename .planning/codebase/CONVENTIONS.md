# Coding Conventions

## TypeScript / React

### General
- **Mode:** Strict TypeScript
- **Path Alias:** `@/*` maps to `src/`
- **Styling:** Tailwind CSS v4
- **No ESLint/Prettier** configured

### Class Utility Pattern
```typescript
import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
```

### Import Order
1. React imports
2. Third-party libraries
3. `@/*` path aliases
4. Relative imports

### React Patterns
- **State Management:** Zustand with `subscribeWithSelector` middleware
- **Forms:** react-hook-form + Zod validation
- **Error Boundaries:** Class component pattern
- **Components:** PascalCase, functional components

### Naming
| Type | Convention | Example |
|------|-----------|---------|
| Components | PascalCase | `ClaudeCodeSession.tsx` |
| Hooks | camelCase, `use` prefix | `useAgent.ts` |
| Variables/Functions | camelCase | `getAgents`, `isLoading` |
| Constants | SCREAMING_SNAKE_CASE | `MAX_RETRIES` |

### TypeScript Patterns
- **Heavy `as any` casting** present (see CONCERNS.md)
- **Strict mode enabled** but some `as any` workarounds exist

## Rust

### Edition & Style
- **Edition:** 2024
- **Error Handling:** `thiserror` for custom errors, `anyhow::Result` for application errors
- **Logging:** `log` + `env_logger` crate (no `println!`)

### Naming
| Type | Convention | Example |
|------|-----------|---------|
| Functions | snake_case | `get_agents` |
| Structs/Enums | PascalCase | `AgentDb`, `AgentKind` |
| Modules | snake_case | `message_middleware` |
| Constants | SCREAMING_SNAKE_CASE | `MAX_MESSAGE_SIZE` |

### Error Handling Pattern
```rust
use thiserror::Error;

#[derive(Error, Debug)]
pub enum AgentError {
    #[error("Agent not found: {0}")]
    NotFound(String),
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),
}
```

### Database Pattern
```rust
// SQLite with thread-safe access
type DbPool = Arc<Mutex<Connection>>;

// Wrap in struct for type-safe queries
pub struct AgentDb(Arc<Mutex<Connection>>);
```

### Async Pattern
```rust
#[tokio::test]
async fn test_agent_creation() {
    // Use tokio::test for async tests
}
```

### Platform Gating
```rust
#[cfg(target_os = "macos")]
use cocoa_framework;

#[cfg(not(target_os = "macos"))]
mod stub;
```

### Comments
- Chinese comments common in business logic files
- English in library code

## Shared Patterns

### Serialization
- `#[derive(Serialize, Deserialize)]` on all types crossing IPC boundary
- JSON via `serde_json`

### Database
- Parameterized queries (no string interpolation)
- Timestamps via `chrono` with `DateTime<Utc>`

### UUIDs
- `uuid::Uuid::new_v4()` for IDs

## API Conventions

### Tauri Commands
```rust
#[tauri::command]
async fn get_agents(state: State<'_, AppState>) -> Result<Vec<Agent>, String> {
    // Return Result<T, String> for frontend compatibility
}
```

### Frontend Invoke
```typescript
const agents = await invoke<Agent[]>("get_agents", { state });
```
