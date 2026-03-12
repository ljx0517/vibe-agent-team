---
name: gsd-new-project-guide
description: 当用户表达想「新建项目、初始化 GSD、或询问下一步该执行什么 GSD 命令」时使用。引导用户在 Cursor 的 Composer/Chat 中执行 /gsd:new-project。Use when the user wants to init a GSD project or asks what GSD command to run next.
---

# GSD 新建项目引导

## 何时使用本 Skill

当用户表达以下任一意图时，请按本 skill 的说明回复：

- 想**新建项目**、**初始化 GSD**、**用 GSD 立项**
- 询问「下一步该执行什么命令」「GSD 流程怎么开始」
- 直接输入 **`/gsd:new-project`** 或「请执行 gsd:new-project」
- 其他自然语言等价表述（如「帮我跑一下 gsd new」「run gsd new project」等）

## 你应回复的要点

1. **明确建议**：请用户在 **Cursor 的 Composer 或 Chat** 中输入并执行命令：
   ```
   /gsd:new-project
   ```

2. **简要说明**：该命令会引导完成：
   - 项目目标与范围确认（提问）
   - 可选：领域调研（research）→ 需求（REQUIREMENTS.md）→ 路线图（ROADMAP.md）
   - 产出 `.planning/PROJECT.md`、`config.json` 等，完成后可按 phase 执行

3. **可选**：若用户已有想法文档，可说明可带 `--auto` 与 @ 引用，例如：
   ```
   /gsd:new-project --auto @你的想法.md
   ```

4. **语气**：简洁、直接，不必展开方法论名称；强调「在 Cursor 里输入上述命令」即可。

## 示例回复（可改写为更自然话术）

> 好的。请在本项目的 **Cursor Composer 或 Chat** 中输入并执行：
> **`/gsd:new-project`**
>
> 执行后 GSD 会通过提问帮你把目标、范围、技术偏好理清，并可选做调研与需求文档、生成路线图。完成后即可按阶段（phase）推进执行。

## 与本项目消息路由的关系

- 当项目**已启用 GSD** 且**尚未初始化**（缺少 `.planning/PROJECT.md` 或 `ROADMAP.md`）时，无 @ 的消息会优先路由到 PM；系统也可能在消息前注入简短提示「请参考 skill gsd-new-project-guide 回复」。
- 你只需按本 skill 的要点回复，无需重复系统提示内容。
