# 方案 2：Message Middleware + LLM 消息路由 — 设计与实现规划

**目标**：用户未 @ 任何人时，由 message_middleware 调用一次大模型，根据「问题类型」将消息路由到 PM / Team Lead / 对口开发，与 create-project-team Skill 中的「角色与消息路由约定」一致。

**约定回顾**：

| 用户问题类型     | 应回应的角色   |
|------------------|----------------|
| 产品设计         | PM             |
| 进度 / 技术决策  | Team Lead      |
| 技术实现         | 对应开发       |

---

## 1. 当前流程（无 @ 时）

```
用户发消息(无 @) → handle_incoming
  → parse_message_target(content) → None
  → 直接查 DB：role_type = 'teamlead' → 得到 target_agent_id
  → 找进程 / 自动启动 → 发消息 → 存库 → 返回
```

**改动点**：在「无 @」分支中，**不**再直接查 Team Lead，而是先走「LLM 路由」得到目标（pm / teamlead / 某 agent 名），再解析为 `target_agent_id`。

---

## 2. 新流程（无 @ 时）

```
用户发消息(无 @) → handle_incoming
  → parse_message_target(content) → None
  → [同步、持 DB 锁] list_project_agents_for_routing(project_id)  // 拿 id, name, role_type，clone 后释放锁
  → [释放锁后] llm_route_message(content, agents)  // 异步，不持锁
  → [再持锁] resolve_route_target(project_id, llm_result) → (agent_id, agent_name)
       - "pm" → 查 role_type='pm' 的 agent（见 6）
       - "teamlead" → 查 role_type='teamlead' 的 agent
       - "AgentName" → find_agent_by_name(project_id, name)，name 与列表原文一致、大小写敏感
  → 若 LLM 超时/失败/返回无法解析 → 静默 fallback 用 Team Lead（不向用户报错，仅打日志）
  → 后续与现有一致：找进程/自动启动 → 发消息 → 存库 → 返回
```

**锁与异步**：必须先**同步**持锁取出成员列表并 clone，**释放锁后再** `await llm_route_message`，最后再持锁做 resolve。禁止在持有 `db.lock()` 时 `await`，避免死锁或长时间占锁。

**有 @ 时**：逻辑不变，仍按 `parse_message_target` 结果走现有分支。

---

## 3. 数据需求

### 3.1 项目内成员列表（供 LLM 输入）

从 DB 查当前项目下所有 agent，供路由 prompt 使用。需要字段：

- `agent_id`（内部 id）
- `name`（展示名，用于 @ 和 LLM 返回「指定某人」）
- `role_type`：`teamlead` | `pm` | `frontend` | `backend` | `mobile` | `qa` | …

**数据来源**（二选一，在实现时确定其一）：
- **A**：在 message_middleware 或 message_routing 内单独写一条 SQL，只查 `a.id, a.name, a.role_type`（JOIN project_agents），不依赖 agents 模块。
- **B**：在 agents 中新增 `list_project_agents_for_routing(project_id)`，返回轻量结构体 `{ id, name, role_type }`，message_routing 依赖 agents。若希望 middleware 不依赖 agents，选 A。

### 3.2 路由结果解析

- LLM 输出约定为**单一 token/短语**，便于解析、避免歧义：
  - `pm` → 查本项目 `role_type = 'pm'`（若多个同 role_type，按 `ORDER BY a.created_at ASC LIMIT 1` 取唯一）
  - `teamlead` → 查本项目 `role_type = 'teamlead'`（同上，稳定排序）
  - 或返回某个成员的 **name**（必须与列表中 name 原文完全一致、大小写敏感）→ `find_agent_by_name(project_id, name)`；未匹配到则 fallback Team Lead

---

## 4. LLM 调用方式（二选一或分层）

### 4.1 方案 A：Anthropic HTTP API（推荐）

- **方式**：`reqwest` 调 Anthropic Messages API，单轮对话，系统提示 + 用户消息，要求只返回一个词（pm / teamlead / AgentName）。
- **优点**：延迟可控、不启进程、易测试与 mock。
- **依赖**：`ANTHROPIC_API_KEY`（环境变量或应用配置）。若未配置则走 fallback（见下）。
- **模型**：可用 `claude-3-5-haiku` 或 `claude-3-5-sonnet`，路由任务轻量，haiku 足够。

