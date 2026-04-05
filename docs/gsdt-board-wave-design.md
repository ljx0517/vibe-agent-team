# GSDT 看板与 Wave 模型设计

> 分析「Wave 内并行、Wave 间串行」在看板上的体现，以及 tasks 看板需要的修改。  
> 作者：Jaxon  
> 日期：2025-03-12

---

## 一、GSDT Wave 模型回顾

| 规则 | 含义 |
|------|------|
| **Wave 内可并行** | 同一 Wave 的多个 Plan 可同时被分配、同时执行 |
| **Wave 间串行** | 只有前一 Wave 全部完成后，下一 Wave 的 Plan 才会被调度器入队/分配 |
| **自动依赖分析** | gsdt-planner 根据任务依赖分配 `wave` 字段（frontmatter），调度器按 wave 顺序取 open 的 plan |

后端已支持：`gsdt_assignments` 表存 `wave`；`gsdt_execute_phase` 只入队 wave=1；调度器按 `ORDER BY wave, plan_id` 取 open 的 plan。

---

## 二、当前看板与 GSDT 的差距

- **看板数据源**：仅 `listTasks(projectId)`（tasks 表），未展示 GSDT 计划。
- **无 Wave 概念**：列按 status 分（Backlog / 待领取 / 执行中 / 测试中 / 已完成 / 已中断），没有「第几波」「可并行/需等待」的视觉。
- **GSDT 计划**：`listGsdtPlans(projectId)` 已存在且返回 `wave`，但前端看板未使用。

因此：**看板需要修改，才能满足「Wave 内并行、Wave 间串行」的可视化与使用体验。**

---

## 三、看板修改目标

1. **统一展示**：看板同时展示「普通任务」（tasks 表）与「GSDT 计划」（listGsdtPlans），同一套 status 列（待领取 / 执行中 / 测试中 / 已完成）。
2. **Wave 可见**：GSDT 卡片展示 Wave 标签（如「Wave 1」「Wave 2」）；同一列内按 Wave 分组（Wave 1 块 → Wave 2 块 → 普通任务），便于理解「哪些可并行、哪些需等前一波」。
3. **事件与刷新**：监听 `gsdt-assignment:{projectId}`，GSDT 计划状态变化时刷新看板中的 GSDT 列表。
4. **可选提示**：对 Wave ≥ 2 的 plan，若前一 Wave 仍有未完成项，可在卡片或列头提示「需等 Wave N-1 完成」。

---

## 四、实现要点

- **数据**：并行请求 `listTasks` 与 `listGsdtPlans`；用统一「看板项」类型区分 `task` | `gsdt`，GSDT 项带 `wave`。
- **列内排序**：先按 `wave` 升序（1, 2, 3…），再按 plan_id / task id；无 wave 的普通任务放在最后（或单独「普通任务」分组）。
- **GSDT 卡片**：仅展示用（objective、wave、assignee、status）；不提供「确认发布/删除」等 tasks 专属操作，生命周期由 GSDT 流程与调度器驱动。
- **Backlog / 已中断**：仅普通任务存在；GSDT 计划无 draft/interrupted，只出现在 待领取 / 执行中 / 测试中 / 已完成。

---

## 五、小结

| 问题 | 结论 |
|------|------|
| tasks 看板是否需要改？ | **需要**。为支持 GSDT Wave 模型，看板应展示 GSDT 计划并按 Wave 分组。 |
| 改什么？ | 数据源增加 `listGsdtPlans`；列内按 Wave 分组展示；GSDT 卡片显示 Wave；监听 `gsdt-assignment` 刷新。 |
| 与现有 tasks 关系？ | 看板「合并展示」：同一列中既有 tasks 也有 GSDT plans，用 Wave 分组和类型标识区分。 |
