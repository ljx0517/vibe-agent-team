# GSDT execute-phase 与多 Teammate 结合方案

> 把 GSDT 的「按 wave 执行多个 plan」交给本项目的多 teammate（Frontend / Backend / 全栈等）执行，而不是 Claude 原生的 `Task(gsdt-executor)`。  
> 作者：Jaxon  
> 日期：2025-03-10

---

## 一、目标

- **GSDT execute-phase**：发现某 phase 的 plans → 按 wave 分组 → 每 wave 内并行 spawn 多个 **gsdt-executor** 子 Agent → 每个执行一个 PLAN.md，提交、写 SUMMARY。
- **本项目的多 teammate**：有按角色区分的 project agents（frontend、backend、teamlead、pm、qa 等），任务通过 **tasks 表 + task_scheduler** 分配，由 **start_task_subagent** 启动子进程执行，子进程收到的「任务内容」是 title + description。

**结合方式**：用**后端做「GSDT Phase 编排」**，把「执行某个 plan」变成一条 **task**，由现有 **task_scheduler** 按 role 分配给空闲 teammate；teammate 收到的 description 里写明「按 GSDT execute-plan 流程执行指定 PLAN 文件」。这样多个 plan 由多个真实 teammate（前端/后端等）并行执行，而不是 Claude 内部的 Task(gsdt-executor)。

---

## 二、架构对比

| 维度 | GSDT 原生 execute-phase | 结合多 teammate 后 |
|------|------------------------|---------------------|
| 编排者 | Claude 会话（跑 execute-phase workflow） | 本应用后端（新：GSDT Phase 执行流） |
| 执行者 | Claude 的 Task(gsdt-executor) 子 Agent | 本项目的 teammate 子进程（按 role 分配） |
| 计划来源 | gsdt-tools phase-plan-index → wave + plans | 同上，后端调 gsdt-tools 或等价逻辑 |
| 分配方式 | 每 plan 一次 Task(...) | 每 plan 一条 DB task，task_scheduler 按 role_type 分配 |
| 并行 | 同一 wave 内多 Task 并行 | 同一 wave 内多条 open task，多 teammate 并行领任务 |
| 验证 | execute-phase workflow 里调 verifier | 全部 plan 完成后，后端触发验证（或单独一条 QA/verifier 任务） |

---

## 三、数据流（结合后）

```
用户操作：「执行 GSDT Phase N」（按钮 / 聊天指令 / 接口）
         │
         ▼
┌─────────────────────────────────────────────────────────────────┐
│ 后端：GSDT Phase 执行流程（新）                                   │
│ 1. 解析 project_id → project_path                                │
│ 2. 调 gsdt-tools phase-plan-index N（或本地等价实现）              │
│    → 得到 waves[]、每 wave 的 plans[]、每 plan 的 id/objective/  │
│      files_modified/wave/has_summary                              │
│ 3. 过滤掉 has_summary 的 plan，按 wave 顺序处理                   │
└─────────────────────────────┬───────────────────────────────────┘
                              │
         ┌────────────────────┴────────────────────┐
         │ 对每个 wave（顺序）                       │
         │ 对 wave 内每个 plan：                     │
         │   - 推断 role_type（见下）                │
         │   - 写入 tasks 表：                      │
│       title: "GSDT Plan {phase}-{plan}: {objective 前 50 字}" │
│       description: GSDT 执行说明（见下）  │
         │       role_type: frontend|backend|...|null │
         │       touches_files: plan.files_modified JSON │
         │       status: open                        │
│       task_type: gsdt_plan（可选，便于过滤）│
         │       parent_task_id / 或 gsd_phase_wave 元数据（可选） │
         │   - 不立即创建下一 wave 的 task，等本 wave 完成再创建   │
         └────────────────────┬────────────────────┘
                              │
         ┌────────────────────▼────────────────────┐
         │ 现有 task_scheduler                      │
         │ - 轮询 open 的 task，按 role_type 匹配   │
         │   空闲 teammate，has_file_conflict 跳过  │
         │ - start_task_subagent + build_task_message(task) │
         │   → 子进程收到 title + description      │
         └────────────────────┬────────────────────┘
                              │
         ┌────────────────────▼────────────────────┐
         │ Teammate 子进程（Frontend/Backend/…）    │
│ - description 中写明：                   │
│   你是 GSDT 执行者；请读取 PLAN 文件 X；  │
         │   按 .claude/get-shit-done/workflows/    │
         │   execute-plan.md 执行；每 task 提交、   │
         │   写 SUMMARY、更新 STATE/ROADMAP         │
│ - 项目目录下需已安装 GSDT（.claude/）    │
         └────────────────────┬────────────────────┘
                              │
         ┌────────────────────▼────────────────────┐
         │ 本 wave 全部 task 完成                   │
         │ - 后端监听 task-changed / 轮询 status   │
         │ - 若还有下一 wave → 为下一 wave 创建     │
         │   open tasks，重复                       │
         │ - 若全部 wave 完成 → 触发验证（见下）    │
         └─────────────────────────────────────────┘
```