### 4.2 方案 B：Claude CLI 子进程

- **方式**：拼一段短 prompt（用户消息 + 成员列表），`std::process::Command` 调本机 `claude -p "..."`，从 stdout 读一行作为路由结果。
- **优点**：与现有 create-project-team 一致，不依赖 API Key（用本机已登录 Claude）。
- **缺点**：进程冷启动延迟、需解析 CLI 输出、跨平台与环境差异需考虑。

### 4.3 建议

- **首选 A**：在存在 `ANTHROPIC_API_KEY` 时用 HTTP API，延迟与可控性更好。
- **可选 B**：作为 A 不可用时的 fallback（例如 API key 未配置或请求失败），或通过配置项切换。
- **统一 fallback**：无论 A/B 失败、超时或解析失败，均回退到「默认 Team Lead」，保证消息一定有人接。
- **成本与频率**：每条无 @ 消息触发 1 次 LLM 调用；首版不做缓存/限流，成本与限流策略作为后续优化项。

---

## 5. Prompt 设计要点

**完整可用的 prompt 文案**见 [docs/message-routing-prompts.md](message-routing-prompts.md)（系统提示 + 用户消息模板 + 示例）。

- **语言**：系统提示与说明使用**中文**，与 create-project-team、前端文案一致。
- **系统提示**（固定）：说明你是「消息路由器」，只根据用户消息和当前项目成员列表，输出**唯一**一个目标：`pm`、`teamlead` 或某个成员的 **name**（必须与列表中该成员的 name **原文完全一致**，大小写敏感）。规则：产品/需求/体验/PRD → pm；进度/排期/架构/技术决策/跨领域 → teamlead；具体技术/代码/接口/Bug/前端/后端/移动端 → 对应开发的 name。若无法判断则输出 `teamlead`。
- **用户消息**：一段结构化文本，例如：
  - 第一行：用户原始消息（content）；若超过长度上限（如 2k 字符）则截断并注明「（前 2k 字）」再交给 LLM，避免超 token/API 限制。
  - 第二段：当前项目成员列表，每行 `name (role_type)`，例如 `Oliver (teamlead)`, `Emma (pm)`, `FrontendDev (frontend)`, `BackendDev (backend)`。
- **输出格式**：仅一行、仅一个词：`pm` | `teamlead` | 或成员的 `name`。便于用简单规则或正则解析，不做 JSON 解析也可。

---

## 6. 解析与解析失败

- **输入规范化**：对 LLM 返回字符串先 trim。匹配 `pm`/`teamlead` 时再做：转小写、去掉空格，并将 `"team lead"` 规一为 `"teamlead"`，再与 `pm`/`teamlead` 比较。对「成员 name」不做小写，与列表**原文、大小写敏感**匹配。
- **按角色解析**：
  - 若得到 `pm`：查本项目 `role_type = 'pm'`，按 `ORDER BY a.created_at ASC LIMIT 1` 取一个；若**查无 PM**，则 fallback 到 Team Lead；若也没有 Team Lead 则与现有逻辑一致报错。
  - 若得到 `teamlead`：查本项目 `role_type = 'teamlead'`，按 `ORDER BY a.created_at ASC LIMIT 1` 取一个；若查无 Team Lead，则报错（与现有一致）。
  - 若得到其它：当作 agent 的 **name**（与列表原文一致、大小写敏感），调用 `find_agent_by_name(project_id, name)`；若未找到则 fallback Team Lead。
- **超时、API/CLI 报错、返回空或无法解析**：一律**静默** fallback Team Lead（消息照常发出，不向用户报错，仅打日志）。

---

## 7. 配置与开关（可选）

- **功能开关**：**落点**为环境变量 `ENABLE_LLM_MESSAGE_ROUTING`，取值 `true`|`false`，**默认 `true`**。为 `false` 时无 @ 仍走当前逻辑（直接 Team Lead），便于灰度或降级。当前不依赖 Tauri 或设置表；若有统一设置表再迁移。
- **超时**：HTTP 或 CLI 均设超时（如 5–10s），避免用户发消息卡住过久。超时或 LLM 失败时静默 fallback，不向用户报错，仅打日志。

---

## 8. 模块与文件规划

