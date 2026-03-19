# CHANGELOG

## [Unreleased] - 2026-03-17

### Author: Jaxon

### 🤖 GSD 自动化：默认启用 + 自动触发

将 GSD 流程从「用户手动勾选 + 手动执行命令」升级为「默认启用 + 自动触发」模式。

**前端变更：**
- 移除项目创建对话框中的「启用 GSD 流程」和「启用 BMAD 流程」开关，GSD 默认启用，BMAD 默认关闭
- 「项目描述」字段升级为「项目 Idea」，提示语引导用户输入任意粒度的想法
- 新增 `gsd-auto-start` 事件监听，项目创建完成后自动发送 GSD 初始化消息
- `CreateProjectDialog.tsx`：移除 `gsdEnabled` state，`gsdEnabled` 硬编码为 `true`
- `App.tsx`：新增 `gsd-auto-start` 监听器，自动向 TeamLead 发送 `/gsd:new-project --auto` 指令

**后端变更：**
- `storage.rs`：项目创建完成后，当 GSD 启用时自动 emit `gsd-auto-start` 事件（含项目描述和名称）
- `message.rs`：无 `@` 消息统一路由到 PM（负责 research、分析整理），PM 不存在时 fallback 到 TeamLead
- `message_middleware.rs`：无 `@` 路由同步改为 PM 优先；GSD 引导提示从「请手动执行 /gsd:xxx」改为「请自动执行 /gsd:xxx」指令式提示

**自动化流程：**
用户创建项目 → 输入 Idea → 系统自动启用 GSD → 项目初始化完成 → 自动发送消息给 PM → PM 执行 `/gsd:new-project --auto` → 自动完成 research → discuss → plan 全流程

### 🧪 Pipeline 全链路测试

新增 30+ 测试，覆盖任务执行 Pipeline 的关键链路。

**纯函数单元测试（`--lib`，秒级完成）：**
- `task_scheduler.rs`（新增 6 个）：`build_task_message`（首次/QA失败/无描述）、`build_qa_message`、`has_file_conflict`（冲突/无重叠/无文件声明）
- `task_parser.rs`（新增 13 个）：`extract_wave_and_description`（lowercase/uppercase/mixed/none/empty/无标记）、`split_title_and_dependency`（em-dash/hyphen/无依赖/冒号变体）、完整 wave 解析（单条/多条含 wave 消息）
- `message_middleware.rs`（新增 5 个）：`extract_marker_json`（任务完成/QA不通过/无标记/标记后无JSON/嵌入文本中）

**Pipeline 集成测试（`--test pipeline`）：**
- `test_parse_tasks_creates_draft_records`：【技术拆分】→ 任务创建 → DB 验证
- `test_confirm_and_wave_scheduling_logic`：确认 → Wave 调度 → 最小 wave 选择 → wave 完成后递进
- `test_task_lifecycle_state_transitions`：draft→open→in_progress→testing→completed 全状态链
- `test_qa_fail_reopens_task`：QA 不通过 → testing→open + qa_fail_count++
- `test_same_wave_tasks_all_eligible`：同 wave 多任务并行可调度
- `test_null_wave_always_eligible`：NULL wave 任务始终可调度
- `test_real_claude_task_execution`（`--ignored`，需 Claude CLI + API Key）：真实 Claude 端到端执行

**执行方式：**
```bash
cd src-tauri && cargo test --lib                                             # 86 单元测试
cd src-tauri && cargo test --test pipeline                                    # 6 集成测试
cd src-tauri && cargo test --test pipeline test_real_claude -- --ignored --nocapture  # 真实 Claude
```

### 📊 全链路 [PIPELINE] 追踪日志

为从"项目创建"到"任务执行完成"的完整链路添加结构化追踪日志，统一使用 `[PIPELINE]` 前缀，方便通过日志观察整个执行流程。

- **storage.rs**：项目创建起止日志（`PROJECT CREATION START/END`）、Agent 创建与关联日志
- **agents.rs**：Agent 添加到项目的日志（含 agent_name、role_type）
- **task_parser.rs**：`【技术拆分】` 检测、任务解析数量、逐条任务详情（title/role/wave）
- **tasks.rs**：`create_task` 创建日志、`confirm_task` 确认日志（含状态转换）、`batch_confirm_tasks` 批量确认日志（含每条任务详情）
- **message_middleware.rs**：`【技术拆分】` 中间件检测与解析结果、`【任务完成】/【QA通过】/【QA不通过】` 标记检测、任务状态转换日志（`in_progress→testing`、`testing→completed`、`testing→open`）
- **task_scheduler.rs**：调度起止标记（`START/END`）、当前 Wave 选择、open/testing 任务数量、逐条任务评估详情、Agent 分配结果（含 agent_name 和 cwd）、subagent 启动与消息发送确认
- **teammate.rs**：subagent 启动参数日志（run_id/task_id/agent_id/cwd）、subagent 退出日志（exit_code）、主进程和 subagent 的退出处理日志（task_id/status/crash_count）

### 🚀 Task 系统支持 Wave 调度

- **tasks 表新增 `wave` 字段**（`agents.rs`）：可选整数，标记任务所属的执行批次。含自动迁移，兼容已有数据。
- **Task 结构体**（`task_parser.rs`）：`Task` 和 `ParsedTask` 新增 `wave` 字段。
- **create_task 命令**（`tasks.rs`）：新增可选参数 `wave`，创建任务时可指定批次。
- **Wave 感知调度**（`task_scheduler.rs`）：`try_auto_assign_tasks` 只调度当前最小未完成 wave 的任务（wave 为 NULL 的任务始终可调度），同 wave 并行、跨 wave 串行。
- **【技术拆分】格式支持 wave**（`task_parser.rs`）：解析依赖文本中的 `wave:N` 标记，自动设置任务批次。新增 `extract_wave_and_description` 函数。
- **前端 Task 类型**（`api.ts`）：`Task` interface 新增可选字段 `wave`。

### 🔧 新增 Skill: plan-to-tasks-bridge

- **`.cursor/skills/plan-to-tasks-bridge/SKILL.md`**：桥接 GSD 规划产出与 Vibe Agent Team 任务系统的核心 Skill。
  - 将 GSD 的 PLAN.md / ROADMAP.md 转换为系统原生的【技术拆分】格式
  - 自动生成跨 repo 接口契约（contracts.md）
  - 按依赖关系分配 Wave 编号（同 wave 并行，跨 wave 串行）
  - 为每个任务生成包含目标仓库、接口契约引用、完成标准的详细描述
  - 支持 6 种 role_type 角色映射（backend/frontend/mobile/uiux/qa/teamlead）
  - 复用已有的 `parse_and_create_tasks_internal` 和 `try_auto_assign_tasks`，无需新增后端代码

### 📄 新增多 Agent 全自动化流水线设计文档

- **docs/multi-agent-auto-pipeline-design.md**：基于多轮讨论，整理了多 Agent 并行全自动完成大型项目的架构设计方案。
  - 弹性输入设计：支持从一句话模糊想法到完整 PRD 的任意粒度输入
  - 三阶段流水线：Auto Research/补全 → Auto Execute(多 Agent 并行) → 人工调优
  - 关键产出物定义：decisions.md(决策记录)、contracts.md(接口契约)、TASK-BRIEF.md(任务简报)
  - Wave 调度策略：同 wave 并行、跨 wave 串行
  - **新增**：§八 规划层与执行层的依赖关系分析
    - 主目录规划唯一依赖：子项目画像(Sub-Project Profile)
    - Greenfield vs Brownfield 场景区分
    - map-codebase 定位：服务于子目录执行层，不服务于主目录规划
    - 完整依赖链设计（文件传递，无运行时耦合）
  - **新增**：GSD 源码拆分可行性分析及结论（不推荐改造，采用桥接层策略）
  - GSD 多层级嵌套可行性分析及结论
  - Vibe Agent Team 已有能力盘点（已完成约 60-70%）
  - 待构建能力优先级排序(P0-P2)

### 📄 GSD 文档同步更新至 v1.25.1

- **路径统一**：所有文档中 `docs/get-shit-done-main` 引用更新为 `docs/get-shit-done-team`（旧目录已删除，新目录为 GSD v1.25.1 完整克隆）。
- **docs/gsd-integration-suggestions.md**：新增「§〇 GSD 当前版本与新增能力」章节，覆盖 v1.23-v1.25 新命令（autonomous/do/note/profile-user/ui-phase/ui-review/stats）、新 Agent（ui-researcher/ui-checker/ui-auditor/user-profiler）、Antigravity 运行时、Node repair、canonical_refs、UI Design Contract Gate 等特性。
- **docs/gsd-from-idea-to-feature.md**：新增「快捷方式」章节（quick/do/autonomous），补充 UI 工作流（ui-phase/ui-review）到流程图，新增 FAQ（UI 阶段、小改动、笔记、运行时支持），新增「§六 GSD 版本说明」。
- **docs/gsd-frontend-usage.md**：新增「§5 GSD v1.25+ 新增能力」前端集成建议表（autonomous/quick/stats/ui-phase/ui-review/profile-user/note/node repair）。
- **CHANGELOG.md**：更新 3 处旧路径引用。

## [Unreleased] - 2026-03-16

### Author: Jaxon

### 📄 新增技能 message-humanizer

- **位置**: `.cursor/skills/message-humanizer/SKILL.md`
- **作用**: 将 GSD 流程中的技术性/系统性消息转换为自然的用户友好语言。
- **分析基础**: 基于 `docs/get-shit-done-team` 全量 GSD 代码分析（v1.25.1），覆盖 Stage Banners（~25条）、Agent Spawning（~10条）、Checkpoint 提示（~8条）、进度状态（~15条）、CLI 错误（~80条）、健康检查（~15条）、Context 警告等全部消息类型。
- **内容**: 8 大转换规则表（Stage Banners / Agent Spawning / Checkpoint / 进度状态 / Context 警告 / 错误消息 / 通用术语 / 应移除内容）+ 3 个完整转换示例。