---

## 四、关键实现点

### 4.1 后端：GSDT Phase 编排入口

- **触发方式**（任选或并存）：
  - 前端按钮「执行 GSDT Phase N」调用 Tauri command。
  - 项目聊天中发送特定指令（如「/gsdt:execute-phase 1」或「执行 GSDT 阶段 1」），由 message_middleware 或 slash 解析后调后端。
- **入口命令**（示例）：`gsdt_execute_phase(project_id, phase_number)`。
- **逻辑**：
  1. 查 `projects.working_dir` 得到 `project_path`。
  2. 在 `project_path` 下执行 `node get-shit-done/bin/gsd-tools.cjs phase-plan-index N`（若 GSDT 装在项目本地，路径为 `project_path/.claude/get-shit-done/bin/gsd-tools.cjs`）；或若已集成到应用资源，用 Rust 调用并解析 JSON。
  3. 解析输出：`phase`, `plans[]`（含 `id`, `wave`, `objective`, `files_modified`, `has_summary`）, `waves`。
  4. 过滤 `has_summary === true` 的 plan；按 `wave` 分组。
  5. **只创建当前 wave 的 tasks**（见 4.2）；若有多 wave，第一轮只创建 wave 1 的 task；wave 1 全部完成后（见 4.4）再创建 wave 2，依此类推。

### 4.2 为每个 plan 创建一条 task

- **title**：`GSDT Plan {phase}-{plan_id}: {objective 前 50 字}`，便于列表展示。
- **description**：teammate 作为「GSDT 执行者」的完整说明，建议包含：
  - 本任务类型：执行 GSDT 计划，不是普通需求描述。
  - PLAN 文件路径：`.planning/phases/{phase_dir}/{phase}-{plan}-PLAN.md`（或从 phase-plan-index 拿到的相对路径）。
  - 执行要求：先 Read 上述 PLAN 文件及 `.planning/STATE.md`、`.planning/config.json`；按项目内 `get-shit-done/workflows/execute-plan.md`（或 `.claude/get-shit-done/workflows/execute-plan.md`）执行；每个 task 完成后原子提交；最后在该 phase 目录下生成 `{phase}-{plan}-SUMMARY.md` 并更新 STATE/ROADMAP（可写「通过 gsdt-tools 或按 workflow 说明操作」）。
  - 成功标准：与 GSDT 一致（所有 task 完成、有 commit、有 SUMMARY）。
- **role_type**（推断逻辑，可逐步细化）：
  - 从 plan 的 `files_modified` 或 objective 关键词推断：若主要涉及 `src/components`、`*.tsx`、`*.vue`、frontend 等 → `frontend`；若主要涉及 `src/api`、`*.rs`、backend、server 等 → `backend`；若跨前后端或写「全栈」→ 不设或 `null`，由 scheduler 分配给任意空闲开发。
  - 若无法推断则 `role_type = null`，由现有逻辑「任意空闲非 PM/TeamLead 的 agent」领取。
- **touches_files**：plan 的 `files_modified` 数组序列化为 JSON 字符串写入，便于 **has_file_conflict** 避免同一文件被多 task 同时改。
- **status**：`open`。
- **task_type**（若表有该字段）：`gsd_plan`，便于筛选与统计。
- **可选**：`parent_task_id` 或扩展字段记录 `gsd_phase`、`gsd_wave`，便于「本 wave 全部完成」判断（见 4.4）。

### 4.3 Teammate 侧：能「按 GSDT 执行」的 prompt / 技能

- 当前 teammate 的 system_prompt 以「角色职责」为主；收到任务后看到的是 title + description。
- **做法**：在 description 里写清「这是 GSDT 计划执行任务」和 PLAN 路径、执行步骤即可；若希望统一规范，可：
  - 在项目内放一份 **skill**（如 `skills/gsdt-executor-task/`），说明「当 description 中包含 GSDT Plan 与 PLAN 路径时，按 execute-plan 流程执行」；并在 teammate 的 settings 里引用该 skill；或
  - 在 PM/Team Lead 的 role prompt 中加一句：若任务描述中带有「GSDT Plan」「.planning/phases/」「execute-plan」等，则按 GSDT 执行流程处理（读 PLAN、按 task 提交、写 SUMMARY）。
- 项目目录下必须已安装 GSDT（`project_path/.claude/get-shit-done/` 及 `commands/gsdt/`），这样 teammate 进程的 cwd 是 project_path 时，可读 `.claude/get-shit-done/workflows/execute-plan.md` 和 gsdt-tools。

### 4.4 Wave 顺序与「全部完成」检测

