# 消息路由与中间件 — 执行计划与 Todo 列表

依据 [message-routing-llm-design.md](message-routing-llm-design.md)、[message-routing-prompts.md](message-routing-prompts.md) 与「统一经消息路由 + @ 错由 teammate 回复话术」的结论整理。**仅供评审，不执行；待你检查通过后再按 Todo 逐项执行。**

---

## 一、执行计划（阶段划分）

### Phase 0：范围确认与依赖

- **目标**：确认实现范围、依赖与开关策略。
- **产出**：无代码产出；可选：在 design 或本文件中标注「首版做 / 首版不做」。
- **关键决策**：
  - 首版是否实现「任务上下文路由」（分支 B）：是则需约定 sender 语义（用户 vs teammate）；否则分支 B 留空。
  - 首版是否实现「teammate 启动时注入当前项目成员列表」：是则改 `start_teammate_agent_core` 或拼装 system prompt 处。
  - 功能开关 `ENABLE_LLM_MESSAGE_ROUTING` 默认值（建议 true）。

---

### Phase 1：数据层与路由解析（无 LLM）

- **目标**：消息路由模块可独立于 LLM 做「选目标」解析与兜底。
- **产出**：
  - 新模块 `message_routing.rs`（或 `message_middleware/route.rs`）：
    - `list_agents_for_routing(project_id) -> Result<Vec<(id, name, role_type)>, String>`（按 design §3.1 选 A 或 B 实现）。
    - `resolve_route_target(project_id, route_result: &str, db) -> Result<(agent_id, agent_name), String>`：输入规范化（trim、小写、team lead→teamlead）、pm/teamlead/name 解析、ORDER BY created_at LIMIT 1、角色缺失与 name 未匹配时 fallback Team Lead。
    - `resolve_route_target` 在无法给出目标时返回 Err 或 Ok(teamlead)，由上层统一兜底。
  - 单元测试：`resolve_route_target` 多种输入（pm、teamlead、AgentName、空、非法）；多 PM/多 Team Lead 时取第一个；查无 PM 时 fallback teamlead。
- **依赖**：无（仅 DB 与现有 agents/project_agents/tasks 表）。
- **不涉及**：handle_incoming 改动、LLM 调用、前端。

---

### Phase 2：LLM 路由调用

- **目标**：无 @ 时能通过 LLM 得到 pm/teamlead/name，并交给 resolve_route_target。
- **产出**：
  - 在 message_routing 中：
    - 常量或内联：system prompt + user 消息模板（与 message-routing-prompts.md 一致）；用户消息长度上限（如 2k 字符）与截断。
    - `llm_route_message(content, agents, project_path?) -> Result<String, String>`：拼装 user 消息（【用户消息】+【当前项目成员】）、调 Anthropic Messages API（reqwest）、超时（如 10s）、解析返回 `content[0].text`，trim 后返回；未配置 API Key 或超时/失败返回 Err。
  - 环境变量：`ANTHROPIC_API_KEY`（可选，无则走兜底）；`ENABLE_LLM_MESSAGE_ROUTING`（默认 true）。
  - 集成或 mock 测试：给定 content + agents，mock HTTP 返回 "pm"/"teamlead"/name，断言 resolve 后得到正确 agent_id。
- **依赖**：Phase 1（list_agents_for_routing、resolve_route_target）。
- **不涉及**：handle_incoming 分支顺序、任务上下文、teammate prompt 注入。

---

### Phase 3：handle_incoming 统一分支与兜底

- **目标**：所有消息经同一套「选目标」逻辑；有 @ 直转、无 @ 走 LLM（及可选任务上下文）、任何失败兜底 Team Lead。
- **产出**：
  - 在 `message_middleware.rs` 的 `handle_incoming` 中：
    - Step 1：`parse_message_target(content)`（现有）。
    - 分支 A（有 @）：按现有逻辑解析 target；若 find_agent_by_name 或 run_id 反查失败 → 不报错，将 target 置为「无效」，进入兜底。
    - 分支 B（无 @，任务上下文）：若实现，则当 sender 可识别为 project_agent_id 时调 `try_resolve_target_by_task_context`；否则跳过。
    - 分支 C（无 @，LLM）：若 `ENABLE_LLM_MESSAGE_ROUTING != false`，持锁取 `list_agents_for_routing` + project_path，释放锁后 `await llm_route_message`，再持锁 `resolve_route_target`；任一步失败 → 进入兜底。
    - 分支 D（兜底）：上述未得到有效 target 时，target = 本项目 Team Lead；无 Team Lead 再报错。
  - 保证持锁不跨 await（先持锁取列表并 clone，释放后再 await LLM，再持锁 resolve）。