### 🔧 项目初始化自动安装 message-humanizer skill

- **位置**: `src-tauri/src/commands/storage.rs` — `execute_project_team_skill` 函数
- **内容**: 在初始化项目时（步骤 2e），将 `message-humanizer` skill 自动安装到 `working_dir/.claude/skills/message-humanizer/SKILL.md`，使项目内所有 Agent 均可使用消息自然化能力。

## [Unreleased] - 2026-03-12

### Author: Jaxon

### 📝 detect_requirement_intent 注释说明

- **位置**: `src-tauri/src/commands/requirements.rs`
- **内容**: 为 `detect_requirement_intent` 增加文档注释，标明该 Tauri 命令当前未被前端使用，后续可能移除。

### 📄 新增技能 detect-requirement-intent

- **位置**: `.cursor/skills/detect-requirement-intent/SKILL.md`
- **作用**: 从用户输入判断是否表达「新建项目/需求」意图，并在是时抽取项目名（`Option<String>`）。
- **内容**: 意图匹配 pattern（中英文）、抽取规则（pattern 后按空白与「的一个款」切分）、泛用词过滤列表、示例与检查清单；并说明本项目中对应实现为 `requirements.rs` 的 `detect_requirement_intent` Tauri command。

### ✨ 项目聊天「多角色讨论 → 整合最佳方案」完整实现

- **2.1 Prompt 微调**（已有）：首轮广播 + 综合提示已明确「整合最佳方案、不向用户追问」。
- **2.2 入口说明**：项目聊天输入区上方增加一行说明（Info 图标 + 文案）：「不 @ 某人时，全体成员会参与讨论多轮，最后由 Team Lead 整合成一条最佳方案给您。」
- **2.3 综合结论 UI 区分**：
  - **后端**（`message_middleware.rs`）：新增 `AWAITING_SYNTHESIS`；`run_broadcast_synthesis` 发送前登记 `(project_id, run_id)`；`handle_outgoing` 保存该 run 的首条 Response 时写入 `message_type='synthesis'` 并移除登记，综合结论不再转发给其他成员。
  - **前端**（`ProjectChatView`）：`message_type === 'synthesis'` 时显示标签「综合结论」、气泡样式为翠绿边框/背景。
- **文档**：`docs/project-chat-integrate-best-plan.md` 已更新为 2.1～2.3 完成状态。

### 📄 2-generate-tasks 对「PRD 根本性不完整」的升级逻辑

- **新增**：`docs/2-generate-tasks-prd-escalation.md` — 说明 2-generate-tasks 如何判断 PRD 根本性不完整并 escalate 到 1-create-prd。
- **结论**：文档未给出硬性 checklist，判断为**程度裁量**——能通过 1～2 轮 A/B/C/D 澄清则在本 agent 追问（CRITICAL）；否则视为 fundamentally broken 并交给 1-create-prd 重做需求/范围。

### 📄 1-create-prd Agent 分析

- **新增**：`docs/1-create-prd-analysis.md` — 对 liteagents 中 **1-create-prd** Agent 的完整分析（基于 docs/liteagents-main 四套包）。
- **内容**：定位与用途、在 GSD/工作流中的位置、三阶段流程（Input → Elicitation 最多 2 轮 10 问 → Generate/Review/Present）、PRD 文档结构、CRITICAL RULES、四套包元数据差异、与 vibe-agent-team/GSD 的对照建议。

### 📄 docs/liteagents-main 目录分析

- **新增**：`docs/liteagents-main-directory-analysis.md` — 对 `docs/liteagents-main`（liteagents 项目快照）的目录与模块分析。
- **内容**：项目定位、顶层结构、installer/packages/tools/docs/scripts 说明、四套工具包（claude/ampcode/opencode/droid）差异、11 Agent 与 22 命令/技能、Hot Memory 流程、与 vibe-agent-team 的对照。

### ✨ 全员广播包含 Team Lead

- **需求**：项目聊天中「全员」应包含 Team Lead，即未 @ 任何人时，Team Lead 与所有 teammate 都会收到消息并启动进程参与群聊讨论。
- **实现**：
  - **message.rs**：新增 `list_project_members_for_broadcast(conn, project_id)`，返回该项目下 `role_type IN ('teamlead', 'teammate')` 的 (agent_id, project_agent_id)，按 Team Lead 优先、再按 name 排序。`send_message` 在无 @ 时改用该函数作为广播列表，不再仅用 `list_project_teammates`。
  - **message_middleware.rs**：群聊讨论转发（`handle_broadcast_discussion_forward`）中改用 `list_project_members_for_broadcast`，使某成员回复时也会转发给 Team Lead 及其他成员，保持全员参与一致。

### ✨ 项目聊天未 @ 某人时改为转发给全体 teammate（群聊讨论）

- **需求**：在项目聊天窗口发送消息时，若没有 @ 某个 teammate，则将该消息转发给项目中**所有** teammate（广播），各成员按角色参与讨论，可多轮进行。
- **实现**（**src-tauri/src/commands/message.rs**）：
  - 新增 `list_project_teammates(conn, project_id)`：查询该项目下所有 `role_type = 'teammate'` 的 (agent_id, project_agent_id)。
  - `send_message` 在无 @ 时先取 teammate 列表；若列表非空则走**广播**分支：对每个 teammate 发送带「群聊讨论」前缀的提示（请从角色出发给出建议、其他成员也会参与），保存一条用户消息，`target_name` 为「全体成员」。
  - 不设固定延迟自动综合：讨论可多轮进行，由用户根据需要再 @ Team Lead 等请求综合建议。
  - 若项目下没有 teammate，则保持原逻辑：按 BMAD/GSD 是否未完成路由到 PM 或 Team Lead。

### ✨ 群聊讨论中 agent 回复自动转发给其他成员（未运行则自动 start）

- **需求**：广播讨论里 A 回复 A-s1、B 回复 B-s1、C 回复 C-s1 时，每条回复应转发给**其他** teammate（如 A-s1 发给 B 和 C），以便各自基于「看到别人说了什么」产生第二轮 A-s2、B-s2、C-s2，实现多轮讨论。
- **实现**（**src-tauri/src/commands/message_middleware.rs**）：
  - 在 `handle_outgoing` 保存一条 response 后，若该项目下存在「该回复之前」的全体成员广播用户消息，则判定处于群聊讨论，调用 `handle_broadcast_discussion_forward`。
  - 取 `list_project_teammates` 并排除当前回复的 sender，对每个其他成员：拼「【群聊·{sender_name} 的回复】\n\n{content}」作为用户消息注入其进程；若对方未运行则先 `start_teammate_agent_core` 再转发（采用「未运行也自动 start 再转发」）。
  - **message.rs**：`list_project_teammates` 改为 `pub(crate)` 供 middleware 使用。

### ✨ 项目聊天消息按项目隔离（事件通道 + 后端过滤）

- **需求**：每个项目聊天窗口只展示、只接收该项目的消息，不在前端混入其他项目消息。
- **实现**：
  - **后端**（**message_middleware.rs**）：发送新消息时改为按项目发射事件 `new-message:{project_id}`，不再使用全局 `new-message`，这样只有订阅了该 project_id 的窗口会收到。
  - **前端**（**ProjectChatView.tsx**）：订阅 `new-message:${projectId}`，只收当前项目的新消息，移除对 payload.project_id 的过滤（通道已隔离）。
  - **后端**（**message.rs** / **message_middleware.rs**）：所有消息的查询、保存、广播讨论与综合均带 `project_id` 条件，数据层面按项目隔离。

### ✨ 群聊讨论最大轮数 + 达限自动综合（环境变量配置）

- **需求**：限制讨论轮数防止无限转发；达到最大轮数后自动触发一次「统一结论」，由 Team Lead 综合讨论内容给出最佳建议。
- **实现**：
  - **最大轮数**：通过环境变量 `BROADCAST_MAX_ROUNDS` 配置，默认 `6`。轮数 = ceil(该广播后的回复条数 / 项目 teammate 数)；当 round > max_rounds 时不再把新回复转发给其他成员。
  - **达限综合**：首次达到超限的那条回复处理时，仅一次触发综合任务：取该广播之后的所有 response，拼成「用户问题 + 成员讨论回复」，发给该项目 Team Lead，请求「综合以上内容给用户一份统一结论/最佳建议」；用静态 set 记录已综合的 (project_id, broadcast_created_at)，避免同一广播多次综合。
  - **message.rs**：新增 `pub(crate) fn get_responses_after` 供综合时查询回复列表。
  - **message_middleware.rs**：`broadcast_max_rounds()` 读 env、`handle_broadcast_discussion_forward` 内算轮数并分支；`run_broadcast_synthesis` 执行综合并发送给 Team Lead。

### 🐛 修复 @某人后按 backspace 弹出 Agent Picker 时搜索框显示 [uuid]人名

- **问题**：输入 @ 并已选择成员（如哈珀）后，再按 backspace 会弹出 Agent Picker，其「Search agents」输入框里错误显示为 `[671c05aa-4a6d-489f-9392-2d06983335dd]哈珀` 等原始序列化格式。
- **原因**：打开 Picker 时把「@ 到光标」的整段序列化字符串（含 `@[id]displayName`）直接作为 `agentPickerQuery` 传入，未剥离 `[id]` 前缀。
- **修复**（**FloatingPromptInput.tsx**）：新增 `mentionSliceToSearchQuery(slice)`，将 `[uuid]displayName` 转为仅 `displayName`；在 contenteditable 的 `syncFromContentEditable` 与 textarea 的 `handleTextChange` 中设置 `agentPickerQuery` 时均通过该函数处理，使搜索框只显示人名或用户已输入的查询文本。

