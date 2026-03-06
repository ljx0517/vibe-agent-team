# CHANGELOG

## [Unreleased] - 2026-03-06

### Author: Jaxon

### 🔧 Feat — 左侧一级导航增加 MCP 入口

- **ThreeLevelLayout.tsx**：在左侧一级目录（globalNavItems）中新增「MCP」按钮（Network 图标）
- 点击后主内容区展示现有 MCP Servers 页面（MCPManager：Manage Model Context Protocol servers）
- 新增 `renderMCPPage()`，与设置、成员管理同级；返回时回到「项目」导航

### 🐛 Perf — MCP 页面加载体验：去掉整页转圈

- **原因**：进入 MCP 页时先调后端 `mcp_list`（执行 `claude mcp list` 子进程），前端在拿到结果前整页显示 loading，导致「先转圈」。
- **改动**：**MCPManager.tsx** 改为「框架优先」——标题 + 三个 Tab（Servers / Add Server / Import-Export）立即渲染；仅「Servers」Tab 内的列表区随 `loading` 在卡片内转圈，Add Server 与 Import/Export 不依赖列表，立即可点。
- 效果：页面骨架秒出，只有服务器列表区域在拉取数据时转圈。

---

### 🔧 Feat — 任务自动调度系统全链路接入

**Phase 1: 后端接入（parse + schedule → 消息流）**

**1.1 message_middleware 接入 task_parser（已有）**：
- `handle_outgoing` 检测 TeamLead【技术拆分】消息 → `parse_and_create_tasks_internal`

**1.2 tasks.rs 补充命令**：
- 新增 `batch_confirm_tasks`：批量 draft→open + 触发 `try_auto_assign_tasks`
- 新增 `assign_task`：手动指派任务给指定 project_agent，更新 assignee 字段
- 重构：提取 `task_from_row` + `TASK_SELECT_COLS` 消除 6 处重复代码
- 新增 `touches_files` 字段到所有 SELECT/Task 构建
- 注册到 `main.rs` invoke_handler

**1.3 调度触发点（已有）**：
- `confirm_task` / `batch_confirm_tasks` → `try_auto_assign_tasks`
- `complete_testing(failed)` → `try_auto_assign_tasks`
- `teammate.rs` 进程退出 → `try_auto_assign_tasks`

**1.4 输出标记检测 → 状态流转**：
- `message_middleware.rs` 新增 `handle_task_markers` 方法
- 检测 `【任务完成】` → in_progress→testing，清空 assignee，存储 `files_changed` 到 `touches_files`
- 检测 `【QA通过】` → testing→completed
- 检测 `【QA不通过】` → testing→open，qa_fail_count++，存储 qa_notes
- `extract_marker_json`：支持标记后内嵌 JSON 解析（含 brace-matching fallback）
- 每次状态变更后 emit `task-changed:{project_id}` + 触发 `try_auto_assign_tasks`

**Phase 2: 前端**

**2.1 api.ts**：
- 新增 `batchConfirmTasks(projectId)` / `assignTask(taskId, projectAgentId)`
- Task 接口增加 `touches_files?: string`

**2.2 TaskBoard.tsx 增强（已有完整看板）**：
- 顶部工具栏：新增"全部确认 (N)"按钮，batch draft→open
- GenericTaskCard：open 状态新增手动指派按钮（UserPlus 图标），展开成员列表选择
- 已指派的 open 卡片显示"已指派给 XXX，等待执行…"

**2.3 ThreeLevelLayout 集成（已有）**：chat/board 视图切换

**Phase 3: 增强**

**3.1 混合调度 — task_scheduler.rs 三模式匹配**：
- Mode 1：`assignee_project_agent_id` 有值 → 直接启动指定 agent
- Mode 2：`role_type` 有值 → 按角色匹配空闲 agent（原有逻辑）
- Mode 3：无 role_type → 任何非 teamlead/pm 的空闲 agent 可领取

**3.2 文件冲突检测**：
- `agents.rs`：tasks 表新增 `touches_files TEXT` 列（含 ALTER TABLE 迁移）
- `task_scheduler.rs`：新增 `has_file_conflict()` 函数
  - 解析当前任务和所有 in_progress 任务的 `touches_files`（JSON 数组）
  - 检测文件路径交集，有交集则跳过分配
- 在分配前调用 `has_file_conflict`，冲突时 skip 并 log

**DB 迁移**：`ALTER TABLE tasks ADD COLUMN touches_files TEXT`（`agents.rs` init_database 中）

**验证**：`cargo check` 零错误 / `cargo test --lib` 36 pass（1 pre-existing fail in approvals）

---

### 🔧 Feat — 新建 task-execution Skill（团队任务执行协议）

**新建文件**：
- `src-tauri/src/commands/templates/task-execution/SKILL.md`

**功能**：
- 定义任务生命周期状态机：draft → open → in_progress → testing → done（QA 不通过回 open）
- 任务领取规则：指定分配 > role_type 匹配 > 开放领取
- 【任务完成】混合标记格式：中文标记 + 内嵌 JSON（task, summary, files_changed, test_result, remaining_issues）
- 【QA通过】/【QA不通过】标记格式：供 message_middleware 自动检测状态流转
- 文件冲突避免协议：检测到并发修改时 @TeamLead 报告
- 阻塞升级规则：依赖阻塞→TeamLead，需求不清→PM，技术不确定→TeamLead
- 各角色特定行为规范（TeamLead/开发/QA/PM）