| 模块 / 文件 | 职责 |
|-------------|------|
| `message_middleware.rs` | 在 `handle_incoming` 无 @ 分支中：持锁取成员列表 → 释放锁 → 调路由模块 → 再持锁 resolve；保留现有有 @ 分支不变。 |
| 新增 `message_routing.rs`（或 `message_middleware/route.rs`） | `list_agents_for_routing(project_id)`（按 3.1 数据来源 A 或 B 实现）、`llm_route_message(content, agents)`、`resolve_route_target(project_id, route_result)`；内部调用 Anthropic API 或 CLI。 |
| 可选 `message_routing/prompt.rs` 或内联 | 拼装路由用 system prompt + user message 文本。 |

**成员列表由谁提供**：在实现时按 3.1 选定 A（middleware/route 内单独 SQL）或 B（agents 暴露轻量接口），并在本模块内保持统一。

**依赖**：若用 HTTP，需在 `Cargo.toml` 中已有 `reqwest`（已有）；若用 CLI，复用现有 `find_claude_binary` 等。

---

## 9. 测试建议

- **单元**：`resolve_route_target`：给定 project_id + "pm"|"teamlead"|"SomeName"，mock DB 返回固定成员列表，断言得到正确 agent_id。
- **单元**：LLM 返回字符串的解析逻辑（各种大小写、空白、非法值）→ 预期 fallback 或正确 agent。
- **集成**：在测试环境设 `ANTHROPIC_API_KEY`，发一条「产品需求」类消息，断言路由到 PM；发「技术方案」类，断言路由到 Team Lead（或 mock HTTP 返回固定字符串）。
- **E2E**：无 @ 发消息 → 检查存库消息的 target_id 是否符合预期（可选，依赖环境）。

---

## 10. 与 create-project-team Skill 的一致性

- create-project-team 的 SKILL 已约定「产品→PM、进度/决策→Team Lead、技术→开发」，并写明各角色 prompt 需体现职责。
- 本方案中的**路由规则与 prompt 文案**与上述约定一致，确保新建项目生成的 PM/Team Lead 与后续 LLM 路由的语义对齐；开发角色以 `name` + `role_type` 参与列表，便于 LLM 选「对口开发」。

---

## 11. 实现顺序建议（不编码，仅规划）

1. **数据层**：按 3.1 选定 A 或 B，实现「按 project_id 查 id+name+role_type」；注意在 handle_incoming 中**先持锁取列表、释放锁后再 await**。
2. **路由解析**：实现 `resolve_route_target(project_id, "pm"|"teamlead"|name)`，含 6 的规范化、排序（ORDER BY created_at LIMIT 1）、角色缺失与 name 未匹配时的 fallback。
3. **Prompt**：定稿 system + user 模板（中文），写死或放到常量；用户消息长度上限与截断规则见 5。
4. **LLM 调用**：先实现方案 A（HTTP），再可选实现方案 B（CLI）作为 fallback。
5. **接入 handle_incoming**：无 @ 时按 2 的锁顺序：取成员列表 → 释放锁 → 调 LLM 路由 → 再持锁 resolve → 后续沿用现有发送与存库逻辑。
6. **配置与超时**：环境变量 `ENABLE_LLM_MESSAGE_ROUTING`（默认 true）、超时 5–10s，失败时静默 fallback。
7. **测试**：解析与 resolve 单测（含规范化、多 PM/Team Lead 排序、角色缺失）→ 集成 mock 或真实 API 测试。

以上为方案 2 的完整设计与实现规划；§12 中的建议已并入上文各小节，可直接作为开发任务拆分的依据。

---

## 12. 修订说明

§12 曾为「不足与模糊点分析」；其建议已全部并入正文（锁与异步顺序 → §2、§8；多 PM/Team Lead 排序 → §3.2、§6；角色不存在 fallback → §6；LLM 返回规范化与 name 匹配 → §5、§6；数据来源与模块边界 → §3.1、§8；功能开关与超时、静默 fallback → §7；Prompt 语言与长消息 → §5；成本与频率 → §4.3）。本节仅作修订记录保留。

---

## 13. 技术角度分析

从实现与运维视角对方案做技术拆解，便于落地时规避坑点与做权衡。

### 13.1 架构与集成边界