### ✨ 项目聊天主输入区改为 contenteditable，根治 @teammate 后长空白

- **问题**：输入框里 @ 选择队友后名称后仍有一大段空白（此前用零宽字符占位效果仍不理想，因 textarea 与镜像层叠加存在布局差异）。
- **方案**：主输入区（非展开）改为 **contenteditable**：@ 提及以不可编辑的 `<span data-mention>` 渲染为「@displayName」，不包含 UUID 文本，从根源消除长空白；发送时将 DOM 序列化为 `@[uuid]displayName` 传给后端。
- **实现**（**FloatingPromptInput.tsx**）：
  - 新增 `parsePromptToSegments` / `setEditableContentFromPrompt` / `serializeContentEditable` / `getCursorOffsetInSerialized` / `insertMentionSpanAtSelection` / `placeCursorAtEnd` 等工具，实现 prompt 字符串与 contenteditable DOM 的双向同步。
  - 主输入区由「镜像 div + 透明 textarea」改为单一 `contenteditable` div；展开栏仍用 Textarea，逻辑分支按 `isExpanded` 区分。
  - AgentPicker / FilePicker / SlashCommand 选择后，在非展开时向 contenteditable 插入节点或通过序列化 setPrompt 再由 effect 回写；handleSend 时非展开从 contenteditable 序列化取最新内容。
  - @ 提及 span 使用 `mention-inline bg-primary/10 text-primary rounded` 样式区分。

### 🐛 修复 @teammate 后输入框不显示人名

- **问题**：选择 @ 的队友后，输入框里没有正确显示所 @ 的人名。
- **原因**：打开 AgentPicker 后焦点/选区移到下拉，插入 mention 时用的是 Picker 上的选区，插到了错误位置；且 setPrompt 异步导致 sync effect 用旧 prompt 覆盖了 contenteditable。
- **修复**（**FloatingPromptInput.tsx**）：打开 @ 选择器时保存当前选区到 `savedSelectionRangeRef`；在 handleAgentSelect 中先 focus contenteditable、恢复该选区再执行插入；并增加 `skipNextSyncRef`，程序化插入后跳过下一次 prompt→editable 同步，避免被旧 prompt 覆盖。

### 🐛 修复 @ 后显示「@@人名」双 @

- **问题**：选择 @ 的队友后输入框显示「@@哈珀」等双 @。
- **原因**：保存的是光标选区（折叠），插入时在已有「@」之后插入 mention span「@哈珀」，未替换原「@」及已输入查询。
- **修复**：新增 `getRangeForSerializedOffsets(container, start, end)`，按序列化偏移在 contenteditable 内创建 Range。打开 Picker 时用「从 @ 到当前光标」的区间（刚输入 @ 时为 [offset-1, offset]，输入了查询时为 [atPos, offset]）保存为替换范围；选择队友后恢复该 Range 再插入，用 mention span 整体替换「@」+ 查询，只保留一个「@人名」。

### ✨ 统一头像展示逻辑（Avatar 组件）

- **需求**：聊天消息、成员列表、Agent 选择器等处的头像展示逻辑分散，需统一以便样式与行为一致；并兼容 Font 图标、首字母、图片 URL、Emoji 等多种形式；teammate/agent 的 `color` 字段仅作背景色，不误当英文名首字母显示。
- **实现**：
  - 新增 **Avatar** 组件（`src/components/Avatar.tsx`）：接收 `avatar`、`name`、`variant`、可选 `backgroundColor`，按优先级渲染：(1) 图片 URL → `<img>`；(2) ICON_MAP key → Lucide Font 图标；(3) `avatar` 为 hex 颜色（`#xxx`）时仅作背景、内容用 `name` 首字母，不把颜色当首字母；(4) 其它非空字符串 → 直接显示（Emoji/文本）；(5) 否则 → `name` 首字母。`backgroundColor`（agent/teammate 的 color）优先作为圆形背景。
  - **ProjectChatView**：消息头像传 `sender_color` 为 `backgroundColor`；**Member** 类型增加 `color?: string`。
  - **AgentPicker**：传 `agent.color` 为 `backgroundColor`。
  - **ThreeLevelLayout**：Agent→Member 映射时写入 `color`，成员头像传 `member.color` 为 `backgroundColor`。

### ✨ @ 选择器按 project_agent_id 插入，展示为人名，避免同名 @ 错人

- **需求**：@ 选择器插入的应是 `project_agent_id`，展示仍为「@人名」，这样同名成员也不会 @ 错人。
- **实现**：
  - **前端**（**FloatingPromptInput**）：选择成员时若有 `project_agent_id` 则插入 `@[project_agent_id]displayName`，否则回退为 `@displayName`；输入框用镜像层显示 `@displayName`（不显示 uuid），发送/存储仍为完整格式。
  - **前端**（**ProjectChatView**）：消息列表展示用 `displayMentionContent()` 将 `@[project_agent_id]displayName` 替换为 `@displayName`；`parseTargetNameFromContent` 支持从两种格式解析展示名用于「You → @某人」。
  - **后端**（**message.rs**）：`parse_target_project_agent_id` 解析 `@[uuid]`，优先按 `project_agent_id` 查 `project_agents` 得到 `agent_id` 再路由；保留按 name/nickname 的 fallback。
  - **后端**（**message_middleware.rs**）：`MessageTarget::ProjectAgentId(pa_id)`，`parse_message_target` 优先匹配 `@[uuid]`；`handle_incoming` / `handle_outgoing` / `handle_mention_forward` / `forward_to_target` 均支持按 project_agent_id 解析与转发。

### 🐛 send_message：@ 按昵称匹配项目成员，teammate 进程能正确启动

- **问题**：在项目聊天里 @克洛伊 等使用昵称发消息时，后端只按 `agents.name` 查找，昵称（如「克洛伊」）与 name 不一致时返回「Agent @克洛伊 not found」，teammate Claude 进程不会启动。
- **修复**（**message.rs**、**message_middleware.rs**）：
  - `find_agent_by_name` 改为按 `a.name = ? OR a.nickname = ?` 匹配，与前端 @ 选择器插入的「nickname || name」一致；返回展示名用 `COALESCE(a.nickname, a.name)`。

### 🐛 项目聊天：@某人 发消息时消息仍显示，发送失败时保留并标为「发送失败」

- **问题**：在项目聊天里 @某人 发送消息时，若后端报错（如找不到该成员），前端会移除乐观消息，导致聊天窗口看不到用户发出的内容。
- **修复**（**ProjectChatView.tsx**）：
  - 发送失败时不再从列表中移除该条消息，改为保留并标记 `_error`，在气泡旁显示「发送失败」，hover 可看具体错误信息。
  - 乐观消息增加从内容解析的 `target_name`（首个 @ 提及），使「You → @某人」在发送中/失败时也能正确展示。

### ✨ 任务看板：主列按 Wave、移除 PBL 列，支持「当前波执行中、下一波可提前整理」

- **需求**：看板以 Wave 为里程碑（一波内任务全部完成再进入下一波）；teammate 执行当前 wave 时，PM/Team Lead 可继续对话整理下一 wave 任务；移除 PBL 列，每个 wave 单独一列展示。
- **实现**（**TaskBoard.tsx**）：
  - **主列改为 Wave**：看板主轴由「状态列」改为 **Wave 1 | Wave 2 | … | 普通任务**，每个 wave 一列；无 GSD 计划时也预先显示空的 **Wave 1** 列，便于 PM/Team Lead 整理第一波任务。
  - **移除 PBL/Backlog 整列**：不再单独设全幅 Backlog 列；草稿任务仅在「普通任务」列内以「草稿」子列展示。
  - **列内状态子列**：每列内为 待领取 | 执行中 | 测试中 | 已完成 | 已中断；普通任务列额外增加「草稿」子列。
  - **数据**：`buildWaveList(gsdPlans)` 得到 wave 序号列表并追加 `'task'`；`getBoardItemsByWaveAndStatus(wave, status)` 按 wave + status 筛任务与 GSD 计划；Wave 列仅展示 GSD 计划，普通任务列仅展示 tasks。
- **体验**：下一 wave 列始终可见，PM/Team Lead 可在对话中提前整理下一波任务，与「当前波执行中」并行。

### ✨ 任务看板支持 GSD 计划与 Wave 分组（Wave 内并行、Wave 间串行）

- **背景**：GSD 流程中 gsd-planner 按依赖分配 wave；Wave 内可并行执行，Wave 间串行（前一 Wave 完成后才调度下一 Wave）。看板需体现该模型以便用户理解执行顺序。
- **设计**：新增 **docs/gsd-board-wave-design.md**，说明看板修改目标与实现要点（统一展示任务 + GSD 计划、Wave 可见、事件刷新）。
- **实现**：
  - **TaskBoard.tsx**：并行加载 `listTasks` 与 `listGsdPlans`；监听 `gsd-assignment:{projectId}` 以刷新 GSD 列表。
  - 引入 **BoardItem** 联合类型（`task` | `gsd`），按 status 合并任务与 GSD 计划；列内按 **Wave 分组**（Wave 1 → Wave 2 → … → 普通任务）展示，同一 Wave 内多卡片表示「可并行」。
  - **GsdPlanCard**：展示 plan 的 objective、Wave 标签、phase_dir/plan_id、执行人；仅展示用，无编辑/删除（生命周期由 GSD 与调度器驱动）。
  - 顶部统计：有 GSD 计划时显示「共 X 个任务、Y 个 GSD 计划」。