**同步修改**：
- `src-tauri/src/commands/storage.rs`：在 `execute_project_team_skill` 中新增 task-execution skill 安装逻辑（`include_str!` + 写入 `.claude/skills/task-execution/SKILL.md`）

**设计决策**（来自与用户讨论）：
- Skill 受众：写给项目中的 AI Teammate，注入到 system prompt
- 完成标记格式：混合模式（人类可读中文标记 + 机器可解析 JSON）
- 存放位置：项目模板目录，通过 `include_str!` 编译进二进制

**验证**：`cargo check` 零错误通过

### 🚀 Feat — Task Kanban Board 完整实现（25 个 Todo 全部完成）

**后端 Rust（新建/修改 9 个文件）**：
- `process/registry.rs`：新增 `send_interrupt`（SIGINT×2）、`try_get_exit_code`、`get_process_info`/`RestartInfo`
- `commands/agents.rs`：tasks 表扩展为完整 25 字段（含 `qa_crash_count`、`qa_notes`、时间戳等）
- `commands/task_parser.rs`（新建）：`parse_and_create_tasks_internal`，解析【技术拆分】格式，事务保护批量 INSERT，5 个单元测试
- `commands/task_scheduler.rs`（新建）：`try_auto_assign_tasks`，两阶段自动分配（open→开发/testing→QA），Mutex 跨 await 安全
- `commands/tasks.rs`（新建）：9 个 Tauri 命令（list/create/update/delete/confirm/interrupt/move/completeTesting/triggerParse）
- `commands/teammate.rs`：进程退出监控块三分支（正常完成/崩溃自动重试/中断跳过）+ `teammate-output:{session_id}` 实时事件
- `commands/message_middleware.rs`：自动检测【技术拆分】消息并调用 task_parser
- `commands/claude.rs`：提取 `restore_checkpoint_internal` 为 `pub(crate)` 函数
- `main.rs`：启动对账（重置悬空任务）+ 注册所有新命令

**前端 TypeScript（新建/修改 3 个文件）**：
- `src/lib/api.ts`：Task 类型（25 字段）+ 9 个 API 函数
- `src/components/ProjectChatView.tsx`（新建）：从 ThreeLevelLayout 提取聊天逻辑
- `src/components/TaskBoard.tsx`（新建）：6 列看板（Backlog/待领取/执行中/测试中/已完成/已中断）、实时事件监听、Level 1+2 状态、Side Sheet、弹窗、折叠列
- `src/components/ThreeLevelLayout.tsx`：标题栏新增视图切换下拉（聊天/任务看板）

### 🔧 Feat — 新建 ProjectChatView.tsx & TaskBoard.tsx（前端看板 + 聊天视图提取）

**新建文件**：
- `src/components/ProjectChatView.tsx`（286 行）
- `src/components/TaskBoard.tsx`（641 行）

**修改文件**：
- `src/components/ThreeLevelLayout.tsx`：移除聊天相关 state/refs/effects，导入 ProjectChatView

#### ProjectChatView.tsx

将 `ThreeLevelLayout.tsx` 中 ~192 行聊天逻辑提取为独立组件：
- **导出类型**：`Member`、`ProjectInfo`，供 ThreeLevelLayout 复用
- **保留完整功能**：游标分页消息加载、新消息实时监听（`new-message` 事件）、自动滚动到底部、向上滚动加载历史、拖拽分隔条
- **Props**：`projectId`、`projectName`、`projectMembers`、`selectedProject`

#### TaskBoard.tsx

全功能 6 列任务看板（Backlog / 待领取 / 执行中 / 测试中 / 已完成 / 已中断）：
- **数据层**：`useEffect` 加载 `api.listTasks`，实时监听 `task-changed:{projectId}` / `task-created:{projectId}` 事件（含 cleanup）
- **各状态卡片**：
  - `draft` — [确认发布] [编辑] [删除]
  - `open` — 等待认领提示；role_type 无匹配 Agent 时橙色警告；`qa_fail_count > 0` 显示失败徽章
  - `in_progress`（`InProgressCard`）— [打断执行]；计时器（基于 `assigned_at`）；订阅 `teammate-output:{session_id}` 实时显示 `tool_name`
  - `testing`（`TestingCard`）— `assignee_project_agent_id != null` 时按钮禁用；`== null` 时 [测试通过] / [测试失败]（失败弹出 BugDialog 填写描述）
  - `interrupted` — 橙色警告条（根据 `crash_count`/`qa_crash_count` 显示对应文字）；[编辑并发布]（一步完成 updateTask + confirmTask）；[删除]
- **已完成列折叠**：默认 10 条，超出时显示「查看全部 N 条」按钮调用 `listTasks(includeCompletedAll=true)`
- **新建/编辑弹窗**（`TaskFormDialog`）：标题（必填）、描述、角色类型下拉（来自 `projectMembers` 去重）
- **任务详情 Side Sheet**（`TaskDetailSheet`）：完整描述、QA 反馈、时间线、崩溃统计
- **Props**：`projectId`、`projectMembers`、`onSwitchToChat`

---


### 🔧 Feat — 新建 commands/task_scheduler.rs（task-scheduler-rs）

