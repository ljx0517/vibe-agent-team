---
name: create-project-team
description: 为项目创建开发团队，生成 Team Lead 与 PM 预置角色，创建团队配置文件
argument-hint: <project-name> <project-description> <workspace-path> [gender]
disable-model-invocation: true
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

- `$0` = project-name（项目名称）
- `$1` = project-description（项目描述）
- `$2` = workspace-path（工作目录路径）
- `$3` = gender（可选，指定性别：男/女，不指定则随机）

## 执行步骤

### 1. 随机生成 Team Lead 人名

使用 Rust 命令 `name_generator` 模块生成随机人名（用于 Team Lead）。

**方式一：通过 Tauri 命令调用（推荐）**
```bash
tauri invoke random_english_name -- '{"gender": "男"}'
```

**方式二：使用内置列表（备用）**

如果无法调用 Tauri，从以下列表中根据 `$3` 参数选择：
- `$3` = "男" → 从男性名字列表随机选择
- `$3` = "女" → 从女性名字列表随机选择
- `$3` 为空 → 从全部名字随机选择

| 中文 | 英文 | 性别 |
| --- | --- | --- |
| 奥利佛 | Oliver | 男 |
| 詹姆斯 | James | 男 |
| 威廉 | William | 男 |
| 本杰明 | Benjamin | 男 |
| 卢卡斯 | Lucas | 男 |
| 亨利 | Henry | 男 |
| 亚历山大 | Alexander | 男 |
| 伊森 | Ethan | 男 |
| 丹尼尔 | Daniel | 男 |
| 马修 | Matthew | 男 |
| 约瑟夫 | Joseph | 男 |
| 大卫 | David | 男 |
| 塞缪尔 | Samuel | 男 |
| 瑞安 | Ryan | 男 |
| 内森 | Nathan | 男 |
| 克里斯托弗 | Christopher | 男 |
| 安德鲁 | Andrew | 男 |
| 约书亚 | Joshua | 男 |
| 杰克 | Jack | 男 |
| 托马斯 | Thomas | 男 |
| 查尔斯 | Charles | 男 |
| 康纳 | Connor | 男 |
| 塞巴斯蒂安 | Sebastian | 男 |
| 亚当 | Adam | 男 |
| 朱利安 | Julian | 男 |
| 加布里埃尔 | Gabriel | 男 |
| 迪伦 | Dylan | 男 |
| 卢克 | Luke | 男 |
| 索菲亚 | Sophia | 女 |
| 艾玛 | Emma | 女 |
| 奥利维娅 | Olivia | 女 |
| 伊莎贝拉 | Isabella | 女 |
| 艾娃 | Ava | 女 |
| 米娅 | Mia | 女 |
| 夏洛特 | Charlotte | 女 |
| 阿米莉亚 | Amelia | 女 |
| 哈珀 | Harper | 女 |
| 伊芙琳 | Evelyn | 女 |
| 索菲 | Sophie | 女 |
| 格蕾丝 | Grace | 女 |
| 克洛伊 | Chloe | 女 |
| 维多利亚 | Victoria | 女 |
| 莱利 | Riley | 女 |
| 阿里亚 | Aria | 女 |
| 莉莉 | Lily | 女 |
| 奥罗拉 | Aurora | 女 |
| 佐伊 | Zoey | 女 |
| 佩内洛普 | Penelope | 女 |
| 莱拉 | Layla | 女 |
| 斯嘉丽 | Scarlett | 女 |
| 塞奇 | Sage | 女 |
| 维奥莱特 | Violet | 女 |
| 鲁比 | Ruby | 女 |
| 弗洛拉 | Flora | 女 |
| 珀尔 | Pearl | 女 |
| 艾瑞斯 | Iris | 女 |
| 杰德 | Jade | 女 |
| 锡达 | Cedar | 女 |

### 2. 随机生成 PM 人名（与 Team Lead 不同名）

再生成一个人名用于 PM。**必须与 Team Lead 的英文名不同**：若与步骤 1 重名，则重新从列表中随机一次，直到得到不同名字。

### 3. 生成 Team Lead Prompt

