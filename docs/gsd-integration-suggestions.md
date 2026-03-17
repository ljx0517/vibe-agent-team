# GSD 集成到 vibe-agent-team 的建议

> 在现有 BMAD + 消息路由 + 项目创建流程基础上，如何把 Get Shit Done (GSD) 集成进本应用。  
> 作者：Jaxon  
> 日期：2025-03-10  
> 更新：2026-03-17（同步 GSD v1.25.1 新特性，路径引用更新为 `docs/get-shit-done-team`）

---

## 〇、GSD 当前版本与新增能力（v1.25.1）

自本文档初稿以来，GSD 已从 v1.22.x 演进到 **v1.25.1**，主要新增：

| 版本 | 新增命令/能力 | 说明 |
|------|-------------|------|
| v1.23 | `/gsd:ui-phase`, `/gsd:ui-review`, `/gsd:stats` | UI 设计契约生成 + 6 维视觉审计 + 项目统计；新增 Copilot 运行时支持 |
| v1.24 | `/gsd:quick --research`, `inherit` 模型配置 | Quick 模式支持调研；模型配置可继承父级 |
| v1.25 | `/gsd:autonomous`, `/gsd:do`, `/gsd:note`, `/gsd:profile-user` | 全自动执行剩余阶段；自然语言路由到 GSD 命令；快速记录笔记；开发者行为画像（8 维度） |
| v1.25 | 新增 Agent | `gsd-ui-researcher`, `gsd-ui-checker`, `gsd-ui-auditor`, `gsd-user-profiler` |
| v1.25 | Antigravity 运行时 | 新增支持 Antigravity AI agent runtime |
| v1.25 | Node repair | 任务失败时的 RETRY/DECOMPOSE/PRUNE 自动恢复机制 |
| v1.25 | canonical_refs | CONTEXT.md 中强制引用规范，避免上下文漂移 |
| v1.25 | UI Design Contract Gate | plan-phase 中自动检测前端阶段并提示生成 UI-SPEC |

**参考源**：`docs/get-shit-done-team/`（v1.25.1 完整克隆）

---

## 一、现状与 GSD 的契合点

| 现状 | GSD 能提供 |
|------|-------------|
| 项目有 `working_dir`，创建时可选装 BMAD（`npx bmad-method install`） | 同样可在创建时可选安装 GSD 到 `working_dir/.claude/`，Claude 以该目录为 cwd 时自动识别 `/gsd:*` 命令 |
| Claude 以 `project_path` 为 cwd 启动，会读 `./.claude/` 和 `~/.claude/` | GSD 安装到 `项目/.claude/` 即「仅本项目可用」；装到 `~/.claude/` 则全局可用 |
| 有「BMAD 引导」按钮，无 @ 时可按 BMAD 状态路由到 PM | 可增加「GSD 引导」入口，并由 PM/Team Lead 在 prompt 中知道「有 GSD 时建议用 /gsd:*」 |
| PM 知道 BMAD 阶段与命令对应 | PM/Team Lead 可增加「当存在 .planning/ 或 GSD 命令时」的 GSD 阶段与命令说明 |

因此：**集成方式可以对齐现有 BMAD 的「可选安装 + 引导 + 角色 prompt」模式**，再按需决定是否做「未初始化时路由到谁」。

---

## 二、三种集成深度（建议选「推荐方案」）

### 方案 1：仅文档与手动安装（最小）

**做法：**

- 在「项目设置」或帮助里增加说明：若希望在本项目使用 GSD，请在项目根目录执行：
  - `npx get-shit-done-cc@latest --claude --local`
- 或把 `docs/get-shit-done-team` 拷到某处，在项目根执行：`node /path/to/get-shit-done-team/bin/install.js --claude --local`
- 不改 DB、不改创建流程、不改 UI。

**优点**：零开发量，立刻可用。  
**缺点**：用户需自己知道 GSD、自己执行命令；应用内无「GSD 引导」或路由优化。

---

### 方案 2：可选安装 + 引导 + 角色 prompt（推荐）

与 BMAD 对称：创建项目时可勾选「启用 GSD 流程」；安装到项目本地；聊天里提供入口；PM/Team Lead 知道有 GSD 时该建议什么。

**2.1 数据与创建流程**