**新建文件**：
- `src-tauri/src/commands/task_scheduler.rs`（330 行）

**功能**：
- `pub(crate) async fn try_auto_assign_tasks`：Agent 自动分配核心逻辑，两阶段执行

**第一阶段 — open 任务 → 开发类 Agent**：
1. 查询 `status='open'` 的 tasks（ORDER BY sort_order, created_at DESC）
2. 按 `role_type` 匹配 project_agents
3. 通过 `MEMBER_STATUS` 全局状态过滤掉正在运行的 Agent，取第一个空闲 Agent
4. 调用 `start_teammate_agent_core`（同步，无 await）启动进程
5. `send_to_process_async(...).await` 发送任务消息（含 QA 反馈重试格式）
6. UPDATE tasks SET status='in_progress', assignee_*=agent WHERE id=?
7. emit `task-changed:{project_id}` 事件

**第二阶段 — testing 任务（无 assignee）→ QA Agent**：
1. 查询 `status='testing' AND assignee_project_agent_id IS NULL` 的 tasks
2. 匹配 `role_type='qa'` 的 Agent，过滤运行中
3. 启动 QA Agent → 发送测试指令 → UPDATE assignee_* → emit 事件

**关键设计**：
- 所有 `db.lock()` 操作封闭在独立 `{ ... }` 块，MutexGuard 在 `.await` 前必然释放，规避 MutexGuard 跨 await Send 编译错误
- `MEMBER_STATUS`（lazy_static）改为 `pub(crate)` 以供跨模块访问
- `build_task_message`：qa_fail_count=0 时发送原始描述，>0 时附带 QA 反馈轮次及 notes
- `build_qa_message`：QA Agent 标准测试指令格式
- `TaskChangedPayload`：携带 project_id、更新后 task（JSON）、old_status

**同步修改**：
- `src-tauri/src/commands/mod.rs`：新增 `pub mod task_scheduler;`
- `src-tauri/src/commands/teammate.rs`：`MEMBER_STATUS` 改为 `pub(crate) static ref`

**验证**：`cargo check` 零错误通过

### 🔧 Feat — 新建 commands/task_parser.rs（task-parser-rs）

**新建文件**：
- `src-tauri/src/commands/task_parser.rs`（305 行）

**功能**：
- `pub(crate) fn parse_and_create_tasks_internal`：解析 TeamLead【技术拆分】格式消息，事务保护批量 INSERT 到 tasks 表，commit 后批量 emit `task-created:{project_id}` 事件
- `Task` / `TaskCreatedPayload` 结构体定义（供其他模块复用）
- `@mention → role_type` 映射（BackendDev/FrontendDev/QAAgent/MobileDev/UIUXDev/TeamLead 及 fallback 小写）
- 支持 em-dash（—）/ en-dash（–）/ 连字符三种依赖分隔符
- 内置 5 个单元测试（parse_task_line、full_message、无 marker 返回空等场景）

**同步修改**：
- `src-tauri/src/commands/mod.rs`：新增 `pub mod task_parser;` 声明

### 🔧 Feat — ProcessRegistry 新增三个进程控制方法（registry-send-interrupt / registry-exit-code / registry-process-info）

**修改文件**：
- `src-tauri/src/process/registry.rs`

**新增内容**：
- `RestartInfo` 结构体（第 299 行）：存储 TeammateAgent 崩溃重启所需的元数据（`agent_id`、`project_path`、`model`）
- `send_interrupt`（第 946 行）：向进程发送两次 SIGINT（`kill -2`），间隔 500ms，模拟双击 ESC 中断 Claude 执行；run_id 不存在时返回 `Ok(false)`
- `try_get_exit_code`（第 975 行）：在进程退出后、unregister 之前获取退出码；信号终止返回 `None`，正常退出返回 `Some(0)`
- `get_process_info`（第 990 行）：从注册表读取进程元数据，仅对 `TeammateAgent` 类型返回 `Some(RestartInfo)`，其他类型返回 `None`

### 🗄️ Feat — 完善 tasks 表结构（db-tasks-table）

**修改文件**：
- `src-tauri/src/commands/agents.rs` — 在 `init_database_with_path` 中将不完整的 `tasks` 表 DDL 替换为完整版本

**新增字段**：
- `task_type TEXT NOT NULL DEFAULT 'task'` — 任务类型
- `last_checkpoint_id TEXT` — 最近检查点 ID
- `parent_task_id TEXT` — 父任务 ID（支持子任务树）
- `crash_count INTEGER NOT NULL DEFAULT 0` — 崩溃次数
- `qa_crash_count INTEGER NOT NULL DEFAULT 0` — QA 崩溃次数
- `qa_fail_count INTEGER NOT NULL DEFAULT 0` — QA 失败次数
- `qa_notes TEXT` — QA 备注
- `assigned_at TEXT` — 分配时间
- `started_execution_at TEXT` — 开始执行时间
- `completed_at TEXT` — 完成时间

**行号变更**：旧定义 446-463 行 → 新定义 446-475 行（新增 10 个字段）

---


### ♻️ Refactor — 提取 restore_checkpoint 内部函数（p2-checkpoint-extract）

**修改文件**：
- `src-tauri/src/commands/claude.rs` — 将 `restore_checkpoint` Tauri command 的核心逻辑提取为 `pub(crate) async fn restore_checkpoint_internal`，原 command 改为委托调用该函数。

