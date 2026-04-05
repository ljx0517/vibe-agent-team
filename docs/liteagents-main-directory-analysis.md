# docs/liteagents-main 目录分析

> 分析日期：2025-03-14 | 分析对象：liteagents 项目快照（位于 docs/liteagents-main）

## 一、项目定位

**liteagents** 是一个 **AI 开发工具包**（npm 包名 `liteagents`，当前版本 2.5.3），提供：

- **11 个专用 Agent**：产品/架构/开发/QA/UX 等角色
- **22 条工作流命令**：每套工具 22 条（含 3 条自动触发技能 + 19 条手动命令/技能）
- **4 套工具支持**：Claude Code、Vibe Agent Team（liteagents 包目录名仍为 `opencode`）、Ampcode、Droid
- **一键安装**：交互式 CLI 安装到各工具配置目录

与当前 **vibe-agent-team** 的关系：本目录是 **liteagents 的参考快照**，放在 `docs/` 下用于对照 GSDT、Agent 设计或安装逻辑，并非本仓库的运行时代码。

---

## 二、顶层目录结构

| 路径 | 说明 |
|------|------|
| `README.md` | 项目说明、Quick Start、Agent/命令列表、Hot Memory 流程 |
| `package.json` | npm 包定义，bin: `liteagents`→installer/cli.js，`liteag`→cli.js |
| `CHANGELOG.md` | 版本变更记录（含 friction/remember、多平台路径等） |
| `LICENSE` | MIT |
| `cli.js` | 备用入口（liteag 指向此文件） |
| `installer/` | **安装器**：交互式 CLI + 包管理 + 校验 + 报告模板 |
| `packages/` | **多工具包**：claude / ampcode / opencode / droid 四套内容 |
| `tools/` | 各工具的 **manifest 模板**（如 tool id、路径、variant） |
| `docs/` | 使用与开发文档（安装、知识库、迁移、发布等） |
| `scripts/` | 校验、发布、版本更新等脚本 |

---

## 三、核心模块说明

### 1. installer/（安装器）

- **cli.js**：交互式安装主入口  
  - 步骤：安装/卸载选择 → 包 variant（如 pro）→ 选择工具（Claude / Vibe Agent Team（包名 `opencode`）/ Ampcode / Droid）→ 路径配置 → 安装执行  
  - 工具与默认路径：Claude `~/.claude`，Vibe Agent Team `~/.config/opencode`，Ampcode `~/.config/amp`，Droid `~/.factory`
- **package-manager.js**：按工具加载 `packages/<tool>/variants.json`，做安全校验（大小、null 字节等），管理要安装的文件
- **path-manager.js**：解析、规范化各工具安装路径（含 ~ 与平台差异）
- **installation-engine.js**：执行拷贝/写入等实际安装步骤
- **verification-system.js**：安装后校验
- **report-template.js**：安装报告输出模板

### 2. packages/（四套工具包）

每套对应一个「AI 工具」的配置与内容，目录约定略有不同：

| 工具 | 指令文件 | Agents 路径 | 命令/技能路径 | 特点 |
|------|----------|-------------|----------------|------|
| **claude** | 使用 Claude Code 约定 | `agents/*.md` | `commands/*.md` + `skills/*/SKILL.md` | 完整 subagent + 自动触发技能 |
| **ampcode** | `AGENT.md` | `agents/*.md` | `commands/*.md` | 11 subagents + 22 命令，与 Claude 能力对齐 |
| **opencode**（包名） | 与 Vibe Agent Team / `opencode` 工具链目录约定一致 | `agent/*.md`（单数） | `command/*.md`（单数） | 仅命令 + agent 参考文档 |
| **droid** | 使用 Droid 约定 | `droids/*.md` | `commands/*.md` | 仅命令 + droids 参考文档 |

**11 个 Agent（各包名称/路径一致）：**

