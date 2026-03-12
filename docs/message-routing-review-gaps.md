# 消息路由三文档 — 遗漏 / 疏忽 / 不清晰点分析

基于 [message-routing-execution-plan.md](message-routing-execution-plan.md)、[message-routing-llm-design.md](message-routing-llm-design.md)、[message-routing-prompts.md](message-routing-prompts.md) 的交叉阅读与现有代码对照，整理出以下需澄清或补全的点。**建议在动手实现前先定稿这些决策。**

---

## 一、命名与术语不统一

| 问题 | 位置 | 建议 |
|------|------|------|
| **列表接口命名** | design 中同时出现 `list_project_agents_for_routing`（§2、§3.1）与 `list_agents_for_routing`（§8、§14.3）；execution-plan 统一用 `list_agents_for_routing`；prompts 用 `list_project_agents_for_routing` | 三文档统一为一个名字（建议 `list_agents_for_routing`），并在 design §3.1 明确「对外接口名」。 |
| **「字」vs「字符」** | prompts：「2000 字」；execution-plan Phase 2：「2k 字符」；design §5：「长度上限（如 2k 字符）」 | 明确采用「字符」（UTF-8 / code points）还是「汉字/字」，并统一写法（如「2000 字符」）。 |

---

## 二、数据与实现细节未定

| 问题 | 说明 | 建议 |
|------|------|------|
| **ORDER BY 用哪张表** | design §3.2 / §6 写「ORDER BY a.created_at ASC LIMIT 1」；§13.1 又写「若希望项目内先加入的成员优先，可改为 ORDER BY pa.created_at ASC」 | 执行计划或 design 中明确首版用 `agents.created_at` 还是 `project_agents.created_at`，并在 SQL 注释中写明。 |
| **数据来源 A/B 未选** | design §3.1 列了 A（middleware/route 内单独 SQL）与 B（agents 暴露轻量接口），写「在实现时确定其一」 | Phase 0 或 1 的 Todo 中增加一条：选定 A 或 B，并在 design 中标注「已采用 A/B」。 |
| **project_path 是否传入 LLM** | execution-plan Phase 2 写 `llm_route_message(content, agents, project_path?)`；design §2 的流程与 prompts 均未把 project_path 作为 LLM 输入 | 明确：若仅用于日志/后续扩展，在 execution-plan 或 design 中注明「project_path 仅用于调用方，不拼入 prompt」；若需要拼入，在 prompts 中补充模板。 |

---

## 三、边界与异常场景

| 问题 | 说明 | 建议 |
|------|------|------|
| **成员列表为空** | 项目下 0 个 agent 时，若仍调 `list_agents_for_routing` → 空列表 → 再调 LLM → resolve 必然失败 → 再 fallback Team Lead → 仍失败（无 Team Lead） | 在 design §2 或 execution-plan Phase 3 约定：若 `list_agents_for_routing` 返回空，是否**直接跳过 LLM、进入兜底**（避免无意义 LLM 调用）；并约定「无任何成员时」的报错文案。 |
| **仅有单一角色** | 例如只有 PM、无 Team Lead 时，LLM 若返回 teamlead，resolve 会查不到；design §6 已说 fallback Team Lead，但「无 Team Lead 再报错」 | 已覆盖；建议在 execution-plan 的单测 1.5 中加一条：无 Team Lead 时 resolve("teamlead") 或 fallback 的预期（Err 或明确错误码）。 |
| **API Key 无效** | 文档只写「未配置则 fallback」；若已配置但 key 错误/过期，HTTP 会返回 4xx | 在 design §7 或 §13.5 注明：请求失败（含 401/403）时与「未配置」同等处理，静默 fallback + 打日志，不向用户报错。 |
| **LLM 返回多行/多块** | prompts §3 写「取模型返回的**第一段非空文本**」；design §13.3 写「取 content[0].text」 | 明确：是否只取 `content[0].text` 再 trim；若有多块，是否拼接或只取第一块。并在实现注意中写「只使用 content 第一个 block 的 text」。 |

---

## 四、可选功能与分支 B/C 的衔接

| 问题 | 说明 | 建议 |
|------|------|------|
| **sender 语义未定** | 任务上下文路由（分支 B）依赖「sender 是否为 project_agent_id」；design §14.2 给出方案 1（前端传 user_id vs project_agent_id）与方案 2（仅内部调用传） | 若首版不做任务上下文（Phase 4 不做），在 Phase 0 明确「分支 B 留空，sender 暂不用于路由」；若做，在 Phase 0 选定方案 1 或 2，并在 message 层约定入参。 |
| **RunId 分支** | handle_incoming 现有「有 @」包含 AgentName 与 RunId 两种；design §14.1 写「有显式 @」含两者 | 执行计划 3.1 写「有 @ 时若解析失败…进入兜底」：明确 RunId 反查失败时也进兜底（与 AgentName 查无此人一致），不在文档中留下「只针对 AgentName」的歧义。 |
| **任务上下文 role_type** | design §14.4 写「role_type = 'backend'（或扩展为可配置）」 | 首版若实现 Phase 4，在 execution-plan 或 design 中写死「仅 backend」或列出可配置项，避免实现时临时猜。 |