**函数签名**：
```rust
pub(crate) async fn restore_checkpoint_internal(
    app: &crate::checkpoint::state::CheckpointState,
    checkpoint_id: String,
    session_id: String,
    project_id: String,
    project_path: String,
) -> Result<crate::checkpoint::CheckpointResult, String>
```

**验证**：`cargo check` 通过，退出码 0。

---

### ✨ Feature — Teammate 实时输出 Tauri 事件（p1-live-output-event）

**修改文件**：
- `src-tauri/src/commands/teammate.rs` — 在 `start_teammate_agent_core` 的 `stdout_task` 中，`append_live_output` 调用之后新增 `app_handle.emit("teammate-output:{session_id}", &line)`，前端可通过 `listen("teammate-output:<session_id>")` 实时订阅每一行输出。

**关键代码（约第 562 行）**：
```rust
let _ = app_handle.emit(
    &format!("teammate-output:{}", session_id_clone),
    &line,
);
```

**验证**：`cargo check` 通过，退出码 0。

### ✨ Feature — 前端角色拆分：Web Frontend 与 Mobile Developer 独立

**背景**：Web 与移动端技术栈差异显著（浏览器 API vs 原生模块、SEO vs App Store 发布），单一 `frontend` 角色无法支撑专业化分工，尤其在 Web + App 并行项目中需要精确 @mention 路由。

**新增文件**：
- `templates/role-prompts/mobile.md` — 移动端开发 Prompt，覆盖 React Native/Expo/Flutter/iOS/Android，包含平台差异处理、发布流程、推送通知等移动端专属场景

**修改文件**：
- `templates/role-prompts/frontend.md` — 明确定位为 Web 前端，新增 Web 专属技术栈说明（浏览器 API/SEO/SSR/Core Web Vitals），并与 `@MobileDev` 的职责边界划清
- `src/lib/utils.ts` — `ROLE_TYPE_OPTIONS` 新增 `mobile`（Mobile Developer / 移动端开发），`frontend` label 更新为 "Web Frontend Developer"，角色总数从 7 增至 8
- `src-tauri/src/commands/agents.rs` — `get_role_prompt()` 新增 `"mobile"` 分支，匹配 `mobile.md`

**最终角色体系（8 种）**：teamlead / pm / frontend(web) / mobile / backend / qa / uiux / teammate

---

### ✨ Feature — Role Type 下拉与模板角色对齐 + 统一 role 映射工具

**背景**：Create New Agent 页面的 Role Type 只有 4 个旧选项（general/developer/reviewer），与后端 role-prompts 模板脱节，Teammates 页面筛选和 badge 显示也不一致。

**修改文件**：

- `src/lib/utils.ts` — 新增 `ROLE_TYPE_OPTIONS`（7 种角色的 value/label/labelZh）、`RoleTypeValue` 类型和 `getRoleLabel()` 函数，作为全局唯一数据源
- `src/components/CreateAgent.tsx` — Role Type 下拉改为遍历 `ROLE_TYPE_OPTIONS` 渲染，默认值从 `"general"` 改为 `"teammate"`，import 引入 `ROLE_TYPE_OPTIONS`
- `src/components/Teammates.tsx` — 角色筛选 `roleOptions` 改为由 `ROLE_TYPE_OPTIONS` 派生，role badge 改为用 `getRoleLabel()` 展示友好文案
- `src/components/ThreeLevelLayout.tsx` — 成员列表中 role 显示改为用 `getRoleLabel()` 展示

**对齐的 7 种角色**：teamlead / pm / frontend / backend / qa / uiux / teammate

---

### ✨ Feature — Agent 角色固定 Prompt 模板系统

**背景**：团队成员（TeamLead、PM、Frontend 等）的协作规范和职责边界，不应依赖用户手动在 DB 里维护，而应作为固定准则在 Agent 初始化时自动注入。

**新增文件** (`src-tauri/src/commands/templates/role-prompts/`)：

- `teamlead.md` — 技术架构师：技术决策、任务技术拆分、跨领域协调、Devil's Advocate
- `pm.md` — 产品经理：需求→任务两阶段拆分协议（What/Why 拆分 → @TeamLead 技术评审 → 分发）
- `frontend.md` — 前端开发：UI 实现、API 对接、接口问题 @mention 规范
- `backend.md` — 后端开发：API 设计、接口变更通知、就绪通知协议
- `qa.md` — 测试工程师：Bug 报告标准模板、验收通过通知流程
- `uiux.md` — UI/UX 设计师：设计交付规范、体验评审模板
- `teammate.md` — 通用团队成员：阻塞升级、任务完成通知、@mention 响应原则

**修改文件** (`src-tauri/src/commands/agents.rs`)：

- 新增 `get_role_prompt(role_type)` 函数：通过 `include_str!()` 在编译时内嵌各角色 prompt 文件，按 `role_type` 路由（teamlead/pm/frontend/backend/qa/uiux，其余回退到 teammate）
- 新增 `build_system_prompt(agent_prompt, role_type)` 函数：将 DB 中的个人 prompt 与角色固定模板以 `---` 分隔拼接，生成最终 system prompt
- `execute_agent` 中将 `--system-prompt` 参数从单一 `agent.system_prompt` 替换为 `build_system_prompt` 的拼接结果