- 在 `projects` 表增加 `gsd_enabled INTEGER NOT NULL DEFAULT 0`（与 `bmad_enabled` 并列）。
- `CreateProjectInput` 增加 `gsd_enabled: Option<bool>`，默认 `false`。
- 在**创建项目后台任务**中，BMAD 安装步骤之后（或并行）增加：
  - 若 `gsd_enabled == true`，在 `workspace_path` 下执行 GSD 安装：
    - **方式 A**：`npx get-shit-done-cc@latest --claude --local`（需在 `workspace_path` 下执行，即 `current_dir(workspace_path)`），无需打包 GSD 源码。
    - **方式 B**：若希望不依赖 npm、可离线，把 `docs/get-shit-done-team` 打包进应用资源，在安装阶段用 `node <资源路径>/bin/install.js --claude --local`，且 `current_dir(workspace_path)`。
- 安装失败不阻塞项目创建（与 BMAD 一致），仅打日志或在前端 progress 里提示「GSD 安装失败，可稍后在项目根手动执行 npx get-shit-done-cc --claude --local」。

**2.2 安装命令实现要点（Rust）**

- 使用 `std::process::Command`，`current_dir(workspace_path)`。
- 若用 npx：  
  `Command::new("npx").args(["get-shit-done-cc@latest", "--claude", "--local"]).current_dir(workspace_path)`。
- 若用 bundled：  
  `Command::new("node").args([bundled_install_js_path, "--claude", "--local"]).current_dir(workspace_path)`。
- 环境变量：建议传入 `HOME`（或保持默认），以便 install.js 在需要时写 `~/.claude`；若只做 `--local`，则只写 `./.claude/`，不依赖 HOME。

**2.3 UI：GSD 引导入口**

- 在项目聊天输入区工具栏增加「GSD 引导」按钮（与「BMAD 引导」并列）。
- 点击后发送一条预设消息，例如：
  - 「请按 GSD 流程告诉我下一步该执行什么命令」，或
  - 「当前 GSD 进度如何？下一步建议执行哪个 /gsd: 命令？」
- 该消息**不强制 @ 某人**，走现有路由：无 @ 时可根据需要路由到 Team Lead（或 PM，见下）。

**2.4 路由与角色 prompt（可选但建议）**

- **是否做「GSD 未初始化时优先路由到 PM」**：  
  - 若做：类似 BMAD 的「无 PRD 时优先 PM」，可增加「无 .planning/PROJECT.md 且 gsd_enabled 时优先 PM」，由 PM 引导先跑 `/gsd:new-project`。  
  - 若不做：无 @ 时仍只路由到 Team Lead，由 Team Lead 在 prompt 中说明「若项目启用了 GSD，可建议用户先 /gsd:new-project 或 /gsd:progress」。
- **PM / Team Lead 的 role prompt**：增加一小节「当项目已启用 GSD 时」：
  - 检测方式：项目根存在 `.planning/PROJECT.md` 或 `.claude/commands/gsd/`（或仅根据 `gsd_enabled` 从后端传入）。
  - 说明：GSD 阶段与常用命令（new-project → discuss-phase → plan-phase → execute-phase → verify-work → complete-milestone）；建议在用户问「接下来做什么」时给出当前阶段和对应 `/gsd:*` 命令。
  - 可与 BMAD 小节并列：「当项目已安装 BMad Method 时」与「当项目已启用 GSD 时」。

这样：**创建时勾选即装 GSD；用户点「GSD 引导」就能被引导到下一步命令；PM/Team Lead 知道有 GSD 时该建议什么。**

---

### 方案 3：与 BMAD 并列的「双轨流程」与路由（完整）

在方案 2 基础上，把 GSD 提到与 BMAD 同等级：有独立「未完成」状态、影响默认路由、有明确阶段提示。

**3.1 状态与路由**

- 定义「GSD 未完成」：`gsd_enabled == true` 且（项目根不存在 `.planning/PROJECT.md` 或不存在 `.planning/ROADMAP.md`）。
- 无 @ 时：
  - 若 BMAD 未完成（现有逻辑）：优先路由到 PM。
  - **否则**若 GSD 未完成：也优先路由到 PM（或统一改为「未完成则 PM，完成则 Team Lead」）。
- 发往 PM 时的系统提示中，可增加一句：若为 GSD 未完成，则「当前项目已启用 GSD 但尚未初始化，请引导用户先执行 /gsd:new-project」。

**3.2 UI 与入口**

- 保留「GSD 引导」按钮。
- 在「创建项目」表单中与「启用 BMAD 流程」并列增加「启用 GSD 流程」勾选项；两者可同时勾选（BMAD 偏产品/PRD/故事，GSD 偏执行/phase/plan，可互补）。
- 可选：在项目概览或设置页显示「GSD 已安装 / 未初始化 / 已初始化」（根据 `.planning/` 是否存在及 PROJECT.md/ROADMAP.md 判断）。