### ✨ 项目聊天气泡支持 Markdown 渲染与代码块语法高亮

- **需求**：项目聊天窗口（ProjectChatView）中消息气泡内容支持 Markdown 渲染，便于展示加粗、列表、链接、代码等格式；代码块需带语言高亮。
- **实现**：在 `src/components/ProjectChatView.tsx` 中引入 `react-markdown`、`remark-gfm`、`react-syntax-highlighter`（Prism）与 `getClaudeSyntaxTheme`；将原先的纯文本改为 `ReactMarkdown` 渲染，并为 `code` 组件区分行内与块级，块级代码块使用 `SyntaxHighlighter` + 当前主题的 Claude 语法主题；用户气泡（蓝底白字）使用 `prose-invert` 与链接/行内代码浅色样式，Agent 气泡沿用默认 prose；代码块容器增加 `[&_pre]:overflow-x-auto`、`[&_pre]:rounded` 以适配气泡内展示。

### 🔧 gsd-next-step-guide：从「引导执行」改为「自动执行」

- **需求**：用户问「下一步」「GSD 流程怎么走」时，不希望只被引导去执行某条命令，而是由 Agent 根据意图**直接自动执行**对应的 GSD 命令。
- **实现**：修改 `src-tauri/src/commands/templates/gsd-next-step-guide/SKILL.md`：
  - 标题与描述改为「GSD 下一步自动执行」；触发场景不变（不知道下一步、卡住、问流程等）。
  - 状态判断逻辑与决策表保留；将「建议的下一条命令」改为「下一步命令（需自动执行）」。
  - **执行要点**：结论先行后，**直接执行**该命令——优先通过 `mcp_task` 调用对应 GSD 子流程（gsd-planner、gsd-executor、gsd-roadmapper 等）；若无可用 subagent 则按 GSD workflow 文档在本轮执行相应步骤。不再仅输出「请在 Composer 中执行 /gsd:xxx」。
  - 示例改为「示例行为（自动执行）」：说明正在执行哪一步并实际调用对应流程。
- **与本项目关系**：新建/初始化、discuss/plan/execute 等下一步均改为「自动执行」对应流程，无需用户再手动输入 slash 命令。

### ✨ gsd-next-step-guide：有 map-codebase 提示时自动执行 /gsd:map-codebase

- 在「如何判断下一步」中增加优先分支：若存在 **map-codebase 相关提示**（系统提示、注入上下文或流程中建议「先 map codebase」「run map-codebase first」等），则**优先**自动执行 `/gsd:map-codebase`，不继续走后续状态表。
- 执行要点与示例行为中补充：有 map-codebase 提示时，调用 `gsd-codebase-mapper` 或按 map-codebase workflow 执行。

### 🔧 模板重命名：gsd-new-project-guide → gsd-next-step-guide

- 将 `src-tauri/src/commands/templates/gsd-new-project-guide/` 重命名为 `gsd-next-step-guide`，与 skill 名称及「下一步引导」语义一致。
- 更新 `storage.rs` 中安装路径与 `include_str!` 路径；更新 `message_middleware.rs` 中注入提示的 skill 名称；更新 `CHANGELOG.md`、`docs/gsd-frontend-usage.md` 中相关描述。
- 新建项目且启用 GSD 时，安装到 `项目/.claude/skills/gsd-next-step-guide/`。

### ✨ 新增 GSD 下一步引导 Skill（gsd-next-step-guide）

- **需求**：用户在不知道接下来该做什么时，能根据 GSD 最佳实践被自动引导到正确的下一步命令（如 new-project → discuss-phase → plan-phase → execute-phase）。
- **实现**：
  - 新增项目级 Skill：`.cursor/skills/gsd-next-step-guide/SKILL.md`。
  - **触发场景**：用户表示「不知道下一步」「卡住了」「GSD 流程怎么走」或询问「该 discuss 还是 plan」「先 plan 还是先 execute」等。
  - **逻辑**：根据当前项目状态（有无 .planning/、PROJECT.md、ROADMAP.md、当前阶段、CONTEXT/PLAN/SUMMARY 数量、UAT gaps）判断应执行的下一条 GSD 命令，并给出唯一主建议（new-project / discuss-phase N / plan-phase N / execute-phase N / plan-phase N --gaps / new-milestone / complete-milestone 等）。
  - **回复**：结论先行 + 明确的一条命令（代码块）+ 简洁引导语气；可选建议先 `/gsd:progress` 查看完整进度与多选项。
- **本 skill（gsd-next-step-guide）**：在「想新建项目/初始化 GSD」时引导到 `/gsd:new-project`，在「不知道下一步做什么」时根据状态引导到任意合适的下一步。

### ✨ 项目聊天中通过自然语言或 GSD 引导触发 /gsd:new-project

- **需求**：在项目聊天窗口里通过自然语言或一键入口触发「执行 /gsd:new-project」的引导，而不必记住命令。
- **实现**：
  - **后端 message_middleware**：新增 `is_gsd_incomplete(project_path)`（.planning 存在但缺 PROJECT.md 或 ROADMAP.md）；新增 `wants_gsd_new_project(content)`，识别显式 `/gsd:new-project` 或自然语言（如「新建项目」「初始化新项目」「gsd 流程」「想用 gsd 立项」等）。当项目 `gsd_enabled` 且（GSD 未完成或用户表达想跑 new-project）时，向发往 PM/Team Lead 的消息注入系统提示：建议用户在 Cursor 的 Composer/Chat 中执行 `/gsd:new-project`。
  - **路由**：无 @ 时，若 GSD 未完成（与 BMAD 对称）优先路由到 PM，由 PM 给出 /gsd:new-project 建议。`message.rs` 的 `send_message` 与 `message_middleware` 均读取 `gsd_enabled` 并据此做 PM 路由与提示注入。
  - **前端 ProjectChatView**：在「BMAD 引导」旁新增「GSD 引导」按钮（Sparkles 图标、琥珀色），点击发送「请按 GSD 流程帮我初始化新项目，下一步该执行什么命令？」，走上述路由与提示，PM/Team Lead 会回复建议执行 `/gsd:new-project`。
  - **Skill 实现（更易维护）**：新增 **gsd-next-step-guide** skill 模板（`templates/gsd-next-step-guide/SKILL.md`），创建项目且勾选「启用 GSD 流程」时自动安装到 `项目/.claude/skills/gsd-next-step-guide/`。中间件注入的提示改为「请参考并遵循已安装的 skill gsd-next-step-guide 回复」，PM/Team Lead 按 skill 内说明统一给出「在 Cursor 中执行 /gsd:new-project 或其它合适的下一步命令」的引导；话术与示例集中在 skill 文件中，后续只需改 skill 即可，无需改 Rust。
- **使用方式**：① 点击「GSD 引导」；② 或输入「我想新建项目」「帮我初始化 GSD」「/gsd:new-project」等，系统会引导到 PM 并给出在 Cursor 中执行该命令的说明。

### ✨ Teammate 配置仓库与分支时自动 clone 代码

- **需求**：为项目配置 teammate（agent）时支持填写仓库地址与分支；若多个成员使用同一仓库，clone 到项目 working_dir 下需保证目录名唯一。
- **实现**：
  - **project_agents 表**：新增 `work_dir` 字段（TEXT，可选）；配置了 git_repo + git_branch 时自动 clone 到 `working_dir / "{branch}@{agent_name}"` 并写入 `work_dir`。
  - **agents.rs**：`sanitize_for_dir_name`、`compute_agent_work_dir_name(branch, agent_name)` 生成合法目录名（替换 `/`、空格等）；`clone_repo_for_agent(url, branch, dest_path)` 调用 `git clone -b branch url path`（目录已存在且为 git 仓库则跳过）；`get_project_path_for_project_agent(conn, project_id, project_agent_id)` 返回 `COALESCE(pa.work_dir, p.working_dir)`。
  - **add_agent_to_project**：插入 project_agents 后，若 git_repo 与 git_branch 均非空，则取项目 working_dir、计算子目录名、执行 clone、更新 `work_dir`；克隆失败则返回错误。
  - **路径解析**：启动 teammate 或分配任务时使用「该成员的工作目录」：`message.rs`、`message_middleware.rs` 中获取 target 的 project_agent_id 后调用 `get_project_path_for_project_agent`；`task_scheduler.rs`、`gsd.rs` 在分配任务时按 assignee 的 project_agent_id 解析 project_path。
  - **list_project_agents**：返回的 Agent 增加 `work_dir` 字段，便于前端展示成员专属代码目录。
- **说明**：同一仓库多分支或多成员时，目录名为 `branch@agent_name` 形式，保证唯一且可读。

### ✨ 项目内成员人名唯一性保证

- **需求**：同一项目内成员名称（agent name）不可重复，保证 @提及 路由唯一、避免歧义。
- **实现**：
  - **agents.rs**：新增 `is_agent_name_unique_in_project(conn, project_id, agent_name, exclude_agent_id)`，按 `project_agents` + `agents` 查询项目内是否已有同名成员（可选排除某 agent_id，用于改名场景）。
  - **add_agent_to_project**：添加成员前校验该成员名字在项目内唯一，否则返回错误文案「项目内已存在名为「xxx」的成员，请使用其他名字或先修改已有成员名称。」
  - **update_agent**：修改 agent 名称时，对该 agent 所属的每个项目做唯一性校验（排除自身），若某项目内已有同名成员则返回错误。
  - **创建项目保存成员**（storage.rs）：保存每个成员前校验项目内无重名，重名则跳过并打 log；链接已有 teamlead/PM 时同样校验，重名则跳过并打 warn。