- 工作流 3 个：`1-create-prd`、`2-generate-tasks`、`3-process-task-list`
- 专家 8 个：`orchestrator`、`code-developer`、`quality-assurance`、`context-builder`、`feature-planner`、`market-researcher`、`system-architect`、`ui-designer`

**22 条命令/技能（概念上）：**

- 自动触发（3）：test-driven-development、testing-anti-patterns、verification-before-completion  
- 手动（19）：brainstorming、code-review、condition-based-waiting、docs-builder、root-cause-tracing、skill-creator、systematic-debugging、debug、explain、friction、git-commit、optimize、refactor、remember、review、security、ship、stash、test-generate  

**Hot Memory 流程**：`/stash` → `/friction` → `/remember`（会话快照 → 日志分析 → 写入 MEMORY.md 并注入到指令文件）。

各包还包含：

- **variants.json**：variant 定义（如 lite/standard/pro）及包含的 agents/commands
- **settings.json**（部分）：工具特定设置
- **AGENT.md / 指令文件**：全局说明 + 命令/Agent 列表，供安装后注入

### 3. tools/

- `claude/manifest-template.json`、`ampcode/`、`droid/`、`opencode/` 等：各工具的 **manifest 模板**
- 内容包含：`tool`、`name`、`default_path`、`supported_variants`、`integration_type` 等，供安装器或插件系统使用

### 4. docs/

- **INSTALLER_GUIDE.md**：安装与故障排除  
- **KNOWLEDGE_BASE.md**：架构、Agent/Skill 参考、variant、配置（文档中数字与 README 略有出入，以 README 为准）  
- **QUICK-START.md**：快速上手  
- **TROUBLESHOOTING.md**：常见问题  
- **CONTRIBUTING.md**、**SECURITY.md**、**PRIVACY.md**：贡献与安全  
- **MIGRATION.md**、**SKILLS_CONVERSION.md**：迁移与技能转换  
- **VARIANT_CONFIGURATION.md**、**UPDATED_VARIANT_CONFIGURATION.md**：variant 配置说明  
- **PASS_QUICK_START.md**、**PASS_INTEGRATION.md**：与 PASS 的集成  
- **PUBLISHING.md**、**RELEASE_NOTES_*.md**：发布与版本说明  
- **SILENT_MODE_GUIDE.md**、**TESTING.md** 等：静默模式、测试等

### 5. scripts/

- **validate-package.js**：包结构/清单校验  
- **validate-references.sh**：引用校验  
- **publish.sh**、**UPDATE_VERSION.sh**：发布与版本号  
- **set-github-token.sh**：CI/发布用 token 配置  

### 6. 其他重要文件

- **packages/subagentic-manual.md**：Subagentic 手册，说明设计动机、11 agents、技能/命令、各平台安装方式（与 README 互补）

---

## 四、与 vibe-agent-team 的对照（简要）

- **vibe-agent-team**：Tauri 2 桌面应用，管理 Claude Code 会话、CC Agents、MCP、时间线等，带 Rust 后端与 React 前端。  
- **liteagents（本目录）**：纯 Node/npm 的「Agent + 命令」内容包 + 安装器，不包含 Tauri/前端。  

若要在本项目中参考 liteagents：

- **GSDT/工作流**：可对照 `1-create-prd` / `2-generate-tasks` / `3-process-task-list` 与 `orchestrator` 的职责划分。  
- **Agent 与命令列表**：可参考 `packages/ampcode/AGENT.md` 或 `packages/claude` 的 agents + commands + skills。  
- **安装与路径**：可参考 `installer/` 的交互流程与 `tools/*/manifest-template.json` 的路径与 variant 设计。

---

## 五、文件统计（约）

- 总文件约 **225**（含多层级 packages 下的 .md、.json、.js、.sh、.py 等）。  
- 体量主要集中在 **packages/** 下四套工具 ×（agents + commands + skills）的重复与变体。

如需对某一块做「逐文件」或「接口级」分析，可以指定子目录（如 `installer/`、`packages/claude/`、`docs/`）再细化。