- **调用链**：`send_message`（message.rs）→ `MessageMiddleware::handle_incoming`；middleware 仅持有 `Arc<Mutex<Connection>>` 与 `Arc<ProcessRegistry>`，**不持有** Tauri `AppHandle` 以外的全局状态。新增的 `llm_route_message` 若用 HTTP，需在 message_routing 内读 `ANTHROPIC_API_KEY`（env）；若用 CLI，需能拿到 Claude 二进制路径（与现有 `find_claude_binary` 一致）。
- **ID 语义**：设计中的「target_agent_id」指 **agents.id**（UUID）。后续 `find_teammate_run_id(project_path, agent_id)` 与「查 project_agents 取 run_id 再启动」都基于 agents.id；resolve 返回的必须是 agents.id，不能是 project_agents.id（run_id）。
- **排序字段**：resolve 时「第一个 PM/Team Lead」使用 `ORDER BY a.created_at ASC` 时，排序的是 **agents 表的 created_at**（agent 创建时间）。若希望「项目内先加入的成员优先」，可改为 `ORDER BY pa.created_at ASC`（project_agents 的加入时间）；需在实现时统一约定并写进 SQL。

### 13.2 异步与锁

- **Mutex 边界**：`MessageMiddleware` 的 `db` 是 `Arc<Mutex<Connection>>`，所有 DB 访问都在**同步**块内完成。实现时务必：第一次 `db.lock()` → 查成员列表 → 将结果 clone 到 `Vec<(String, String, String)>` 等 owned 类型 → **drop(guard)** 释放锁 → 再 `await llm_route_message(...)`；之后第二次 `db.lock()` 做 resolve。若在 `let conn = db.lock()?` 后直接 await，会阻塞其他需要 DB 的 Tauri 命令或 task_scheduler。
- **错误类型**：当前 `handle_incoming` 返回 `Result<Message, String>`。`llm_route_message` 与 `resolve_route_target` 建议同样用 `Result<T, String>` 或与现有一致，fallback 时在路由层返回 Ok(teamlead_agent_id) 而非把错误抛到上层，保证「无 @ 必有一条消息被发出」。

### 13.3 LLM 调用（HTTP）

- **API 形态**：Anthropic Messages API 为 HTTP POST，请求体含 `model`, `max_tokens`, `system`, `messages`。路由只需一条 user 消息 + 短 system，`max_tokens` 可设为 8–32，减少延迟与成本。
- **超时与重试**：reqwest 建议用 `Client::builder().timeout(Duration::from_secs(10))`；不做重试，超时即 fallback，避免用户等待过长。
- **响应解析**：API 返回 JSON，取 `content[0].text` 作为模型输出；需 trim、规范化后再走 §6 的 pm/teamlead/name 分支。若返回被截断或非文本块，视为解析失败 → fallback。

### 13.4 LLM 调用（CLI，若实现）

- **进程**：`tokio::process::Command` 调本机 `claude -p "..."`，当前目录可设为项目路径或临时目录；需捕获 stdout 并按行读，取**第一行非空**或约定好的 delimiter 之前的内容作为路由结果，避免把 CLI 的 banner 等读进来。
- **超时**：用 `kill_on_drop(true)` + `tokio::time::timeout` 包住 `child.wait()` 或 stdout 读完，超时则 kill 子进程并 fallback。
- **跨平台**：Windows 下命令行与二进制路径可能不同，需与现有 Claude 启动逻辑一致（若当前仅支持 macOS/Linux，可注明）。

### 13.5 安全与鲁棒性

- **API Key**：从环境变量读取，不写进代码或前端；若未配置，直接走 fallback，不报错给用户。
- **Prompt 注入**：用户消息会原样拼进 prompt；若用户输入极长或含大量特殊字符，按 §5 截断即可；路由任务不执行用户指令，仅做分类，风险较低。若后续在 system 里加「不要泄露 key」等说明，可保留。
- **输入校验**：`resolve_route_target` 收到的 LLM 输出应先做长度上限（如 200 字符），再 trim/规范化，避免异常输出导致后续逻辑异常。

### 13.6 可观测性

- **日志**：建议在「无 @ 且走 LLM 路由」时打 info：project_id、截断后消息长度、路由结果（pm/teamlead/name）；fallback 时打 warn：原因（超时/解析失败/查无 PM 等）。
- **指标**：首版可不做；若后续需要，可对「路由命中 PM/Team Lead/某 name」与「fallback 次数」做简单计数，便于调优 prompt 与排查问题。

