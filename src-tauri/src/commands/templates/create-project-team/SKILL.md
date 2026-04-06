---
name: create-project-team
description: 为项目创建开发团队，规范项目名与项目描述，生成 Team Lead 与 PM 预置角色，并创建团队配置文件
argument-hint: <project-name> <project-description> <workspace-path>
disable-model-invocation: false
user-invocable: true
---

# Create Project Team

为项目创建开发团队，预置 **Team Lead** 与 **PM** 两个角色。

## 角色与消息路由约定（与系统路由决策一致）

本系统对用户消息采用 **按意图路由**：用户不 @ 任何人时，由 message_middleware 根据问题类型自动选择回应人。创建团队时各角色的职责需与下列约定一致，以便后续路由正确：

| 用户问题类型 | 应回应的角色 | 说明 |
|-------------|-------------|------|
| **产品设计** | PM | 功能需求、产品体验、PRD、需求澄清、验收标准、优先级讨论等 |
| **进度或技术决策** | Team Lead | 排期、里程碑、架构选型、技术方案决策、跨领域协调、资源与分工 |
| **技术实现** | 对应开发 | 具体代码、接口、Bug、前端/后端/移动端实现（后续添加开发成员时，由路由选 Frontend/Backend/Mobile 等） |

- **Team Lead** 的 prompt 中应体现：负责进度、技术决策、架构与跨角色协调；无 @ 时的默认兜底角色。
- **PM** 的 prompt 中应体现：负责产品设计、需求拆分、优先级与验收；用户问产品/需求类问题时由系统路由到 PM。
- 后续若添加开发成员（如 Frontend/Backend/Mobile），其 role_type 与 prompt 应体现技术领域，便于路由到「对口开发」。

## 输入参数

- `$0` = project-name（**支持中文；原值作为项目展示名，另外会派生合法英文目录名 `team-name`**）
- `$1` = project-description（项目描述；允许是原始长文本，后续会提炼为精简摘要）
- `$2` = workspace-path（工作目录路径）

## 执行步骤

### 1. 归一化项目名与项目描述

在生成成员前，先得到两个中间变量：

- `project_name`：项目展示名。可以去掉首尾空白，但**不要**擅自改写项目含义，不要把它替换成 `team-name`、英文 slug、拼音，或额外包装成营销标题。最终 `config.json.name` 必须使用这个展示名。
- `project_description_summary`：基于 `$1` 提炼出的精简项目描述。要求优先保留以下三类信息：目标用户/使用场景、核心价值/主要能力、当前阶段/MVP 范围。
- 若 `$1` 为空、过短、只有口号式表述，需根据 `project_name` 补出一句中性的工作描述，再用于后续成员生成。
- `project_description_summary` 建议控制在 1-3 句，避免把冗长需求原文直接塞给 `generate-teammate`，否则容易让角色 prompt 失焦。

### 2. 生成 Team Lead 配置

调用 `generate-teammate` skill 生成 Team Lead：

先构造 `teamlead_options`：

- 若 `$3` 有值，则 `teamlead_options = "gender=$3"`
- 若 `$3` 为空，则不传第 4 个参数

推荐调用：

若指定了 gender：

```
/generate-teammate teamlead "{{project_name}}" "{{project_description_summary}}"
```

若未指定 gender：

```
/generate-teammate teamlead "{{project_name}}" "{{project_description_summary}}"
```

注意：`generate-teammate` 新版将可选约束收敛到第 4 个参数 `options`，**不再需要空字符串占位**。旧的位置参数调用仅用于兼容，不应作为新流程默认写法。

这会返回 Team Lead 的完整 JSON 配置（name, nickname, gender, color, prompt）。

### 3. 生成 PM 配置

调用 `generate-teammate` skill 生成 PM：

先构造 `pm_options`：

- 默认至少包含 `exclude_names={{leader_en_name}}`
- 若 `$3` 有值，再追加 `gender=$3`

推荐调用：

若指定了 gender：

```
/generate-teammate pm "{{project_name}}" "{{project_description_summary}}" "gender=$3;exclude_names={{leader_en_name}}"
```

若未指定 gender：

```
/generate-teammate pm "{{project_name}}" "{{project_description_summary}}" "exclude_names={{leader_en_name}}"
```

这里的 `exclude_names` 至少要包含步骤 2 生成出的 `leader_en_name`，让 `generate-teammate` 在生成 PM 时优先避开 Team Lead 的英文名。

这会返回 PM 的完整 JSON 配置。**注意**：PM 的 name 必须与 Team Lead 的 name 不同。

### 4. 验证人员生成质量

至少检查以下内容：

- PM 返回的 `name` 不能与 Team Lead 的 `name` 相同，也不能命中 `pm_options` 中的 `exclude_names`；若冲突则重新生成，并更新 `pm_options` 中的 `exclude_names`，直到名字唯一。
- `name` 应是自然的人名，不要出现 `TeamLead`、`PM`、`Manager`、`Leader`、项目 slug、纯角色称呼等泛化占位词。
- `nickname` 不能为空，且应是正常中文显示名。
- `prompt` 不能只是空泛的岗位说明，必须同时体现：角色职责、消息路由约定、以及当前项目的上下文（来自 `project_name` 与 `project_description_summary`）。
- 若返回的 `prompt` 与项目关系很弱，像“通用 PM/通用 Team Lead 模板”而没有落到当前项目，就重新生成一次，不要直接写入最终团队配置。

不要继续沿用旧版 `"" "$3"` 空字符串占位写法；新版优先通过 `options` 传递 `gender` 与 `exclude_names`，稳定性更高。

### 5. 生成 team-name（合法文件夹名）