### 🏗️ Architecture — `agent_backend` 多工具后端架构骨架（`src-tauri/src/agent_backend/`）

**背景**：不同 CLI 工具（claude、cursor、codex）在命令参数、输出格式、会话管理上存在根本性差异，需要一个抽象层屏蔽这些差异，使上层业务代码无需感知工具切换。

**新增文件**：

- `agent_backend/mod.rs` — 定义核心接口：
  - `AgentBackend` trait（`find_binary`、`build_command`、`parse_output_line`、`sessions_dir`、`skills_dir`）
  - `SpawnOptions` — 统一的进程启动参数结构
  - `AgentEvent` — 统一的输出事件枚举（`Text`、`ToolUse`、`SessionId`、`Done`、`Error`、`Raw`）
  - `create_backend(AgentTool)` 工厂函数
- `agent_backend/claude.rs` — `ClaudeBackend` 完整实现（stream-json 解析、env 继承、skills_dir → `.claude/skills/`）
- `agent_backend/cursor.rs` — `CursorBackend` 骨架（所有方法标注 TODO，待 Cursor CLI 文档确认后实现）
- `agent_backend/codex.rs` — `CodexBackend` 骨架（所有方法标注 TODO，待 Codex CLI 接口确认后实现）

---

### ♻️ Refactor — 抽象后台 Agent 工具层 + 统一 Skill 安装路径（`claude_binary.rs` + `storage.rs`）

**背景**：后台进程工具名（`claude`）原先散落在各处硬编码，不利于未来扩展 cursor、codex 等其他工具。

**改动**：

#### `src-tauri/src/claude_binary.rs`
- 新增全局常量 `DEFAULT_AGENT_TOOL: &str = "claude"`，作为后台进程工具的默认值
- 新增 `AgentTool` 枚举（`Claude` / `Cursor` / `Codex` / `Custom`），为未来多工具支持建立扩展点
- `AgentTool` 提供三个辅助方法：
  - `binary_name()` — 返回可执行文件名
  - `from_str()` — 从字符串解析（不区分大小写）
  - `display_name()` — 返回用户可读的显示名称

#### `src-tauri/src/commands/storage.rs`
- `execute_project_team_skill` 中 `agent-team-comms` skill 安装路径由 `.cursor/skills/agent-team-comms/` 改为 `.claude/skills/agent-team-comms/`，与 claude 工具的标准目录约定保持一致

---

### ✨ Feature — 创建项目时自动安装 `agent-team-comms` Skill（`storage.rs`）

**功能**：在 `execute_project_team_skill` 中新增步骤 2b：创建项目时自动将 `agent-team-comms` 跨 Agent 团队通信协议 skill（`SKILL.md`、`examples.md`、`team-roles.md`、`git-workflow.md`）安装到项目工作目录的 `.cursor/skills/agent-team-comms/` 路径下，无需手动操作，每个新项目均可开箱即用地支持 Agent 团队 @mention 通信协议。

---

### ✨ Feature — Agent @mention 消息在聊天窗口可视化（`message_middleware.rs` + `ThreeLevelLayout.tsx`）

**功能**：Agent 之间通过 @mention 通信时，消息现在会在项目聊天窗口中显示明确的发送方→接收方标识，并带有专属视觉样式，方便用户直观追踪 Agent 团队的对话记录。

**改动**：

#### `src-tauri/src/commands/message_middleware.rs`
- `handle_outgoing` 在构建消息对象前新增目标解析逻辑：当 Agent 回复内容包含 `@mention` 时，将消息的 `target_id` 和 `target_name` 设置为被 @的目标 Agent 信息（而非原来统一写死为 `"user"/"You"`）
- 同时支持 `@AgentName` 和 `@uuid:msg` 两种 @mention 格式的目标解析
- Step 注释编号从 3→7 重新对齐

#### `src/components/ThreeLevelLayout.tsx`
- 新增 `isAgentToAgent` 判断（`sender_id !== 'user' && target_id !== 'user'`）
- 消息头部 label 三态显示：`You → @Target`（用户发）/ `AgentA → @AgentB`（Agent 间）/ `AgentA → You`（Agent 发给用户）
- Agent→Agent 消息专属样式：紫色渐变头像、紫色 `Agent` 徽标、`bg-purple-50` 气泡背景 + `border-purple-200` 边框

---

### 📝 Docs — 新增 Git 多成员协作工作流规范（`git-workflow.md`）

**改动**：
- 新增 `.cursor/skills/agent-team-comms/git-workflow.md`：完整的 Git 协作规范，包含分支命名规则、日常工作流、PR 合并流程（Squash Merge）、冲突处理（rebase 策略）、Agent 间 Git 通信模板、main 分支保护规则
- `SKILL.md` 参考链接区新增 `git-workflow.md` 引用

---

### 📝 Docs — Agent 团队角色新增 UIUX Agent（`team-roles.md`）

**改动**：
- `典型团队配置示例` 中新增 `@UIUXAgent`，描述为"UI/UX 设计师，负责交互设计和视觉规范"
- 新增 `UIUX Agent` 角色职责边界：交互设计方案输出、设计系统维护、用户体验评审
- 明确 UIUX Agent 不处理：具体组件代码实现（交给 Frontend Agent）、业务需求定义（交给 PM Agent）
- Frontend Agent 描述从"负责 UI/UX 实现"修正为"负责组件实现"，职责更清晰

