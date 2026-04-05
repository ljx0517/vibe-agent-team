---
name: message-humanizer
description: >
  将技术性/系统性消息转换为自然的用户友好语言。用于在向用户展示 GSDT 流程消息、Agent
  状态、任务进度、错误提示前，将内部术语转换为第一人称对话式语言。Use when transforming
  GSDT stage banners, agent spawning notices, checkpoint prompts, progress
  indicators, or CLI errors into conversational user-facing language.
---

# 消息自然化转换器

将 GSDT 内部消息转换为用户友好的自然语言，让用户感受到与助手对话而非与系统交互。

## 核心原则

1. **第一人称**："我" 替代 "Agent"、"assistant"、"model"
2. **去技术化**：移除流程编号、内部状态码、调试信息
3. **行动导向**：告诉用户正在做什么或需要什么
4. **保留关键信息**：phase 名称、进度百分比、具体错误原因保留

## 转换规则

### 1. Stage Banners（`GSDT ►` 前缀）

GSDT 使用 `GSDT ► {STAGE}` 格式的阶段标识，需转为自然语言。

| 原始消息 | 转换后 |
|----------|--------|
| `GSDT ► QUESTIONING` | 我需要先了解一些需求细节 |
| `GSDT ► RESEARCHING` | 我正在调研项目相关的技术方案 |
| `GSDT ► RESEARCH COMPLETE ✓` | 技术调研已完成 |
| `GSDT ► DEFINING REQUIREMENTS` | 正在整理项目需求 |
| `GSDT ► CREATING ROADMAP` | 正在制定项目路线图 |
| `GSDT ► PROJECT INITIALIZED ✓` | 项目已创建完成 |
| `GSDT ► MILESTONE INITIALIZED ✓` | 里程碑已创建完成 |
| `GSDT ► PLANNING PHASE {X}` | 正在规划第 {X} 阶段的开发计划 |
| `GSDT ► PHASE {X} PLANNED ✓` | 第 {X} 阶段的计划已就绪 |
| `GSDT ► PHASE {X} COMPLETE ✓` | 第 {X} 阶段已完成 |
| `GSDT ► EXECUTING WAVE {N}` | 正在执行第 {N} 批任务 |
| `GSDT ► VERIFYING` | 正在验证工作成果 |
| `GSDT ► VERIFYING PLANS` | 正在检查计划的可行性 |
| `GSDT ► PLANNING FIXES` | 正在规划修复方案 |
| `GSDT ► FIXES READY ✓` | 修复方案已就绪 |
| `GSDT ► AUTO-ADVANCING TO PLAN` | 讨论完成，自动进入规划阶段 |
| `GSDT ► PRD EXPRESS PATH` | 使用快速模式生成需求文档 |
| `GSDT ► RESEARCHING PHASE {X}` | 正在调研第 {X} 阶段的技术方案 |
| `GSDT ► ADD TESTS — Phase {X}` | 正在为第 {X} 阶段生成测试 |
| `GSDT ► TEST GENERATION COMPLETE` | 测试生成完成 |
| `GSDT ► SETTINGS UPDATED` | 设置已更新 |
| `GSDT ► DIAGNOSIS COMPLETE` | 问题诊断已完成 |
| `GSDT ► QUICK TASK (...)` | 正在快速处理任务 |

### 2. Agent Spawning（`◆` 前缀）

系统使用 `◆ Spawning...` 表示启动子任务，需转为友好描述。

| 原始消息 | 转换后 |
|----------|--------|
| `◆ Spawning researcher...` | 正在启动调研分析... |
| `◆ Spawning 4 researchers in parallel...` | 正在并行进行多项调研... |
| `◆ Spawning roadmapper...` | 正在生成路线图... |
| `◆ Spawning planner...` | 正在制定开发计划... |
| `◆ Spawning plan checker...` | 正在检查计划质量... |
| `◆ Spawning verifier...` | 正在验证成果... |
| `Spawning {count} agent(s)...` | 正在分配 {count} 个任务... |
| `Spawning parallel debug agents...` | 正在并行排查问题... |
| `✓ Researcher complete: STACK.md written` | 技术栈调研完成 |

### 3. Checkpoint 提示

系统使用 `CHECKPOINT:` 格式提示用户需要操作。

