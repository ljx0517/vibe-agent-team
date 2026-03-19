# Directory Structure

## Root

```
/Users/admin/Workspace/vibe-agent-team/main/
├── src/                      # React frontend
├── src-tauri/                # Rust/Tauri backend
├── src-libs/                 # Local Rust libraries
├── scripts/                  # Build and utility scripts
├── docs/                     # Documentation
├── .planning/                # GSD planning docs
├── package.json              # Node dependencies
├── vite.config.ts            # Vite bundler config
├── tsconfig.json             # TypeScript config
├── tailwind.config.js        # Tailwind CSS config
└── CLAUDE.md                 # Claude Code instructions
```

## Frontend Structure (`src/`)

```
src/
├── main.tsx                  # React entry point
├── App.tsx                   # Root app component
├── index.css                 # Global styles
├── components/               # UI components
│   ├── ui/                   # shadcn/ui components
│   ├── ClaudeCodeSession.tsx # Session management UI
│   ├── CCAgents.tsx          # Custom agent management
│   ├── UsageDashboard.tsx    # Analytics dashboard
│   ├── MCPManager.tsx        # MCP server config
│   ├── TimelineNavigator.tsx # Session timeline
│   └── TabContent.tsx       # Main tab layout
├── stores/                   # Zustand state stores
│   └── (store files)
├── hooks/                    # Custom React hooks
├── contexts/                 # React context providers
│   └── TabContext.tsx
├── services/                 # API service modules
│   ├── ApiService.ts
│   ├── ClaudeCodeService.ts
│   └── UsageService.ts
└── lib/                      # Library code
    └── analytics/            # PostHog analytics
        └── index.ts
```

## Backend Structure (`src-tauri/`)

```
src-tauri/
├── src/
│   ├── main.rs               # Desktop entry point
│   ├── lib.rs                # Tauri app builder
│   ├── web_main.rs           # Web server entry point
│   ├── commands/             # Tauri command handlers
│   │   ├── agents.rs         # Agent CRUD & lifecycle
│   │   ├── message_middleware.rs
│   │   ├── storage.rs
│   │   ├── task_parser.rs
│   │   ├── task_scheduler.rs
│   │   ├── tasks.rs
│   │   ├── teammate.rs
│   │   ├── claude.rs
│   │   ├── mcp.rs
│   │   ├── usage.rs
│   │   ├── checkpoint.rs
│   │   └── requirements.rs
│   ├── agent_backend.rs     # AgentBackend trait
│   ├── db.rs                # SQLite wrapper
│   ├── process.rs           # Process registry
│   ├── protocol.rs          # JSON protocol
│   ├── web_server.rs        # axum web server
│   ├── approvals.rs         # Approval handling
│   ├── checkpoint/          # Checkpoint module
│   │   ├── mod.rs
│   │   └── state.rs
│   ├── process/             # Process management
│   │   └── mod.rs
│   ├── agent_backends/      # Backend implementations
│   │   ├── claude.rs
│   │   ├── cursor.rs        # Stub
│   │   └── codex.rs         # Stub
│   └── protocol/            # Protocol module
│       └── mod.rs
├── binaries/                # Bundled Claude Code binaries
├── tests/
│   └── integration/
│       ├── integration_test.rs
│       └── pipeline_test.rs
├── Cargo.toml
├── build.rs
└── tauri.conf.json
```

## Local Libraries (`src-libs/`)

```
src-libs/
├── git-tools/               # Git operations
│   └── src/
└── workspace/               # Workspace management
    └── src/
```

## Scripts (`scripts/`)

```
scripts/
└── fetch-and-build.js      # Downloads Claude Code binaries
```

## Planning (`.planning/`)

```
.planning/
├── codebase/                # Codebase map documents
│   ├── STACK.md
│   ├── ARCHITECTURE.md
│   ├── STRUCTURE.md
│   ├── CONVENTIONS.md
│   ├── TESTING.md
│   ├── INTEGRATIONS.md
│   └── CONCERNS.md
└── (phase directories)      # GSD phase plans
```

## Naming Conventions

| Category | Convention | Example |
|----------|-----------|---------|
| React Components | PascalCase | `ClaudeCodeSession.tsx` |
| Hooks | camelCase, `use` prefix | `useAgent.ts` |
| Zustand Stores | camelCase | `useAppStore.ts` |
| Rust Modules | snake_case | `message_middleware.rs` |
| Rust Structs | PascalCase | `AgentDb` |
| Rust Functions | snake_case | `get_agents` |
| TypeScript Files | camelCase or PascalCase | `ApiService.ts` |
| Directories | kebab-case | `src-tauri`, `src-libs` |