---

## 五、Prompt 与 LLM 调用

| 问题 | 说明 | 建议 |
|------|------|------|
| **模型与 max_tokens** | design §4.1 建议 haiku/sonnet；§13.3 写 max_tokens 8–32；prompts 未写 | 在 prompts「实现时注意」或 design §4.1 中固定：模型名（如 claude-3-5-haiku）、max_tokens（如 32）、temperature（如 0）。 |
| **UI/UX 路由示例** | 系统提示里含 UI/UX 规则，但 prompts 示例只有 pm / BackendDev | 在 prompts 中加一条「好不好看、好不好用」→ 路由到 UI/UX 成员的示例（输入 + 期望输出 name），便于联调与测试。 |
| **多 PM / 多 Team Lead** | 规则已约定 ORDER BY created_at LIMIT 1，但示例均为单 PM、单 Team Lead | 可选：在 prompts 或单测中加「多 PM 时取最早创建」的示例或测试用例，避免实现与预期不一致。 |

---

## 六、实现与文档一致性

| 问题 | 说明 | 建议 |
|------|------|------|
| **resolve_route_target 的 DB 入参** | execution-plan Phase 1 写 `resolve_route_target(project_id, route_result: &str, db)`；design §8 写 `resolve_route_target(project_id, route_result)` | 统一签名：若在 message_routing 内拿不到 db，需由调用方传入（如 `&Connection` 或 `Arc<Mutex<Connection>>`），在 design §8 与 execution-plan 中写清入参来源。 |
| **CLI fallback 未进 Todo** | design §4.2 / §4.3 保留「可选 B：CLI 作为 fallback」；execution-plan Phase 2 仅实现 HTTP，无 CLI 相关 Todo | 若首版不做 CLI：在 design §4.3 注明「首版仅实现 A（HTTP），B 留作后续」；若做：在 Phase 2 增加 2.x Todo（读配置、调 CLI、超时、解析 stdout）。 |
| **Phase 6 role 列表与仓库一致** | execution-plan 列出 frontend/backend/pm/teamlead/mobile/qa/uiux/teammate；仓库中 `role-prompts` 下 8 个 md 一致 | 无遗漏；建议在 Phase 6 注明「与 `src-tauri/.../role-prompts/*.md` 一一对应」，便于后续加角色时同步。 |

---

## 七、可观测与运维

| 问题 | 说明 | 建议 |
|------|------|------|
| **日志字段** | execution-plan 7.1 要求「无 @ 走 LLM 时 info（project_id、路由结果）；fallback 时 warn（原因）」 | 在 design §13.6 或 execution-plan 中列出建议字段（如 project_id、route_result、fallback_reason、duration_ms），便于排查与后续做指标。 |
| **成本与限流** | design §4.3 写「首版不做缓存/限流，成本与限流策略作为后续优化项」 | 保持现状即可；若希望首版可关路由降成本，确认 ENABLE_LLM_MESSAGE_ROUTING=false 时完全不走 HTTP（无隐性调用）。 |

---

## 八、与现有代码的对应关系

| 问题 | 说明 | 建议 |
|------|------|------|
| **run_id 与 project_agents.id** | 代码中 `run_id` 即 `project_agents.id`（message.rs 注释、agents 写入 project_agents.id） | design §14.4 已写「sender_project_agent_id（即 project_agents.id，与 run_id 一致）」— 无歧义；实现时用同一语义即可。 |
| **有 @ 时查无此人** | 当前 handle_incoming 对「@某人但查无此人」返回 `Err("Agent @{} not found in project")` | 按 design/execution-plan 改为：不返回 Err，标记为无有效 target，进入兜底（target = Team Lead）；在 execution-plan 3.1 或 design §14.5 注明「替换现有报错为兜底」。 |

---

## 九、建议的 Phase 0 补充项（供你勾选）

- [ ] 首版是否实现任务上下文路由（分支 B）；不实现则分支 B 留空，sender 不参与路由。
- [ ] 首版是否实现 teammate 启动时注入「当前项目成员」；确认功能开关默认值。
- [ ] 数据来源选 A（route 内单独 SQL）还是 B（agents 暴露接口）。
- [ ] 排序字段采用 `agents.created_at` 还是 `project_agents.created_at`。
- [ ] 成员列表为空时是否跳过 LLM 直接兜底。
- [ ] 接口命名统一为 `list_agents_for_routing` 或 `list_project_agents_for_routing`。
- [ ] 用户消息长度上限统一为「2000 字符」并全文档一致。
- [ ] 模型与 max_tokens/temperature 在 design 或 prompts 中定稿。

---

**总结**：三文档在「有 @ / 无 @、兜底、持锁顺序、@ 错了由 teammate 回复」等主流程上一致；主要缺口在**命名统一、数据/排序/空列表等边界、LLM 参数与解析细节、以及可选功能（任务上下文、CLI）的取舍与落点**。建议在 Phase 0 把上表与第九节的勾选项定掉，再按 execution-plan 的 Todo 执行，可减少返工。
