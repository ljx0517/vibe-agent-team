# Technology Stack

**Analysis Date:** 2026-03-17

## Languages

**Primary:**
- TypeScript 5.6 - Frontend UI development
- Rust 2024 edition - Backend/Tauri application

**Secondary:**
- Python (referenced in Cargo.toml for build scripts)

## Runtime

**Environment:**
- Node.js (for frontend build and dev server)
- Bun (package manager, script execution)
- Tauri 2.x (desktop application runtime)

**Package Manager:**
- Bun (primary)
- Cargo (Rust dependencies)
- Lockfile: `bun.lockb` (present)

## Frameworks

**Core (Frontend):**
- React 18.3 - UI framework
- Vite 6.0 - Build tool and dev server
- Tailwind CSS 4.1 - Styling framework
- Zustand 5.0 - State management

**Core (Backend):**
- Tauri 2.x - Desktop application framework
- Tokio 1.x - Async runtime for Rust
- Axum 0.8 - Web framework for optional web server mode

**UI Components:**
- Radix UI (Dialog, Dropdown, Select, Tabs, Toast, Tooltip, Switch, Popover, Radio, Label)
- shadcn/ui patterns
- Lucide React - Icon library

**Testing:**
- Rust built-in test framework
- Integration tests via Cargo

**Build/Dev:**
- @vitejs/plugin-react 4.3 - React support for Vite
- @tailwindcss/vite 4.1 - Tailwind CSS Vite plugin
- Tauri CLI 2.7 - Build and development

## Key Dependencies

**Critical (Frontend):**
- @tauri-apps/api 2.8 - Tauri IPC communication
- @tauri-apps/plugin-dialog 2.4 - Native file dialogs
- @tauri-apps/plugin-shell 2.3 - Shell command execution
- @tauri-apps/plugin-global-shortcut 2.3 - Global keyboard shortcuts
- react-hook-form 7.54 - Form handling
- zod 3.24 - Schema validation
- recharts 2.14 - Analytics charts
- posthog-js 1.258 - Analytics

**Critical (Backend):**
- tauri 2 - Desktop framework
- rusqlite 0.32 - SQLite database
- tokio 1 - Async runtime
- serde 1 - Serialization
- reqwest 0.12 - HTTP client
- git2 0.20 - Git operations
- zstd 0.13 - Compression for checkpoints

**Infrastructure:**
- sqlite-vec 0.1.6 - Vector search in SQLite
- walkdir 2 - Directory traversal
- chrono 0.4 - Date/time handling

## Configuration

**Environment:**
- Vite environment variables via `VITE_` prefix
- Tauri environment variables via `TAURI_ENV_*` prefix
- `.env` files supported (not committed to repo)

**Build:**
- `vite.config.ts` - Vite and build configuration
- `tsconfig.json` - TypeScript configuration
- `src-tauri/tauri.conf.json` - Tauri application configuration
- `src-tauri/Cargo.toml` - Rust dependencies

**Code Splitting (vite.config.ts):**
- react-vendor chunk
- ui-vendor chunk (Radix components)
- editor-vendor chunk (Markdown editor)
- syntax-vendor chunk (Code highlighting)
- tauri chunk
- utils chunk

## Platform Requirements

**Development:**
- Node.js 18+
- Rust 2024 edition
- Bun (for package management)
- macOS (for macOSPrivateApi feature)

**Production:**
- Desktop application (Windows/macOS/Linux)
- Optional: Web server mode via Axum

---

*Stack analysis: 2026-03-17*
