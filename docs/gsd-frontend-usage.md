# GSD 前端调用与事件监听

本文档说明前端如何调用 GSD 相关 Tauri 命令、如何监听 `gsd-assignment` 事件，以及可选集成方式。

## 1. API 与类型（已接入 `src/lib/api.ts`）

- **`api.listGsdPlans(projectId)`** → `Promise<GsdPlanWithAssignment[]>`
- **`api.gsdExecutePhase(projectId, phaseNumber)`** → `Promise<GsdExecutePhaseResult>`

类型定义：

```ts
// 计划基础信息（与后端 GsdPlanInfo 一致）
interface GsdPlanInfo {
  plan_id: string;
  phase_dir: string;
  phase_number: string;
  wave: number;
  objective: string;
  files_modified: string[];
  has_summary: boolean;
}

// 列表项 = 计划信息 + 分配状态（后端 flatten，字段都在顶层）
interface GsdPlanWithAssignment extends GsdPlanInfo {
  status: string;           // open | in_progress | testing | completed
  assignee_project_agent_id?: string;
  assignee_agent_name?: string;
  session_id?: string;
}

// 执行阶段返回
interface GsdExecutePhaseResult {
  phase_number: string;
  enqueued: number;
  message: string;
}
```

## 2. 调用示例

### 拉取 GSD 计划列表

```ts
import { api } from '@/lib/api';

const projectId = '...'; // 当前项目 id
const plans = await api.listGsdPlans(projectId);
// plans[].plan_id, .phase_dir, .wave, .objective, .status, .assignee_agent_name, .session_id 等
```

### 入队执行某阶段（wave 1）

```ts
const result = await api.gsdExecutePhase(projectId, '1'); // 阶段号 "1" 或 "01"
console.log(result.enqueued, result.message);
// 之后调度器会自动把 open 的 GSD 计划分配给空闲 teammate
```

## 3. 监听 `gsd-assignment` 事件

当 GSD 计划被分配、子进程结束（进入 testing/open）时，后端会发出：

- 事件名：**`gsd-assignment:{projectId}`**
- Payload：`GsdAssignmentPayload`（见下）

```ts
import { listen } from '@tauri-apps/api/event';

interface GsdAssignmentPayload {
  plan_id: string;
  assignee_agent_name?: string;
  session_id?: string | null;
  status: string;  // in_progress | testing | open
}
```

在 React 中订阅并刷新 GSD 列表的示例：

```ts
import { listen } from '@tauri-apps/api/event';

useEffect(() => {
  let unlisten: (() => void) | undefined;
  const setup = async () => {
    unlisten = await listen<{ payload: GsdAssignmentPayload }>(
      `gsd-assignment:${projectId}`,
      (_event) => {
        // 可选：刷新 GSD 计划列表
        loadGsdPlans();
      }
    );
  };
  setup();
  return () => {
    if (unlisten) unlisten();
  };
}, [projectId]);
```

## 4. 在 TaskBoard 或项目视图中集成（建议）

- **入口**：在项目任务/看板同一层级增加「GSD 计划」区块或 Tab，仅当项目存在 `.planning/phases` 时显示。
- **列表**：用 `api.listGsdPlans(projectId)` 拉取，按 `phase_dir` / `wave` 分组展示；展示 `plan_id`、`objective`、`status`、`assignee_agent_name`、`session_id`（可跳转会话）。
- **执行阶段**：提供「执行阶段 N」按钮，调用 `api.gsdExecutePhase(projectId, String(N))`，成功后刷新列表并提示 `result.message`。
- **实时更新**：监听 `gsd-assignment:${projectId}`，在 payload 中根据 `plan_id` 更新本地列表项或直接重新拉取 `listGsdPlans`。

这样即可完整使用 GSD 任务源 + 最小运行时分配表，并与现有任务看板并列或融合展示。

## 5. GSD v1.25+ 新增能力（前端可关注）

GSD v1.25.1 相比初版新增了以下能力，前端集成时可考虑：

| 新能力 | 前端集成建议 |
|--------|------------|
| `/gsd:autonomous` 全自动执行 | 可在看板/项目视图增加「自动执行剩余阶段」按钮 |
| `/gsd:quick` 快速任务 | 可在聊天输入框旁增加「Quick Task」快捷入口 |
| `/gsd:stats` 项目统计 | 可在项目概览页展示阶段数、计划数、需求覆盖率等统计 |
| `/gsd:ui-phase` UI 设计契约 | 前端阶段执行前可提示「是否先生成 UI-SPEC」 |
| `/gsd:ui-review` UI 审计 | 前端阶段完成后可提示「是否做 UI 审计」 |
| `/gsd:profile-user` 开发者画像 | 可在设置页展示用户行为画像（8 维度雷达图） |
| `/gsd:note` 快速笔记 | 可在聊天中识别并展示 note 相关操作结果 |
| Node repair 自动恢复 | 任务失败时前端可展示 RETRY/DECOMPOSE/PRUNE 恢复状态 |

**参考源**：`docs/get-shit-done-team/`（v1.25.1），详见 `docs/get-shit-done-team/docs/COMMANDS.md` 和 `docs/get-shit-done-team/docs/FEATURES.md`。

## 6. 在项目聊天中通过自然语言触发 /gsd:new-project

项目聊天窗口支持两种方式「触发」执行 `/gsd:new-project` 的引导（实际命令需在 **Cursor 的 Composer/Chat** 中执行）：

### 方式一：点击「GSD 引导」按钮

- 在项目聊天输入区工具栏，与「BMAD 引导」并列有 **「GSD 引导」** 按钮（琥珀色、Sparkles 图标）。
- 点击后会自动发送一条预设消息：「请按 GSD 流程帮我初始化新项目，下一步该执行什么命令？」
- 若项目已启用 GSD（创建时勾选「启用 GSD 流程」）且尚未初始化（缺少 `.planning/PROJECT.md` 或 `ROADMAP.md`），消息会路由到 PM，并注入系统提示，PM 会回复建议在 Cursor 中执行 **`/gsd:new-project`**。

### 方式二：自然语言输入

在聊天框直接输入以下任一类型的表述，也会走同一套逻辑（路由到 PM/Team Lead + 注入 GSD 提示，得到「请执行 /gsd:new-project」的回复）：

- 显式命令：`/gsd:new-project`、`请执行 gsd:new-project`
- 自然语言：**新建项目**、**初始化新项目**、**初始化 gsd**、**想用 gsd 立项**、**用 gsd 新建**、**gsd 流程**、**run gsd new**、**帮我跑一下 gsd new** 等（含关键词即可，不区分中英文）

**说明**：`/gsd:new-project` 的完整工作流（提问、调研、需求、路线图）在 **Cursor/Claude Code** 中执行；项目聊天中的「触发」是**引导**——由 PM/Team Lead 回复说明「请在 Cursor 的 Composer 或 Chat 中输入并执行 `/gsd:new-project`」，用户再到 Cursor 中执行即可。

### 用 Skill 统一引导话术（推荐）

当项目创建时勾选「启用 GSD 流程」，系统会在项目下安装 **gsd-next-step-guide** skill（`项目/.claude/skills/gsd-next-step-guide/SKILL.md`）。上述自然语言或按钮触达 PM/Team Lead 时，中间件会注入「请参考 skill gsd-next-step-guide 回复」，Agent 按该 skill 的说明统一给出引导。这样：

- **话术与示例**集中在一个 skill 文件中，便于维护与迭代；
- 修改引导内容只需编辑该 SKILL.md，无需改后端代码；
- 与 create-project-team、agent-team-comms、task-execution 等 skill 的安装方式一致。
