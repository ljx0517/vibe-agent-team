# tasks 表与 GSDT plan 互通性分析：能否只用 GSDT 文件、废弃 tasks 表？

> 分析「tasks 表」与「GSDT 的 plan/phase 文件」的对应关系，以及「不再使用 tasks 表、所有任务从 GSDT 生成的文件读取」是否合适。  
> 作者：Jaxon  
> 日期：2025-03-10

---

## 一、两套模型对比

### 1.1 当前 tasks 表（本应用）

| 字段 / 概念 | 用途 |
|-------------|------|
| id, project_id | 任务唯一标识、归属项目 |
| title, description | 展示与发给执行者的内容 |
| status | draft → open → in_progress → testing → completed / interrupted；驱动看板、调度、退出后状态更新 |
| task_type, role_type | 类型与「谁来做」匹配（task_scheduler 按 role 找空闲 agent） |
| assignee_* , session_id | 当前谁在执行、对应进程；子进程退出时用 session_id 更新该任务状态 |
| touches_files | 文件冲突检测（同一文件不同 task 不能同时 in_progress） |
| crash_count, qa_fail_count, qa_notes | 崩溃重试、QA 反馈与再分配 |
| parent_task_id, source_message_id | 来源与层级（如从 Team Lead 消息解析出的子任务） |
| sort_order, created_at, updated_at | 列表顺序与审计 |

**使用方**：task_scheduler（选 open → 分配 → 起 subagent → 发 title+description）、teammate 退出逻辑（更新 status/testing/completed）、message_middleware（解析【技术拆分】创建任务、更新 touches_files）、list_tasks/看板 UI、interrupt_task。

### 1.2 GSDT 的「任务」模型（文件）

| 概念 | 所在位置 | 含义 |
|------|----------|------|
| 阶段 / Phase | ROADMAP.md + .planning/phases/XX-name/ | 大阶段，内含多个 plan |
| 计划 / Plan | phases/XX-name/XX-YY-PLAN.md | 一个可执行单元；frontmatter 含 wave、depends_on、files_modified、requirements、must_haves；body 含 \<tasks\>（多个 \<task type="auto"\> 等） |
| Plan 状态 | 同目录下是否存在 XX-YY-SUMMARY.md | 有 SUMMARY = 已执行完；无 = 待执行或执行中 |
| 执行人 / 分配 | （无） | GSDT 本身不存「谁在做」「session_id」 |
| 项目状态与决策 | STATE.md | decisions、blockers、session 记忆；仍无「当前分配」 |

**结论**：GSDT 的「要做的事」= Phase + Plan（文件）；「是否完成」= 是否有对应 SUMMARY；**没有**「谁在做、进程 id、QA 轮次、崩溃次数」等运行时状态。

---

## 二、能否互通？

### 2.1 语义对应关系

| tasks 表 | GSDT 文件 | 说明 |
|-----------|----------|------|
| 一条 task（open，待开发） | 一个「无 SUMMARY 的 PLAN」 | 可 1:1：一个 plan = 一条「待办」 |
| title | plan 的 objective / 文件名 01-02 | 可来自 PLAN 的 \<objective\> 或 phase-plan-index 的 objective |
| description | PLAN 全文路径 + 执行说明 | 可生成：「执行 .planning/phases/.../01-02-PLAN.md，按 execute-plan 流程」 |
| role_type | 无，需推断 | 从 plan 的 files_modified 或 objective 推断 frontend/backend |
| touches_files | plan frontmatter 的 files_modified | 一一对应 |
| status = open | 无 SUMMARY 的 plan | 等价 |
| status = in_progress | 无 SUMMARY，但需额外记录「正在被谁执行」 | GSDT 无此字段，需别处存 |
| status = completed | 存在 SUMMARY | 等价（SUMMARY 存在即完成） |
| assignee_*, session_id | 无 | **GSDT 没有**，必须单独存 |
| crash_count, qa_* | 无 | **GSDT 没有**，若保留 QA/重试逻辑需单独存 |
| 来源（如【技术拆分】） | 无 | GSDT 任务来自 plan-phase，不是聊天解析；若保留「从消息拆任务」仍要来源追溯 |

所以：**「要做啥」和「涉及文件」可以完全从 GSDT 读；「谁在做、执行中状态、QA、崩溃」GSDT 不覆盖，要么保留少量表，要么用文件扩展。**

### 2.2 「互通」的两种理解

