# 创建项目后：预置 PM 角色 + BMAD 开发设置（可选）

本文说明在**已创建项目团队**（含预置 PM 与 Team Lead）且使用 **Claude** 的前提下，如何**可选**启用 BMAD、并让 **PM 角色** 按 BMAD 阶段直接使用对应命令完成开发设置（无需引导性询问）。

---

## 1. 前提

- 已用本应用的「创建项目团队」在目标工作目录下生成团队配置（含 PM、Team Lead）。
- 使用 Claude（Claude Code / Cursor 等 AI IDE）在该项目目录下工作。
- 若希望按 **BMad Method** 的流程（分析 → 规划 PRD/UX → 方案 架构/Epic/Story → 实现 Sprint/Story/Dev/Code Review）进行，需在**创建项目时勾选「启用 BMAD 流程」**；**默认不启用**。

---

## 2. BMAD 安装（可选，创建项目时勾选启用）

**仅当创建项目时勾选「启用 BMAD 流程」**时，系统才会在项目工作目录执行 BMAD 安装（非交互）：

- 命令等价于：`npx bmad-method@6.0.4 install --directory . --modules bmm,bmb,cis,gds,tea --tools claude-code,cursor --communication-language Chinese --yes`（安装全部官方模块：BMM 敏捷主模块、Builder、创意套件、游戏开发、测试架构）
- 未勾选则不会安装 BMAD，无 @ 时默认路由到 Team Lead；若 Node/npx 不可用或安装失败，项目创建仍会成功，可稍后在项目根目录手动执行上述命令。

安装完成后，项目下会出现：

- `_bmad/` — BMAD 的 agents、workflows、配置；
- `_bmad-output/`（或你指定的输出目录）— 后续产生的 PRD、架构、Epic/Story、Sprint 等产物。

---

## 3. PM 与 BMAD 阶段命令对应

**PM 角色** 的 system prompt 中已包含「当项目已安装 BMAD 时」的阶段与命令对应表。项目存在 `_bmad/` 时，按阶段直接使用以下命令即可，无需先做引导性询问：

| 阶段 | 目的 | 命令 |
|------|------|------|
| 1 分析 | 头脑风暴、研究、产品简报（可选） | `/bmad-brainstorming`、`/bmad-create-product-brief` 等 |
| 2 规划 | 产品需求文档、UX 设计 | `/bmad-create-prd`；有 UI 再 `/bmad-create-ux-design` |
| 3 方案 | 架构、Epic/Story、实现就绪检查 | `/bmad-create-architecture` → `/bmad-create-epics-and-stories` → `/bmad-check-implementation-readiness` |
| 4 实现 | Sprint 与故事开发循环 | `/bmad-sprint-planning`，然后 `/bmad-create-story` → `/bmad-dev-story` → `/bmad-code-review`（每步建议新开对话） |

详见 **PM 的 role prompt**（`role-prompts/pm.md`）中「当项目已安装 BMad Method 时」一节。

---

## 4. 新建项目后 BMAD 优先（仅当项目启用 BMAD 时）

当项目**创建时勾选了「启用 BMAD 流程」**且**已安装 BMAD 但尚未产出 PRD**（即 `_bmad/` 存在且 `_bmad-output/planning-artifacts/PRD.md` 不存在）时：

- **无 @ 的消息**会优先路由到 **PM**（而非 Team Lead），由 PM 引导先做 PRD。
- 发往 PM 的消息会带上系统提示「当前项目尚未产出 PRD，请引导用户先设计/产出 PRD，勿提及 BMAD 或具体命令」；PM 会**自然说明**「目前还没有 PRD，需要先把产品需求文档设计出来」，不提及 BMAD 或 `/bmad-xxx` 命令。
- 对产品用法或项目/成员元信息 → 正常回答，末尾可顺带提建议先定需求文档；对用户明确拒绝先做 PRD → 认可即可。

产出 PRD 后，无 @ 时恢复为路由到 Team Lead。

## 5. 在项目聊天窗口启动 BMAD 引导

在应用内打开**项目聊天**后，有两种方式让 PM 按 BMAD 阶段给出下一步命令：

1. **点击「BMAD 引导」按钮**  
   聊天输入栏上方工具栏中有 **「BMAD 引导」** 按钮（绿色）。点击后会自动发送一条预设消息「请按 BMAD 阶段告诉我下一步该执行什么命令」，系统会将该消息路由到 PM，PM 会回复当前阶段及建议执行的 BMAD 命令（如 `/bmad-create-prd`、`/bmad-create-architecture` 等）。

2. **手动输入**  
   在输入框中直接输入相同或类似内容发送即可，例如：「请按 BMAD 阶段告诉我下一步该执行什么命令」或「按 BMAD 流程下一步做什么」。若未 @ 任何人，消息会按意图路由（产品/需求类会路由到 PM）。

---

## 6. 推荐动线（创建项目后第一次设置）

1. **创建项目团队**（本应用）  
   在目标工作目录创建团队，得到预置 PM + Team Lead；若勾选「启用 BMAD 流程」，**BMAD 会在创建过程中自动安装**；默认不勾选则不安装。

2. **按阶段直接运行命令**  
   从阶段 2 规划开始：`/bmad-create-prd` → 有 UI 则 `/bmad-create-ux-design`；阶段 3：`/bmad-create-architecture` → `/bmad-create-epics-and-stories` → `/bmad-check-implementation-readiness`；阶段 4：`/bmad-sprint-planning`，再按故事循环。每个工作流建议新开对话。

3. **实现阶段**  
   Sprint 规划后，按「Create Story → Dev Story → Code Review」循环；PM 做需求澄清与任务分发，技术实现与 Code Review 由开发角色/BMAD Dev 工作流完成。

---

## 7. 参考

- **BMAD 快速入门**：`reference/BMAD-METHOD-main/docs/tutorials/getting-started.md`（或 [官方文档](https://docs.bmad-method.org/tutorials/getting-started/)）。
- **BMAD 与 PM 的对照与可借鉴点**：`docs/reference-bmad-method-analysis.md`。
- **PM 角色中 BMAD 阶段与命令**：见 `src-tauri/src/commands/templates/role-prompts/pm.md` 中「当项目已安装 BMad Method 时」一节。
