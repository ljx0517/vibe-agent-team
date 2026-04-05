# Technology Stack

**Analysis Date:** 2026-03-31

## Languages

**Primary:**
- **Rust** - Backend implementation (Tauri 2, command handlers, database, process management)
- **TypeScript** - Frontend implementation (React, type-safe components)
- **JavaScript** - Frontend runtime (React 18)

## Runtime

**Frontend:**
- **Node.js** (for build tooling and Vite dev server)
- **Bun** - Package manager (package.json scripts use `bun`)

**Backend:**
- **Tokio** async runtime (Rust) - powers async operations in Tauri commands

**Desktop:**
- **Tauri 2** - Desktop app framework wrapping WebView (macOS, Windows, Linux)

## Frameworks

**Frontend (`src/`):**
- **React 18.3.1** - UI framework
- **Vite 6.0.3** - Build tool and dev server
- **Tailwind CSS v4.1.8** - Utility-first CSS with `@tailwindcss/vite`
- **shadcn/ui** - Radix UI primitives (`@radix-ui/react-*` packages)
- **Zustand 5.0.6** - State management (`src/stores/agentStore.ts`, `src/stores/sessionStore.ts`)

**Backend (`src-tauri/`):**
- **Tauri 2** - Desktop framework with plugins
- **Axum 0.8** - HTTP server for web mode (`src-tauri/src/web_server.rs`)
- **Tower/Tower-HTTP 0.5/0.6** - Middleware (CORS, static file serving)

**Testing:**
- **Rust:** `cargo test`, `cargo llvm-cov` (coverage)
- **TypeScript:** Manual testing via Tauri dev mode

**Build/Dev:**
- **esbuild** - JavaScript bundler (via Vite)
- **Rollup** - Production bundler (via Vite)
- **Tauri CLI** - `bunx tauri` for building

## Key Dependencies

**Critical:**

| Package | Version | Purpose |
|---------|---------|---------|
| `@tauri-apps/api` | 2.8.0 | Tauri IPC (invoke, events) |
| `@tauri-apps/plugin-shell` | 2.3.1 | Shell command execution |
| `@tauri-apps/plugin-dialog` | 2.4.0 | Native file dialogs |
| `@tauri-apps/plugin-fs` | 2 | File system operations |
| `@tauri-apps/plugin-global-shortcut` | 2.3.0 | Keyboard shortcuts |
| `@tauri-apps/plugin-notification` | 2 | System notifications |
| `react-hook-form` | 7.54.2 | Form state management |
| `zod` | 3.24.1 | Runtime type validation |
| `framer-motion` | 12.0.0 | Animations |
| `posthog-js` | 1.258.3 | Analytics |

**Backend Critical:**

| Crate | Version | Purpose |
|-------|---------|---------|
| `tauri` | 2 | Desktop framework |
| `tokio` | 1 (full features) | Async runtime |
| `rusqlite` | 0.32 (bundled) | SQLite database |
| `sqlite-vec` | 0.1.6 | Vector search extension |
| `serde`/`serde_json` | 1 | Serialization |
| `reqwest` | 0.12 | HTTP client |
| `axum` | 0.8 | Web server |
| `zstd` | 0.13 | Compression |
| `uuid` | 1.6 | UUID generation |
| `chrono` | 0.4 | Date/time |
| `anyhow`/`thiserror` | 1/2 | Error handling |

**Local Libraries:**

| Library | Path | Purpose |
|---------|------|---------|
| `git-tools` | `../src-libs/git-tools` | Git operations (git2) |
| `workspace` | `../src-libs/workspace` | Worktree management |

## Configuration Files

**Frontend:**
- `package.json` - Dependencies and scripts
- `vite.config.ts` - Vite build configuration
- `tsconfig.json` - TypeScript configuration
- `src/styles.css` - Global styles with Tailwind

**Backend:**
- `src-tauri/Cargo.toml` - Rust dependencies
- `src-tauri/tauri.conf.json` - Tauri configuration (bundles, plugins, window settings, CSP)
- `src-tauri/entitlements.plist` - macOS entitlements

**Build Output Splitting (`vite.config.ts`):**
```typescript
manualChunks: {
  'react-vendor': ['react', 'react-dom'],
  'ui-vendor': ['@radix-ui/react-*'],
  'editor-vendor': ['@uiw/react-md-editor'],
  'syntax-vendor': ['react-syntax-highlighter'],
  'tauri': ['@tauri-apps/api', '@tauri-apps/plugin-*'],
  'utils': ['date-fns', 'clsx', 'tailwind-merge'],
}
```

## Platform Requirements

**Development:**
- Node.js 18+ (for Vite frontend build)
- Rust 1.75+ (for Tauri/Rust backend)
- Bun (for package management)

**Desktop App (macOS):**
- macOS 10.15+ (Catalina)
- Apple Silicon or Intel
- Tauri macOS private API features enabled

**Desktop App (Windows):**
- Windows 10+
- WebView2 Runtime

**Desktop App (Linux):**
- GTK 3.0+
- WebKit2GTK 4.1+

## Build Commands

```bash
# Frontend only (Vite dev server)
bun run dev:front

# Full desktop app with hot reload
bun run tauri dev

# Production build
bun run tauri build

# Type checking
bun run check  # tsc --noEmit && cargo check

# Rust tests
cd src-tauri && cargo test

# Integration tests (ignored by default)
cd src-tauri && cargo test -- --ignored --nocapture

# Coverage
cd src-tauri && cargo llvm-cov test --lib --test integration

# Web server mode (phone/remote access)
cd src-tauri && cargo run --bin VibeAgentTeamWeb -- --port 8081

# Format code
cd src-tauri && cargo fmt
```

---

*Stack analysis: 2026-03-31*
