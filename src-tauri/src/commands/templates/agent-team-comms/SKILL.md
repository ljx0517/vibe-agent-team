---
name: agent-team-comms
description: 跨 Agent 团队通信协议。当 Agent 需要向同项目其他 Agent 寻求帮助、委派任务、或升级问题时使用。支持前端 Agent @后端 Agent 询问接口、PM Agent @开发 Agent 分配任务、任意 Agent @其他 Agent 请求协作。Use when an agent needs to delegate, escalate, or collaborate with other agents in the same project team.
---

# Agent 团队通信协议

## @mention 语法

项目内 Agent 可通过两种方式相互通信：

```
@AgentName 你的消息内容
@uuid-run-id:你的消息内容
```

**格式选择：**
- `@AgentName`：按 Agent 名称路由（需确保名称唯一，**大小写敏感**）
- `@uuid:消息`：精确路由到指定进程，适合高确定性场景

**无 @mention 时**：消息默认路由给团队的 TeamLead。

> ✅ **自动启动**：目标 Agent 未运行时，系统会自动将其启动，稍等片刻后消息自动转发，无需手动干预。

---

## 向人类用户收集选择题（项目聊天）

当你需要**用户在聊天界面里点选选项**（而非仅阅读 Markdown）时，在 Vibe Agent Team 中应使用 **`AskUserQuestion`** 工具，传入结构化 `questions` / `options`。  
**不要**用 GFM 任务列表（`- [ ]`）或纯 `A. B. C.` 文字代替——前端会将 Markdown 渲染为只读内容，复选框不可提交。  
与 Agent 同事用 `@mention` 协作；与**人类**确认范围/优先级/技术偏好时，用 `AskUserQuestion` 收集答案。

---

## 团队角色与通信矩阵

| 发起方 | 目标 | 典型场景 |
|-------|------|---------|
| Frontend Agent | Backend Agent | 接口问题、数据结构确认、API 联调 |
| Backend Agent | Frontend Agent | API 变更通知、部署就绪 |
| PM Agent | 任意 Dev Agent | 任务分配、优先级调整、需求澄清 |
| 任意 Agent | PM Agent | 阻塞升级、范围确认、资源申请 |
| 任意 Agent | TeamLead | 架构决策、跨领域协调（无需 @mention）|

---

## 消息结构模板

### 1. 请求帮助（Ask for Help）

```
@TargetAgentName

**问题类型**：[接口/逻辑/需求/阻塞]
**上下文**：简要描述当前在做什么
**具体问题**：
  - 遇到的现象：...
  - 期望的行为：...
  - 已尝试的方案：...
**紧急程度**：[阻塞/高/中/低]
```

### 2. 任务委派（Delegate Task）

```
@TargetAgentName

**任务**：[一句话说明]
**背景**：[为什么需要这个任务]
**验收标准**：
  - [ ] 条件 1
  - [ ] 条件 2
**截止**：[ASAP / 本轮迭代 / 下个里程碑]
```

### 3. 问题升级（Escalate Blocker）

```
@PM  (或 @TeamLead)

**阻塞类型**：[依赖缺失 / 需求不清 / 技术债 / 外部依赖]
**影响范围**：当前阻塞任务描述
**已做尝试**：...
**需要的支持**：...
```

### 4. 接口协作（API Contract — Frontend ↔ Backend）

```
@BackendDeveloper

**接口**：[HTTP方法] [路径]
**问题**：
  - 请求体：{ ... }
  - 实际响应：{ ... }
  - 期望响应：{ ... }
**文档参考**：[API 文档链接或片段]
**复现步骤**：...
```

---

## 响应规范

当你收到 @mention 消息时：

1. **优先响应**：@mention 优先于当前任务，除非当前任务处于关键不可中断阶段
2. **明确确认**：先确认收到，再给出解答或预计回复时间
3. **结构化回复**：针对对方的问题点逐条回应
4. **继续追踪**：若无法立即解决，说明下一步行动和预计时间
5. **关闭循环**：解决后明确告知对方"已解决，请确认"

**回复示例：**
```
已收到你的请求，关于 POST /api/users 接口：
- 原因：该接口尚未部署到当前环境，仅在 staging 可用
- 解决方案：请改用 /api/v2/users，已在所有环境部署
- 文档更新：我会同步更新 API 文档
请确认是否解决了你的问题。
```

---

## 自动升级规则

遇到以下情况，主动 @mention 对应 Agent：

| 情况 | 升级目标 |
|-----|---------|
| 接口返回非预期结果超过 2 次尝试 | `@BackendDeveloper` |
| 前端需求变更影响接口设计 | `@PM` + `@BackendDeveloper` |
| 任务范围超出当前 Agent 职责 | `@PM` |
| 发现对其他 Agent 工作有影响的 Bug | 相关 Agent + `@PM` |
| 技术方案决策需要跨团队对齐 | `@TeamLead` |

---

## 多方会话（Group Mention）

目前不支持同时 @mention 多人。需多方协调时：

1. 先 @mention 优先级最高的 Agent
2. 在消息中说明"需要同步知会 @OtherAgent"
3. 收到回复后，再单独 @mention 第二个 Agent，附上前一轮对话摘要

---

## 参考链接

- 详细团队角色定义：[team-roles.md](team-roles.md)
- 完整通信示例：[examples.md](examples.md)
- Git 协作工作流规范：[git-workflow.md](git-workflow.md)