- **说明**：未在数据库层加 UNIQUE 约束（name 在 agents 表，项目维度在 project_agents，需应用层或冗余字段）；当前以应用层校验保证唯一。

### ✨ 创建项目时可勾选「启用 GSD 流程」并自动安装 GSD

- **后端**：`projects` 表新增 `gsd_enabled` 字段（与 `bmad_enabled` 并列）；`CreateProjectInput` 增加 `gsd_enabled: Option<bool>`，默认 `false`。创建项目后台任务中，在 BMAD 安装步骤之后若 `gsd_enabled == true`，在 workspace 下执行 `npx get-shit-done-cc@latest --claude --local` 自动安装 GSD；安装失败不阻塞项目创建，仅打日志并向前端 progress 提示可稍后手动安装。
- **前端**：创建项目弹窗中与「启用 BMAD 流程」并列增加「启用 GSD 流程」勾选项；进度条增加 `installing_gsd` 步骤展示。

### ✨ GSD 集成实现（任务源为 GSD 文件 + 最小运行时分配表）

- **数据库**：`agents.rs` 新增表 `gsd_assignments`（project_id, plan_id, phase_dir, wave, status, assignee_*, session_id, touches_files），用于 GSD 计划的分配与执行状态；迁移：若表已存在则 ALTER 增加 `touches_files`。
- **GSD 模块**：新增 `commands/gsd.rs`：从项目 `.planning/phases` 扫描 `*-PLAN.md`、解析 frontmatter（wave、files_modified）与 `<objective>`，判断是否有 `*-SUMMARY.md`；提供 `read_plans_from_project`、`build_gsd_plan_task_message`、`has_file_conflict_gsd`、`try_assign_one_gsd_plan`。
- **Tauri 命令**：`list_gsd_plans(project_id)` 返回 GSD 计划列表并与 `gsd_assignments` 合并状态；`gsd_execute_phase(project_id, phase_number)` 将指定阶段中未完成（无 SUMMARY）的 wave 1 计划插入为 `open`，供调度器分配。
- **调度器**：`task_scheduler::try_auto_assign_tasks` 在原有 tasks 分配后，调用 `gsd::try_assign_one_gsd_plan`：从 `gsd_assignments` 取一条 `open`，按 `files_modified` 推断 role_type、检查文件冲突，选空闲 teammate，`start_task_subagent` 并发送 GSD 执行说明，更新为 `in_progress` 并写入 `touches_files`。
- **Teammate 退出**：`teammate.rs` 进程退出监控中，若 `session_id` 包含 `:gsd:`，则按 `gsd_assignments.session_id` 更新该条为 `testing`（正常退出）或 `open`（异常），清空 assignee/session_id，并 emit `gsd-assignment:{project_id}`。
- **main.rs**：注册 `list_gsd_plans`、`gsd_execute_phase` 到 invoke_handler。
- **前端**：`src/lib/api.ts` 新增类型 `GsdPlanInfo`、`GsdPlanWithAssignment`、`GsdExecutePhaseResult`、`GsdAssignmentPayload`，以及方法 `listGsdPlans(projectId)`、`gsdExecutePhase(projectId, phaseNumber)`；新增文档 **docs/gsd-frontend-usage.md**，说明前端调用方式与监听 `gsd-assignment:{projectId}` 的示例及在 TaskBoard/项目视图中的集成建议。

### 📋 tasks 表与 GSD plan 互通性分析

- **文档**：新增 `docs/gsd-tasks-table-interop-analysis.md`，分析 tasks 表与 GSD plan 的对应关系；结论：任务内容与完成状态可从 GSD 文件读取（待办=无 SUMMARY 的 PLAN），但「谁在做、session_id、QA、崩溃」GSD 不包含，需最小运行时存储；建议以 GSD 为任务定义与完成状态唯一源，用最小表或 .planning/assignments 存分配与状态，可废弃完整 tasks 表或仅保留非 GSD 任务。

### 📋 GSD execute-phase 与多 Teammate 结合方案

- **文档**：新增 `docs/gsd-execute-phase-with-teammates.md`，说明把 GSD 的「按 wave 执行多个 plan」交给本项目的多 teammate 执行：后端做 GSD Phase 编排（调 gsd-tools phase-plan-index）、按 plan 创建 task（title/description/role_type/touches_files）、由现有 task_scheduler 按 role 分配、wave 顺序与验证衔接、实施顺序建议。

### 📋 从模糊主意到完整功能：GSD 安装与使用指引

- **文档**：新增 `docs/gsd-from-idea-to-feature.md`，面向「只有一个模糊主意、想用 GSD 引导成完整功能」的场景：安装 GSD（npx 或本仓库 docs/get-shit-done-team）、用 Claude 的注意事项、从 `/gsd:new-project` 到 discuss/plan/execute/verify 的完整流程与常见问题。已更新补充 v1.25.1 新特性（quick/autonomous/do/ui-phase/ui-review/stats/note 等命令）。

### 📋 GSD 集成到本项目的建议

- **文档**：新增 `docs/gsd-integration-suggestions.md`，给出三种集成深度（仅文档 / 推荐：可选安装+引导+角色 prompt / 完整：与 BMAD 并列路由），推荐在创建项目时增加「启用 GSD 流程」、项目本地安装 GSD、聊天「GSD 引导」按钮、PM/Team Lead 的 GSD 阶段与命令说明；并说明安装实现要点与实施顺序。

### 📋 Get Shit Done (GSD) 项目代码与原理分析