- **A. 双向同步**  
  - 以 GSDT 为主：plan 存在且无 SUMMARY → 在应用里展示为「待办」；SUMMARY 出现 → 标记完成。  
  - 以 tasks 表为辅：仅存「当前分配、session_id、status 细粒度、QA/崩溃」等 GSDT 没有的运行时状态；可选地 task 与 plan_id 一一绑定（如 task 表加 gsdt_plan_id = "01-02"）。  
  - 这样：**任务列表与内容从 GSDT 读，执行状态与分配在表里**，两套互通、各管一块。

- **B. 单源：完全废弃 tasks 表，全部从 GSDT 读**  
  - 「待办」= 扫描 .planning/phases 下无 SUMMARY 的 PLAN；  
  - 「谁在做」和「执行中」必须落在别处：例如在 STATE.md 里加一段、或单独一个 .planning/assignments.json（plan_id → assignee_project_agent_id, session_id, status），或**极简表**（只存 plan_id, assignee, session_id, status）。  
  - 若还要 QA 流程、崩溃重试，同样要在这份「扩展」里记录，因为 GSDT 文件没有。

---

## 三、「不要 tasks 表，所有任务从 GSDT 生成的文件里读取」合适吗？

### 3.1 结论概览

- **「任务内容」和「待办列表」从 GSDT 读**：合适，且能统一到「单一事实来源」。
- **完全不要任何「表」或「运行时状态存储」**：不合适，因为 GSDT 不包含分配、进程、QA、崩溃等信息，这些必须有地方存。
- **折中**：**任务定义与完成状态以 GSDT 为准（文件读）；运行时状态用「最小存储」**（见下）。

### 3.2 仅用 GSDT 文件能覆盖的