- **只开放当前 wave**：创建 task 时只把「当前 wave」的 plan 写成 `status=open`；下一 wave 的 plan 可先不创建，或创建为 `status=draft` / 自定义 `blocked`，等当前 wave 完成后再改为 open 或再插入 open task。
- **当前 wave 完成**：轮询或监听 `task-changed`，统计「本 phase、本 wave 的 gsdt_plan 任务」是否全部变为 `testing` 或 `done`（与现有 task 状态机一致：开发完成 → testing，QA 通过 → done）。实现方式示例：
  - 为每条 GSDT plan task 存 `gsdt_phase`、`gsdt_wave`（例如扩展表或 JSON 元数据）；后端定时或事件触发时查询「phase=N 且 wave=W 且 status 已非 in_progress/open 的任务数」是否等于「该 wave 总 plan 数」。
  - 或：不存 wave，只按「同一 phase 下、同一批创建的 gsd_plan 任务」视为同一 wave，用 `created_at` 或 batch_id 分组判断。
- **下一 wave**：当「当前 wave 全部完成」时，为下一 wave 的 plans 插入 open tasks，重复 scheduler 分配与执行。
- **全部 wave 完成**：触发**验证**（见 4.5）。

### 4.5 阶段验证（Verifier）

- GSDT 原版在 execute-phase 末尾会调 **gsdt-verifier** 检查 must_haves、goal 等。
- **结合后**可选：
  - **方式 A**：后端在「本 phase 全部 wave 完成」后，在 project_path 下执行 `node gsd-tools.cjs ...`（若有验证相关子命令）或调用 GSDT 的验证脚本；根据结果在 UI 展示或写回 `.planning/phases/.../VERIFICATION.md`。
  - **方式 B**：创建一条 **验证任务**（task_type=gsdt_verify），description 写明「对 Phase N 执行 GSDT 验证：检查 must_haves、生成 VERIFICATION.md」；`role_type=qa` 或 `teamlead`，由 QA/Team Lead 子进程执行，其 prompt 中约定「收到 GSDT 验证任务时按 get-shit-done 的 verify-phase 逻辑执行」。

---

## 五、与现有组件的衔接

| 组件 | 用法 |
|------|------|
| **tasks 表** | 新增 gsdt_plan（及可选 gsdt_verify）任务；title/description/role_type/touches_files 见上。 |
| **create_task** | 可由后端 Phase 编排逻辑直接 INSERT 或调用现有 create_task 后 update touches_files、task_type 等。 |
| **task_scheduler** | 无需改；继续轮询 open task、按 role 匹配、has_file_conflict、start_task_subagent + build_task_message。 |
| **start_task_subagent** | 无需改；仍用 task.title + task.description 作为首条用户消息发给子进程。 |
| **build_task_message** | 无需改；description 已含完整 GSDT 执行说明。 |
| **has_file_conflict** | 已用 touches_files；GSDT 的 files_modified 写入 touches_files 即可避免同文件并行改。 |
| **message_middleware / 聊天** | 若用聊天触发「执行 Phase N」，需解析意图并调 `gsdt_execute_phase(project_id, N)`。 |

---

## 六、实施顺序建议

1. **后端**：实现 `gsdt_execute_phase(project_id, phase_number)`：调 gsdt-tools phase-plan-index（或本地解析 .planning 目录）、只创建**第一 wave** 的 open tasks（title/description/role_type/touches_files），并打上 task_type=gsdt_plan 或等价标记。
2. **description 模板**：写好「GSDT 计划执行」的 description 模板（含 PLAN 路径、execute-plan 引用、成功标准），确保 teammate 子进程能按说明执行。
3. **role 推断**：用 plan.files_modified 或 objective 做简单 frontend/backend 推断并写入 role_type；验证 task_scheduler 是否把任务分给对应角色。
4. **Wave 推进**：实现「当前 wave 全部完成 → 创建下一 wave 的 open tasks」；可先轮询，再考虑 event 驱动。
5. **验证**：全部 wave 完成后调用 GSDT 验证或发 gsdt_verify 任务给 QA/Team Lead。

---

## 七、小结

- **能结合**：GSDT execute-phase 的「多 plan、按 wave 并行」可以映射为本项目的「多 task、按 wave 开放、由 task_scheduler 分配给多 teammate」。
- **编排在后端**：不再依赖 Claude 跑 execute-phase workflow 和 Task(gsdt-executor)；后端调 gsdt-tools 拿 plan 列表，写 tasks 表，由现有调度器与子进程完成执行。
- **teammate 当执行者**：每个 teammate 收到的任务描述里写明「按 GSDT 执行指定 PLAN」；项目内已装 GSDT 即可按 execute-plan 流程跑。
- **role 与冲突**：用 plan 的 files_modified 推断 role_type 并写入 touches_files，即可兼顾「按角色分配」和「文件冲突」检测。

按上述方式即可在保留 GSDT 阶段与 plan 语义的前提下，用多 teammate（agent）完成 execute-phase。