- **文档**：GSD 项目分析文档（原 `docs/get-shit-done-main/ANALYSIS.md`，该目录已移除，完整 GSD 参考源现为 `docs/get-shit-done-team/`）。
- **内容**：梳理 GSD 定位（元提示 + 上下文工程 + 规格驱动）、五层架构（命令→工作流→工具→Agent）、核心原理（上下文工程、多 Agent 编排、Wave 执行、原子提交、XML Plan）、以及代码结构（install.js、gsd-tools.cjs、lib/*.cjs、workflows、agents、templates）。
- **用途**：便于在 vibe-agent-team 中借鉴 GSD 的流程与设计，或与 BMAD/消息路由等文档结合使用。

### 📋 Teammate 主进程 + Subagent 机制实现

- **架构**：每个 teammate 一个主进程（收件箱）；task 由调度器启动的 **subagent** 执行，run_id = `task:{project_agent_id}:{task_id}`，主进程可继续接收非 task 输入。
- **ProcessRegistry**：新增 `has_teammate_busy(project_agent_id)`，用于判断该成员是否有主进程或任意 subagent 在跑。
- **teammate.rs**：新增 `start_task_subagent`，启动仅执行单任务的子进程；subagent 退出时按 session_id 更新任务状态并清理；主进程退出时仅处理 session_id 为自身或 NULL 的任务（避免误匹配 subagent 任务）。
- **task_scheduler**：Phase1/Phase2 改为调用 `start_task_subagent` 并写入 task.session_id = run_id；空闲判断改为 `is_teammate_busy(registry, project_agent_id)`。
- **message_middleware**：`find_active_task` 支持 subagent run_id（按 session_id 查任务）；`get_agent_info_by_run_id` 对 `task:pa:task_id` 解析出 project_agent_id 再查表。
- **tasks.rs**：`interrupt_task` 优先按 session_id（subagent run_id）发 SIGINT，否则按 assignee_project_agent_id。
- 文档：**docs/teammate-main-subagent-architecture.md** 已存在，本实现与之对应。
- **测试**：`ProcessRegistry::has_teammate_busy` 单元测试（空 / 主进程 / subagent / 主+subagent）；`message_middleware` 中 `project_agent_id_for_lookup` 与 `find_active_task` 测试（subagent run_id 按 session_id 查、主进程按 assignee 查）；`teammate::TASK_SUBAGENT_RUN_ID_PREFIX` 与 run_id 格式测试。
- **docs/test-coverage-analysis.md**：57 个 lib 测试覆盖范围分析（已覆盖模块、缺口、建议补测优先级）。

### 📋 Token 与 Context 展示实现（按文档建议）

- **ClaudeCodeSession.tsx**：从 `messages` 用 `useMemo` 计算 `lastUsage`（最后一条带 usage 的 response）；底部 Token 浮动条改为千位 `formatTokens` 显示，并用 **TooltipSimple** 悬停展示「累计 / 上轮 in·out / Context ≈」及说明文案。
- **SessionHeader.tsx**：新增可选 prop `lastUsage?: { input_tokens, output_tokens }`；累计 Badge 使用 `formatTokens`；当 `lastUsage` 存在时增加 Badge「X in / Y out · Context ≈ X」；两处 Badge 均加 **Tooltip** 说明 Total 与 Context ≈ 含义。
- **ClaudeCodeSession.refactored.tsx**：用 `useMemo` 从 `messages` 计算 `lastUsage` 并传入 **SessionHeader**，与主会话组件行为一致。
- 文档见 **docs/token-and-context-from-claude.md** §5。

### 📋 不保存、不展示 type=user（skill/tool_result 注入）消息

- **需求**：`{"type":"user","message":{"role":"user","content":[...]}}` 类消息（如 skill 说明注入、`tool_result` 的「Launching skill」「File created」等）不在项目聊天中展示。
- **message_middleware.rs**：`handle_outgoing` 开头若检测到顶层 `type == "user"`，直接 `return Ok(None)`，不写入 DB、不 emit，避免此类消息进入聊天列表。

### 📋 type=result & subtype=success 作为最终对用户展示的消息并向前端推送

- **约定**：`{"type":"result","subtype":"success", ...}` 表示 agent 的**最终展示给用户的消息**，应推送到前端并在项目聊天中显示。
- **message_middleware.rs**：`handle_outgoing` 中 `should_skip_emit` 调整：仅当 `type=="result"` 且 `subtype != "success"` 时不推送（统计类 result 不展示）；`type=="result"` 且 `subtype=="success"` 时照常写入 DB 并 emit `new-message`，前端即可展示该条最终消息。

### 📋 项目聊天消息乐观更新：发送即显示 +「发送中」状态

- **需求**：项目聊天窗口发送消息后不等后端返回就显示在列表中，并显示「发送中」状态，成功后再更新为正式消息。
- **ProjectChatView.tsx**：引入 `DisplayMessage` 类型（`Message & { _sending?: boolean }`），发送时先向列表追加一条乐观消息（临时 id `opt-${Date.now()}`，`_sending: true`），请求成功后用后端返回的 `Message` 替换该条；失败则从列表中移除该条。气泡旁在「发送中」时显示旋转图标 +「发送中」文案。

### 📋 创建项目时生成 .vibe-team-workspace 目录及默认 docs 子目录

- **需求**：`.vibe-team-workspace` 为**目录**，并在其中默认生成 `docs` 子目录（`.vibe-team-workspace/docs`）。
- **storage.rs**：`check_directory_status` 仅当 `.vibe-team-workspace` 为**目录**时视为有效工作空间（`is_dir()`）。
- **storage.rs**：`create_workspace_marker` 创建目录 `.vibe-team-workspace` 并创建子目录 `docs`（`create_dir_all(.vibe-team-workspace/docs)`）；若该路径已存在且为文件则先删除再创建目录。
- **storage.rs**：`storage_create_project` 在写入数据库后确保存在 `.vibe-team-workspace` 目录及 `.vibe-team-workspace/docs`；若已存在为文件则先删除再创建目录结构。

### 📋 BMAD 改为可选项，默认不启用

- **需求**：BMAD 仅当用户配置启用时使用，默认不开启。
- **agents.rs**：`projects` 表新增 `bmad_enabled INTEGER NOT NULL DEFAULT 0`（CREATE 与 ALTER 迁移）。
- **storage.rs**：`CreateProjectInput` 新增可选字段 `bmad_enabled: Option<bool>`（默认 false）；创建项目 INSERT 时写入 `bmad_enabled`；后台任务与 `execute_project_team_skill` 增加参数 `bmad_enabled`，仅当为 true 时执行 BMAD 安装/升级步骤，否则跳过并发送进度「未启用 BMAD，跳过」。
- **message_middleware.rs**：解析目标时从 `projects` 读取 `working_dir, bmad_enabled`；仅当 `bmad_enabled` 为真时才做「BMAD 未完成 → 路由到 PM、注入 PRD 引导提示」逻辑，否则无 @ 时一律路由到 Team Lead。
- **message.rs**：`get_project_path_and_bmad` 返回 `(path, bmad_enabled)`；无 @ 时仅当 `bmad_enabled && is_bmad_incomplete` 时路由到 PM，否则 Team Lead。
- **前端**：`CreateProjectDialog` 增加「启用 BMAD 流程」开关（Switch），默认关闭；创建时传入 `bmad_enabled`；`ThreeLevelLayout` / `App.tsx` 将 `project.bmadEnabled` 传给 `storage_create_project` 的 `input.bmad_enabled`。
- **文档**：`create-project-team/SKILL.md`、`docs/bmad-pm-integration.md` 更新为「BMAD 为可选项，默认不启用；仅勾选时安装并参与路由」。

### 📋 界面隐藏 call_function / tool 消息，日志保留

- **ClaudeCodeSession.tsx / AgentExecution.tsx / AgentRunOutputViewer.tsx / SessionOutputViewer.tsx**：在 `displayableMessages` 中过滤：仅含 `tool_use` 的 assistant 消息（call_function）、仅含 `tool_result` 的 user 消息（tool）不再在界面展示；`messages` 与 raw JSONL、checkpoint 等仍完整保留，日志不受影响。

### 📋 项目聊天同一条消息显示两条 — 去重修复

- **message_middleware.rs**：对 agent 输出的 `type: "assistant"` 且带 `message.id` 的 JSON，使用 payload 中的 `message.id` 作为入库消息的 `id`，避免同一条 stdout 被处理两次时产生两条展示。`save_message` 改为 `INSERT OR IGNORE` 并返回是否插入；仅当实际插入时才向前端 `emit("new-message")`，重复 id 不再推送。
- **ProjectChatView.tsx**：监听 `new-message` 时按 `message.id` 去重，已存在相同 id 则不追加，防止重复事件或重复展示。

### 📋 创建项目时：若目录已有 BMAD 则只做检查/升级

- **storage.rs**：执行 BMad 步骤前检测工作目录是否已存在 `_bmad/` 或 `_bmad-output/`；若存在则只运行 `npx bmad-method install --action quick-update --yes`（检查升级），否则执行完整安装（`--modules bmm,bmb,cis,gds,tea --tools claude-code,cursor --yes`）。进度文案区分「正在安装」与「正在检查/升级 BMad Method...」。
- **create-project-team/SKILL.md**：「BMAD 自动安装」改为「BMAD 自动安装或升级」，说明已有 BMAD 时仅 quick-update。

### 📋 创建项目时同时创建 PM 与 Team Lead 并加入项目

- **storage.rs**：解析 skill 输出后增加 `ensure_teamlead_and_pm()`，若成员列表中缺少 `teamlead` 或 `pm` 则补全默认成员（使用 `templates/role-prompts/teamlead.md`、`pm.md` 作为 prompt），保证新建项目必有 PM 与 Team Lead；并为此逻辑增加单元测试。
- **storage.rs**：补全的默认 PM/Team Lead 使用 `name_generator::random_english_name` 生成随机英文名+性别（`nickname` 为中文名），并与现有成员不同名；颜色使用 `get_random_color()`。

### 📋 Teammate 恢复会话：使用 Claude 的 session_id 而非 project_agent_id

- **teammate.rs**：修复 “No conversation found with session ID” 问题。`--resume` 改为使用 `project_agents.session_id` 中存储的 **Claude 返回的会话 ID**；若无则不再传 `--resume`（新会话）。启动后从 teammate 进程 stdout 解析首条含 `session_id` 的 JSON 并写回 `project_agents.session_id`，供下次恢复使用。

### 📋 BMAD 安装改为最全面：安装全部官方模块

- **storage.rs**：创建项目时 BMAD 安装由 `--modules bmm` 改为 `--modules bmm,bmb,cis,gds,tea`，即安装 BMad Method 主模块(bmm)、BMad Builder(bmb)、Creative Intelligence Suite(cis)、Game Dev Studio(gds)、Test Architect(tea)，功能最全。
- **docs/bmad-pm-integration.md**、**create-project-team/SKILL.md**：同步更新安装命令与说明。

### 📋 approvals::manager 测试：避免在 runtime 内阻塞

- **approvals/manager.rs**：`test_tool_check` 从 `#[tokio::test]` 改为普通 `#[test]`，用 `Runtime::new_current_thread().block_on` 仅做 cache 写入，再在同步上下文中调用 `is_tool_auto_approved`，避免在 tokio 工作线程上调用 `blocking_read()` 导致 “Cannot block the current thread from within a runtime” panic。

### 📋 集成测试 JSON 解析：TeamMember 支持 camelCase

- **storage.rs**：为 `TeamMember` 的 `agent_id`、`agent_type`、`role_type` 增加 `#[serde(alias = "agentId")]` 等别名，使从 Claude CLI / skill 输出的 camelCase JSON 能正确反序列化，消除 `test_real_claude_skill_execution` 中的 “missing field `agent_id`” 解析警告。

### 📋 自动创建项目 — 自动化测试

- **storage.rs**：为 `find_json_in_output`、`parse_team_members_from_output` 增加单元测试（`#[cfg(test)] mod tests`），覆盖 skill 输出 JSON 解析与 role 推断。
- **tests/integration/project_creation_test.rs**：修正 `project_agents` INSERT 为 3 个占位符（id, project_id, agent_id）；`AgentDb` 使用 `Arc::new(Mutex::new(conn))` 以匹配类型；`create_test_db` 改为 `open_in_memory()` 避免并行测试锁冲突；`test_project_name_validation` 改为接受 DB 接受或拒绝空名称两种结果。
- **docs/project-creation-testing.md**：新增自动化测试方案说明（单元/集成/可选 E2E、运行命令、扩展方式）；新增 §6 覆盖率：如何用 cargo-llvm-cov / cargo-tarpaulin 查看行与分支覆盖率，以及创建项目流程/功能/分支的覆盖对照表。

### 📋 真实 LLM 测试：API Key 回退

- **tests/integration/project_creation_test.rs**：`test_real_claude_skill_execution` 读取 API Key 时在 `ANTHROPIC_API_KEY` 之后增加 `ANTHROPIC_AUTH_TOKEN` 回退，未找到时提示设置二者之一。

### 📋 测试环境：测试 DB 与真实 LLM 测试后清理

- **agents.rs**：新增 `is_test_run()`、`get_database_path(app)`；`init_database` 在环境变量 `VIBE_AGENT_TEAM_TEST` 或 `VIBE_AGENT_TEAM_TEST_DB` 存在时使用测试用 SQLite 路径（不写正式 app 数据目录）。
- **claude_binary.rs**：查找 Claude 二进制时改为使用 `agents::get_database_path`，测试模式下与 agents 共用同一测试 DB 路径。
- **tests/integration/project_creation_test.rs**：`test_real_claude_skill_execution` 使用临时目录并在其下创建测试 DB、设置 `VIBE_AGENT_TEAM_TEST_DB`，测试结束由 `TestRunCleanupGuard` 恢复环境变量并随 `TempDir` 删除临时目录（含测试 DB）；可真实调用 LLM/API，跑完即清理。
- **docs/project-creation-testing.md**：新增 §3 测试环境（测试 DB 与真实 LLM 调用后清理），并顺延原 §4–§6 为 §5–§7。

### 📋 BMAD 安装时 communication_language 固定为中文

- **storage.rs**：创建项目时自动安装/升级 BMAD 的 npx 命令增加 `--communication-language Chinese`（全新安装与 quick-update 均生效），BMAD 智能体与工作流对话一律使用中文。

### 📋 无 PM 时回退到 Team Lead，修复发消息后无响应

- **message.rs**：当 bmad_incomplete 且 find_pm 返回 None 时，不再返回 Err，改为回退到 find_teamlead 并打日志「no PM in project, falling back to Team Lead」，保证消息有去处。
- **message_middleware.rs**：无 @ 且 BMAD 未完成时先查 PM，若无 PM 再查 Team Lead；无 PM 时打日志「no PM in project, using Team Lead as default target」。

### 📋 新建项目默认 BMAD 优先 + 按意图分流

- **message_middleware.rs**：注入 PM 的系统提示改为：用简洁话术引导用户从「头脑风暴 / 市场与竞争 / 行业与领域 / 敲定产品想法」中选一步，再过渡到需求文档，全程勿提及任何方法论或工具名称。
- **role-prompts/pm.md**：「未产出需求文档时的引导规则」：提供口语化选项（引导式头脑风暴、市场与竞争、行业与领域、敲定产品想法），简短问用户想先做哪一块，不提及 BMAD 或任何工具名。
- **docs/bmad-pm-integration.md**：新增 §4「新建项目后默认 BMAD 优先（按意图分流）」；章节号顺延。

### 📋 项目聊天窗口启动 BMAD 引导

- **ProjectChatView.tsx**：在项目聊天输入栏上方工具栏增加「BMAD 引导」按钮（绿色，ListChecks 图标）；点击后自动发送「请按 BMAD 阶段告诉我下一步该执行什么命令」，由后端路由到 PM，PM 按 BMAD 阶段回复建议命令。发送中按钮禁用。
- **docs/bmad-pm-integration.md**：新增 §4「在项目聊天窗口启动 BMAD 引导」，说明通过「BMAD 引导」按钮或手动输入相同/类似文案两种方式启动。

### 📋 BMAD 创建项目时全自动安装

- **storage.rs**：在 `execute_project_team_skill` 中，团队解析完成后增加步骤 8：在项目工作目录自动执行 `npx bmad-method@6.0.4 install --directory . --modules bmm --tools claude-code,cursor --yes`；失败仅打日志，不导致项目创建失败。
- **ThreeLevelLayout.tsx**：进度条增加 `installing_bmad` 步骤（75%），并调整 saving_agents 为 85%。
- **create-project-team/SKILL.md**：将「可选：安装 BMAD」改为「BMAD 自动安装」，说明创建时自动执行及失败可手动安装。
- **docs/bmad-pm-integration.md**：§2 改为「创建项目时自动执行」；§4 动线去掉手动安装步骤。

### 📋 PM + BMAD：去掉引导询问，按阶段直接使用命令

- **role-prompts/pm.md**：「当项目已安装 BMad Method 时」改为仅保留阶段→命令表，去掉「推荐第一步 /bmad-help」与「你可以这样说」示例；明确「无需先做引导性询问」，未安装时仅告知 `npx bmad-method install`。
- **docs/bmad-pm-integration.md**：标题与正文去掉「引导」表述；§3 改为阶段命令对应表，不再写「PM 会建议先运行 /bmad-help」；§4 动线改为按阶段直接运行命令。
- **create-project-team/SKILL.md**：「可选：安装 BMAD 并由 PM 引导」改为「可选：安装 BMAD 并由 PM 按阶段使用」，去掉引导询问描述。

### 📋 Doc — BMAD-METHOD 参考项目分析

- **docs/reference-bmad-method-analysis.md**：新增对 `reference/BMAD-METHOD-main` 的完整分析。涵盖：项目定位（AI 驱动敏捷框架、免费开源）；技术栈与入口（Node/npx、CLI、Astro 文档）；核心架构（Module/Agent/Workflow/Skill、module-help.csv、Party Mode）；安装与 IDE 集成（Installer、BaseIdeSetup、配置与路径）；工作流设计模式（步骤文件、配置驱动、阶段顺序、Skill 引用）；与 Vibe Agent Team 的对照及可借鉴点（Agent 元数据与 persona、Menu/Trigger、阶段顺序、步骤状态、Skill manifest）；文件结构速览与小结。

### 📋 Doc — 消息路由三文档遗漏/疏忽/不清晰点分析

- **docs/message-routing-review-gaps.md**：新增评审文档，对 message-routing-execution-plan、message-routing-llm-design、message-routing-prompts 做交叉分析。涵盖：命名与术语不统一（list_agents_for_routing vs list_project_agents_for_routing、字 vs 字符）；数据与实现未定（ORDER BY 用 agents 还是 project_agents.created_at、数据来源 A/B、project_path 是否传入 LLM）；边界与异常（成员列表为空、API Key 无效、多块返回解析）；可选功能与 sender/分支 B 衔接；Prompt 与 LLM 参数（模型、max_tokens、UI/UX 示例）；实现与文档一致性（resolve 的 db 入参、CLI fallback 未进 Todo）；可观测与运维；与现有代码对应。文末附 Phase 0 建议补充项清单，供实现前定稿。

### 📋 Doc — 消息路由执行计划与 Todo 列表（待检查后执行）

- **docs/message-routing-execution-plan.md**：新增执行计划与 Todo 列表。计划分 Phase 0（范围确认）→ 1（数据层与 resolve）→ 2（LLM 调用）→ 3（handle_incoming 统一分支与兜底）→ 4 可选（任务上下文）→ 5 可选（teammate 成员注入）→ 6（role @ 错话术）→ 7（配置/日志/测试）；Todo 为可勾选清单，供检查通过后再执行，不自动执行。

### 📋 Doc — 方案对比：统一经消息路由 + @ 错由 teammate 回复话术

- **docs/message-routing-llm-design.md**：新增 §15「方案对比：统一经消息路由 vs 当前分叉」：所有消息经同一消息路由/中间件，统一整合成员 + tasks（含 assignee）；有 @ 则直接转发目标，无 @ 再走任务上下文/LLM/兜底；@ 错了不由系统改发，由被 @ 的 teammate 回复固定话术。结论：该设计合理且更简单统一，推荐采用。
- **docs/message-routing-prompts.md**：在兜底规则下补充「@ 错了的处理」：由被 @ 的 teammate 用固定话术回复，各 role prompt 可约定此条。

### 📋 Doc — message_middleware 与消息路由整合设计

- **docs/message-routing-llm-design.md**：新增 §14「与 message_middleware 的整合设计」：handle_incoming 内选目标的分支顺序（A 有 @ → B 任务上下文 → C LLM 路由 → D 兜底 Team Lead）；sender 语义与可选扩展以支持任务上下文；middleware / message_routing / send_message 的模块分工；try_resolve_target_by_task_context 的接口约定与调用时机；与现有有 @/无 @ 分支及存库的衔接。实现时按此顺序与兜底规则接入即可。

### 📋 Doc — 消息路由兜底规则：分析不出该 @ 谁则 @ Team Lead

- **docs/message-routing-prompts.md**：在 §0 下新增「兜底规则（全路径适用）」：无论 LLM 路由、任务推断、按角色 @ 等，只要最终分析不出该 @ 谁，一律 fallback 到 @ Team Lead；实现时在所有选目标分支末尾加一层未得到有效 target 则用 Team Lead。

### 📋 Doc — Teammate 如何知道其他成员 name（用于正确 @）

- **docs/message-routing-prompts.md**：新增 §0.1「本系统内：Teammate 如何知道其他成员的 name」：说明用户可通过群成员列表看到 name；当前 teammate 启动时**未**注入项目成员列表，role 模板使用通用名可能导致 @ 失败；建议在 `start_teammate_agent_core` 或拼装 system prompt 时用 project_id 查成员列表并自动追加到 teammate 的 system prompt，便于正确 @ 其他成员。

### 📋 Doc — 消息路由 Prompt 文案（可落地使用）

- **docs/message-routing-prompts.md**：新增路由用 prompt 正文：系统提示（消息路由器规则、只输出 pm/teamlead/name）、用户消息模板（【用户消息】+【当前项目成员】）、示例与实现注意（长度截断、解析顺序）。设计文档 §5 已引用该文件。**整合用户提供的完整 prompt**：Role（资深研发协作专家/智能任务路由器）、固定角色职责边界 R&I 矩阵（PM/UI/UX/Team Lead/前端/后端/移动端/QA）、统一路由规则（一句话映射）、协作与优先级、回答纪律；输出仍为仅一个词以兼容后端解析；并注明后续可扩展「沟通建议」等结构化输出。

### 📋 Doc — 方案 2（Message Middleware + LLM 路由）设计与实现规划

- **docs/message-routing-llm-design.md**：新增设计文档，包含：当前流程 vs 新流程（无 @ 时先 LLM 路由再 resolve）；数据需求（项目成员 id/name/role_type）；LLM 调用方式（推荐 Anthropic HTTP API，可选 Claude CLI fallback）；Prompt 与输出格式（pm/teamlead/AgentName）；解析与 fallback（失败/超时→Team Lead）；配置开关与超时；模块与文件规划（message_middleware + 新增 message_routing）；测试建议；与 create-project-team 约定的一致性；实现顺序建议（仅规划，不编码）。**§12 不足与模糊点分析**：曾列出 10 项待澄清点；**已全部并入正文**：§2 锁与异步顺序、§3.1/3.2 数据来源与排序、§4.3 成本与频率、§5 语言与长消息截断与 name 原文、§6 规范化/排序/角色缺失/静默 fallback、§7 功能开关落点与超时、§8 成员列表由谁提供、§11 实现顺序与修订说明。

**§13 技术角度分析**：新增技术分析章节：架构与集成（target 为 agents.id、ORDER BY 用 a.created_at 或 pa.created_at 约定）；异步与锁（Mutex 边界、错误类型）；LLM 调用 HTTP（API 形态、超时、响应解析）与 CLI（进程、超时、跨平台）；安全与鲁棒性（API Key、prompt 注入、输入长度）；可观测性（日志、指标）；测试与 Mock；与现有 handle_incoming 的衔接及 project_path 一次查完建议。

### 📋 Skill — create-project-team 与消息路由决策对齐

- **create-project-team/SKILL.md**：新增「角色与消息路由约定」小节，明确产品设计→PM、进度/技术决策→Team Lead、技术实现→对应开发；在步骤 3（Team Lead Prompt）、步骤 4（PM Prompt）与注意事项中注明 prompt 需体现上述职责，便于后续 message_middleware 按意图路由。

### 📋 Doc — 用户消息路由方案对比（方案1 各 teammate 自决 vs 方案2 message_middleware + LLM）

- **背景**：用户发一条问题（无 @mention）时，需要决定「这条消息该发给哪个 teammate」。
- **方案1（各 teammate 自己决定）**：每条消息先广播/通知给所有 teammate，每个 teammate 各自调一次 LLM 判断「是不是发给我的」「是否该我来回应」，再决定是否接手。
  - 优点：每个 agent 最了解自己的职责，自判「是否该我接」理论上更贴角色。
  - 缺点：N 个 teammate = N 次 LLM 调用，成本与延迟成倍增加；多人同时判「该我接」时需要额外冲突解决（谁真正接手）；需实现「广播 → 各 agent 过滤 → 再选一个/多个」的流程，架构更复杂。
- **方案2（message_middleware 统一调 LLM 路由）**：在现有 `MessageMiddleware::handle_incoming` 中，当没有 @mention 时，先调一次大模型，输入「当前消息 + 项目内 teammate 列表（名称、角色/技能）」→ 输出「目标 agent_id 或 teamlead」，再按结果单点转发。
  - 优点：一次 LLM 调用完成路由，成本与延迟可控；决策单一、易日志与排查；与现有「无 @ 则走 TeamLead」的 fallback 自然兼容；路由逻辑集中，便于加规则（如歧义时默认 TeamLead）。
  - 缺点：middleware 需能拿到各 teammate 的 role/skill 信息（当前已有 agent 表与 project_agents，可查 role_type 等）；若路由错误，可依赖「agent 回复时转交」或默认 TeamLead 兜底。
- **结论**：更推荐 **方案2（message_middleware + 单次 LLM 路由）**：在成本、延迟、实现复杂度和可维护性上更优；方案1 适合对「谁该接」要求极高且可接受 N 倍调用与冲突处理的场景，当前系统下优先采用方案2。

### ✨ Feat — 新建项目预置 Team Lead + PM 双角色，PM 可选已有替换

- **Skill（templates/create-project-team/SKILL.md）**：新建项目时预置两个角色 Team Lead 与 PM；PM 人名与 Team Lead 不同名；PM 的 prompt 使用同目录下 `pm-role-prompt.md`（方案 B：与项目内 role-prompts/pm.md 一致，由后端写入工作区）。
- **后端**：`execute_project_team_skill` 在写入 SKILL.md 后写入 `pm-role-prompt.md`（来自 `templates/role-prompts/pm.md`）；解析 skill 输出时优先使用 JSON 中每个 member 的 `role_type`，无则按 leadAgentId 推断；支持 `existing_pm` 与 `existing_teamlead` 一致逻辑：替换姓名/昵称/性别、写回 config.json、从待插入列表中过滤并改为关联已有 agent。
- **CreateProjectInput**：新增 `pm: Option<SelectedTeamlead>`；后台保存成员时对 PM 使用 `existing_pm_id`，并在完成后将已有 PM 写入 project_agents。
- **API**：新增 `list_pms`（agents 表 role_type='pm'），前端 `api.listPms()`、apiAdapter 中 list_pms 映射。
- **前端**：CreateProjectDialog 增加 PM 下拉（新建 / 选择已有），onConfirm 传 `pm`；ThreeLevelLayout / App 将 `project.pm` 传入 `storage_create_project`。

### 🔧 Refactor — src-libs/workspace：默认目录与命名与项目一致

- **get_worktree_base_dir()**：默认目录改为项目的 working_dir（通过 `set_default_working_dir` 设置）；未设置时仍使用系统临时目录。Debug 下临时目录名为 `vibe-team-dev`，否则 `vibe-team`。
- **命名**：`.vibe-kanban-workspaces` 改为 `.vibe-team-workspace`，与项目内 `.vibe-team-workspace` 标记一致。
- **API**：新增 `WorktreeManager::set_default_working_dir(PathBuf)`，用于设置项目 working_dir 作为 worktree 根目录。

### 🔧 Feat — project_agents 表增加 git_repo、git_branch，添加项目成员时可配置

- **需求**：某 agent 在某个项目里可配置使用的 Git 仓库地址与分支。
- **DB**：`project_agents` 表新增 `git_repo TEXT`、`git_branch TEXT`；新建表与已有库均通过迁移支持（CREATE TABLE 与 ALTER TABLE）。
- **后端**：`add_agent_to_project` 增加可选参数 `git_repo`、`git_branch`，写入 `project_agents`；`list_project_agents` 的 SELECT 与 `Agent` 结构体增加 `git_repo`、`git_branch`（仅列表接口返回）；所有构造 `Agent` 的地方补全 `git_repo`/`git_branch`（非列表处为 `None`）。
- **前端**：「添加项目成员」弹窗改为每人一行、右侧「添加」按钮，无勾选；点击「添加」后弹出「设置 Git 信息」小窗（Git 仓库地址、Git 分支，可选），确认后添加该成员；`api.addAgentToProject` 支持传入 `gitRepo`、`gitBranch`；`Agent`/`Member` 类型与列表映射增加 `git_repo`、`git_branch`。
- **测试**：`project_creation_test.rs` 中 `project_agents` 的 CREATE TABLE 增加 `git_repo`、`git_branch` 列。

### 📋 Doc — 创建项目逻辑流程（每步骤说明）

- **入口（三栏布局）**：用户点击项目列表旁的「+」→ 打开 `CreateProjectDialog`，填写名称、描述、工作目录、可选 TeamLead；点确认 → `handleConfirm` 校验名称/工作目录，调用 `onConfirm(project)`。
- **App 层**：`onAddClick` 收到 project → 调用 Tauri `storage_create_project`，传入 name、description、work_dir、teamlead 等；拿到 `project_id`、`workspace_id` 后，立即把新项目加入 `dbProjects`（`initializing: true`，`progress: { step: 'starting', message: '启动后台任务...' }`），并关闭弹窗/loading，展示 Toast。
- **后端 storage_create_project**：① 生成 `project_id`、`workspace_id`；② 在 DB 插入 `projects`（initializing=1）、`workspaces`；③ 用 `tokio::spawn` 延迟约 100ms 后发 `project-progress`（step: starting）；④ 再 `tokio::spawn` 后台任务执行 `execute_project_team_skill`；⑤ 立即返回 `CreateProjectResult`，不等待后台完成。
- **后台 execute_project_team_skill**：① 发 progress「准备环境」；② 创建 `.claude/skills/create-project-team` 并写入 `SKILL.md`；③ 发 progress「写入 Skill 文件」；④ 安装 agent-team-comms skill（.claude/skills/agent-team-comms/）；⑤ 安装 task-execution skill（.claude/skills/task-execution/）；⑥ 发 progress「查找 Claude」；⑦ 查找 Claude 二进制、拼装 `/create-project-team "name" "desc" path`；⑧ 发 progress「正在调用 Claude Code (40%)」并启动随机进度条（40%→90%）；⑨ 同步执行 `claude --print --init --dangerously-skip-permissions` 子进程；⑩ 发 progress「解析 JSON」；⑪ 从 stdout 用 `parse_team_members_from_output` 解析 leadAgentId + members 数组；⑫ 若传入 existing_teamlead 则替换 teamlead 的 name/nickname/gender；⑬ 返回 members 列表。
- **后台保存成员并收尾**：① 发 progress「调用 Claude Code 完成，正在保存团队成员」；② 打开 DB，逐条 INSERT `agents` 与 `project_agents`（teamlead 可用已有 agent_id），每保存一人发 progress「正在保存 (n/total)」；③ 若有 existing_teamlead 再 INSERT 一条 project_agents 关联；④ UPDATE projects SET initializing=0；⑤ 发 project-progress step completed；⑥ 发 `project-initialized` 事件。
- **前端监听**：`project-progress` 更新对应项目的 `progress.step/message`（列表项展示进度）；`project-initialized` 触发 `storage_list_projects` 刷新列表，合并后将该项目标记为已完成（initializing=false）。
- **说明**：选目录入口（FilePicker）走的是 `api.createProject(path)` → Tauri `create_project`（claude.rs），在 ~/.claude/projects 下建目录，与上述「新建项目」流程不同。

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