---

## [Unreleased] - 2026-03-05

### Author: Jaxon

### ✨ Feature — @mention 目标 Agent 自动启动（`teammate.rs` + `message_middleware.rs`）

**功能**：当用户或 Agent 通过 `@AgentName` @mention 一个未运行的 Teammate Agent 时，系统自动启动该 Agent 进程，等待初始化（800ms）后转发消息，无需手动启动。

**改动**：

#### `src-tauri/src/commands/teammate.rs`
- 辅助函数（`get_permission_mode`、`get_disallowed_tools`、`parse_agent_settings`、`parse_agent_hooks`、`find_claude_bin`、`create_command_with_env`）改为 `pub(crate)`
- 新增 `pub fn start_teammate_agent_core(app, project_agent_id, agent_id, project_path, project_id, model, db: Arc<Mutex<Connection>>, registry: Arc<ProcessRegistry>)`：接受原始 Arc 类型（而非 Tauri State）的同步启动核心函数，供 message_middleware 直接调用
- `start_teammate_agent` Tauri command 重构为委托调用 `start_teammate_agent_core`，消除代码重复

#### `src-tauri/src/commands/message_middleware.rs`
- `handle_mention_forward` 新增 `app: AppHandle` 参数，`handle_outgoing` 调用时透传
- 两处自动启动逻辑：
  1. **`handle_incoming`**：用户手动 @mention 未运行 Agent → 自动启动再发消息
  2. **`handle_mention_forward`**：Agent 输出中 @mention 未运行 Agent → 自动启动再转发

**技术细节**：`start_teammate_agent_core` 设计为普通 `fn`（非 `async fn`），规避 Rust async 状态机将局部变量编入 future 结构体导致的 `!Send` 问题，确保可在 `tokio::spawn` 的 async 闭包内安全调用。

---

### ✨ New — 新增 Agent 团队跨 Agent 通信 Skill（`.cursor/skills/agent-team-comms/`）

**功能**：为项目内多个 Agent 建立标准化的相互通信协议，支持：
- 前端 Agent @后端 Agent 进行接口协作
- PM Agent @开发 Agent 分配任务
- 任意 Agent 遇到阻塞时 @其他 Agent 寻求帮助

**新增文件**：
- `.cursor/skills/agent-team-comms/SKILL.md` — 主 Skill 文件，含 @mention 语法、团队角色矩阵、消息结构模板、响应规范和自动升级规则
- `.cursor/skills/agent-team-comms/team-roles.md` — 团队角色定义与职责边界
- `.cursor/skills/agent-team-comms/examples.md` — 完整通信场景示例集（6 个典型场景）

**技术背景**：基于现有 `message_middleware.rs` 的 `@AgentName` 和 `@UUID:消息` 两种路由格式设计，与项目进程注册表（`ProcessRegistry`）无缝集成。

---

### 🐛 Fix — 群成员进程状态指示点三处 Bug 修复（`agents.rs` + `teammate.rs` + `api.ts` + `ThreeLevelLayout.tsx`）

**问题根因**：`project_agent_id`（agent 在某项目的席位 ID）与 `agent_id`（agent 全局 ID）设计语义不同，但前后端三处代码混用，导致右侧成员列表的状态指示点始终显示灰色（未启动），从不更新。

**改动**：

#### 后端 `src-tauri/src/commands/agents.rs`
- `Agent` 结构体新增 `project_agent_id: Option<String>` 字段（序列化时 None 省略）
- `list_project_agents` SQL 增加 `pa.id as project_agent_id`，映射到新字段
- 其余所有 `Agent` 构造处补充 `project_agent_id: None`，保证编译通过

#### 后端 `src-tauri/src/commands/teammate.rs`
- 监控任务 spawn 前新增 `project_agent_id_for_monitor` 克隆
- 进程完成时的状态更新由 `session_id`（错误）改为 `project_agent_id`（正确），保证 running/completed 两个状态用同一个 key 存储
- `stop_teammate_agent` 新增 `project_agent_id: String` 入参，停止时也按 `project_agent_id` 更新状态

#### 前端 `src/lib/api.ts`
- `MemberProcessStatus` 接口字段 `agent_id` → `project_agent_id`（对齐后端序列化字段名）
- 移除不存在的 `run_id` 字段
- `Agent` 接口新增可选字段 `project_agent_id?: string`

#### 前端 `src/components/ThreeLevelLayout.tsx`
- `Member` 接口新增 `projectAgentId?: string` 字段（区分于 `id` 即全局 agent_id）
- `fetchProjectMembers` 从 `invoke` 返回值中读取 `project_agent_id`，映射到 `member.projectAgentId`
- 添加成员后的刷新逻辑同步更新 `projectAgentId`
- 状态查询（初次加载 + 实时事件触发）改用 `s.project_agent_id === member.projectAgentId` 作为匹配条件

### ✨ Feature — 项目聊天窗口全面改造（`ThreeLevelLayout.tsx` + `message.rs` + `api.ts`）

**问题**：聊天窗口无自动滚动、无消息分页（一次性加载全部历史）、发消息后全量重拉、前后端双重消息过滤。

**改动**：