### 13.7 测试与 Mock

- **解析单测**：对 `normalize_and_parse_route_result(s: &str)` 的多种输入做断言（如 `"  PM  "` → pm，`"team lead"` → teamlead，`"FrontendDev"` → name）；无需真实 LLM。
- **resolve 单测**：需 mock DB 或使用内存 SQLite；给定 project_id + 成员列表 + 路由字符串，断言返回的 agent_id 与预期一致，以及「无 PM 时 fallback Team Lead」等。
- **HTTP Mock**：集成测可用 `reqwest_mock` 或 `wiremock` 模拟 Anthropic 响应，返回固定 "pm"/"teamlead"/name，验证端到端路由目标正确。

### 13.8 与现有代码的衔接

- **handle_incoming 无 @ 分支**：当前在 `else` 里直接查 Team Lead 并赋值 `(agent_id, agent_name)`；改为：若功能开关开启，则先取成员列表 → 调 LLM → resolve 得到 (agent_id, agent_name)；若开关关闭或任一步失败/fallback，则沿用现有「查 Team Lead」逻辑。这样有 @ 分支、RunId 分支、以及「无 @ 但未启用 LLM 路由」的路径都不变。
- **project_path**：后续「找进程 / 自动启动」需要 project_path；当前在持锁块内与 target 一起查出。若把「取成员列表」与「取 project_path」拆成两次锁，可先取列表（含 project_path 一次查完）再释放锁、调 LLM、再持锁 resolve；或第一次持锁时同时查出 project_path 并 clone，避免 resolve 后再查一次 project_path。

以上为从技术角度对设计的补充，实现时可按节对照检查。

---

## 14. 与 message_middleware 的整合设计

以下为「消息路由 + 任务看板 + 兜底」与现有 **message_middleware** 的整合方式，便于在 `handle_incoming` 中实现统一入口、分支顺序与模块分工。

### 14.1 handle_incoming 内「选目标」的完整分支顺序

在 **Step 1 解析 @** 之后、**Step 2 确定 target_agent_id** 时，按下列顺序执行；任意一步得到有效 target 即不再往后走，全部失败则**兜底到 Team Lead**。

```
handle_incoming(project_id, content, sender, sender_name)
  │
  ├─ Step 1: target_parsed = parse_message_target(content)
  │
  ├─ 分支 A：有显式 @
  │     若 target_parsed = Some(AgentName(username)) 或 Some(RunId(run_id))
  │     → 按现有逻辑解析出 target_agent_id（find_agent_by_name 或 run_id 反查）
  │     → 若解析失败（如 @ 的 name 查无此人）→ 不报错，落入兜底（见下）
  │
  ├─ 分支 B：无 @，尝试「任务上下文」路由（可选，发送方为 teammate 时）
  │     若 sender 可识别为「当前项目某成员的 project_agent_id」（例如 sender 为 UUID 且在 project_agents 中存在）
  │     → 调用 try_resolve_target_by_task_context(project_id, sender_project_agent_id, content)
  │     → 查发送方当前 in_progress/testing 任务 → 取 parent_task_id → 查同 parent 下 role_type=backend 等任务的 assignee
  │     → 若得到唯一 assignee（agent_id）→ 返回 Ok(agent_id)，作为 target_agent_id
  │     → 若得不到（无任务、无父任务、无匹配 assignee）→ 返回 None，继续下一分支
  │     注：若 sender 为前端用户（非 teammate），可跳过本分支或传入 sender=user 占位，直接走分支 C
  │
  ├─ 分支 C：无 @，LLM 路由（功能开关开启时）
  │     若 ENABLE_LLM_MESSAGE_ROUTING != false
  │     → [持锁] list_agents_for_routing(project_id) + 取 project_path，clone 后释放锁
  │     → [释放锁] llm_route_message(content, agents)  // 异步
  │     → [持锁] resolve_route_target(project_id, llm_result) → (agent_id, agent_name)
  │     → 若 LLM 超时/失败或 resolve 失败 → 不报错，落入兜底
  │
  ├─ 分支 D：兜底
  │     以上均未得到有效 target_agent_id 时（含：有 @ 但 name 查无此人、任务上下文无结果、LLM 未开或失败）
  │     → target_agent_id = 本项目 Team Lead（与现有「无 @ 时查 teamlead」一致）
  │     → 若项目无 Team Lead → 再报错
  │
  └─ 后续：与现有一致
        用 target_agent_id 查 run_id / 自动启动 → 发消息 → 存库 → 返回 Message
```

