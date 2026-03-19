# Technology Stack

## Languages

- **Frontend:** TypeScript 5.6.2
- **Backend:** Rust (edition 2024)
- **Styling:** CSS (Tailwind CSS v4)

## Runtime & Tooling

- **Package Manager:** Bun
- **Frontend Build:** Vite 6.0.3
- **Desktop Framework:** Tauri 2
- **Rust Async:** tokio
- **Desktop Window:** Tauri 2 with window-vibrancy (macOS)

## Frontend Dependencies

### Core Framework
- `react` 18.3.1
- `react-dom` 18.3.1

### Build & Config
- `vite` 6.0.3
- `typescript` 5.6.2
- `@vitejs/plugin-react` 4.3.4

### State & Data
- `zustand` 5.0.6 (global state)
- `@tanstack/react-query` 5.60.0
- `zod` 3.24.1 (validation)
- `react-hook-form` 7.54.2

### UI Components
- `tailwindcss` v4
- `shadcn/ui` components (dialog, dropdown-menu, select, tabs, tooltip, switch, popover)
- `@radix-ui/*` primitives
- `framer-motion` 11.15.0
- `recharts` 2.14.1
- `@uiw/react-md-editor` 4.0.4

### Utilities
- `clsx`, `tailwind-merge` (class merging)
- `lucide-react` (icons)
- `date-fns` (date formatting)

### Analytics
- `posthog-js` 1.258.3

## Backend Dependencies (Rust)

### Database
- `rusqlite` 0.32 (SQLite bindings)
- `sqlite-vec` 0.1.6 (vector search extension)

### HTTP & Networking
- `reqwest` 0.12 (HTTP client)
- `axum` 0.8 (web framework)
- `tower-http` (HTTP middleware)

### Serialization
- `serde`, `serde_json` (serialization)
- `bincode` (binary encoding)

### Async Runtime
- `tokio` (async runtime)
- `futures` (async utilities)

### Logging
- `log`, `env_logger` (logging)

### CLI & Config
- `clap` 4.0 (CLI argument parsing)
- `dirs` (directory paths)

### Process Management
- `portable-pty` (pseudo-terminal)
- `reptyz` (process reparenting)

### Compression
- `zstd` (checkpoint compression)

### Utilities
- `uuid` (UUID generation)
- `chrono` (date/time)
- `thiserror`, `anyhow` (error handling)
- `walkdir` (directory traversal)

## Local Crates

- `src-libs/git-tools` — Git operations library
- `src-libs/workspace` — Workspace management library

## Configuration Files

- `package.json` — Node dependencies
- `vite.config.ts` — Vite bundler config
- `tsconfig.json` — TypeScript config
- `tailwind.config.js` — Tailwind CSS config
- `src-tauri/tauri.conf.json` — Tauri app config
- `src-tauri/Cargo.toml` — Rust dependencies
- `src-tauri/build.rs` — Tauri build script

## Platform Support

- **macOS:** 10.15+
- **Linux:** Bundles via Tauri
- **Windows:** Bundles via Tauri
- **Web Server Mode:** Remote access via browser

## Executable Fetching

- `scripts/fetch-and-build.js` downloads Claude Code binaries
- Supported platforms: Linux, macOS, Windows
- Target version: Claude Code v1.0.41