- **依赖**：Phase 1、Phase 2。
- **不涉及**：任务上下文实现（若 Phase 4 未做，分支 B 留空或返回 None）。

---

### Phase 4（可选）：任务上下文路由

- **目标**：发送方为 teammate 且无 @ 时，优先按「发送方当前任务 → 同 parent 的 backend 任务 assignee」得到 target。
- **产出**：
  - `try_resolve_target_by_task_context(project_id, sender_project_agent_id, _content) -> Option<(agent_id, agent_name)>`：查 assignee_project_agent_id = sender、status in (in_progress, testing) 的任务 T；若 T.parent_task_id 非空，查同 parent、role_type=backend、assignee 非空的任务，取 assignee 反查 agent_id/name。
  - handle_incoming 中：无 @ 且 sender 能识别为 project_agent_id 时调用；若返回 Some 则用其作为 target，否则继续分支 C。
  - 若需要「用户 vs teammate」区分：在 send_message 或前端约定 sender 传 user_id vs project_agent_id（见 design §14.2）。
- **依赖**：Phase 3（分支 B 占位已存在）。
- **不涉及**：LLM 逻辑、role prompt 话术。

---

### Phase 5（可选）：Teammate 启动时注入当前项目成员

- **目标**：每个 teammate 的 system prompt 中包含「当前项目成员（name + role_type）」以便正确 @ 其他人。
- **产出**：
  - 在 `start_teammate_agent_core`（或拼装 teammate system prompt 处）：用 project_id 查 `list_agents_for_routing`（或等价），拼成「当前项目成员：name1 (role_type1), ...」追加到 system prompt 末尾。
  - 保证不破坏现有 agent.system_prompt 与 role 模板顺序（建议追加在最后）。
- **依赖**：Phase 1（list_agents_for_routing 可复用）；与路由是否启用无强依赖。
- **不涉及**：消息路由分支、LLM、任务上下文。

---

### Phase 6：Role 话术 — @ 错了由 teammate 回复

- **目标**：被 @ 错的 teammate 能按约定回复固定话术，不依赖系统改发。
- **产出**：
  - 在各 role prompt（frontend.md、backend.md、pm.md、teamlead.md、mobile.md、qa.md、uiux.md、teammate.md）中增加一条：若收到明显不属你职责的 @ 消息，请简短回复固定话术，例如：「你 @ 错人了，这个问题不是我负责的，建议 @XX 或请 Team Lead 分配。」
- **依赖**：无（与路由实现可并行）。
- **不涉及**：后端路由逻辑、LLM、任务上下文。

---

### Phase 7：配置、日志与测试收尾

- **目标**：可观测、可关、可测。
- **产出**：
  - 环境变量文档或注释：`ENABLE_LLM_MESSAGE_ROUTING`、`ANTHROPIC_API_KEY`；默认值与兜底行为。
  - 日志：无 @ 且走 LLM 时打 info（project_id、路由结果）；fallback 时打 warn（原因）；有 @ 解析失败进兜底时打 warn。
  - 单测：resolve_route_target、规范化逻辑；可选集成：mock HTTP 的 LLM 路由端到端。
- **依赖**：Phase 1–3 完成。
- **不涉及**：新功能，仅完善与文档。

---

## 二、Todo 列表（按执行顺序，供你检查）

以下为从执行计划拆出的具体 Todo；**请先检查顺序与范围，确认后再执行。**