**兜底规则**：凡「分析不出该 @ 谁」的情况（@ 查无此人、任务推断无结果、LLM 超时/解析失败、开关关闭等），**一律**在分支 D 使用 Team Lead 作为目标，不向用户报路由失败。

### 14.2 入参约定（sender 的语义）

- **当前**：`send_message` 由前端调用，`sender` / `sender_name` 多为用户 id 与昵称，表示「谁发的这条消息」。
- **为支持「任务上下文」路由**：若希望「teammate 发出一条无 @ 的消息时，能按发送方当前任务推断该 @ 谁」，需要能区分「发送方是用户 vs 某 teammate」。
  - **方案 1**：前端在「用户发消息」时传 `sender=user_id`（或固定 "user"），在「teammate 代发/转发」时传 `sender=project_agent_id`（即 run_id）。middleware 内用「sender 是否为 project_agents.id 或是否能反查到 project_agent_id」判断是否走分支 B。
  - **方案 2**：暂不区分为 teammate，分支 B 仅在后端「agent 回复里带 @ 并触发 handle_mention_forward」等场景由后端在内部调用时传入 run_id；用户从 UI 发的消息一律只走分支 C + D。则 handle_incoming 的 sender 可先不改，任务上下文路由仅在「内部调用且带 sender=project_agent_id」时生效。
- 实现时二选一即可；若首版不实现任务上下文，可只做分支 A → C → D，分支 B 留空或直接返回 None。

### 14.3 模块分工与调用关系

| 位置 | 职责 |
|------|------|
| **message_middleware.rs** | 实现 `handle_incoming` 的上述分支顺序；Step 1 后先走 A（有 @），再在无 @ 时依次调 B、C，最后 D；持锁/释放锁/await 顺序按 §2、§13.2；拿到 `(target_agent_id, target_agent_name, project_path, json_content)` 后，与现有一致：找进程、自动启动、发消息、存库。 |
| **message_routing.rs**（或 mod route） | `list_agents_for_routing(project_id)`；`llm_route_message(content, agents)`；`resolve_route_target(project_id, route_result)`；可选 `try_resolve_target_by_task_context(project_id, sender_project_agent_id, content)`（查发送方当前任务 → 同 parent 下 backend 任务 assignee）。所有「选人」接口在无法给出目标时返回 `Option` 或 `Result`，由 middleware 统一做兜底。 |
| **message.rs (send_message)** | 保持调用 `MessageMiddleware::handle_incoming`；若采用方案 1，在调用时根据「是否 teammate 代发」传入对应 sender；否则无需改。 |

### 14.4 任务上下文路由的接口约定（分支 B）

- **函数**：`try_resolve_target_by_task_context(project_id, sender_project_agent_id, _content) -> Option<(agent_id, agent_name)>`
  - 用 `sender_project_agent_id`（即 project_agents.id，与 run_id 一致）查：当前项目下 `assignee_project_agent_id = sender_project_agent_id` 且 `status IN ('in_progress', 'testing')` 的任务 T。
  - 若 T 存在且 T.parent_task_id 非空：查同 project_id、parent_task_id = T.parent_task_id、role_type = 'backend'（或扩展为可配置），且 assignee_project_agent_id 非空的任务；取其中一条的 assignee，由 assignee_project_agent_id 反查 agent_id 与 name，返回。
  - 若 T 不存在或无 parent 或无匹配兄弟任务 → 返回 None。
- **调用时机**：仅在「无 @」且 sender 被识别为 teammate（project_agent_id）时调用；在 middleware 内先持锁查一次 sender 是否为本项目 project_agent_id，再决定是否调此函数，避免为「用户」做无意义查库。

### 14.5 与现有代码的衔接点