#### 后端 `src-tauri/src/commands/message.rs`
- 新增 `MessagesPage` struct（`messages`, `has_more`, `oldest_created_at`）
- `get_messages` 增加 `limit: Option<u32>` 和 `before_created_at: Option<String>` 参数，实现**游标分页**
- SQL 使用 `ORDER BY created_at DESC LIMIT N+1`，Rust 端反转为 ASC 返回，多取 1 条判断 `has_more`
- `before_created_at` 为游标：`WHERE created_at < ?`，精准定位历史消息段

#### 前端 `src/lib/api.ts`
- `getMessages` 增加 `limit` / `beforeCreatedAt` 可选参数，返回类型更新为 `MessagesPage`

#### 前端 `src/components/ThreeLevelLayout.tsx`
- **自动滚动**：新增 `shouldAutoScrollRef`，新消息到来时若用户在底部（距底 < 100px）则平滑滚动跟随
- **反向无限滚动**：用户上划到顶部 150px 内自动触发 `loadOlderMessages()`，游标分页向后端按需请求历史消息
- **滚动位置保持**：prepend 历史消息后用 `scrollHeight` 差值补偿 `scrollTop`，视图完全不跳变
- **修复发送**：`handleSendMessage` 直接使用 `send_message` 返回的 Message 追加到列表，消除多余的全量 `getMessages` 请求
- **移除冗余过滤**：删除前端的 `message_type` 二次 filter（后端 SQL 已过滤 init/result）
- **加载指示器**：顶部显示"↑ 继续向上滚动加载更多"或加载 spinner
- `hasMoreMessagesRef` / `oldestCreatedAtRef`：用 ref 存分页状态防止 scroll handler stale closure

## [Unreleased] - 2026-03-04

### Author: Jaxon

### ✨ Feature — 聊天历史真正后端分页（防止大会话卡顿）

**问题**：前端分页虽然减少了渲染量，但后端仍一次性读取并传输整个 JSONL 文件，大会话（数千条消息）时 IPC 序列化/反序列化仍会卡顿。

**改动**：
- `src-tauri/src/commands/claude.rs`：新增 `SessionHistoryPage` struct（`messages`, `total_count`, `has_more`）；`load_session_history` 增加 `limit` / `offset_from_end` 可选参数，只读取、只解析、只传输所需的那部分消息行
- `src-tauri/src/web_server.rs`：引入 `Query` extractor，新增 `HistoryPaginationParams` struct，HTTP 接口支持 `?limit=20&offset_from_end=0` 查询参数
- `src/lib/api.ts`：`loadSessionHistory` 增加 `limit` / `offsetFromEnd` 可选参数，返回类型更新为 `{ messages, total_count, has_more }`
- `src/components/ClaudeCodeSession.tsx`：移除 `allHistoryRef`（不再在前端缓存全部历史），改为 `loadedFromEndRef` 追踪已加载偏移量；`loadOlderMessages` 改为 async，真正向后端按需分页请求
- `src/services/sessionPersistence.ts`：`isSessionRestorable` 只请求 1 条消息（`limit=1`）验证存在性，不再拉取全部历史

### ✨ Feature — 聊天历史反向无限滚动（`src/components/ClaudeCodeSession.tsx`）

**需求**：打开历史会话时只展示最新的 20 条消息，用户向上滚动时自动加载更早的消息，同时保持滚动位置不跳变。

**改动**：
- 新增 `allHistoryRef`：后端一次性返回所有历史，缓存在 ref 中，前端分批展示（零后端改动）
- 新增 `historyStartIdxRef`：追踪当前展示的历史起始索引
- 新增 `isLoadingOlder` / `isLoadingOlderRef`：加载状态（ref 防止 stale closure，state 驱动 UI）
- 新增 `hasMoreHistory`：是否还有更早的历史可加载
- 新增 `loadOlderMessages()`：从 `allHistoryRef` 取前一批（PAGE_SIZE=20）消息，prepend 到 `messages` 状态
- 修改 `handleMessagesScroll`：`scrollTop < 150px` 时自动触发 `loadOlderMessages`
- 新增 scroll restoration `useEffect`：prepend 后计算高度差 `(newScrollHeight - oldScrollHeight)` 补偿到 `scrollTop`，视觉位置完全不跳
- 顶部加载指示器：有更早历史时显示提示文字，加载中显示 spinner
- `loadSessionHistory` 改为只 `setMessages(slice(last 20))`，`rawJsonlOutput` 仍保存全部（供"复制会话"功能使用）

### ✨ Feature — 聊天窗口智能自动滚动（`src/components/ClaudeCodeSession.tsx`）

**问题**：聊天窗口收到新消息后，滚动行为不可靠；用户手动往上翻看历史记录时，新消息也会强制把视图拉回底部，体验差。

**改动**：
- 新增 `shouldAutoScrollRef`：追踪用户是否在底部附近，仅当用户在底部时才自动跟随新消息
- 新增 `isProgrammaticScrollRef`：区分程序性滚动与用户手动滚动，避免误判
- 新增 `handleMessagesScroll`：监听消息列表滚动事件，距底部 120px 以内视为"在底部"
- 新增 `scrollToBottomNow` 工具函数：统一滚动逻辑，复用于自动跟随、历史加载和手动按钮
- 流式输出时使用 `behavior: 'auto'`（瞬间到位），普通新消息使用 `behavior: 'smooth'`（平滑过渡）
- 手动点击"滚到底部"按钮时，重置 `shouldAutoScrollRef = true` 并重新开启自动跟随
- 移除了 `rowVirtualizer` 在 auto-scroll effect 依赖数组中的不稳定引用，避免多余触发

