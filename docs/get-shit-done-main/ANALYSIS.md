# Get Shit Done (GSD) 项目代码与原理分析

> 分析对象：`docs/get-shit-done-main`（GSD 文档与参考实现）  
> 作者：Jaxon  
> 日期：2025-03-10

---

## 一、项目定位与目标

**Get Shit Done (GSD)** 是一套面向 **Claude Code / OpenCode / Gemini CLI / Codex** 的：

- **元提示（meta-prompting）**
- **上下文工程（context engineering）**
- **规格驱动开发（spec-driven development）**

系统。核心要解决的问题是：**Context Rot**——随着对话变长，上下文窗口被填满，模型输出质量下降。

**设计哲学：**

- 复杂度在系统里，不在用户工作流里。
- 用户只看到少量命令（如 `/gsd:new-project`、`/gsd:execute-phase 1`），背后是上下文编排、XML 结构化提示、子 Agent 编排、状态管理。
- 不做“企业级仪式”（sprint、故事点、Jira），面向单人/小团队“描述需求 → 系统拆解 → 可靠执行”。

---

## 二、整体架构（五层）

```
┌─────────────────────────────────────────────────────────────────┐
│  用户入口：/gsd:new-project | /gsd:execute-phase N | /gsd:quick   │
└─────────────────────────────┬───────────────────────────────────┘
                              │
┌─────────────────────────────▼───────────────────────────────────┐
│  命令层 (commands/gsd/*.md)                                      │
│  - 定义 name, description, allowed-tools                          │
│  - 引用对应 workflow，传 $ARGUMENTS                               │
└─────────────────────────────┬───────────────────────────────────┘
                              │
┌─────────────────────────────▼───────────────────────────────────┐
│  工作流层 (get-shit-done/workflows/*.md)                          │
│  - 步骤化流程（initialize → validate → execute_waves → verify）   │
│  - 调用 gsd-tools.cjs 做 init / commit / phase-plan-index 等      │
│  - 通过 Task(subagent_type="gsd-xxx") 派发子 Agent                │
└─────────────────────────────┬───────────────────────────────────┘
                              │
┌─────────────────────────────▼───────────────────────────────────┐
│  工具层 (get-shit-done/bin/)                                      │
│  - gsd-tools.cjs：CLI 路由，state/phase/roadmap/verify/init/...   │
│  - lib/*.cjs：core, state, phase, roadmap, config, template, ...   │
└─────────────────────────────┬───────────────────────────────────┘
                              │
┌─────────────────────────────▼───────────────────────────────────┐
│  Agent 层 (agents/gsd-*.md)                                       │
│  - gsd-executor, gsd-planner, gsd-verifier, gsd-phase-researcher… │
│  - 被 Task() 以子 Agent 形式调用，各自 200k 干净上下文            │
└─────────────────────────────────────────────────────────────────┘
```

- **安装层** 独立：`bin/install.js` 负责把 `commands/`、`get-shit-done/`、`agents/` 拷贝到各运行时（Claude/OpenCode/Gemini/Codex）的配置目录，并做路径、frontmatter、Codex TOML 等转换。

---

## 三、核心原理

### 3.1 上下文工程（Context Engineering）

- 项目状态集中在 `.planning/`：
  - `PROJECT.md`：愿景与约束，始终被加载。
  - `REQUIREMENTS.md`：v1/v2/out of scope，与 phase 可追溯。
  - `ROADMAP.md`：阶段与进度。
  - `STATE.md`：决策、阻塞、会话记忆。
  - `phases/XX-name/`：每阶段的 `CONTEXT.md`、`RESEARCH.md`、`XX-YY-PLAN.md`、`XX-YY-SUMMARY.md`、`VERIFICATION.md`。
- 每个 plan 的执行在**子 Agent** 里做，子 Agent 只读「当前 plan + STATE + 必要模板」，不在主会话堆历史，从而控制上下文大小与质量。

### 3.2 多 Agent 编排（Orchestrator + Subagents）

- **Orchestrator 只协调、不干活**：发现 plans → 分析依赖 → 分组 wave → 派发 Agent → 收结果 → 更新状态。
- 典型分工：
  - **new-project**：提问 → 可选 4 路并行 research（stack/features/architecture/pitfalls）→ 需求 → 路线图。
  - **plan-phase**：phase-researcher（可选）→ planner → plan-checker（循环至通过）→ 产出 PLAN 文件。
  - **execute-phase**：按 wave 顺序执行；同一 wave 内多个 plan 可并行，每个 plan 一个 gsd-executor 子 Agent。
  - **verify**：verifier 检查 must_haves；若有问题可走 debug 子 Agent。