为 Team Lead 角色生成适合 project-name、project-description 的 prompt：角色是 Team Lead，能力包含 Software Architect、Devil's Advocate、产品思维与经验。**职责需与消息路由约定一致**：负责进度、排期、技术决策、架构选型、跨领域协调；用户问「进度」或「技术决策」类问题时，系统会将消息路由给 Team Lead。若是女性角色偏产品一些，男性偏技术一些。

### 4. 生成 PM Prompt

**说明**：执行本 skill 之前，系统会在本目录（与 SKILL.md 同目录，即 `.claude/skills/create-project-team/`）下生成 `pm-role-prompt.md`，内容与项目内 role-prompts/pm.md 一致。请读取该文件内容作为 PM 的 `prompt` 字段。若该文件不存在，则写一段与「需求拆分、优先级协调、验收标准、与 TeamLead 协作边界」相关的简短职责描述。**职责需与消息路由约定一致**：用户问「产品设计、需求、体验、PRD」类问题时，系统会将消息路由给 PM。

### 5. 生成 team-name（合法文件夹名）

将项目名转换为合法文件夹名：
- 转小写
- 空格替换为 `-`
- 移除非法字符（`/:?*"<>|`）
- 连续短横线合并为一个
- 不能有中文字符（可以把中文变英文，或者转拼音）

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

### 7. 生成随机颜色

为 Team Lead 和 PM 各从以下颜色中随机选择一个（两人颜色可相同）：
- `#FF6B6B`, `#4ECDC4`, `#45B7D1`, `#96CEB4`, `#FFEAA7`, `#DDA0DD`, `#98D8C8`, `#F7DC6F`, `#BB8FCE`, `#85C1E9`

### 8. 创建团队配置文件

获取当前时间戳（毫秒）：

```bash
date +%s000
```

创建目录并写入 config.json（放在 ~/.claude/teams/ 下，与项目代码目录分离）：

```bash
mkdir -p ~/.claude/teams/{team-name}
mkdir -p ~/.claude/tasks/{team-name}
```

config.json 路径：`~/.claude/teams/{team-name}/config.json`

config.json 内容（**必须包含两个成员**：Team Lead 与 PM，且每个成员都要显式写 `role_type`）：

```json
{
  "name": "{{project_name}}",
  "description": "{{project_description}}｜{{project_name}}项目开发团队 - Team Lead {{leader_name}}, PM {{pm_en_name}}",
  "createdAt": {{current_timestamp}},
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
      "joinedAt": {{current_timestamp}},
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
      "joinedAt": {{current_timestamp}},
      "tmuxPaneId": "",
      "cwd": "$2/{{team-name}}",
      "subscriptions": []
    }
  ]
}
```

## 输出格式

仅输出已创建的 config.json 完整内容（有效 JSON）。不要其他内容。

## BMAD（可选）

**默认不启用**。仅当用户在创建项目时勾选「启用 BMAD 流程」时，系统才会在项目工作目录安装或升级 BMad Method：

- **目录内尚无 BMAD**（无 `_bmad/` 或 `_bmad-output/`）：执行**全新安装** `npx bmad-method install`（非交互，`--modules bmm,bmb,cis,gds,tea --tools claude-code,cursor --communication-language Chinese --yes`）。
- **目录内已有 BMAD 相关**（存在 `_bmad/` 或 `_bmad-output/`）：仅执行**检查/升级** `npx bmad-method install --action quick-update --communication-language Chinese --yes`，不覆盖现有配置。

启用 BMAD 且安装完成后，预置的 **PM** 角色会参与「未写 PRD 时」的默认路由与引导；按阶段可使用 `/bmad-create-prd`、`/bmad-create-architecture` 等。详见 `docs/bmad-pm-integration.md`。若未启用 BMAD 或安装失败（如未安装 Node.js），不影响项目创建，用户可稍后在项目根目录手动执行上述命令并自行启用。

## 注意事项

- team-name 必须是合法的文件夹名称
- **PM 的 name（英文）必须与 Team Lead 的 name 不同**
- 每个 member 必须带 `role_type` 字段（"teamlead" 或 "pm"）
- 确保返回 JSON 格式正确（无尾随逗号）
- 使用当前时间戳
- workspace-path 使用调用时传入的实际路径
- 各角色 prompt 需体现上文「角色与消息路由约定」，以便系统按用户问题类型（产品→PM、进度/决策→Team Lead、技术→开发）正确路由
