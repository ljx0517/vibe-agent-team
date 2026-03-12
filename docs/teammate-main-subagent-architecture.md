# Teammate 主进程 + Subagent 架构

**约定**：每个 teammate 对应一个**主进程**；由该 teammate（主进程）**管理**其 subagent，由 subagent 负责执行 task。主进程持续接收其他输入（用户消息、@、系统通知、暂停/取消等），不因 task 执行而阻塞。

---

## 1. 角色划分

| 角色 | 职责 | 输入来源 |
|------|------|----------|
| **主进程（Teammate）** | 收件箱 + 协调：接收所有发给该 teammate 的消息，处理非 task 输入（聊天、@、中断指令）；**管理** subagent（派发 task、接收结果、取消等） | 用户/系统/其他成员 → 经 message_middleware 路由到本 teammate |
| **Subagent** | 执行**单次 task**：接收 task 内容，跑完一轮或多轮直到完成/失败/被取消；结果回传给主进程或后端 | 仅由主进程（或调度器按约定）派发的 task |

---

## 2. 行为要点

- **一个 teammate = 一个主进程**：主进程常驻（按需启动），run_id 与 `project_agent_id` 对应，用于接收「发给该成员」的所有消息。
- **Task 不直接进主进程**：调度器分配 task 给某 teammate 时，不把 task 消息发到主进程 stdin，而是由**主进程**（或后端按协议）为该 task 启动/分配一个 **subagent**，task 只发给 subagent。
- **主进程始终可读 stdin**：因不执行 task 本身，主进程可一直处理新消息（其他输入），例如用户说「先停掉当前任务」时，主进程能立即收到并决定通知/终止对应 subagent。

---

## 3. 与现有组件的对应关系

- **主进程**：即当前 `start_teammate_agent_core` 启动的、以 `project_agent_id` 注册的进程；后续需区分「只收非 task 消息」与「不接收调度器下发的 task 直连」。
- **Subagent**：新概念，需在 backend 支持「为某 teammate 启动 task 子进程」、独立 run_id（如 `{project_agent_id}:task:{task_id}`）、生命周期与结果回传（含取消）。
- **调度器**：分配 task 时，改为通知主进程「你有新 task」或由主进程轮询/订阅，由主进程决定派发给自己的 subagent；或由后端按协议代主进程启动 subagent 并注入 task（实现时二选一或组合）。

---

## 4. 已实现要点（当前代码）

- **调度器**：分配 task 时调用 `start_task_subagent`，run_id = `task:{project_agent_id}:{task_id}`，任务行写入 `session_id = run_id`；空闲判断用 `registry.has_teammate_busy(project_agent_id)`（主进程或任意 subagent 在跑即视为忙）。
- **Subagent 退出**：按 `session_id = run_id` 找到任务，正常退出→状态流转（in_progress→testing / testing→完成）并触发后续分配；崩溃→计次并回 open/testing，无重启。
- **主进程退出**：仅处理 `session_id IS NULL OR session_id = project_agent_id` 的任务，避免误匹配 subagent 任务。
- **中断**：`interrupt_task` 优先对 `session_id`（subagent run_id）发 SIGINT，否则对 assignee_project_agent_id。
- **消息与任务标记**：`find_active_task` 对 run_id 以 `task:` 开头时按 session_id 查任务；subagent 输出【任务完成】/【QA通过】等仍经 message_middleware 更新任务状态。

---

## 5. 后续可细化

- **并发**：当前同一 teammate 同时仅一个 subagent（串行）；若允许多 task 并行，需放宽 has_teammate_busy 或引入队列。
- **结果回传**：subagent 完成后可考虑给主进程发摘要消息，便于在对话中回复。

---

*文档版本：1.1 | author: Jaxon*