- 主会话只保留“流程控制 + 轻量结果”，重活在子 Agent 的 200k 窗口里完成。

### 3.3 Wave 执行与依赖

- 每个 plan 在 frontmatter 里带 `wave`、`depends_on`、`files_modified`。
- `phase-plan-index`（gsd-tools）按 wave 分组；同一 wave 内 plan 并行执行，wave 之间顺序执行。
- 依赖关系在 **plan-phase** 时就定好，execute-phase 只读 frontmatter，不做运行时依赖分析。

### 3.4 原子 Git 与可追溯性

- 每个 **task** 完成后立即 `git commit`（由 gsd-tools `commit` 或工作流里的 Bash 调用）。
- 提交信息风格：`feat(08-02): add email confirmation flow`，便于 bisect、回滚、后续会话理解历史。

### 3.5 XML 结构化 Plan

- Plan 用 XML 描述 task，便于解析与验证：
  - `<task type="auto">`：名称、涉及文件、action、verify、done。
  - `type="checkpoint:human-verify"` 等用于需人工确认的步骤。
- 带 `must_haves`（truths / artifacts / key_links）用于执行后的 goal-backward 验证。

---

## 四、代码结构说明

### 4.1 安装器 `bin/install.js`

- **入口**：`npx get-shit-done-cc [--claude|--opencode|--gemini|--codex|--all] [--global|--local]`。
- **逻辑**：
  - 选择运行时与安装位置（global/local）。
  - 拷贝 `commands/gsd/` → 各运行时的 commands 或 skills 目录；拷贝 `get-shit-done/`、`agents/` 到配置目录。
  - 路径替换：`~/.claude/` → 目标运行时路径（含 OpenCode/Codex/Gemini 的差异）。
  - Frontmatter 与格式转换：
    - OpenCode：allowed-tools → permission、命令名 /gsd: → /gsd-、颜色名→hex。
    - Gemini：命令→TOML、工具名→snake_case、去掉 MCP/Task 等。
    - Codex：命令→skills（SKILL.md）、Agent→.toml + config.toml 片段、`$ARGUMENTS` → `{{GSD_ARGS}}`、Task → spawn_agent 说明。
  - 写入/合并 `settings.json`（statusline、SessionStart/PostToolUse 的 hook）、OpenCode 权限、Codex config.toml。
  - 可选：本地修改过的 GSD 文件备份到 `gsd-local-patches/`，便于升级后 reapply。

### 4.2 CLI 工具 `get-shit-done/bin/gsd-tools.cjs`

- **用途**：被工作流和 Agent 通过 `Bash` 调用，统一做“读状态、解析 phase、提交、校验”等，避免在 markdown 里写一坨 bash。
- **主要命令**：
  - **state**：load / json / update / patch / advance-plan / add-decision / add-blocker / record-session 等。
  - **init**：`init execute-phase`、`init plan-phase`、`init new-project`、`init quick`… 输出 JSON，供上层的 workflow 解析（phase_dir、plans、model、branch_name 等）。
  - **phase**：find-phase、phase next-decimal、add/insert/remove/complete。
  - **roadmap**：get-phase、analyze、update-plan-progress。
  - **commit**：带 `--files` 的规划文档提交。
  - **verify**：plan-structure、phase-completeness、references、commits、artifacts、key-links。
  - **frontmatter / template / scaffold**：读写 frontmatter、生成 SUMMARY/PLAN/VERIFICATION 等模板。
  - **milestone**：complete（归档、MILESTONES.md）、requirements mark-complete。
  - **validate**：consistency、health（--repair）。
  - **progress**：json/table/bar。
- **输出**：默认 JSON；`--raw` 时只输出便于脚本用的值；大 payload 写临时文件并输出 `@file:path`。

### 4.3 核心库 `get-shit-done/bin/lib/`