- [ ] **0.1** 确认首版是否实现「任务上下文路由」（分支 B）；不实现则分支 B 留空。
- [ ] **0.2** 确认首版是否实现「teammate 启动时注入当前项目成员」；确认功能开关默认值。
- [ ] **1.1** 新增 `message_routing.rs`（或 message_middleware 下 route 子模块）。
- [ ] **1.2** 实现 `list_agents_for_routing(project_id)`（仅查 id, name, role_type；按 design §3.1 选 A 或 B）。
- [ ] **1.3** 实现 LLM 输出规范化（trim、小写、team lead→teamlead）及解析 pm/teamlead/name。
- [ ] **1.4** 实现 `resolve_route_target(project_id, route_result, db)`（含 ORDER BY created_at LIMIT 1、角色缺失与 name 未匹配时 fallback Team Lead）。
- [ ] **1.5** 单测：resolve_route_target 多种输入与 fallback 行为。
- [ ] **2.1** 在 message_routing 中定稿 system + user 模板（与 message-routing-prompts.md 一致）、用户消息 2k 截断。
- [ ] **2.2** 实现 `llm_route_message(content, agents)`：拼装 user、调 Anthropic API、超时 10s、解析 content[0].text。
- [ ] **2.3** 读 `ENABLE_LLM_MESSAGE_ROUTING`、`ANTHROPIC_API_KEY`；未配置或关闭时 llm_route_message 返回 Err，由上层兜底。
- [ ] **2.4** 集成或 mock 测试：LLM 返回 pm/teamlead/name 时端到端得到正确 target。
- [ ] **3.1** 在 handle_incoming 中：有 @ 时若解析失败（查无此人等）不报错，标记为无有效 target，进入兜底。
- [ ] **3.2** 在 handle_incoming 中：无 @ 时先（可选）调任务上下文；再若开关开启则持锁取列表 → 释放锁 → await llm_route_message → 再持锁 resolve_route_target；任一步失败则兜底。
- [ ] **3.3** 兜底：未得到有效 target 时 target = 本项目 Team Lead；无 Team Lead 再报错。
- [ ] **3.4** 确认持锁不跨 await（列表 clone 后释放锁再 await）。
- [ ] **4.1**（可选）实现 `try_resolve_target_by_task_context(project_id, sender_project_agent_id, content)`。
- [ ] **4.2**（可选）在 handle_incoming 无 @ 分支中，当 sender 为 project_agent_id 时调用并优先使用其返回值。
- [ ] **5.1**（可选）在 start_teammate_agent_core 或 system prompt 拼装处，追加「当前项目成员」段（来自 list_agents_for_routing）。
- [ ] **6.1** 在各 role prompt 中增加「@ 错了」固定话术条（你 @ 错人了，这个问题不是我负责的，建议 @XX 或请 Team Lead 分配）。
- [ ] **7.1** 日志：无 @ 走 LLM 时 info；fallback 时 warn；有 @ 解析失败进兜底时 warn。
- [ ] **7.2** 文档或注释：ENABLE_LLM_MESSAGE_ROUTING、ANTHROPIC_API_KEY 的说明与默认值。
- [ ] **7.3** 单测/集成测试收尾（resolve、可选 LLM mock、可选 handle_incoming 集成）。

---

## 三、依赖关系简图

```
Phase 0（范围确认）
    ↓
Phase 1（数据层 + resolve） ──────────────────────────┐
    ↓                                                  │
Phase 2（LLM 调用）                                    │
    ↓                                                  ↓
Phase 3（handle_incoming 统一分支 + 兜底）     Phase 5（teammate 成员注入，可选）
    ↓
Phase 4（任务上下文，可选）
    ↓
Phase 6（role 话术，可与 1–3 并行）
    ↓
Phase 7（配置 / 日志 / 测试）
```

---

## 四、检查要点（请你过目）

1. **阶段顺序**：Phase 1 → 2 → 3 是否与你的预期一致？Phase 4、5、6 的可选与顺序是否接受？
2. **Todo 粒度**：是否需要再拆细（例如 2.2 拆成「拼装请求」「发 HTTP」「解析响应」）或合并？
3. **首版范围**：是否同意首版不做任务上下文（4.x）、不做 teammate 成员注入（5.1），仅做 1–3 + 6 + 7？
4. **文档与代码**：执行时是否同步更新 CHANGELOG、以及 design 中「已实现」的标注？

确认后即可按本 Todo 列表逐项执行；若需增删改 Todo 或阶段，可直接在本文件中修改并保存。