将项目名转换为合法文件夹名：
- 转小写
- 空格替换为 `-`
- 移除非法字符（`/:?*"<>|`）
- 连续短横线合并为一个
- 不能有中文字符（可以把中文变英文，或者转拼音）
- 结果不能为空；若清洗后为空，回退为 `project-team`
- `team-name` 仅用于文件夹路径与 `cwd`，**不要**拿它替换顶层 `project_name`

示例：
- "My Project 123!" → `my-project-123`
- "AI Agent 🤖" → `ai-agent`

### 6. 创建项目代码目录

在 `$2`（workspace-path）下创建项目代码目录：

```bash
mkdir -p "$2/{{team-name}}"
```

例如：`/Users/admin/Workspace/my-project/my-project`

后续所有项目文件都放在这个目录下。

### 7. 创建团队配置文件

创建目录并写入 config.json（放在 **用户选择的工作目录** `$2` 下的 `.claude/teams/`，与步骤 6 的项目代码目录同根，便于随项目迁移；**不要**写 `~/.claude/...`）：

```bash
mkdir -p "$2/.claude/teams/{team-name}" 2>/dev/null
mkdir -p "$2/.claude/tasks/{team-name}" 2>/dev/null
```

config.json 路径：`$2/.claude/teams/{team-name}/config.json`（`$2` 为调用本 skill 时传入的 workspace-path 绝对路径）

config.json 内容（**必须包含两个成员**：Team Lead 与 PM，且每个成员都要显式写 `role_type`）：

```json
{
  "name": "{{project_name}}",
  "description": "{{project_description_summary}}｜团队：Team Lead {{leader_en_name}}, PM {{pm_en_name}}",
  "createdAt": $(date +%s000),
  "leadAgentId": "{{leader_en_name}}@{{project_name}}",
  "leadSessionId": "{{uuid}}",
  "configPath": "{{config_json_file_path}}",
  "members": [
    {
      "agentId": "{{leader_en_name}}@{{project_name}}",
      "name": "{{leader_en_name}}",
      "nickname": "{{leader_zh_name}}",
      "gender": "{{leader_gender}}",
      "agentType": "general-purpose",
      "color": "{{leader_color}}",
      "model": "",
      "role_type": "teamlead",
      "prompt": "{{lead_prompt}}",
      "joinedAt": $(date +%s000),
      "tmuxPaneId": "",
      "cwd": "$2/{{team-name}}",
      "subscriptions": []
    },
    {
      "agentId": "{{pm_en_name}}@{{project_name}}",
      "name": "{{pm_en_name}}",
      "nickname": "{{pm_zh_name}}",
      "gender": "{{pm_gender}}",
      "agentType": "general-purpose",
      "color": "{{pm_color}}",
      "model": "",
      "role_type": "pm",
      "prompt": "{{pm_prompt}}",
      "joinedAt": $(date +%s000),
      "tmuxPaneId": "",
      "cwd": "$2/{{team-name}}",
      "subscriptions": []
    }
  ]
}
```

其中：
- `project_description_summary` 来自步骤 1 对项目描述的提炼结果
- `leader_en_name`、`leader_zh_name`、`leader_gender`、`leader_color`、`lead_prompt` 来自步骤 2 生成的 Team Lead 配置
- `pm_en_name`、`pm_zh_name`、`pm_gender`、`pm_color`、`pm_prompt` 来自步骤 3 生成的 PM 配置

## 输出格式（**必须遵守，否则 Vibe Agent Team 无法写入成员**）

应用会解析 **Claude Code 的标准输出**。你**必须**将完整 team config JSON 放在 Markdown 代码块中输出，格式如下：

- 第一行：` ```json `（三个反引号 + json + 换行）
- 接下来：完整的 team config JSON
- 最后一行：` ``` `（三个反引号 + 换行）

**要求**：
1. 整个 stdout **只能包含这一个代码块**，不要在代码块前后输出任何说明文字、表格或「团队创建成功」类总结。
2. JSON 必须与上文 `config.json` 结构一致，含 `name`、`description`、`createdAt`、`leadAgentId`、`members` 数组（含两个成员：Team Lead 与 PM）等字段。
3. `name` 使用项目展示名 `project_name`；`description` 使用精简后的 `project_description_summary`，不要把整段原始需求无差别塞进去。
4. `generate-teammate` 返回的 Team Lead / PM JSON 只用于中间计算，**不要**把这些中间代码块直接输出到最终 stdout。

**禁止**：
- 不要输出纯 JSON（无 markdown 包裹）
- 不要在代码块前后添加任何文字
- 不要输出 `date` 命令的原始输出
- 不要把 Team Lead / PM 的中间 JSON 代码块拼接到最终输出里

若输出违反本节约定，用户界面会出现「Could not find JSON in skill output」且成员数为 0。

## 注意事项

- team-name 必须是合法的文件夹名称
- 顶层 `name` 使用项目展示名；`team-name` 只用于目录与 `cwd`
- `project_description_summary` / `project-context-summary` 应先由原始 `project-description` 提炼而来，再用于成员生成与团队描述
- **PM 的 name（英文）必须与 Team Lead 的 name 不同**
- 每个 member 必须带 `role_type` 字段（"teamlead" 或 "pm"）
- 确保返回 JSON 格式正确（无尾随逗号）
- 时间戳使用 `$(date +%s000)` 生成，不要单独执行 date 命令
- workspace-path 使用调用时传入的实际路径
- 各角色 prompt 需体现上文「角色与消息路由约定」，并能看出当前项目背景，以便系统按用户问题类型（产品→PM、进度/决策→Team Lead、技术→开发）正确路由