### 🐛 Bug Fixes — 消息链路关键修复

#### P0：后端进程注册机制彻底修复（`src-tauri/src/commands/claude.rs`）

**问题根因**：`spawn_claude_process` 中存在一段废弃的 `ClaudeProcessState` 兼容代码，会在 `stdout_task` 运行之前将 `child` 从 `child_arc` 中取走（`.take()`），导致 `child_arc` 变为空值。随后 `stdout_task` 尝试从 `child_arc` 取出 child 注册到 `ProcessRegistry` 时，取到的是 `None`，注册永远失败。同时 `stdin` 也因 `if let (Some(c), Some(s))` 模式匹配失败而被 drop，Claude 进程的 stdin 被关闭。

**后果**：每次用户发送消息，都会重新 spawn 一个新的 `claude --resume` 进程，完全无法复用 stdin 交互通道。

**修复**：
- 删除劫持 `child` 的 deprecated 代码块（原 1229-1240 行）
- 重写 wait task：不再依赖废弃的 `ClaudeProcessState`，改为直接使用 `child_arc`（注册失败路径）或通过 `registry.take_process_child(run_id)` 获取（注册成功路径）

#### P0：前端 API 调用被 `isListeningRef` 静默拦截（`src/components/ClaudeCodeSession.tsx`）

**问题根因**：`handleSendPrompt` 中，API 调用（`api.resumeClaudeCode` / `api.executeClaudeCode`）以及用户消息的 UI 添加，全部嵌套在 `if (!isListeningRef.current)` 块内。当 `reconnectToSession` 将 `isListeningRef` 设为 `true` 后，存在一个 React state 异步更新的竞态窗口：`isLoading` 还未更新，但 `isListeningRef` 已是 `true`，导致用户消息被静默丢弃，既不加到 UI，也不调用 API。

**修复**：将用户消息添加、埋点、API 调用统一移至 `if (!isListeningRef.current)` 块外部，确保无论 listeners 是否已存在，API 调用始终执行。

#### P1：`continueClaudeCode` 与 `executeClaudeCode` 逻辑完全相同（`src/lib/api.ts`）

**问题根因**：`continueClaudeCode` 错误地调用了 `send_to_claude_session`（`sessionId: null`），与 `executeClaudeCode` 完全相同，后端带 `-c` 继续标志的 `continue_claude_code` 命令从未被使用。

**修复**：`continueClaudeCode` 改为调用 `continue_claude_code` 命令（对应后端 `-c` 标志）。

#### P2：`FloatingPromptInput` 重复传入 `projectId` prop（`src/components/ClaudeCodeSession.tsx`）

**问题根因**：`projectId` prop 被传了两次，后一个空字符串初始值覆盖了前一个有效值。

**修复**：合并为单个 `projectId={effectiveSession?.project_id || projectId || projectPath?.replace(...)}` 表达式。

---

## [Unreleased] - 2026-03-04 (patch 2)

### Author: Jaxon

### 🐛 Bug Fixes — Teammate Agent 无响应问题

#### Bug 1：`start_teammate_agent` 缺少 `--input-format stream-json`（`src-tauri/src/commands/teammate.rs`）

**问题**：Teammate Agent 启动时只传了 `--output-format stream-json`，未传 `--input-format stream-json`。没有该 flag，Claude 进程不以 stream-json 格式读取 stdin 输入，导致后续通过 stdin 发送的消息被完全忽略，进程不产生任何响应输出。

**修复**：在 args 中补充 `--input-format stream-json`。

#### Bug 2：`handle_incoming` 双重编码消息（`src-tauri/src/commands/message_middleware.rs`）

**问题**：`handle_incoming` 先用 `build_claude_message` 把用户消息编码成 JSON（用于存库），然后把**已是 JSON 的字符串**传给 `send_to_process_async`。后者内部**又调一次** `parse_multimodal_input + build_claude_message`，把整个 JSON 字符串当作纯文本再包一层，最终发给 Claude 的是双层嵌套的错误格式：
```json
{"type":"user","message":{"role":"user","content":"{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"原始内容\"}}"}}
```
Claude 无法识别此格式，因此不产生响应。

**修复（patch 3 进一步修正）**：
- `send_to_process_async` 改为直接写入已格式化的 stream-json 字符串，**不再内部 re-wrap**
- 新增公开工具函数 `build_user_message(text) -> String`，供所有需要发送纯文本消息的调用方使用
- 所有调用方（`message_middleware`、`claude.rs`、`teammate.rs`、`web_server.rs`）统一先调用 `build_user_message` 构建 JSON，再传给 `send_to_process_async`
- 未来需要附加 tool_result 或复杂 content array 的场景，直接构建完整 `serde_json::Value` 后 `.to_string()` 传入即可

---

### ✨ Improvements

#### `src-tauri/src/process/registry.rs`

新增 `take_process_child` 方法：从注册表条目中取出 child 句柄，供 wait task 在进程退出后获取 exit status。进程已退出时 `wait()` 立即返回。
