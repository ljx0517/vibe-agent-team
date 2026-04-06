---
name: generate-teammate
description: 根据角色类型、项目上下文和选项，生成单个团队成员的完整配置 JSON。
argument-hint: <role_type> <project-name> <project-context-summary> [options]
---

# Generate Teammate

## 输入参数说明
- `role_type`: `teamlead` | `pm` | `frontend` | `desktop` | `backend` | `qa` | `mobile` | `uiux` | `devops` | `data`
- `project-name`: 项目名称
- `project-context-summary`: 项目核心价值、目标用户或 MVP 范围
- `options`: 字符串格式 `key=value;key=value`。支持：
  - `name`: 指定英文名
  - `gender`: `男` 或 `女`
  - `exclude_names`: 需排除的英文名（逗号分隔）

## 核心数据逻辑
1. **备选库**：
   - **男**: 奥利佛(Oliver), 詹姆斯(James), 威廉(William), 本杰明(Benjamin), 卢卡斯(Lucas), 亨利(Henry), 亚历山大(Alexander), 伊桑(Ethan), 丹尼尔(Daniel), 马修(Matthew)
   - **女**: 索菲亚(Sophia), 艾玛(Emma), 奥利维娅(Olivia), 伊莎贝拉(Isabella), 艾娃(Ava), 米娅(Mia), 夏洛特(Charlotte), 阿米莉亚(Amelia), 哈珀(Harper), 伊芙琳(Evelyn)
   - **颜色**: `#FF6B6B`, `#4ECDC4`, `#45B7D1`, `#96CEB4`, `#FFEAA7`, `#DDA0DD`, `#98D8C8`, `#F7DC6F`, `#BB8FCE`, `#85C1E9`
2. **名字洗练**：
   - 优先使用 `options` 中的 `name`。
   - 若未指定或冲突，根据 `gender` 从库中随机选。若库中所有名字都在 `exclude_names` 中，则发明一个符合性别的自然英文名。
3. **Prompt 注入协议**：
   - 必须包含：角色定位、本项目下的核心 KPI、与其他成员的协作方式（如：Frontend 需与 UIUX 对齐视觉，与 Backend 对齐接口）。

## 执行指令
1. 解析并归一化参数，处理 `exclude_names`（不区分大小写）。
2. 生成针对该角色的 `prompt`：
   - 结合 `project-context-summary`。
   - 强调 **MVP 意识**：自动补全缺失环节，先出原型，后续迭代。
3. 随机选择一个未使用的颜色。

## 输出格式
必须输出且仅输出一个 Markdown 代码块包裹的 JSON：

```json
{
  "name": "{{english_name}}",
  "nickname": "{{chinese_name}}",
  "gender": "{{gender}}",
  "agentType": "general-purpose",
  "color": "{{color}}",
  "model": "",
  "role_type": "{{role_type}}",
  "prompt": "{{generated_structured_prompt}}"
}