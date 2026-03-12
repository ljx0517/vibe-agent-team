---
name: gsd-next-step-guide
description: When the user does not know what to do next, asks "what's next", "下一步", "GSD 流程", or seems lost in the project, use this skill to determine current GSD state and suggest the single next command following best practice (new-project → discuss-phase → plan-phase → execute-phase). Use when the user needs guidance on which GSD command to run next.
---

# GSD 下一步引导

## 何时使用

当用户出现以下任一情况时，按本 skill 回复：

- 表示**不知道接下来该做什么**、**卡住了**、**不知道 GSD 怎么用**
- 询问「下一步是什么」「该执行什么命令」「GSD 流程怎么走」
- 问「我该 discuss 还是 plan」「先 plan 还是先 execute」
- 自然语言等价表述（如 "what's next", "where do I go from here", "下一步"）

## 最佳实践流程（简要）

每个阶段的标准顺序：

```
/gsd:new-project  →  /gsd:discuss-phase N  →  /gsd:plan-phase N  →  /gsd:execute-phase N  →  [可选] /gsd:verify-work N
```

阶段 N 完成后，对阶段 N+1 重复：discuss → plan → execute → verify。

## 如何判断「下一步」

1. **检查项目状态**（按需读取，优先用已有上下文）：
   - `.planning/` 是否存在？`PROJECT.md`、`ROADMAP.md` 是否存在？
   - 当前阶段号：来自 `ROADMAP.md` 或 `.planning/phases/` 目录名（如 `01-foundation` → phase 1）
   - 当前阶段目录下：是否有 `*-CONTEXT.md`？`*-PLAN.md` 数量 vs `*-SUMMARY.md` 数量？
   - 是否有 `*-UAT.md` 且 status 为 diagnosed（需要修复计划）？

2. **按下列顺序匹配，给出第一条匹配的建议**：

| 状态 | 建议的下一条命令 |
|------|------------------|
| 无 `.planning/` 或 无 `PROJECT.md` | `/gsd:new-project` |
| 有 `PROJECT.md` 但 无 `ROADMAP.md`（里程碑已归档） | `/gsd:new-milestone` |
| 当前阶段：无 PLAN（plans=0）且 无该阶段 CONTEXT | `/gsd:discuss-phase {N}`（先讨论再规划） |
| 当前阶段：无 PLAN 但 已有 CONTEXT | `/gsd:plan-phase {N}` |
| 当前阶段：有 PLAN 且 存在未执行的 PLAN（summaries < plans） | `/gsd:execute-phase {N}` |
| 当前阶段：UAT 有 gaps（diagnosed） | `/gsd:plan-phase {N} --gaps` |
| 当前阶段已全部执行完，且还有下一阶段 | `/gsd:discuss-phase {N+1}` 或 `/gsd:plan-phase {N+1}`（若下一阶段已有 CONTEXT） |
| 当前里程碑所有阶段都完成 | `/gsd:complete-milestone` |

3. **若用户想要完整进度与选项**：可建议先执行 `/gsd:progress` 查看状态与多条可选下一步。

## 回复要点

1. **结论先行**：用一两句话说明「你当前处于……，下一步建议执行」。
2. **给出唯一主命令**：在代码块中写出完整命令，例如：
   ```
   /gsd:discuss-phase 1
   ```
3. **语气**：简洁、确定、引导性；不必展开 GSD 方法论，重点让用户知道「就执行这一条即可」。
4. **可选**：如需清空上下文再执行，可附带一句「如需清空对话再执行，可先输入 `/clear`」。

## 示例回复（可改写为更自然话术）

> 你这边已经跑过 new-project，路线图里的阶段 1 还没有讨论过具体要做成什么样，下一步建议先和 GSD 把阶段 1 的设想聊清楚，再规划执行。
>
> 请在 Composer 或 Chat 中执行：
> **`/gsd:discuss-phase 1`**

---

> 阶段 2 的 CONTEXT 已经有了，可以直接出执行计划。下一步建议执行：
> **`/gsd:plan-phase 2`**

---

> 阶段 1 的计划已经写好，但还没执行。下一步建议执行：
> **`/gsd:execute-phase 1`**

---

> 当前项目还没有用 GSD 做过立项，建议先初始化项目和路线图。请在 Composer 或 Chat 中执行：
> **`/gsd:new-project`**

## 是否需要列举所有 GSD 命令

**不需要。** 本 skill 只负责「根据状态给出下一步那一条命令」，不负责提供完整命令列表。

- 本条流程会用到的命令已在 **「最佳实践流程」** 和 **「如何判断下一步」的决策表** 中体现（new-project、discuss-phase、plan-phase、execute-phase、verify-work、new-milestone、complete-milestone、progress 等）。
- 若用户问「GSD 有哪些命令」或「命令大全」，回复中可建议其执行 **`/gsd:help`** 查看完整命令参考；本 skill 的回复仍以**给出当前建议的那一条下一步命令**为主，不必在回复里罗列全部命令。

## 与本项目其他 GSD 引导的关系

- **gsd-new-project-guide**：仅在「用户想新建项目 / 初始化 GSD」时使用，引导到 `/gsd:new-project`。
- **本 skill**：在「用户不知道下一步做什么」时使用，根据当前状态引导到**任意**合适的下一步（new-project / discuss / plan / execute / verify / new-milestone / complete-milestone 等）。

## 与本项目消息路由的关系

- 当项目**已启用 GSD** 且**尚未初始化**（缺少 `.planning/PROJECT.md` 或 `ROADMAP.md`）时，无 @ 的消息会优先路由到 PM；系统也可能在消息前注入简短提示「请参考 skill gsd-new-project-guide 回复」。
- 你只需按本 skill 的要点回复，无需重复系统提示内容。