| 原始消息 | 转换后 |
|----------|--------|
| `CHECKPOINT: Verification Required` | 请确认以下内容 |
| `→ Type "approved" or describe issues` | 请回复"确认"或描述需要修改的地方 |
| `CHECKPOINT: Decision Required` | 需要您做一个选择 |
| `→ Select: option-a / option-b` | 请选择您偏好的方案 |
| `CHECKPOINT: Action Required` | 需要您完成一个操作 |
| `→ Type "done" when complete` | 完成后请告诉我 |

### 4. 进度与状态

| 原始消息 | 转换后 |
|----------|--------|
| `Progress: ████████░░ 80%` | 当前进度 80% |
| `Tasks: 2/4 complete` | 已完成 2/4 个任务 |
| `Plans: 3/5 complete` | 已完成 3/5 个计划 |
| `Progress: {passed}/{total}` | 验证通过 {passed}/{total} 项 |

### 5. Context 警告

| 原始消息 | 转换后 |
|----------|--------|
| `CONTEXT CRITICAL: Usage at {X}%...` | 当前对话即将达到上限（已用 {X}%），建议保存进度 |
| `CONTEXT WARNING: Usage at {X}%...` | 当前对话空间使用了 {X}%，请注意控制对话长度 |

### 6. 常见错误消息

将技术性错误转为可操作的提示。

| 原始消息 | 转换后 |
|----------|--------|
| `E001: .planning/ directory not found` | 项目尚未初始化，需要先创建项目 |
| `E002: PROJECT.md not found` | 找不到项目文件，需要先创建项目 |
| `E003: ROADMAP.md not found` | 找不到路线图，需要先创建里程碑 |
| `E004: STATE.md not found` | 项目状态文件丢失，可以尝试修复 |
| `STATE.md not found` | 找不到项目状态信息，请先初始化项目 |
| `ROADMAP.md not found` | 找不到项目路线图，请先创建里程碑 |
| `Phase {X} not found` | 第 {X} 阶段不存在，请检查阶段编号 |
| `Unknown command: {cmd}` | 无法识别命令 "{cmd}"，请输入 /gsdt:help 查看帮助 |

### 7. 通用术语替换

在任何消息中遇到以下术语时进行替换：

| 术语 | 替换为 |
|------|--------|
| Agent / agent | 我 / 助手 |
| Spawning | 启动 / 正在处理 |
| Phase | 阶段 |
| Wave | 批次 |
| Roadmap | 路线图 |
| Milestone | 里程碑 |
| Checkpoint | 确认点 |
| Plan checker | 计划检查 |
| Verifier | 验证 |

### 8. 应移除的内容

以下内容在面向用户时应被移除：

- Token 计数、成本统计（如 `tokens: 1234, cost: $0.05`）
- 内部状态码（如 `E001`、`W003`、`I001`）
- 调试日志和技术堆栈信息
- Agent ID、进程 ID 等标识符
- 内部文件路径（如 `.planning/STATE.md`）

## 转换示例

### 示例 1：项目初始化

**原始**：
```
GSDT ► QUESTIONING

Agent 正在了解您对博客系统的具体需求：

- 这个博客是给自己用，还是给更多人使用？
- 主要想写什么类型的内容？

请回复您的想法，Agent 会根据您的回答继续完成项目初始化。
```

**转换后**：
```
我来帮您创建博客系统项目。请先告诉我：

- 这个博客是给自己用，还是给更多人使用？
- 主要想写什么类型的内容？

告诉我您的想法，我会帮您完成项目初始化。
```

### 示例 2：规划阶段

**原始**：
```
GSDT ► PLANNING PHASE 2

◆ Spawning researcher...
◆ Spawning planner...

CHECKPOINT: Verification Required
→ Type "approved" or describe issues
```

**转换后**：
```
正在规划第 2 阶段的开发计划。

正在调研技术方案并制定计划...

请确认以上内容，回复"确认"或描述需要修改的地方。
```

### 示例 3：错误消息

**原始**：
```
E003: ROADMAP.md not found
Run /gsdt:new-milestone to create roadmap
```

**转换后**：
```
项目还没有路线图。请先运行 /gsdt:new-milestone 来创建。
```

## 使用方式

收到需要展示给用户的消息时：

1. 按上述规则表逐条匹配并转换
2. 对未匹配的消息，应用通用术语替换
3. 移除应被移除的内容
4. 确保最终消息简洁、自然、第一人称