**3.3 与 BMAD 的分工（产品文案）**

- BMAD：需求与规划（PRD、架构、Epic/Story、Sprint）。
- GSD：在已有需求/故事的前提下，拆 phase、做 plan、执行与验证（new-project → plan-phase → execute-phase → verify-work）。
- 可引导用户：「先 BMAD 出 PRD/Story，再用 GSD 按 phase 执行」或「仅用 GSD 从 new-project 开始做规格驱动开发」。

---

## 三、技术细节补充

### 3.1 GSD 安装到「项目本地」后的行为

- 安装目标为 `workspace_path/.claude/`（即 `--claude --local` 的语义）。
- 会生成：`commands/gsd/`、`get-shit-done/`、`agents/gsd-*.md`、以及可能用到的 hooks/settings。
- 本应用启动 Claude 时已使用 `project_path`（即 workspace_path）为 `current_dir`，因此无需改启动参数，Claude 会自动加载该 `.claude/` 下的命令与 agents。

### 3.2 与现有 create-project-team skill 的配合

- 当前流程：创建 DB → 写 `.claude/skills/create-project-team/SKILL.md` → 调 Claude 执行 create-project-team → 若 bmad_enabled 再 npx 装 BMAD。
- 建议：GSD 安装放在「create-project-team 执行完成后」、与 BMAD 同层级的步骤中执行（即不塞进 skill 内部，仍在 Rust 后台任务里用 `Command` 调 npx/node）。这样 skill 只负责生成团队与配置，GSD/BMAD 均由应用层按开关安装。

### 3.3 检测「项目是否已装 GSD」

- 用于 UI 展示或路由、prompt 注入：
  - 目录存在：`workspace_path/.claude/commands/gsd/` 或 `workspace_path/.claude/get-shit-done/bin/gsd-tools.cjs`；
  - 或仅依赖 DB 的 `gsd_enabled`（表示「用户曾勾选启用」，实际是否安装成功可再根据上述路径存在与否判断）。

### 3.4 依赖与打包

- 若用 **npx get-shit-done-cc**：需保证运行环境有 Node/npx；与 BMAD 一致。
- 若用 **bundled install.js**：需把 `docs/get-shit-done-team` 中至少 `bin/install.js`、`commands/`、`get-shit-done/`、`agents/` 等随应用分发（例如 Tauri 的 `resources` 或打包进二进制），并处理好路径（多平台、无 Node 时需回退到 npx 或提示用户安装 Node）。

---

## 四、建议实施顺序

1. **先做方案 2**  
   - 加 `gsd_enabled`、创建时可选安装（npx 或 bundled）、「GSD 引导」按钮、PM/Team Lead 的「当项目已启用 GSD 时」prompt。  
   - 不做「GSD 未完成则强制路由到 PM」也可，仅靠引导按钮 + 角色 prompt 就能用起来。

2. **若需要「未初始化就引导」**  
   - 再加 `is_gsd_incomplete(project_path)` 与路由逻辑（类似 `is_bmad_incomplete`），以及发往 PM 时的提示文案。

3. **若希望与 BMAD 并列宣传**  
   - 再补方案 3 的文案与可选的项目状态展示（GSD 已安装/未初始化/已初始化）。

4. **文档**  
   - 在 `docs/bmad-pm-integration.md` 旁增加 `docs/gsd-integration.md`（或把本建议整理成用户向的「如何启用 GSD」），并链到 `docs/get-shit-done-team/README.md`。

---

## 五、小结

| 方案 | 开发量 | 用户体验 | 建议 |
|------|--------|----------|------|
| 1 仅文档 | 无 | 需自己装、自己学 | 适合「先试水」 |
| 2 可选安装+引导+prompt | 中（与 BMAD 对称） | 勾选即装、一键引导、角色会建议命令 | **推荐** |
| 3 双轨+路由 | 中高 | 与 BMAD 并列、路由也考虑 GSD 状态 | 需要「GSD 与 BMAD 并重」时再做 |

推荐从**方案 2** 做起：在创建项目时增加「启用 GSD 流程」、在项目目录执行 GSD 本地安装、增加「GSD 引导」入口，并在 PM/Team Lead 的 prompt 中说明「当项目已启用 GSD 时」的阶段与命令，即可把 GSD 自然融入现有 vibe-agent-team 与 BMAD 的流程中。
