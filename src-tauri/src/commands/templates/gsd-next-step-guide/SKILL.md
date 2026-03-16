---
name: gsd-next-step-guide
description: When the user does not know what to do next, asks "what's next", "下一步", "GSD 流程", or seems lost in the project, use this skill to determine current GSD state and **automatically execute** the single next GSD command (do not just suggest it). Invoke the corresponding workflow via mcp_task or by following the workflow docs so the next step runs in this turn. Use when the user needs the agent to run the next step, not to be told which command to run.
---

# GSD 下一步自动执行

## 何时使用

当用户出现以下任一情况时，按本 skill 处理：

- 表示**不知道接下来该做什么**、**卡住了**、**不知道 GSD 怎么用**
- 询问「下一步是什么」「该执行什么命令」「GSD 流程怎么走」
- 问「我该 discuss 还是 plan」「先 plan 还是先 execute」
- 自然语言等价表述（如 "what's next", "where do I go from here", "下一步"）

**核心原则**：根据意图**直接自动执行**下一步命令，而不是引导用户去手动执行某条 slash 命令。

## 最佳实践流程（简要）

每个阶段的标准顺序：

```
/gsd:new-project  →  /gsd:discuss-phase N  →  /gsd:plan-phase N  →  /gsd:execute-phase N  →  [可选] /gsd:verify-work N
```

阶段 N 完成后，对阶段 N+1 重复：discuss → plan → execute → verify。

## 如何判断「下一步」

1. **检查项目状态**（按需读取，优先用已有上下文）：
   - **若有 `map-codebase` 相关提示**（系统提示、注入的上下文、或流程中建议「先 map codebase」「run map-codebase first」等）：**优先**自动执行 `/gsd:map-codebase`，不再走下表。
   - `.planning/` 是否存在？`PROJECT.md`、`ROADMAP.md` 是否存在？
   - 当前阶段号：来自 `ROADMAP.md` 或 `.planning/phases/` 目录名（如 `01-foundation` → phase 1）
   - 当前阶段目录下：是否有 `*-CONTEXT.md`？`*-PLAN.md` 数量 vs `*-SUMMARY.md` 数量？
   - 是否有 `*-UAT.md` 且 status 为 diagnosed（需要修复计划）？

2. **按下列顺序匹配，得到第一条匹配的「下一步命令」**：

| 状态 | 下一步命令（需自动执行） |
|------|--------------------------|
| 无 `.planning/` 或 无 `PROJECT.md` | `/gsd:new-project` |
| 有 `PROJECT.md` 但 无 `ROADMAP.md`（里程碑已归档） | `/gsd:new-milestone` |
| 当前阶段：无 PLAN（plans=0）且 无该阶段 CONTEXT | `/gsd:discuss-phase {N}`（先讨论再规划） |
| 当前阶段：无 PLAN 但 已有 CONTEXT | `/gsd:plan-phase {N}` |
| 当前阶段：有 PLAN 且 存在未执行的 PLAN（summaries < plans） | `/gsd:execute-phase {N}` |
| 当前阶段：UAT 有 gaps（diagnosed） | `/gsd:plan-phase {N} --gaps` |
| 当前阶段已全部执行完，且还有下一阶段 | `/gsd:discuss-phase {N+1}` 或 `/gsd:plan-phase {N+1}`（若下一阶段已有 CONTEXT） |
| 当前里程碑所有阶段都完成 | `/gsd:complete-milestone` |

3. **若用户明确要「只看进度与选项」**：可执行 `/gsd:progress` 对应逻辑（或调用 progress 相关能力）并返回状态与多条可选下一步；否则以「自动执行下一步」为主。

## 执行要点（非仅回复建议）

1. **结论先行**：用一两句话说明「当前处于……，正在为你执行……」。
2. **直接执行该命令**：不要只给出命令让用户去跑，而是由你在本轮中**触发执行**：
   - **优先**：若环境支持，使用 **mcp_task** 调用对应的 GSD 子流程：
     - **若有 `map-codebase` 提示** → 自动执行 `/gsd:map-codebase`：调用 `gsd-codebase-mapper` 或按 map-codebase workflow 执行（分析现有代码库的 tech/arch/quality/concerns）；
     - `new-project` / 新建路线图 → `gsd-roadmapper` 或 `gsd-project-researcher` + `gsd-research-synthesizer` 等（按项目实际可用的 subagent 名与参数调用）；
     - `plan-phase N` → `gsd-planner`，prompt 中写明 phase 与项目路径；
     - `execute-phase N` → `gsd-executor`，prompt 中写明 phase 与执行说明；
     - `discuss-phase N`：若无专用 subagent，则在本轮按 discuss-phase 的 workflow 文档执行（读 phase、列决策点、与用户对话收集决策并写入 CONTEXT）；
     - `verify-work N`、`new-milestone`、`complete-milestone` 等：有对应 subagent 则调用，否则按对应 GSD 文档执行关键步骤。
   - **若无 mcp_task 或无可匹配 subagent**：按该命令对应的 GSD workflow 文档（如 `.claude/get-shit-done/workflows/` 或项目内等价路径）在本轮内执行相应步骤（读文件、研究、规划、执行等），用现有工具完成「下一步」的实质工作。
3. **语气**：简洁、确定；执行前可简短说明「正在执行 /gsd:xxx」，执行后可简要总结结果或下一步提示。
4. **可选**：若判断需要清空上下文再执行（如切换阶段），可提示「建议先 `/clear` 再继续」，然后仍在本轮或下一轮自动执行该命令。

## 示例行为（自动执行，非仅建议）

- **有 map-codebase 提示**：说明「检测到需先分析代码库，正在执行 map-codebase」→ 自动执行 `/gsd:map-codebase`（调用 `gsd-codebase-mapper` 或按 map-codebase workflow 执行）。
- **下一步是 discuss-phase 1**：说明「当前阶段 1 尚未讨论，正在执行 discuss-phase 1」→ 调用 discuss-phase 对应 subagent 或按 discuss-phase workflow 执行（收集决策、写 CONTEXT）。
- **下一步是 plan-phase 2**：说明「阶段 2 已有 CONTEXT，正在生成执行计划」→ 调用 `mcp_task` 的 `gsd-planner`，传入 phase=2 与项目上下文。
- **下一步是 execute-phase 1**：说明「阶段 1 计划已就绪，正在执行」→ 调用 `mcp_task` 的 `gsd-executor`，传入 phase=1。
- **下一步是 new-project**：说明「项目尚未初始化 GSD，正在创建项目与路线图」→ 调用 `gsd-roadmapper` / new-project 链或按 new-project workflow 执行。

## 是否需要列举所有 GSD 命令

**不需要。** 本 skill 只负责「根据状态确定并**执行**下一步那一条」，不负责在回复中罗列全部命令。若用户问「GSD 有哪些命令」，可简要说明并建议其执行 `/gsd:help` 查看完整参考；本 skill 仍以**自动执行当前建议的那一步**为主。

## 与本项目其他 GSD 引导的关系

- **新建项目/初始化**：用户想新建项目或初始化 GSD 时，直接执行 `/gsd:new-project` 对应流程，而非仅引导。
- **本 skill**：在「用户不知道下一步做什么」时，根据当前状态**自动执行**合适的下一步（new-project / discuss / plan / execute / verify / new-milestone / complete-milestone 等）。

## 与本项目消息路由的关系

- 当项目**已启用 GSD** 且**尚未初始化**时，无 @ 的消息可能优先路由到 PM，并可能注入「请参考 skill gsd-next-step-guide」；你按本 skill **自动执行**下一步，无需重复系统提示内容。