- **有 @ 分支**：保持现有 `MessageTarget::AgentName(username)` / `RunId(run_id)` 的解析与 `find_agent_by_name`；仅增加「查无此人时不要直接报错，改为 fallback 到 Team Lead」的语义（即未得到有效 target 时统一进分支 D）。
- **无 @ 分支**：将当前「直接查 Team Lead」替换为：先尝试 B（若实现）、再尝试 C（若开关开启）、最后 D（一定用 Team Lead）。C 的持锁取列表 → 释放锁 → LLM → 再持锁 resolve 与 §2、§8 一致。
- **存库与推送**：target_id / target_name 使用上述流程得到的 `target_agent_id` / `target_agent_name`，无需改 Message 结构或前端展示逻辑。

按此设计，message_middleware 仍是唯一入口，路由逻辑（含任务看板与兜底）集中在「选目标」四步内，后续发送与存库与现有一致。

---

## 15. 方案对比：统一经消息路由 vs 当前分叉

### 15.1 你提的方案（统一经消息路由）

- **所有消息**都经过消息路由/消息中间件，不区分「有 @ / 无 @」两条入口。
- 路由/中间件**统一整合**：团队成员信息、工作信息、**tasks 列表（含每个 task 的负责人 assignee）**，由这一层判断消息该转发给哪个 teammate。
- **有 @**：直接按 @ 解析，转发到目标；不要求系统再判断「@ 得对不对」。
- **@ 错了**：不靠系统自动改发，而是由**被 @ 错的 teammate** 回复固定话术，例如：「你 @ 错人了，这个问题不是我负责的」，或建议「建议 @XX」/「请 Team Lead 分配」。
- 目标：逻辑更简单、更统一，一个入口、一套上下文、一套决策。

### 15.2 与当前设计（§14）的对比

| 维度 | 当前设计（有 @ 直通、无 @ 才路由） | 统一经消息路由（你的方案） |
|------|------------------------------------|----------------------------|
| 入口 | 有 @ → 直接解析转发；无 @ → 走路由（任务上下文 + LLM + 兜底） | **所有消息**先进同一套「消息路由/中间件」，再决定 target |
| 上下文 | 无 @ 时才拉取成员列表（+ 可选任务）；有 @ 不拉 | 路由层**始终**持有一致上下文：成员 + tasks（含 assignee），有 @ 时也可用（例如后续做「@ 建议」） |
| @ 错了 | 当前：可做成「查无此人 → 兜底 Team Lead」；若 @ 的人存在但不对，需系统推断或加逻辑 | **不推断**：消息照常发给被 @ 的人，由该 teammate **回复话术**「@ 错人了，不是我负责」 |
| 实现复杂度 | 分支多：有 @ 一条路、无 @ 另一条路，两套逻辑 | **一条流水线**：先解析 @ → 若有 @ 则 target=该人，若无 @ 则任务上下文/LLM/兜底；有 @ 时不调 LLM，成本不变 |

### 15.3 结论：统一经消息路由是合理且更易维护的

- **逻辑更简单、更统一**：所有消息都走同一套「消息路由/消息中间件」，该层统一拿「成员 + tasks（含负责人）」做决策；有 @ 时决策就是「target = @ 的人」，无 @ 时再跑任务上下文 + LLM + 兜底。实现上仍是同一个 `handle_incoming`，只是「选目标」的规则统一写在一处。
- **@ 错了由 teammate 回复话术**：不在系统里做「@ 是否合适」的校验或自动改发，被 @ 错的 agent 在 role prompt 里约定：若收到明显不属自己职责的消息，回复固定话术（如「你 @ 错人了，这个问题不是我负责的，建议 @XX 或请 Team Lead 分配」）。这样少一层「系统猜 @ 错」的复杂度，行为也清晰。
- **实现要点**：  
  - 消息路由/中间件在「选目标」时**始终**可访问：成员列表 + 当前项目 tasks（含 assignee、parent_task_id、role_type）。有 @ 时只做解析与查库，不调 LLM；无 @ 时再按 §14 的 B/C/D 走。  
  - 在各 role prompt（如 frontend.md、backend.md、pm.md）中增加一条：**若收到明显不属你职责的 @ 消息，请简短回复固定话术**，例如：「你 @ 错人了，这个问题不是我负责的，建议 @XX（角色或具体成员）或由 Team Lead 分配。」  
  - 这样「统一经消息路由」与「@ 错由人回复」两者结合，逻辑简单、边界清晰，推荐采用。
