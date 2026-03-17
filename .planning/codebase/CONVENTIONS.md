# Coding Conventions

**Analysis Date:** 2026-03-17

## Naming Patterns

**Files:**
- React components: PascalCase (e.g., `AgentRunView.tsx`, `UsageDashboard.tsx`)
- Hooks: camelCase with `use` prefix (e.g., `useApiCall.ts`, `useDebounce.ts`)
- Stores: camelCase (e.g., `agentStore.ts`, `sessionStore.ts`)
- Utilities: camelCase (e.g., `date-utils.ts`, `hooksManager.ts`)
- Rust modules: snake_case (e.g., `message_middleware.rs`, `task_parser.rs`)
- UI components: PascalCase (e.g., `button.tsx`, `dialog.tsx`)

**Functions:**
- React components: PascalCase (e.g., `function AgentRunView()`)
- Hooks: camelCase (e.g., `useApiCall`, `useDebounce`)
- Rust functions: snake_case (e.g., `find_claude_binary`, `init_pipeline_tables`)
- Event handlers: camelCase with `handle` prefix (e.g., `handleSubmit`, `handleAgentRunUpdate`)

**Variables:**
- JavaScript/TypeScript: camelCase (e.g., `agentRuns`, `sessionOutputs`)
- Rust: snake_case (e.g., `agent_id`, `project_agent_id`)
- Constants: SCREAMING_SNAKE_CASE for frontend (e.g., `API_BASE_URL`), lowercase for Rust

**Types:**
- TypeScript interfaces: PascalCase (e.g., `ApiCallState`, `AgentRunWithMetrics`)
- TypeScript types: PascalCase (e.g., `type ApiCallOptions`)
- Rust structs: PascalCase (e.g., `struct Agent`, `struct AgentRun`)
- Rust enums: PascalCase with variants PascalCase

## Code Style

**Formatting:**
- Tool: Prettier (via Vite/Tailwind integration)
- No explicit `.prettierrc` - uses defaults
- Key settings inferred from code: 2-space indent, single quotes for JS, semicolons enabled

**Linting:**
- TypeScript: Strict mode enabled in `tsconfig.json`
- Config settings in `tsconfig.json`:
  ```json
  "strict": true,
  "noUnusedLocals": true,
  "noUnusedParameters": true,
  "noFallthroughCasesInSwitch": true
  ```
- Rust: Uses Clippy and `cargo fmt` for formatting
- No ESLint config file detected at project root

**Import Organization:**
1. External dependencies (e.g., `react`, `zustand`, `@tauri-apps/api`)
2. Internal imports with `@/` alias (e.g., `@/lib/api`, `@/components`)
3. Relative imports (e.g., `./hooks`, `../stores`)

**Path Aliases:**
- Defined in `tsconfig.json`:
  ```json
  "paths": {
    "@/*": ["./src/*"]
  }
  ```

## Error Handling

**Patterns:**
- Frontend: Use `try/catch` with error state in hooks
  - Example from `src/hooks/useApiCall.ts`:
    ```typescript
    } catch (err) {
      if (err instanceof Error && err.name === 'AbortError') {
        return null;
      }
      const error = err instanceof Error ? err : new Error('An error occurred');
      setError(error);
      onError?.(error);
      return null;
    }
    ```
- Rust: Use `Result<T, anyhow::Error>` for fallible operations
- Rust: Use `anyhow::Context` for error context enrichment

**Error Boundaries:**
- React components: `AnalyticsErrorBoundary.tsx`, `ErrorBoundary.tsx`
- Rust: Use `thiserror` for custom error types in some modules

## Logging

**Framework:**
- Frontend: `console.log`, `console.error` (TODO comments for future toast implementation)
- Rust: `log` crate with macros (`debug!`, `info!`, `warn!`, `error!`)

**Patterns:**
- Backend commands: Log at appropriate levels based on operation type
- Frontend: Console logging for development, no production logging framework detected

## Comments

**When to Comment:**
- Complex business logic
- Non-obvious workarounds or decisions
- Public API documentation (JSDoc for hooks and utility functions)

**JSDoc/TSDoc:**
- Used for hook definitions (e.g., `src/hooks/useApiCall.ts`):
  ```typescript
  /**
   * Custom hook for making API calls with consistent error handling and loading states
   * Includes automatic toast notifications and cleanup on unmount
   */
  ```
- Not consistently applied to all components

## Function Design

**Size:**
- Prefer small, focused functions
- Large components separated into sub-components

**Parameters:**
- Use interfaces/types for complex parameter objects
- Default values for optional parameters

**Return Values:**
- Consistent return types via generics where applicable
- Use `null` for optional values rather than `undefined`

## Module Design

**Exports:**
- Named exports for components and hooks
- Default exports for pages/top-level components where appropriate
- Barrel files: `src/components/index.ts`, `src/hooks/index.ts`

**Zustand Stores:**
- Use `subscribeWithSelector` middleware
- Pattern: StateCreator with typed interface
- Example from `src/stores/agentStore.ts`:
  ```typescript
  const agentStore: StateCreator<AgentState, [], [['zustand/subscribeWithSelector', never]], AgentState> = (set, get) => ({ ... })
  export const useAgentStore = create<AgentState>()(subscribeWithSelector(agentStore));
  ```

## Rust Conventions

**Dependencies:**
- Use `use` statements grouped: std, external crates, local modules
- Organized alphabetically within groups

**Error Handling:**
- `anyhow::Result<T>` for application code
- `thiserror` for library/error type definitions
- `?` operator for error propagation

**Async:**
- `tokio` for async runtime
- `async`/`await` pattern throughout

---

*Convention analysis: 2026-03-17*
