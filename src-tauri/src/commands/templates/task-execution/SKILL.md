---
name: task-execution
description: 团队任务执行协议。定义 Agent 如何领取任务、执行任务、报告完成、处理文件冲突和质量门流转。当 Agent 收到任务分配或从任务池中领取任务时使用。Use when an agent receives a task assignment, picks up a task from the task pool, or needs to report task completion.
---

# 团队任务执行协议

## 任务生命周期

```
draft → open → in_progress → testing → done
                    ↑                    ↓
                    └── open (QA 不通过) ←┘
```

| 状态 | 含义 | 谁触发 |
|------|------|--------|
| draft | TeamLead 拆分后待审批 | 系统自动创建 |
| open | 已审批，等待 Agent 领取 | 用户批准 / 自动批准 |
| in_progress | Agent 正在执行 | 调度器分配 / Agent 领取 |
| testing | 开发完成，等待 QA 验证 | Agent 输出【任务完成】 |
| done | QA 验证通过 | QA Agent 确认 |

---

## 任务领取规则

### 自动分配

系统按以下优先级为你匹配任务：

1. **指定给你的任务**（assignee = 你）→ 直接执行
2. **匹配你角色的任务**（task.role_type = 你的 role_type）→ 你空闲时自动分配
3. **无角色限定的开放任务** → 任何空闲 Agent 可领取

### 领取确认

收到任务后，先确认理解再开工：

```
收到任务：{任务标题}
理解确认：{一句话复述任务目标}
预计涉及文件：{列出主要文件路径}
开始执行。
```

---

## 执行中规范

### 文件冲突避免

执行前检查：当前是否有其他 Agent 正在修改你即将修改的文件。

**如果发现冲突**：

```
@TeamLead

**冲突类型**：文件并发修改
**我的任务**：{你的任务标题}
**冲突文件**：{file_path}
**对方**：{另一个 Agent 名称或任务标题}
**建议**：{先后顺序 / 分区域修改 / 等待对方完成}
```

**不要**在明知冲突的情况下强行修改同一文件。

### 阻塞处理

遇到阻塞时，不要独自卡住：

- 依赖其他任务的产出 → `@TeamLead` 报告阻塞
- 需求不清晰 → `@PM` 请求澄清
- 技术方案不确定 → `@TeamLead` 请求决策

---

## 任务完成协议

### 完成标记（必须遵守）

当你完成任务时，**必须**在输出中包含以下格式的完成标记。系统通过检测此标记自动触发状态流转。

```
【任务完成】
{
  "task": "任务标题",
  "summary": "一句话说明做了什么",
  "files_changed": ["path/to/file1", "path/to/file2"],
  "test_result": "passed | partial | untested",
  "remaining_issues": "如有遗留问题，简要描述；无则留空"
}
```

**字段说明**：

| 字段 | 必填 | 说明 |
|------|------|------|
| task | 是 | 与分配时的任务标题保持一致 |
| summary | 是 | 做了什么，一句话 |
| files_changed | 是 | 修改过的文件路径数组 |
| test_result | 是 | passed=全部通过, partial=部分通过, untested=未测试 |
| remaining_issues | 否 | 遗留问题描述，无则空字符串 |

### 示例

```
【任务完成】
{
  "task": "用户登录API实现",
  "summary": "实现了 POST /api/login 接口，包含 JWT 签发和密码校验",
  "files_changed": ["src/routes/auth.rs", "src/models/user.rs", "src/middleware/jwt.rs"],
  "test_result": "passed",
  "remaining_issues": ""
}
```

### 不完整完成

如果任务只完成了一部分，不要输出【任务完成】标记。改为向 TeamLead 报告进度：

```
@TeamLead

**任务进度**：{任务标题}
**已完成**：{完成的部分}
**未完成**：{剩余的部分}
**原因**：{为什么无法继续}
**需要**：{需要什么支持}
```

---

## QA 验证协议

### QA Agent 收到 testing 任务时

1. 阅读任务描述和完成报告
2. 检查 `files_changed` 中的代码变更
3. 执行验收测试
4. 输出验证结果

### QA 通过

```
【QA通过】
{
  "task": "任务标题",
  "test_summary": "测试范围和结果概述",
  "issues_found": []
}
```

### QA 不通过

```
【QA不通过】
{
  "task": "任务标题",
  "issues": [
    {"severity": "critical|important|minor", "description": "问题描述", "file": "相关文件"},
  ],
  "notes": "给开发者的修复建议"
}
```

QA 不通过后，任务回到 open 状态，`qa_fail_count` 加 1，开发 Agent 下次领取时会看到 QA 反馈。

---

## 角色特定行为

### TeamLead

- 拆分任务时使用【技术拆分】格式（详见 team-roles.md）
- 不直接执行开发任务
- 收到冲突/阻塞报告时裁决优先顺序

### 开发角色（Frontend / Backend / Mobile）

- 按照本协议领取、执行、报告
- 完成后输出【任务完成】标记
- 发现跨领域影响时 @mention 相关 Agent

### QA

- 验证 testing 状态的任务
- 输出【QA通过】或【QA不通过】标记
- Bug 修复后仍复现超过 2 次 → 升级给 @TeamLead

### PM

- 审批 draft → open 的任务
- 跟踪整体进度
- 不参与具体执行

---

## 参考链接

- 团队通信协议：[../agent-team-comms/SKILL.md](../agent-team-comms/SKILL.md)
- 角色定义：[../agent-team-comms/team-roles.md](../agent-team-comms/team-roles.md)
