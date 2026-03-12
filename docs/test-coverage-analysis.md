# 57 个 Lib 测试覆盖范围分析

**结论**：当前测试**偏重解析/工具与部分核心分支**，对**调度、任务生命周期、消息完整链路和进程注册**覆盖不足，整体**不全面**。适合作为「关键路径单元测试」基础，再按优先级补缺口。

---

## 1. 已有覆盖（按模块）

| 模块 | 测试数 | 覆盖内容 |
|------|--------|----------|
| **process/registry** | 4 | `has_teammate_busy`（空/主进程/subagent/主+subagent） |
| **commands/message_middleware** | 10 | `parse_message_target`（@run_id、@用户名、无 @）；`project_agent_id_for_lookup`（主进程/subagent 解析）；`find_active_task`（按 session_id 查 subagent、按 assignee 查主进程、错误 status） |
| **commands/teammate** | 1 | `TASK_SUBAGENT_RUN_ID_PREFIX` 与 run_id 格式 |
| **commands/task_parser** | 6 | 技术拆分解析：mention→role_type、parse_task_line（有/无依赖、多依赖）、parse_full_message、无 marker 返回空 |
| **commands/name_generator** | 4 | 随机英文名、按性别、合法文件夹名、随机颜色 |
| **commands/storage** | 10 | find_json_in_output、parse_team_members_from_output（多种情况）、ensure_teamlead_and_pm（补 PM/补 TL/两者都有） |
| **commands/claude** | 9 | `get_project_path_from_sessions`（多种 JSONL/cwd 场景） |
| **protocol/types** | 3 | permission_mode、cli_message 序列化、can_use_tool_request |
| **protocol/client** | 4 | approval 请求创建、deny_all/allow_all/rule_based client |
| **protocol/peer** | 2 | permission_mode、control_response 序列化 |
| **approvals/manager** | 3 | default_config、auto_mode、tool_check |
| **approvals/service** | 2 | deny_all/allow_all service、approval_mode |
| **checkpoint/state** | 1 | checkpoint state 生命周期 |

合计约 **57 个** lib 测试，主要集中在：**解析与格式化、子串/run_id 约定、存储与协议**。

---

## 2. 明显缺口（高价值、可测）

- **task_scheduler**
  - 无测试。`is_teammate_busy` 仅为 registry 的薄封装，可保留现状；但 **Phase1/Phase2 分配逻辑**（选人、冲突、DB 更新、session_id 写入）可用内存 DB + mock registry 做单元测试。
- **commands/tasks**
  - 无测试。`read_task`、状态流转、`interrupt_task` 中「按 session_id vs assignee 选杀进程」的逻辑可用内存 DB + 假 registry 覆盖。
- **commands/agents**
  - 无测试。表结构、迁移、agent/project_agent CRUD 的纯 DB 部分适合用内存 DB 单测。
- **commands/message**
  - 无测试。若有纯函数（如解析、校验），可单测；依赖 Tauri/前端的部分适合集成或 E2E。
- **message_middleware 完整链路**
  - 已有 `find_active_task`、`project_agent_id_for_lookup`；**handle_incoming 路由、handle_outgoing 写库/转发、handle_task_markers（【任务完成】/【QA通过】/【QA不通过】）** 未直接测，可考虑用内存 DB + 假 registry 做集成式单测。
- **checkpoint**
  - 仅 state 有 1 个生命周期测试；**checkpoint/manager、checkpoint/storage** 无测试。

---

## 3. 难以单测或适合集成测的部分

- **teammate.rs**：`start_teammate_agent_core`、`start_task_subagent` 会真实 spawn 进程，单测成本高；可用**集成测试**（或 mock 子进程）验证「起停 + 首次消息」。
- **process/registry**：`register_teammate_agent`、`send_to_process_async`、`kill_process` 等依赖真实 Child/stdin，适合**集成或少量端到端**；当前仅对 `has_teammate_busy` 做了纯逻辑单测，合理。
- **agent_backend、claude_binary、web_server**：强依赖外部进程或 I/O，更适合集成/E2E 或人工场景。

---

## 4. 集成测试现状

- **tests/integration/project_creation_test.rs**：约 10 个测试跑（2 个 ignore），覆盖 DB schema、项目创建、workspace、skill 文件等，**不覆盖** task 分配、subagent、消息路由。

---

## 5. 建议优先级（补全方向）

1. **高**：**task_scheduler** 的分配逻辑（内存 DB + 假 registry，不真正起进程），保证「谁忙、谁被分配、session_id 是否正确」。
2. **高**：**tasks.rs** 中 `interrupt_task` 与状态更新（尤其是 session_id 为 subagent run_id 时杀对进程）的单元/小集成测试。
3. **中**：**message_middleware** 的 handle_task_markers（【任务完成】/【QA通过】/【QA不通过】）用内存 DB + 固定 payload 测状态与 DB 变更。
4. **中**：**agents** 的 DB 初始化与 CRUD（若存在纯函数或可隔离的 DB 层）。
5. **低**：checkpoint manager/storage、message 解析/校验等，按改动频率和风险再补。

---

## 6. 一句话总结

- **57 个测试** 对 **解析、run_id 约定、存储工具、协议与审批** 覆盖较好，对 **任务调度、任务状态与中断、消息完整链路** 覆盖不足。
- 若目标为「主进程 + subagent + 任务流」稳定可靠，建议优先补 **task_scheduler** 与 **tasks** 的单元/小集成测试，再视需要补 **message_middleware** 的 markers 与 **agents** 的 DB 层。

---

*author: Jaxon | 基于当前 src 与 tests 目录整理*