| 文件 | 职责 |
|------|------|
| **core.cjs** | 路径/phase 规范化、comparePhaseNum、findPhaseInternal、loadConfig、resolveModelInternal、MODEL_PROFILES、getMilestoneInfo、getRoadmapPhaseInternal、execGit、output/error |
| **state.cjs** | STATE.md 的读写、frontmatter 解析与 patch、cmdStateLoad/Update/Patch/AddDecision/RecordSession 等 |
| **phase.cjs** | 阶段目录解析、phase-plan-index（wave 分组）、phase add/insert/remove/complete |
| **roadmap.cjs** | ROADMAP.md 解析、get-phase、analyze、update-plan-progress |
| **config.cjs** | .planning/config.json 的 ensure-section、get、set |
| **commands.cjs** | resolve-model、commit、list-todos、verify-path-exists、history-digest、progress、scaffold、todo complete、summary-extract、websearch（Brave API） |
| **init.cjs** | 各 workflow 的 init 入口：execute-phase、plan-phase、new-project、new-milestone、quick、resume、verify-work、map-codebase… 汇总 config + phase + roadmap 等为一份 JSON |
| **verify.cjs** | plan-structure、phase-completeness、references、commits、artifacts、key-links、validate consistency/health |
| **template.cjs** | template fill summary/plan/verification、template select |
| **frontmatter.cjs** | frontmatter get/set/merge/validate |
| **milestone.cjs** | milestone complete、requirements mark-complete |

### 4.4 命令与工作流的关系

- **命令**（如 `commands/gsd/execute-phase.md`）只做三件事：
  1. 声明 name、description、allowed-tools。
  2. 把 `$ARGUMENTS`（如 phase 号）和 `--gaps-only` 等传给 workflow。
  3. 指定「执行哪个 workflow」：`Execute the execute-phase workflow from @.../workflows/execute-phase.md`。
- **工作流**（如 `workflows/execute-phase.md`）里：
  - 先 `gsd-tools init execute-phase ${PHASE}` 拿 phase_dir、plans、waves、model、branch_name 等。
  - 再按步骤：handle_branching → validate_phase → discover_and_group_plans → execute_waves（每 wave 内对多个 plan 调用 `Task(subagent_type="gsd-executor", ...)`）→ verifier → state/roadmap 更新与 commit。

### 4.5 Agent 定义（agents/gsd-*.md）

- 定义角色、工具、以及「被谁在什么场景调用」。
- 例如 **gsd-executor**：
  - 由 execute-phase 的 orchestrator 通过 `Task(subagent_type="gsd-executor", ...)` 调用。
  - 提示里强调：先按 `<files_to_read>` 读 plan、STATE、config、CLAUDE.md、skills；再按 execute-plan 流程执行 task、每 task 提交、写 SUMMARY、更新 STATE/ROADMAP。
- 其他 Agent：gsd-planner、gsd-phase-researcher、gsd-plan-checker、gsd-verifier、gsd-codebase-mapper、gsd-roadmapper、gsd-debugger 等，在 core.cjs 的 MODEL_PROFILES 里都有 quality/balanced/budget 的模型映射。

### 4.6 模板（get-shit-done/templates/）

- **phase-prompt.md**：规定 PLAN.md 的 frontmatter 与 XML 结构（wave、depends_on、tasks、must_haves、checkpoint 等）。
- **summary.md**、**verification-report.md**：SUMMARY 与验证报告的格式。
- **project.md**、**requirements.md**、**roadmap.md**、**milestone.md**：new-project / new-milestone 产出物的结构。
- **context.md**、**continue-here.md**：讨论阶段与断点续传。

---

## 五、与当前仓库的关系

- 本仓库中 `docs/get-shit-done-main/` 是 **GSD 的参考副本**（文档 + 安装器 + 工作流 + 工具链 + Agent 定义）。
- 可用于：
  - 理解 GSD 的流程与设计，以便在 **vibe-agent-team** 中借鉴「规格驱动 + 多 Agent 编排 + 原子提交」。
  - 与 `docs/bmad-pm-integration.md`、`docs/message-routing-prompts.md` 等结合，设计 PM/路由与执行闭环。
  - 需要时从该目录运行 `node bin/install.js --claude --local` 在本地项目安装 GSD 做试验。

---

## 六、小结

| 维度 | 要点 |
|------|------|
| **目标** | 缓解 Context Rot，用规格+上下文+子 Agent 让 Claude Code 等稳定交付可执行计划与代码。 |
| **架构** | 命令 → 工作流 → gsd-tools + 子 Agent；安装器负责多运行时与格式转换。 |
| **核心机制** | 上下文集中在 .planning/；wave 并行+顺序执行；每 task 原子提交；XML plan + must_haves 验证。 |
| **代码重心** | install.js（安装与转换）、gsd-tools.cjs + lib/*.cjs（状态与流程）、workflows/*.md（步骤）、agents/*.md（角色与提示）。 |

以上为对 `docs/get-shit-done-main` 的项目代码与原理的整理，便于后续在 vibe-agent-team 中复用或改造 GSD 思路。