| 需求 | 能否只靠 GSDT 文件 | 说明 |
|------|-------------------|------|
| 有哪些待办 | ✅ 能 | 扫 phases/*/*-PLAN.md，无对应 SUMMARY 的即为待办 |
| 每个待办的内容、涉及文件 | ✅ 能 | PLAN 的 frontmatter + body；phase-plan-index 已暴露 objective、files_modified、wave |
| 阶段 / 路线图 | ✅ 能 | ROADMAP.md + 目录结构 |
| 完成状态 | ✅ 能 | 有 SUMMARY = 完成 |
| 谁在做、哪个进程 | ❌ 不能 | GSDT 无此概念，必须另存 |
| 执行中 / 排队中 / 测试中 | ❌ 不能 | GSDT 只有「无 SUMMARY / 有 SUMMARY」；若要做「testing」需扩展 |
| 文件冲突（谁正在改哪几个文件） | ⚠️ 部分 | 已知 files_modified，但「正在被谁执行」仍要来自分配信息 |
| QA 反馈、重试、崩溃计数 | ❌ 不能 | GSDT 无，需另存 |
| 从聊天消息解析出的任务（【技术拆分】） | ❌ 不适用 | 这类任务不是 GSDT plan，若保留该功能仍需某种「非 GSDT 任务」存储 |

### 3.3 完全废弃 tasks 表会带来的问题

1. **调度与分配**  
   task_scheduler 现在依赖：status=open、role_type、assignee、session_id、touches_files。若没有表：  
- 「待办」可改为读 GSDT（无 SUMMARY 的 plan）；  
   - 「该 plan 是否已被某人领取、对应 session_id」仍要存，否则无法避免重复分配、也无法在进程退出时更新「完成」或「重试」。

2. **子进程退出时的状态更新**  
   当前：teammate 退出时根据 session_id 找到 task，把 status 改为 testing 或 completed。若没有表：  
   - 要么在「最小存储」里用 plan_id + session_id 记录「这个 plan 正在被这个 run_id 执行」，退出时根据 run_id 找到 plan_id，然后**写 SUMMARY**（由子进程在退出前自己写，或由后端在收到「完成」信号后调 gsdt-tools 写）；  
   - 要么保留一个**极简表**：plan_id, assignee_project_agent_id, session_id, status，用于退出时逻辑和冲突检测。

3. **QA 与重试**  
   现有：status=testing、qa_fail_count、qa_notes、再打开任务。若完全无表：  
- GSDT 侧只有「有/无 SUMMARY」；若要「已执行但待 QA」「QA 不通过再执行」，需要在 GSDT 外记录（例如 STATE.md 的某段、或 assignments 文件、或最小表）。

4. **看板与列表**  
- 列表可以从 GSDT 生成：遍历 phases，对每个 PLAN 显示「有/无 SUMMARY、objective、wave、files_modified」；  
   - 若要做「进行中」「测试中」列，仍需从「运行时状态」读，不能只靠「有无 SUMMARY」。

5. **非 GSDT 任务**  
   - 从消息解析的【技术拆分】、或将来其他来源的「非 plan」任务，若仍需要，就要有地方存；要么保留少量「非 GSDT 任务」表，要么放弃该来源。

### 3.4 推荐：GSDT 为「任务定义 + 完成状态」源，最小运行时存储

- **任务定义与完成状态**：只从 GSDT 读。  
  - 待办 = 无 SUMMARY 的 PLAN（可经 phase-plan-index 或直接扫文件）；  
  - 完成 = 存在对应 SUMMARY；  
  - 不再在 tasks 表里重复存 title/description/touches_files，这些一律从 PLAN 来。

- **运行时状态（最小存储）**：  
- 方案 1：**最小表**，例如 `gsdt_assignments(plan_id, project_id, assignee_project_agent_id, session_id, status, created_at)`。  
    - plan_id = "01-02" 这种；status = open | in_progress | testing | completed。  
    - 调度时：待办 = GSDT 中无 SUMMARY 的 plan 且 plan_id 不在表中 in_progress；分配后插入/更新一行；子进程退出时更新 status 或删行，并依赖子进程或后端写入 SUMMARY。  
  - 方案 2：**文件**，例如 `.planning/assignments.json`：`{ "01-02": { "assignee_project_agent_id": "...", "session_id": "...", "status": "in_progress" } }`。  
    - 同样用于「谁在做、是否执行中」；冲突检测用 plan 的 files_modified + 该文件。  
  - QA/崩溃：若仍要做，可在同一最小表加 qa_fail_count、qa_notes，或在 assignments 文件里加字段；若不做，可省略。

- **tasks 表**：  
- 若接受「所有开发任务都来自 GSDT」且不需要「从聊天解析任务」：可以**废弃现有 tasks 表**，用上面「GSDT + 最小运行时存储」替代。  
- 若仍要保留「非 GSDT 任务」（如【技术拆分】）：可保留一个**精简的 tasks 表**，只存「非 GSDT」任务；或统一成「任务 = 要么 GSDT plan，要么一条 task 行」，由类型字段区分。

---

## 四、实施建议（若采用「GSDT 为源、最小运行时」）

1. **待办列表 API**  
   - 输入：project_id。  
   - 实现：取 project_path → 调 gsdt-tools phase-plan-index 各 phase（或扫 .planning/phases）→ 汇总「无 SUMMARY 的 plan」；再与「最小表/assignments 文件」合并，标出 in_progress/testing 及 assignee。  
   - 返回：list of { plan_id, phase, wave, objective, files_modified, status, assignee }。

2. **调度器**  
- 不再查 tasks 表 status=open；改为：上一步得到的「待办且未 in_progress」的 plan 列表，按 wave 过滤后，为每个 plan 推断 role_type，再按现有逻辑找空闲 agent、做 has_file_conflict（用 plan 的 files_modified + 当前 assignments）。  
   - 分配时：写入最小表/assignments（plan_id → assignee, session_id, status=in_progress）；启动 subagent 时传入「执行该 plan」的 description（从 PLAN 内容生成）。

3. **子进程退出**  
   - 根据 session_id 在最小表/assignments 里找到 plan_id；若正常退出，标记 completed 并触发「写 SUMMARY」逻辑（子进程已写则只更新状态；否则后端可调 gsd-tools 或要求子进程必须写）；若崩溃，更新 crash_count 或重试逻辑（若保留）。

4. **看板 / UI**  
   - 数据源改为「GSDT 待办 + 运行时状态」；列可保留「待办 / 进行中 / 测试中 / 完成」，后三列依赖最小存储。

5. **【技术拆分】与 PM 创建的任务**  
   - 若保留：可单独保留「非 GSDT 任务」表（仅 id, project_id, title, description, status, assignee_*, ...），与「GSDT plan 待办」在 UI 上合并展示、调度时统一考虑；  
   - 若不再需要：可完全移除，只做 GSDT 驱动。

---

## 五、小结

| 问题 | 结论 |
|------|------|
| tasks 表和 GSDT plan 能互通吗？ | **能**。任务内容、涉及文件、完成状态可与 GSDT 一一对应；分配、session、QA、崩溃需单独存。 |
| 不要 tasks 表，所有任务都从 GSDT 生成的文件里读取，合适吗？ | **任务定义和完成状态**从 GSDT 读是合适的；**完全不要任何存储**不合适，因为「谁在做、执行中、QA、崩溃」GSDT 不包含。 |
| 推荐做法 | **GSDT 作为唯一任务定义与完成状态源**；用**最小运行时存储**（表或 .planning/assignments.json）只存 plan_id → assignee, session_id, status；可废弃现有 tasks 表，或仅保留「非 GSDT 任务」用于消息解析等。 |

这样既做到「所有任务从 GSDT 生成的文件里读取」，又保留调度、分配和状态更新所需的最小信息，不依赖完整的 tasks 表。
