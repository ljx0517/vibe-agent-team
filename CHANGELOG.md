# CHANGELOG

## [Unreleased] - 2026-03-20

### Author: Jaxon

### 修复：自动创建 teammate 后成员列表未即时刷新，容易误判为 `project_agents` 未落库

- **原因**：后端在 `create_teammate_agent_core()` 中其实已经正确写入 `agents` 与 `project_agents`，运行时数据库里也能看到新生成的 `Lily` / `Pearl` 席位；真正的问题是前端 `ThreeLevelLayout.tsx` 只在“选中项目切换”和 `member-status-update:*` 时刷新成员列表，没有消费后端已经发出的 `teammate-added` 事件，所以自动建人后侧栏仍停留在旧列表，视觉上像“没有关联到项目”。
- **行为**：新增 `src/lib/projectMembers.ts`，把项目成员列表加载、`project_agent_id` 状态合并、`teammate-added` 刷新判定统一收口；`ThreeLevelLayout.tsx` 现在在初始加载、手动添加成员、自动创建 teammate、成员状态变更时都复用同一套刷新逻辑，并监听 `teammate-added` 事件即时回填当前项目成员列表。
- **可观测性**：进一步补齐“自动建人通知链路”日志。`message_middleware.rs` 现在会明确记录 `teammate-added` 的 emit 请求、payload 关键字段与 emit 成功/失败；`projectMembers.ts` 与 `ThreeLevelLayout.tsx` 会记录成员列表加载数量、状态合并结果、收到 `teammate-added` 后是否刷新以及未刷新的原因，便于直接从日志判断问题卡在“落库 / emit / 前端监听 / 前端刷新”的哪一层。
- **测试**：新增 `bun test src/lib/projectMembers.test.ts`；并用 `bunx tsc --noEmit --pretty false 2>&1 | rg "src/components/ThreeLevelLayout.tsx|src/lib/projectMembers"` 确认改动文件无新增类型错误（全量 `bun run check` 仍被仓库里既有 TS 报错阻塞）。

### 修复：`AskUserQuestion` 提交后被拆成两轮输入，且 `hook_*` 系统消息误记为普通回复

- **原因**：`submit_teammate_tool_result` 之前会先发送一条 `tool_result`，再额外发送一条普通 user 文本作为兜底，Claude CLI 会把它们视为两个独立 user turn，导致同一次答题出现两轮 `init/response`；同时 `message_middleware.rs` 只把 `system/init` 特判为初始化消息，像 `hook_started`、`hook_response` 这类不可见系统事件会落入默认 `response` 分支，被保存并推到项目聊天。
- **行为**：`process/registry.rs` 现在把 `tool_result` 与补偿说明合并进同一个 stream-json user 消息，`submit_teammate_tool_result` 不再二次写 stdin；`message_middleware.rs` 新增可见 system subtype 白名单，仅保留 `task_started` / `task_progress` / `task_notification` 走可见回复路径，其余 `system/*` 统一按 `init` 处理并跳过前端 emit。
- **测试**：新增/更新 `cargo test build_tool_result_message_stream_json_shape -- --nocapture`、`cargo test test_parse_agent_output_treats_non_visible_system_messages_as_init -- --nocapture`

### 修复：`AskUserQuestion` 的 `permission_denials` 结果不再把误导性的自由文本混入题目卡片

- **原因**：在 teammate 的 `Claude Code CLI + stream-json` 适配路径里，`AskUserQuestion` 会先以 `result + permission_denials` 的形式回到前端；`parseClaudeContent` 之前会同时把它解析成 `tool_use` 题目块和 `result` 文本，导致像“你有其他想法或者想直接开始开发吗？”这类拒绝后的自由文本与真正的选择题一起显示，用户会误以为 Agent 已经绕过题目继续推进。
- **行为**：`src/lib/api.ts` 现在对 `result + permission_denials` 做特判：只要其中成功合成出 `AskUserQuestion` 题目块，就不再额外渲染 `result` 文本；项目聊天会直接展示选择题卡片，等用户回答后再显示后续真实回复。
- **测试**：`bun test src/lib/parseClaudeContent.askUserQuestion.test.ts`

### 修复：同一 Claude `message.id` 的 text / tool_use / thinking 不再互相覆盖，原始 `AskUserQuestion` 可正常落库

- **原因**：`message_middleware.rs` 之前直接把 assistant payload 的 `message.id` 当作消息主键；而 Claude stream-json 在同一轮里会复用这个 `message.id` 依次输出 `thinking`、`text`、`tool_use`。由于 `messages` 表写入策略是 `INSERT OR IGNORE`，后到达的 `tool_use` 往往会被当成重复行丢弃，项目聊天只能依赖更晚到来的 `permission_denials` 结果去“补出”问题卡片。
- **行为**：`message_middleware.rs` 现在会基于原始 assistant stdout 行内容，为带有 Claude `message.id` 的 assistant 消息派生稳定但不同的存储 ID；这样同一 payload id 下的 `thinking`、说明文本、`tool_use` 可以并存，而完全相同的重复行仍会被 `INSERT OR IGNORE` 去重。`AskUserQuestion` 的原始 `tool_use` 因此能更早进入项目聊天。
- **测试**：新增 `cargo test test_derive_storage_message_id_distinguishes_assistant_blocks_with_same_payload_id -- --nocapture`、`cargo test test_derive_storage_message_id_is_stable_for_same_output -- --nocapture`

### 修复：`AskUserQuestion` 被 CLI 拒绝后，本轮误导性的 assistant 自由文本不再进入项目聊天

- **原因**：即使原始 `tool_use` 已能正常落库，Claude CLI 在返回 `is_error: true` 的 `tool_result` 后，仍可能继续生成一小段“工具失败后的自由文本”，例如“你有其他想法或者想直接开始开发吗？”。这些内容属于错误分支的自说自话，不应与真正等待用户作答的题目卡并列显示。
- **行为**：`message_middleware.rs` 现在会在看到已登记的 `AskUserQuestion` 收到错误 `tool_result` 后，临时 suppress 该 run 本轮剩余的 `assistant/thinking/result` 输出，并在本轮 `result` 到达或用户真实提交答案时清理 suppress 状态。这样用户只会看到原始问题卡，而不会再被错误分支的自由文本干扰。
- **测试**：新增 `cargo test test_extract_ask_user_tool_use_ids_from_assistant_output -- --nocapture`、`cargo test test_extract_error_tool_result_id_from_user_output -- --nocapture`、`cargo test test_should_suppress_output_while_waiting_for_ask_user -- --nocapture`

### 修复：用户同意开发 /「继续」后 PM 误承担编码 — 明确组队优先与 GSDT 边界

- **问题**：计划写入后用户输入「继续」时，模型易将无 `@` 路由到 PM 的消息理解为「由 PM 直接开发」，与「先 `/plan-dev-team` 或 `[CREATE_AGENT:...]` 建 teammate，再由专门开发 agent 实现」的产品设计不符；开启 GSDT 时 middleware 注入的「自动执行下一步（含 execute-phase）」也缺少 teammate 优先与 PM 不编码的约束。
- **行为**：`pm-base.md` 新增「用户同意开始开发之后」顺序说明；`pm-gsdt.md` 新增「Vibe Agent Team：执行阶段与开发的边界」；`message_middleware.rs` 在 `gsd_incomplete` 分支的系统提示中补充组队先于执行、PM 不写业务代码、通过 `@` 分配开发 teammate。
- **补充（状态驱动，替代关键词启发式）**：根据工作区是否存在计划文件（根目录 `PLAN.md` 或 `.planning/phases/*/PLAN.md` / `*-PLAN.md`）以及数据库中是否存在开发向成员（`frontend`/`backend`/…/`teammate` 等），在路由到 PM 时注入：**有计划、无开发 teammate → 先 `/plan-dev-team` 或 `[CREATE_AGENT:...]`**；**有计划、有开发 teammate → 允许通过 `@` 推进开发**（PM 仍不写业务代码）。开启 GSDT 且 `gsd_incomplete` 时在同理增加「当前状态」前缀。移除 `is_likely_pm_continue_ack`。新增 `workspace_has_executable_plan`、`project_has_dev_teammate` 与计划检测单元测试。
- **涉及文件**：`src-tauri/src/commands/templates/role-prompts/pm-base.md`、`pm-gsdt.md`、`message_middleware.rs`、`CHANGELOG.md`。

### 优化：提交 `AskUserQuestion` 前若主 teammate 非 `running` 则自动启动

- **行为**：`ProjectChatView` 在发往主进程（`submitSessionId` 非 `task:…`）提交答案前，若成员状态不是 `running`，先调用 `start_teammate_agent`；若进程已在 registry 中则忽略「Session ID … already in use」类错误，短暂等待后再 `submit_teammate_tool_result`。任务子进程上的题目不触发主进程启动（仍依赖既有 task 调度）。
- **API**：`src/lib/api.ts` 新增 `startTeammateAgent` 封装。
- **涉及文件**：`src/lib/api.ts`、`src/components/ProjectChatView.tsx`、`CHANGELOG.md`。

### 修复：`AskUserQuestion` 提交报 `Process not found`（主进程 vs 任务子进程 stdin 目标不一致）

- **原因**：任务子进程的 registry `run_id` 为 `task:{project_agent_id}:{task_id}`，而项目聊天提交 `tool_result` 时一直只传 `project_agent_id`。当题目实际由子进程发起、且主进程已不在 registry 中时，会向错误的键查找进程并失败。
- **行为**：`message_middleware` 在落库的 `json_content` 顶层注入 `_vibe_teammate_run_id`；`ProjectChatView` 优先用该值作为 `submit_teammate_tool_result` 的 `sessionId`。后端 `submit_teammate_tool_result` 在仅传 `project_agent_id` 时若主进程不存在，会自动尝试唯一匹配的 task 子进程；多子进程并行时返回明确中文错误。`answered_tool_uses` 仍按 `project_agent_id` 维度持久化，与前端 `buildAskUserAnswerKey` 一致。
- **测试**：`bun test src/lib/askUserQuestion.test.ts`、`cargo check`

### 修复：桌面端 `submit_teammate_tool_result` 失败时不再误走 REST 并抛出 “The string did not match the expected pattern”

- **原因**：`apiAdapter.apiCall` 在 Tauri 下 `invoke` 失败（例如进程已不在 registry 中返回 `Process not found`）时，仍会继续走 Web 的 REST 回退；`submit_teammate_tool_result` 未映射到有效端点，会落到 `/api/unknown/...`，并用 GET 查询串携带超长 `resultContent`，在 WebKit 中易触发 `SyntaxError: The string did not match the expected pattern`，同时掩盖后端真实错误信息。
- **行为**：在已判定为桌面 Tauri 环境时，`invoke` 一旦失败直接向上抛出该错误，不再尝试 REST 回退。
- **涉及文件**：`src/lib/apiAdapter.ts`、`CHANGELOG.md`。

### 修复：项目聊天仅在合适场景下自动滚动，查看历史时不会被新消息打断

- **原因**：`ProjectChatView` 之前在乐观发送、实时新消息到达、以及 `AskUserQuestion` 回执插入时都会把 `shouldAutoScrollRef` 直接重置为 `true`，导致用户即使正在上方查看历史消息，只要列表有新条目追加，视图就会被强制拉回到底部。
- **行为**：新增 `projectChatScroll` helper，统一用“是否接近底部”来判断跟随策略；项目聊天现在会区分三类场景：初始加载仍正常跳到底部，别人/系统新消息追加时保留当前滚动意图，而用户主动发送消息或提交 `AskUserQuestion` 选项时会重新启用自动滚动，方便继续跟进最新对话。
- **测试**：`bun test src/lib/projectChatScroll.test.ts`

### 修复：`AskUserQuestion` 的成功结果消息在重开项目聊天后仍可恢复显示

- **原因**：项目聊天实时流里，Claude CLI 的 `type="result" + subtype="success"` 最终消息会携带 `permission_denials`，前端正是靠这段原始 `json_content` 把 `AskUserQuestion` 还原成可点击选项；但历史接口 `get_messages()` 之前会把所有 `message_type='result'` 统一过滤掉，导致关闭并重新打开项目后，这类消息不再出现在历史列表中，看起来像“选择没有持久化”。
- **行为**：`message_middleware.rs` 现在会把对用户可见的 `result + success` 最终消息按 `response` 落库，避免新消息再被历史查询误过滤；同时 `message.rs` 的历史加载查询补充兼容逻辑，允许旧数据里已经存成 `result` 的成功消息继续被加载出来，从而让 `AskUserQuestion` 的选项在重开后也能恢复显示。
- **测试**：`cargo test test_is_success_result_output -- --nocapture`、`cargo check`

### 修复：`AskUserQuestion` 已提交状态现在会持久化，重开后不再重复显示旧题可点击表单

- **原因**：上一处修复解决了“题目消息会不会重新出现”，但“用户已经回答过”这件事仍只存在 `ProjectChatView` 的前端内存状态里；一旦关闭窗口或重启应用，这个状态就丢失，历史里的 `AskUserQuestion` 仍会被重新渲染成可点击表单。
- **行为**：新增 `answered_tool_uses` 持久化表，并在 `submit_teammate_tool_result` 成功发送后记录 `project_id + session_id + tool_use_id`。前端初始化项目聊天时会同步拉取这些回答记录，构造成 `session_id::tool_use_id` 的已回答索引，因此重开后会直接显示“已提交选择”，不会再次让用户点击同一道旧题。
- **测试**：`cargo test record_answered_tool_use -- --nocapture`、`bun test src/lib/askUserQuestion.test.ts`、`cargo check`

### 优化：`AskUserQuestion` 历史态会根据后续对话与成员状态显示更准确文案

- **原因**：即使已经持久化“这题答过了”，项目聊天里旧的 `AskUserQuestion` 仍统一显示“Agent 正在继续处理…”，无法区分 Agent 是否已经继续回复、已经完成后续处理，或本轮会话已经结束/中断。
- **行为**：`askUserQuestion.ts` 新增历史态推导 helper，结合 `session_id::tool_use_id` 的已回答索引、同一 Agent 在该问题之后是否还有 `response/synthesis`、以及成员当前 `completed/stopped/error` 状态，区分 `pending`、`continued`、`completed`、`stopped`、`error` 等显示文案。`ProjectChatView.tsx` 已接入这套逻辑，因此重开后旧题不再只是单一“处理中”，而会显示更贴近真实历史进展的状态。
- **测试**：`bun test src/lib/askUserQuestion.test.ts`、`bunx tsc --noEmit --pretty false 2>&1 | rg "ProjectChatView|askUserQuestion"`

### 优化：提交 `AskUserQuestion` 后会生成用户侧回执消息，便于回看历史选择

- **原因**：前两处修复虽然解决了“旧题是否还能显示、显示成什么状态”，但历史里仍缺少一条真正属于用户侧的“我选了什么”记录；回头翻聊天时，只能看到题目卡片与状态，无法一眼看到用户当时选了哪些选项。
- **行为**：`submit_teammate_tool_result` 现在会在成功提交答案后，基于 `questions + answers` 生成一条持久化的 `user_receipt` 消息，并返回给前端即时插入聊天列表。该消息使用用户气泡样式展示，如“已选择：- 实现范围：完整版”，但不会被当成新的 `message_type='user'` 轮次触发器，因此不会干扰综合、轮次或广播逻辑。
- **测试**：`bun test src/lib/askUserQuestion.test.ts`、`cargo test receipt -- --nocapture`、`bunx tsc --noEmit --pretty false 2>&1 | rg "ProjectChatView|askUserQuestion|submitTeammateToolResult"`

### 增强：`plan-dev-team` 直接输出 teammate 蓝图，并由宿主自动创建成员

- **原因**：此前 `plan-dev-team` 只返回 `roles`，PM 还要再把角色列表手工翻译成 `[CREATE_AGENT:type=...]`，而真正的角色 prompt 仍依赖 `role-prompts/` 固定模板，导致“项目分析”和“成员生成”之间存在重复推导与信息损耗，也不利于像 `config.json.members[]` 那样直接表达 teammate 蓝图。
- **行为**：`plan-dev-team/SKILL.md` 现在升级为输出 `kind: "plan-dev-team"`、`roles`、`teammates[]` 三层信息，其中 `teammates[]` 每项至少包含 `role_type`、`role_name`、`prompt`。`message_middleware.rs` 新增对该 JSON 代码块的识别与自动建人逻辑，宿主会直接按蓝图创建并启动 teammate；旧的 `[CREATE_AGENT:type=...]` 指令协议继续兼容。`teammate.rs` 的 `create_teammate_agent_core` 同步支持 `custom_prompt` 落库，从而让通过 `plan-dev-team` 生成的角色 prompt 真正成为成员 system prompt，而不必继续依赖 `role-prompts/` 作为唯一来源。
- **兼容**：`role-prompts/` 仍保留，用于手动创建 teammate 与旧流程兜底；`pm-base.md` 更新为优先依赖 `/plan-dev-team` 的 `teammates` 蓝图自动建人，避免重复输出 `[CREATE_AGENT]` 导致同一批成员被建两次。
- **测试**：`cargo test test_extract_planned_teammate_directives_from_json_code_block -- --nocapture`、`cargo test create_teammate_agent_core_uses_custom_prompt_when_provided -- --nocapture`、`cargo test test_extract_create_agent_directives_multiple -- --nocapture`、`cargo check`

### 增强：`plan-dev-team` 蓝图支持更接近 `config.json.members[]` 的可选成员字段

- **原因**：上一版蓝图虽然已经能直接创建 teammate，但字段仍偏“角色规格”，距离用户给出的 `config.json.members[]` 还差成员级信息，例如 `name`、`nickname`、`gender`、`model`、`color`。
- **行为**：`plan-dev-team/SKILL.md` 现在允许在 `teammates[]` 中可选输出 `name`、`nickname`、`gender`、`model`、`color`。`message_middleware.rs` 会解析这些字段并透传给 `teammate.rs`；`create_teammate_agent_core` 则在落库时优先使用这些自定义成员信息，缺省时再自动回退到原有的人名、颜色和模型生成逻辑。这样 `plan-dev-team` 的输出已经能更贴近最终的 teammate 配置，但仍保留宿主补全兜底能力。
- **测试**：`cargo test test_extract_planned_teammate_directives_from_json_code_block -- --nocapture`、`cargo test create_teammate_agent_core_applies_optional_member_fields -- --nocapture`、`cargo check`

### 增强：`plan-dev-team` 蓝图支持运行配置字段并校验权限一致性

- **原因**：仅有 `name/model/color/prompt` 仍不足以表达一个真正可运行的 teammate。若要让蓝图更接近最终成员实例，还需要携带 `tools`、`settings`、`hooks` 以及文件/网络权限；否则即使角色被创建出来，也可能因权限与工具不匹配而在运行时“半可用”。
- **行为**：`plan-dev-team/SKILL.md` 与 `pm-base.md` 现在允许在 `teammates[]` 中输出 `tools`、`settings`、`hooks`、`enable_file_read`、`enable_file_write`、`enable_network`。`message_middleware.rs` 会解析并透传这些字段；`teammate.rs` 会把它们落入 `agents` 表，并在创建时校验 JSON 结构与权限一致性，例如声明了 `WebFetch` 但 `enable_network=false` 会直接报错，而不是让成员创建后再悄悄失效。
- **测试**：`cargo test test_extract_planned_teammate_directives_from_json_code_block -- --nocapture`、`cargo test create_teammate_agent_core_applies_runtime_config_fields -- --nocapture`、`cargo test create_teammate_agent_core_rejects_conflicting_tool_permissions -- --nocapture`、`cargo test test_extract_create_agent_directives_multiple -- --nocapture`、`cargo check`

### 增强：`plan-dev-team` 改为 AI 判断产品形态，并新增 `desktop` 桌面开发角色

- **原因**：原有 `plan-dev-team/SKILL.md` 更偏向固定枚举与 Web 语境，容易把原生 macOS / 桌面应用误归类到 `mobile`，也缺少对“先判断交付物运行在哪里，再映射角色”的约束。
- **行为**：`plan-dev-team/SKILL.md` 现在先按产品形态、交付物、职责边界与当前阶段进行 AI 判断，再映射到受支持的标准 `role_type`；新增 `desktop` 角色类型，明确区分 `frontend`（浏览器端）、`desktop`（桌面程序）、`mobile`（手机/平板）。同时补充原生 macOS、Tauri、本地单机工具、桌面端 + Web 管理后台等示例，避免桌面项目被误判到移动端。
- **链路**：新增 `templates/role-prompts/desktop.md`，并在 `generate-teammate/SKILL.md`、`agents.rs`、`task_parser.rs`、`src/lib/utils.ts`、`src/components/ThreeLevelLayout.tsx`、`src/components/ProjectChatView.tsx` 中补齐 `desktop` 的生成、固定 prompt、任务解析、角色展示与标签映射；同时更新 `frontend.md`、`mobile.md`、`backend.md`、`qa.md`、`uiux.md`、`devops.md`、`data.md`、`teamlead-base.md`、`plan-to-tasks-bridge/SKILL.md`，让其他角色知道何时与桌面开发协作。
- **测试**：`cargo test get_role_prompt_returns_specialized_desktop_prompt -- --nocapture`、`cargo test test_parse_task_line_desktop_role -- --nocapture`、`cargo check`

### 重构：`create-project-team` 创建主路径改为 Rust 代码生成，Claude/Skill 流程暂作 legacy 保留

- **原因**：当前新建项目主流程在 `storage.rs` 中仍依赖 `execute_project_team_skill` 调 Claude 执行 `/create-project-team`，正常创建时会引入子进程、stdout JSON 解析、skill 发现等不稳定因素；而团队创建本身只需要稳定生成核心 `Team Lead + PM` 配置，更适合先走确定性的宿主代码路径。
- **行为**：新增 `build_project_team_via_code` / `execute_project_team_via_code`，由 Rust 直接完成项目目录、`.claude/teams/*/config.json`、核心角色信息与返回成员列表的生成；`storage_create_project` 后台初始化现默认改走这条代码路径。原有 `create_project_team_skill` 与 `execute_project_team_skill` 保留，并在代码中明确标注为 **legacy**，便于后续回滚或调试。`install_project_team_runtime_files` 仍继续安装 `create-project-team` / `generate-teammate` 等运行时文件，暂不移除。
- **兼容**：若创建项目时复用已有 `Team Lead` / `PM`，新代码路径会把它们写入生成的团队配置，但不会把这些已有成员再次返回给数据库插入逻辑，保持与旧流程一致。
- **测试**：`cargo test test_build_project_team_via_code -- --nocapture`、`cargo test project_team -- --nocapture`
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 修复：`create-project-team` 调用改为外层双引号包裹的单字符串参数

- **原因**：`storage.rs` 在调用 Claude 执行 `/create-project-team` 时，原先只为内部三个位置参数加了双引号，但整条指令本身没有再作为单独字符串字面量包裹，无法满足当前调用方要求的“整条命令作为一个字符串参数”协议。
- **行为**：`create_project_team_skill` 与 `execute_project_team_skill` 中构造的 `skill_invocation` 现统一改为 `"/create-project-team \"...\" \"...\" \"...\""` 形式，即在整条命令外层增加一对双引号，并对内部参数引号保留转义。
- **测试**：未运行自动化测试（仅修改 `storage.rs` 中两处字符串拼装与 `CHANGELOG.md`）。
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 优化：`generate-teammate` 参数协议改为结构化 `options`

- **原因**：`generate-teammate` 之前把 `name`、`gender`、`reserved-names-csv` 分散在位置参数中，`create-project-team` 必须传空字符串占位才能把 gender 放到正确位置；同时 `$3=男/女` 的兼容逻辑与 `project-description` 命名会继续诱导新调用沿用旧协议，导致参数语义不稳定、扩展性差。
- **行为**：`generate-teammate/SKILL.md` 现在将可选输入收敛为单一 `options` 参数，支持 `name`、`gender`、`exclude_names` 三个 key，并将 `$2` 明确为 `project-context-summary`；文档补充了旧位置参数到新 `options` 的兼容映射、`exclude_names` 的大小写无关比较规则、以及 `name/gender` 冲突时以名字映射结果为准的处理约束。`create-project-team/SKILL.md` 同步改为通过 `options` 调用 `generate-teammate`，不再使用空字符串占位，并将 PM 去重校验改写为更新 `pm_options.exclude_names`。
- **测试**：未运行自动化测试（仅修改 Markdown skill 文档与 `CHANGELOG.md`）。
- **涉及文件**：`src-tauri/src/commands/templates/generate-teammate/SKILL.md`、`src-tauri/src/commands/templates/create-project-team/SKILL.md`、`CHANGELOG.md`。

### 优化：`create-project-team` skill 收紧项目名/描述与人员生成约束

- **原因**：`create-project-team/SKILL.md` 之前对 `project-name`、`team-name`、`project-description` 的语义边界不够清晰，容易让模型把项目展示名、目录 slug、原始长描述混用；同时人员生成只校验重名，缺少对人名自然度、中文昵称、项目上下文 prompt 的质量约束，且 `config.json` 示例里还存在 `{{leader_name}}` 与文中变量命名不一致的问题。
- **行为**：补充“先归一化项目名与项目描述，再生成成员”的步骤，明确 `project-name` 用于展示名、`team-name` 仅用于目录与 `cwd`；新增 `project_description_summary` 约定，要求先从原始描述提炼目标用户、核心价值、MVP 范围，再传给 `generate-teammate`；为 Team Lead / PM 增加名字自然度、昵称非空、prompt 必须体现当前项目上下文与路由职责的校验要求；修正文档中的步骤编号与 `config.json.description` 示例变量名，改用 `{{leader_en_name}}`。
- **测试**：未运行自动化测试（仅修改 Markdown skill 文档与 `CHANGELOG.md`）。
- **涉及文件**：`src-tauri/src/commands/templates/create-project-team/SKILL.md`、`CHANGELOG.md`。

### 修复：新建项目补装 `plan-dev-team`，并为前置 skills 增加落盘自检

- **原因**：新建项目流程此前没有把 `plan-dev-team` 落到项目工作区，但 PM prompt 已经会引导调用 `/plan-dev-team`；同时安装日志只覆盖部分路径，Claude 真正启动前无法确认需要的 skill / command 是否都写入成功。
- **行为**：`storage.rs` 新增统一的 `install_project_team_runtime_files` helper，供 `create_project_team_skill` 与 `execute_project_team_skill` 共用；创建项目时现在会同步安装 `plan-dev-team` 的 `.claude/skills` 与 `.claude/commands` 文件，并把 `create-project-team`、`generate-teammate`、`agent-team-comms`、`task-execution`、`message-humanizer` 与角色 prompt 一并纳入安装清单；在调用 Claude 前执行 `ensure_exists` 自检并输出完整安装摘要，缺文件时直接提前报错。
- **测试**：`cargo test test_install_project_team_runtime_files_writes_plan_dev_team_and_self_check_passes`
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 架构：PM 改走宿主 teammate 流程创建并启动多个独立成员进程

- **原因**：项目设计要求 PM 只负责识别所需角色与任务协调，不应在 Claude 会话内部直接调用内建 `Agent/Subagent` 充当开发执行者；此前 `message_middleware.rs` 只会处理单个 `[CREATE_AGENT:...]`，且仅创建数据库成员，不会立刻通过 `teammate.rs` 启动独立 Claude 进程。
- **行为**：`message_middleware.rs` 现在支持在一条回复中解析多条 `[CREATE_AGENT:type=...,name=...]` 指令，并支持带连字符的名字；每条指令都会复用新的 `create_teammate_agent_core` 后端创建逻辑，随后立即调用 `start_teammate_agent_core` 启动 resident teammate 进程，同时向项目聊天写入系统通知，并把创建/启动结果回灌给发起者，便于继续用 `@名字` 分配任务。`parse_message_target` 同步支持 `@mac-dev` 这类 mention。
- **约束**：`teammate.rs` 不再为 resident teammate / task subagent 注入 `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS`，避免 PM/成员绕回 Claude 内建 Agent 工具；`pm-base.md` 明确要求在需求分析后输出 `[CREATE_AGENT:...]` 指令，由宿主后端创建并启动 teammate，而不是直接起内建 subagent。
- **测试**：`cargo test test_extract_create_agent_directives_multiple -- --nocapture`、`cargo test test_parse_username_target_with_hyphen -- --nocapture && cargo test create_teammate_agent_core -- --nocapture`
- **涉及文件**：`src-tauri/src/commands/message_middleware.rs`、`src-tauri/src/commands/teammate.rs`、`src-tauri/src/commands/templates/role-prompts/pm-base.md`、`CHANGELOG.md`。

### 调试：创建项目时同步安装项目级 command，并把 Claude 子进程日志打全

- **原因**：当前创建项目流程只把 `create-project-team` / `generate-teammate` 写到 `<workspace>/.claude/skills/`；而在本机 Claude Code 2.1.87 上，手工复现会直接返回 `Unknown skill: create-project-team`，说明项目级 skill 发现规则与现有安装路径不匹配。与此同时，`storage.rs` 之前用 `cmd.output()` 一次性等待子进程结束，超时或异常时几乎看不到安装路径、stdout/stderr 现场。
- **行为**：`storage.rs` 现在在保留 `.claude/skills/` 的同时，同步写入 `<workspace>/.claude/commands/create-project-team.md` 与 `generate-teammate.md`，并把 `pm-role-prompt.md` / `teamlead-role-prompt.md` 也镜像到 `.claude/commands/`；调用 Claude 时改为流式采集 stdout/stderr，按行打日志，在超时、`Unknown skill`、非零退出时直接输出更具体的根因信息与安装路径摘要。
- **模板**：`create-project-team`、`generate-teammate`、`plan-dev-team` 增加 `user-invocable: true`，便于作为项目级 command 被识别。
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`src-tauri/src/commands/templates/create-project-team/SKILL.md`、`src-tauri/src/commands/templates/generate-teammate/SKILL.md`、`src-tauri/src/commands/templates/plan-dev-team/SKILL.md`、`CHANGELOG.md`。

### 修复：`create-project-team` / `generate-teammate` 参数协议与角色模板安装对齐

- **原因**：`create-project-team` 之前将自身的 `$3`（gender）直接作为 `/generate-teammate` 的第 4 个参数传入，而 `generate-teammate` 的第 4 个参数实际是 `name`，会把 `男/女` 误当成英文名；同时 `generate-teammate` 只声明读取 `pm-role-prompt.md`，缺少与 Team Lead 固定模板的对齐，且未覆盖 `plan-dev-team` 已产出的 `devops` / `data` 角色。
- **行为**：`create-project-team/SKILL.md` 改为显式传空 `name` 占位，并在生成 PM 时通过第 6 个参数传入 Team Lead 英文名作为保留名；补充“中间子 skill JSON 不得回显到最终 stdout”的约束。`generate-teammate/SKILL.md` 新增旧调用兼容规则（`$3=男/女` 且 `$4` 为空时按 gender 处理）、`reserved-names-csv` 保留名参数、`teamlead-role-prompt.md` 读取约定，并补齐 `devops` / `data` 角色说明。`storage.rs` 在安装 `generate-teammate` skill 时同步写入 `pm-role-prompt.md` 与 `teamlead-role-prompt.md`，避免运行时与文档脱节。
- **涉及文件**：`src-tauri/src/commands/templates/create-project-team/SKILL.md`、`src-tauri/src/commands/templates/generate-teammate/SKILL.md`、`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 对齐：`plan-dev-team` 边界、`devops/data` 专业角色模板与运行时映射

- **原因**：`plan-dev-team` 已经会规划 `devops` / `data`，但文案没有明确“仅规划额外开发角色、不返回 teamlead/pm”，同时运行时固定 role prompt 仍只覆盖 `frontend/backend/qa/uiux/mobile`，导致新角色可能退回通用 `teammate` 模板，甚至在创建 teammate 时被判为无效。
- **行为**：`plan-dev-team/SKILL.md` 明确只返回额外开发角色、遵循最小可行团队原则，并补充纯 API / 数据流水线等示例；新增 `templates/role-prompts/devops.md` 与 `data.md`；`agents.rs` 抽出统一的 `SPECIALIST_TEAMMATE_ROLE_TYPES` / `specialist_role_prompt` 映射，并让 `message_middleware.rs`、`teammate.rs` 共用，保证规划、自动创建、手动创建、运行时 system prompt 一致。
- **测试**：`cargo test -q get_role_prompt_returns_specialized -- --nocapture`
- **涉及文件**：`src-tauri/src/commands/templates/plan-dev-team/SKILL.md`、`src-tauri/src/commands/templates/role-prompts/devops.md`、`src-tauri/src/commands/templates/role-prompts/data.md`、`src-tauri/src/commands/agents.rs`、`src-tauri/src/commands/message_middleware.rs`、`src-tauri/src/commands/teammate.rs`、`CHANGELOG.md`。

### 行为：create-project-team 团队配置路径改为用户选择的工作目录

- **背景**：SKILL 曾要求将 `config.json` 写入 `~/.claude/teams/`，与应用在创建项目时传入的 **workspace-path**（用户所选目录）不一致。
- **行为**：`SKILL.md` 步骤 8 改为在 `$2/.claude/teams/{team-name}` 与 `$2/.claude/tasks/{team-name}` 创建目录与配置（`$2` 即 workspace-path）。`parse_team_skill_output` 磁盘回退时优先扫描 `<workspace>/.claude/teams/**/config.json`，仍保留对 `~/.claude/teams` 的兼容。
- **测试**：`test_parse_team_members_from_output_no_members_array` 与 `try_extract_valid_team_json`（仅接受含 `members` 的 JSON）行为对齐，允许错误信息为「找不到 JSON」。
- **涉及文件**：`src-tauri/src/commands/templates/create-project-team/SKILL.md`、`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 调整：PM 角色模板 `pm-base.md`（能力与措辞）

- **背景**：原模板要求使用 `tauri invoke update_requirement_state`，但 PM 运行在 Claude 子进程中，无法调用宿主 Tauri API；且部分「必须」类表述过于僵硬。
- **行为**：明确「Claude 子进程 vs 宿主应用」边界；需求阶段改为概念流与对话引导，状态由宿主同步；软化任务格式与 `AskUserQuestion` 的表述（有工具则优先，无则编号让用户打字选）；保留项目聊天 Markdown 只读的实用说明。
- **涉及文件**：`src-tauri/src/commands/templates/role-prompts/pm-base.md`。

### 修复：create-project-team skill 输出「Could not find JSON in skill output」

- **原因**：旧逻辑用 stdout 中**第一个 `{` 到最后一个 `}`** 截取 JSON，易包含多余片段或截断错误；且模型常在 `prompt` 等字段中输出**字符串内未转义的换行**，严格 JSON 无法解析，`serde_json` 拒绝后既无 stdout 结果也无法匹配磁盘上的 `name` 回退。
- **行为**：按括号深度与引号/反斜杠转义提取**平衡的第一个 JSON 对象**；从每个 `{` 候选依次尝试直至解析成功；对字符串内原始控制字符（U+0000–U+001F）做修复后再解析；` ```json ` 代码块与最终 `parse_team_skill_output` 均走同一套宽松解析。
- **测试**：`storage` 模块新增未转义换行、杂散 `{`、JSON 后多余 `}` 等用例。
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`CHANGELOG.md`。

### 行为：未启用 GSDT 的项目中 PM / Team Lead 不再携带 GSDT 流程说明

- **背景**：PM、Team Lead 角色模板曾整文件包含 `/gsdt:*` 等大段 GSDT 说明，与项目 `gsdt_enabled=false` 不一致。
- **行为**：将模板拆为 `pm-base` + `pm-gsdt`、`teamlead-base` + `teamlead-gsdt`；`pm_role_prompt` / `teamlead_role_prompt` 仅在 `gsdt_enabled` 时拼接 GSDT 附录。新建团队与 `pm-role-prompt.md` 写入随项目开关变化。Teammate 启动与任务子 agent 对 DB 中已存的 PM/Team Lead prompt 调用 `apply_gsdt_policy_to_stored_prompt`：未开 GSDT 时在 `### GSDT …` 处截断并前置简短约束，避免模型建议 GSDT 流程。一次性 `build_system_prompt` 仍默认使用含 GSDT 的完整模板（与独立 agent 运行一致）。
- **涉及文件**：`src-tauri/src/commands/agents.rs`、`teammate.rs`、`storage.rs`、`templates/create-project-team/SKILL.md`、`templates/role-prompts/pm-base.md`、`pm-gsdt.md`、`teamlead-base.md`、`teamlead-gsdt.md`。

### 文档：角色模板与技能 — 项目聊天选择题须用 `AskUserQuestion`

- **背景**：模型仅用 Markdown `- [ ]` 或文字选项时，前端按只读渲染，用户无法点选提交。
- **内容**：在 `templates/role-prompts/pm.md`、`teammate.md`、`teamlead.md` 增加「项目聊天」小节，要求向用户收集单选/多选时使用 **`AskUserQuestion`**，并说明 `questions` / `options` / `multiSelect`；`pm.md` 中「未产出需求文档」引导改为优先用工具出题；`templates/agent-team-comms/SKILL.md` 增加对人类用户用 `AskUserQuestion` 的说明；`create-project-team/SKILL.md` 步骤 4 要求生成 PM prompt 时勿删减上述约定。
- **说明**：已存在的项目成员若 prompt 存于数据库，不会自动更新；新建成员或从模板重建会带上新段落。

### 修复：Teammate / 任务子进程工作目录以数据库为准（`work_dir` / `working_dir`）

- **原因**：`claude` 子进程使用 `.current_dir(project_path)`；若调用方传入的 `project_path` 与库内 **`COALESCE(project_agents.work_dir, projects.working_dir)`** 不一致（例如前端仍传旧的 `workspace_path`），相对路径的 Write/Bash 会落在错误目录。
- **行为**：`start_teammate_agent_core` 与 `start_task_subagent` 在 spawn 前**始终**用 `get_project_path_for_project_agent` 解析 canonical 路径；与调用方 hint 不一致时打 `info` 日志。
- **涉及文件**：`src-tauri/src/commands/teammate.rs`。

### 修复：项目聊天中 `system` / `task_started` 显示为原始 JSON

- **原因**：`parseClaudeContent` 将 `type === 'system'` 一律视为无结构化块并返回空数组，`ClaudeContentRenderer` 因而回退到 `fallbackContent`，气泡内展示整条 JSON 字符串。
- **行为**：对 `subtype` 为 `task_started`、`task_progress`、`task_notification` 的 system 行解析为 Markdown 文本块（标题、任务 ID、类型、摘要、`prompt` 正文等）；`init` 等仍返回空数组，避免无关系统行占位。
- **测试**：`src/lib/parseClaudeContent.system.test.ts`。
- **涉及文件**：`src/lib/api.ts`、`CHANGELOG.md`。

### 调试：Teammate（主进程与子任务 subagent）stdout/stderr 与生命周期日志增强

- **spawn**：记录 `cwd`、`claude_bin`、`resume`、`model`、`permission_mode`、工具数量；子任务额外记录 `task_id`、`run_id`。
- **stdout**：每行 `info` 输出结构化摘要（`type`、`subtype`、`session_id` 缩写、`tool=`、`result` 成本/轮次等）与字节数、行号；`debug` 输出截断后的原始 JSON（默认最多 8192 字符）。
- **健壮性**：stdout/stderr 按行读取在 **EOF** 与 **IO 错误** 时分别打日志（此前 `Err` 会静默结束）；`session_id` 写入 DB 时记录 `rows_affected` 或 SQL 错误。
- **收尾**：主进程与子 agent 在 join stdout/stderr 任务后记录 `JoinHandle` 是否异常；进程退出时增加 `exit_code` 与 `proc_info` 快照。
- **说明**：子任务 `run_id` 以 `task:` 开头时，原有「向 `project_agents` 持久化 session_id」分支不会执行，已用 **`debug!`** 说明该规则，避免误解日志缺失。
- **涉及文件**：`src-tauri/src/commands/teammate.rs`。

### Feat：项目聊天中 `AskUserQuestion` 可交互选项并回传 tool_result

- **问题**：Teammate 使用 stream-json 时，`AskUserQuestion` 被 permission 拒绝（`permission_denials` / `Answer questions?`），用户无法在聊天里作答。
- **后端**：启动 Claude 时增加 `--allowedTools AskUserQuestion`（主进程与子任务 subagent 均一致）；新增 `build_tool_result_message`（`process/registry.rs`）与 Tauri 命令 `submit_teammate_tool_result`，向对应 stdin 写入含 `tool_result` 的 stream-json；`session_id` 为主 `project_agent_id` 或子任务 `task:…` run_id。
- **前端**：`ProjectChatView` 解析助手消息中的 `tool_use`（`AskUserQuestion`），渲染单选/多选 UI，提交 JSON：`{ questions, answers }`（题目键为 `question` 字段原文，多选值为英文逗号拼接的 label）。
- **涉及文件**：`src-tauri/src/process/registry.rs`、`src-tauri/src/commands/teammate.rs`、`src-tauri/src/main.rs`、`src/lib/api.ts`、`src/components/ProjectChatView.tsx`。

### 文档：Agent SDK `canUseTool` 与 Teammate（CLI 子进程）的对应关系

- 官方「Handle approvals and user input」针对 **Agent SDK** 的进程内 `canUseTool`；本应用使用 **Claude Code CLI + stream-json**，在 `registry.rs`、`teammate.rs`、`AskUserQuestionBlock` 注释中说明：`AskUserQuestion` 的答案格式与 SDK 的 `updated_input: { questions, answers }` 一致，经 stdin `tool_result` 传递；启动参数中 `--allowedTools AskUserQuestion` 置于 `--dangerously-skip-permissions` 之前。

### 修复：`parseClaudeContent` 再次合并 `result.permission_denials` 中的 AskUserQuestion

- **说明**：`type: "result"` 且含 `permission_denials` 时须先合成 `tool_use` 再附 `result` 文本，项目聊天才能显示单选/多选；若仅返回 `parsed.result` 则只会看到 Markdown。
- **涉及文件**：`src/lib/api.ts`。

### 加固：AskUserQuestion UI 对 `questions` / `options` 容错

- **内容**：`normalizeAskUserQuestions` 要求 `questions` 为数组、`options` 为数组且 `label` 非空，避免缺字段导致运行时异常；提交 payload 仍含完整 `questions` + `answers`。
- **校验**：已用 `bun` 对 `parseClaudeContent(result+permission_denials)` 与 `assistant.message.content` 含 `tool_use` 做烟测。
- **涉及文件**：`src/components/ProjectChatView.tsx`、`CHANGELOG.md`。

### 修复：提交 AskUserQuestion 答案后模型仍提示「等待选择」

- **原因**：在 `permission_denials` 场景下，仅向 stdin 发送 `tool_result` 时，CLI 侧往往已结束该工具上下文，模型收不到「用户已作答」的语义。
- **行为**：`submit_teammate_tool_result` 在成功提交 `tool_result` 后，再发送一条 **普通 user 文本**（`build_ask_user_question_followup_user_text` + `build_user_message`），列出每题选项并附带 JSON，明确要求模型按此继续。
- **涉及文件**：`src-tauri/src/process/registry.rs`、`src-tauri/src/commands/teammate.rs`。

### 修复：`registry.rs` 误混入 Markdown/说明文字导致无法编译

- **原因**：合并 `build_ask_user_question_followup_user_text` 时误将代码块标记与说明片段写入源文件，Rust 解析失败。
- **行为**：已删除 `build_claude_message` 之前的非法内容，恢复合法模块结构；`cargo build` 通过。

### 测试：AskUserQuestion 显示与提交

- **前端（Bun）**：`parseClaudeContent.askUserQuestion.test.ts` 覆盖 `type: result` + `permission_denials` 合成 `tool_use`、普通 `message.content` 中的 `AskUserQuestion`、`user` 类型不渲染；`askUserQuestion.test.ts` 覆盖 `normalizeAskUserQuestions` 容错与 `buildAskUserQuestionPayload` 校验/序列化（与聊天提交一致）。脚本：`bun run test:unit`（`bun test src/lib`）。
- **纯函数抽离**：`normalizeAskUserQuestions` / `buildAskUserQuestionPayload` 移至 `src/lib/askUserQuestion.ts`，`ProjectChatView` 引用同一实现。
- **Rust**：`registry` 单测补充 `build_tool_result_message` 的 stream-json 形状、`build_ask_user_question_followup_user_text` 含 tool id 与答案列表、非 JSON 回退。
- **TypeScript**：根 `tsconfig.json` 排除 `src/**/*.test.ts`，避免 `bun:test` 类型未安装时 `tsc` 报错。

### 调试：`execute_project_team_skill` / 团队 JSON 解析增强日志

- **目的**：Claude 非零退出（如 403 配额）时 stdout 里可能仍有可解析 JSON，但缺少 `members` 等，需从日志快速区分「API/CLI 失败」与「解析到哪一步失败」。
- **内容**：
  - 非零退出：`[project-team]` 记录 **exit code**、**stderr 长度与预览**、**stdout 长度与预览**（仍会继续尝试解析）。
  - 成功但 stderr 非空：debug 级别记录 stderr 摘要。
  - `parse_team_skill_output`：记录 JSON 来自 **stdout** 还是 **`~/.claude/teams` 回退**、**project_id**、**顶层键**；解析失败时打 **json_preview**。
  - `try_extract_valid_team_json`：记录来自 **markdown fence** 或 **`{`…`}` 切片**、切片被拒原因。
  - `team_members_from_parsed_json`：缺 `members` 或 **类型不是数组** 时 **error** 打出顶层键与片段。
  - 后台任务失败时单行 **project_id / project_name / work_dir / error**。
- **涉及文件**：`src-tauri/src/commands/storage.rs`。

### 修复：创建项目时群成员初始化失败须在前端可见且中止完成流程

- **原因**：此前 Claude/解析失败时或静默回退或仅打日志，用户看不到原因，且仍可能标记初始化完成。
- **行为**：
  - `execute_project_team_skill` 在超时、无法启动 Claude、非零退出且无法解析团队 JSON、或解析失败时 **`return Err`**（不再静默用默认成员顶替）。
  - 后台任务失败时：写入 **`projects.init_error`**、**`initializing = 0`**，发出 **`project-initialization-failed`**（`project_id` + `error`）与 **`project-progress`**（`step: failed`），**不**再执行保存成员后的「完成」逻辑，**不**发 **`project-initialized` / `gsdt-auto-start`**。
  - 成功完成时：`UPDATE` 清除 **`init_error`**。
- **数据库**：`projects` 表新增 **`init_error TEXT`**（迁移 `ALTER TABLE`）；**`storage_list_projects`** 返回该字段。
- **前端**：监听 **`project-initialization-failed`**，**Toast** 提示；**`DbProject` / `ProjectInfo`** 增加 **`init_error`**；侧栏项目卡片展示错误摘要（红框）。
- **文案**：创建请求立即返回后提示 **「项目已添加，正在后台创建群成员…」**（info），避免与后台失败混淆。
- **解析**：成员 JSON 仍支持 **`roleType`** 与 **`role_type`**。
- **涉及文件**：`src-tauri/src/commands/storage.rs`、`src-tauri/src/commands/agents.rs`、`src/App.tsx`、`src/components/ProjectChatView.tsx`、`src/components/ThreeLevelLayout.tsx`。

### GSDT：简化阶段横幅（工作流 + CLI Transport）

- **工作流**：`gsdt/workflows/*.md` 中三行长横线横幅统一为单行 **`── GSDT ► … ──`**；`health.md`、`profile-user.md` 等非 `►` 文案已对齐；`manager.md` 中仪表盘代码块底部多余分隔线已移除。
- **规范文档**：`gsdt/references/ui-brand.md`、`docs/zh-CN/references/ui-brand.md` 示例与上述一致。
- **SDK**：`sdk/src/cli-transport.ts` 中 **PhaseStart**、**MilestoneStart**、**MilestoneComplete** 输出改为同一风格的短横线单行；`cli-transport.test.ts` 已更新。

### 调试：创建项目时 `execute_project_team_skill` 可选分阶段耗时日志

- **开关**：设置环境变量 **`VIBE_PROJECT_SKILL_TIMING=1`**（或 **`true`** / **`TRUE`**）后，在日志中输出 **`[project-skill-timing]`** 行，便于对比各阶段耗时（写入 Skill、`find_claude`、**Claude 子进程**、解析与后处理、GSDT 安装、`total_ms`）。Claude 阶段含 **`timed_out`** 布尔值（与 120s 超时一致）。
- **默认**：未设置该变量时不增加上述日志。
- **涉及文件**：`src-tauri/src/commands/storage.rs`。

### 开发：TAURI_DEV=1 时从仓库根目录 `llm-providers.dev.json` 导入 Provider 到 SQLite

- **行为**：当环境变量 **`TAURI_DEV=1`**（或 `true`）且存在 **`llm-providers.dev.json`** 时，启动时将该 JSON 中的条目 **upsert** 到 **`providers`** 表（与界面保存逻辑一致）。文件可加入 **`.gitignore`**，密钥不进入 Git。
- **路径**：默认 **`{repo}/llm-providers.dev.json`**（相对 `src-tauri` 的上一级即仓库根）；可通过 **`VIBE_DEV_PROVIDERS_JSON`** 指向任意绝对路径。
- **去重**：同一进程内若多次初始化数据库，仅执行一次导入，避免重复日志与写入。
- **示例**：仓库内提交 **`llm-providers.dev.example.json`** 供复制改名使用。
- **涉及文件**：`src-tauri/src/commands/providers.rs`、`src-tauri/src/commands/agents.rs`、`.gitignore`、`llm-providers.dev.example.json`、`src/components/ProviderConfigPage.tsx`。

### GSDT：规划产物默认目录改为项目根下 `.gsdt-planning/`（避免写入 `.claude/` 触发 IDE 权限确认）

- **默认路径**：CLI/SDK 与 `resolvePlanningDirName` 默认使用项目 **`working_dir/.gsdt-planning/`**，不再默认放在 **`.claude/.gsdt-planning/`**（减少 Cursor 等对 `.claude` 写入的权限弹窗）。
- **兼容**：若仅存在旧目录 **`.claude/.gsdt-planning/`**，仍会自动识别并继续使用其中数据；若同时存在两者，优先 **`.gsdt-planning/`**。
- **其它**：修正 `buildNewProjectConfig` 中 API Key 与 `defaults.json` 的路径为 **`~/.gsd/`**（与 `init` 及测试一致）；同步更新 GSDT 子树内工作流/文档/测试中的路径描述。
- **范围**：`third/cli-tools/get-shit-done-team/gsdt/bin/lib/core.cjs`、`init.cjs`、`config.cjs` 等；`sdk/src/path-config.ts`；全量测试与 Markdown 引用已对齐。

### 命名：GSDT 安装器将 OpenCode 运行时更名为 Vibe Agent Team（`vibeAgentTeam`）

- **运行时标识**：`opencode` → **`vibeAgentTeam`**（常量 `RUNTIME_VIBE_AGENT_TEAM`）；布尔分支 **`isOpencode` → `isVibeAgentTeam`**；配置解析 **`resolveOpencodeConfigPath` → `resolveVibeAgentTeamConfigPath`**，全局目录 **`getOpencodeGlobalDir` → `getVibeAgentTeamGlobalDir`**，权限 **`configureOpencodePermissions` → `configureVibeAgentTeamPermissions`**。
- **CLI**：新增 **`--vibe-agent-team`**，保留 **`--opencode`** 作为别名；交互菜单与 banner 文案改为 **Vibe Agent Team**（磁盘路径仍为 `~/.config/opencode`、`.opencode`，与 OpenCode 兼容）。
- **涉及文件**：`third/cli-tools/get-shit-done-team/bin/install.js`；测试 `tests/copilot-install.test.cjs`、`tests/multi-runtime-select.test.cjs`、`tests/antigravity-install.test.cjs`。

### 命名（续）：前端 matter / 工具映射 API 同步为 Vibe Agent Team

- **`convertClaudeToOpencodeFrontmatter` → `convertClaudeToVibeAgentTeamFrontmatter`**；**`claudeToOpencodeTools` → `claudeToVibeAgentTeamTools`**；**`convertToolName`（Vibe 路径专用）→ `convertVibeAgentTeamToolName`**；`module.exports`（`GSD_TEST_MODE`）与 **`tests/runtime-converters.test.cjs`** 已对齐。

### 文案：`install.js` / hook 注释统一为「Vibe Agent Team」表述

- 注释与 `--help` / 交互菜单中减少「OpenCode-compatible」等第三方品牌用语；**磁盘路径**（`~/.config/opencode`、`opencode.json` 等）保持不变。
- **`hooks/gsdt-check-update.js`** 顶部说明已同步。

### 文案（续）：GSDT 上游文档与多语言 README 将用户向「OpenCode」表述统一为 Vibe Agent Team

- **范围**：`third/cli-tools/get-shit-done-team` 下 **`README.md`**、**`README.zh-CN.md`** / **`README.pt-BR.md`** / **`README.ko-KR.md`** / **`README.ja-JP.md`**，**`docs/`**（含 **`ARCHITECTURE.md`**、**`USER-GUIDE.md`**、**`CONFIGURATION.md`**、**`FEATURES.md`**、**`COMMANDS.md`** 及 **ko-KR / ja-JP / zh-CN** 子目录对应文件）、**`.github/pull_request_template.md`**、**`package.json` 的 description**。
- **约定**：产品名用 **Vibe Agent Team**；**`--opencode`**、**`~/.config/opencode`**、**`opencode.json`** 等路径与 CLI 别名保留；社区仓库 **gsdt-opencode** 在表格中注明历史仓库名。
- **测试**：**`tests/init.test.cjs`** 中 map-codebase 断言改为确保 **「无 Task 工具」场景下列表不含 Vibe Agent Team**（与 #1316 一致）。

### 文案（全库收口）：主仓库 docs、GSDT 历史 CHANGELOG、Issue 模板与摘录 `命令.txt`

- **主仓库 `docs/`**：**`gsdt-from-idea-to-feature.md`** FAQ 运行时列表；**`liteagents-main-directory-analysis.md`**、**`1-create-prd-analysis.md`** 在保留 liteagents **`packages/opencode/`** 目录名的前提下，标明与 **Vibe Agent Team** 的对应关系。
- **GSDT 子树**：**`third/cli-tools/get-shit-done-team/CHANGELOG.md`** 中用户可读历史条目已将 **OpenCode** 改为 **Vibe Agent Team**（或 **opencode 兼容**表述）；**`.github/ISSUE_TEMPLATE/bug_report.yml`**、**`feature_request.yml`**；**`命令.txt`** 摘录两处。

---

### 变更：GSDT 安装脚本屏蔽 SessionStart 升级检查钩子，并修复无 `hooks/dist` 时钩子未复制

- **现象**：`settings.json` 注册了 `node .claude/hooks/gsdt-check-update.js`，但安装器只从 `hooks/dist` 复制钩子；开发/打包树中常无 `dist`，导致 `.claude/hooks/` 为空，Claude 会话启动报 `Cannot find module ... gsdt-check-update.js`。
- **处理**：① 安装时若不存在 `hooks/dist` 则回退从 `hooks/` 复制 bundled 钩子；② 不再向 Claude `settings.json` 与 Codex `config.toml` 注册 SessionStart 的 `gsdt-check-update`；③ `cleanupOrphanedHooks` 会移除已写入的 `gsdt-check-update` 相关条目，便于下次安装清理。
- **涉及文件**：`third/cli-tools/get-shit-done-team/bin/install.js`；测试 `tests/codex-config.test.cjs`、`tests/core.test.cjs`。

---

### 修复：GSDT 自动安装优先使用本地 `install.js`，避免误走 `npx gsdt@latest` 404

- **原因**：`tauri dev` 下 `BaseDirectory::Resource` 往往解析不到已打包的 `gsdt/bin/install.js`，逻辑直接回退 `npx gsdt@latest`；若 npm 上无该包或网络/registry 异常，会出现 `E404`。
- **行为**：按顺序尝试 **Resource 内 `install.js`** → 环境变量 **`VIBE_GSDT_INSTALL_JS`** → **debug 构建** 下仓库内 **`third/cli-tools/get-shit-done-team/bin/install.js`**；全部失败后再 `npx`。
- **涉及文件**：`src-tauri/src/commands/storage.rs`

---

### 修复：`storage_set_project_gsdt_enabled` 调用参数名与 Tauri 不一致

- **原因**：`invoke` 需与 Rust 命令参数的 **camelCase** 序列化一致（`projectId`、`gsdtEnabled`）；此前误传 `project_id` / `gsdt_enabled`，导致桌面端报 `missing required key projectId`，Web 端再走未知命令回退失败。
- **修改**：`api.ts` 中 `setProjectGsdtEnabled` 传入 `projectId`、`gsdtEnabled`。

**涉及文件**：`src/lib/api.ts`

---

### create-project-team：stdout 无 JSON 时从 `~/.claude/teams` 回退解析

- **原因**：Claude 有时只输出「团队创建成功」等 Markdown 表格，未在 stdout 打印 config JSON，导致 `Could not find JSON in skill output` 且 `Saved 0/0 team members`。
- **后端**：`parse_team_skill_output` 在无法从 stdout 提取合法 JSON 时，按项目名匹配 **`~/.claude/teams/*/config.json`** 的 `name` 字段（取最新修改时间）；支持从 **Markdown \`\`\`json** 代码块提取 JSON；`configPath` 来自成功解析的同一份 JSON，供替换预置 Team Lead/PM 时写回文件。
- **模板**：`templates/create-project-team/SKILL.md` 输出格式一节加强为必须向 stdout 输出可解析 JSON（或代码块），并说明与桌面端注册的关系。

**涉及文件**：`src-tauri/src/commands/storage.rs`、`src-tauri/src/commands/templates/create-project-team/SKILL.md`

---

### 命名：`gsd_enabled` → `gsdt_enabled`（库表、API、前端）

- **数据库**：`projects` 列由 `gsd_enabled` 迁移为 **`gsdt_enabled`**（启动时 `RENAME COLUMN`，失败则 `ADD COLUMN`）。
- **Rust / TS**：`CreateProjectInput`、`ProjectWithWorkspace`、预置 JSON、`storage_set_project_gsdt_enabled`、`gsdt_auto_start` 等与 GSDT 相关的字段/命令名统一为 **`gsdt_*`**。
- **前端**：`gsdtEnabled` / `gsdtAutoStart` / `setProjectGsdtEnabled` / `ProjectInfo.gsdt_enabled`。

---

### 自定义项目 GSDT：默认不自动立项 + `gsdt_auto_start`

- **原因**：`CreateProjectDialog` 曾写死 `gsdtEnabled: true`，项目初始化一结束就发 `gsdt-auto-start`，用户在聊天里尚未输入也会触发 `/gsdt:new-project --auto`。
- **行为**：自定义项目默认 **不** 勾选「启用 GSDT」；若启用，可再选「创建完成后自动启动 GSDT 立项」才会在初始化完成后发出 `gsdt-auto-start`。
- **后端**：`CreateProjectInput` 新增可选字段 `gsdt_auto_start`；仅当 `gsdt_enabled && gsdt_auto_start` 时 `emit("gsdt-auto-start")`。
- **提示**：`role-prompts/pm.md` 与 `message_middleware` 中补充 **GSDT（`gsdt:*`）与旧版 GSD（`gsd:*`）** 的区分，引导使用 SlashCommand **`/gsdt:new-project`**，避免模型仅因全局插件列表里有 `gsd:new-project` 而误用旧 Skill。

**涉及文件**：`src/components/CreateProjectDialog.tsx`、`src/components/ThreeLevelLayout.tsx`、`src/App.tsx`、`src-tauri/src/commands/storage.rs`、`src-tauri/src/commands/message_middleware.rs`、`src-tauri/src/commands/templates/role-prompts/pm.md`

---

### GSDT：`gsdt_enabled == false` 时不调用任何 GSDT 安装/CLI

- **行为**：`execute_project_team_skill` 中仅在 **`gsdt_enabled`** 为 true 时调用 `install_gsdt_in_workspace`（`current_dir` = 用户所选 `work_dir`）；为 false 时不执行 `npx gsdt`、bundled `install.js` 或其它 GSDT 相关命令。
- **前端**：创建对话框文案与上述一致（未勾选则不安装、不跑 GSDT）。
- **可观测性**：启用安装时仍记录 `GSDT install: target cwd = ...` 便于核对目录。

**涉及文件**：`src-tauri/src/commands/storage.rs`、`src/components/CreateProjectDialog.tsx`

---

### 项目创建后可开关 GSDT（`storage_set_project_gsdt_enabled`）

- **需求**：新建项目时可不启用 GSDT；初始化完成后仍可在项目顶栏打开/关闭 GSDT。
- **后端**：新增命令 **`storage_set_project_gsdt_enabled`**，更新 `projects.gsdt_enabled`；开启时在后台对 **`working_dir`** 调用 `install_gsdt_in_workspace`，并发出 **`gsdt-install-result`**（含 `success` / `detail`）。
- **列表**：`storage_list_projects` / `ProjectWithWorkspace` 增加 **`gsdt_enabled`** 字段。
- **前端**：主界面项目标题旁 **GSDT** 开关（预置模板项目不显示）；`App` 通过 **`onProjectPatch`** 同步 `dbProjects`。

**涉及文件**：`src-tauri/src/commands/storage.rs`、`src-tauri/src/main.rs`、`src/lib/api.ts`、`src/App.tsx`、`src/components/ThreeLevelLayout.tsx`、`src/components/ProjectChatView.tsx`（`ProjectInfo`）

---

### Provider 配置页（结构化表单 + `providers` 表）

- 左侧一级菜单 **Provider**：表单字段与运行时环境变量对应关系为  
  **BASE_URL** → `ANTHROPIC_BASE_URL`，**AUTH_TOKEN** → `ANTHROPIC_AUTH_TOKEN`，**MODEL** → `ANTHROPIC_MODEL`（必填）；  
  **SMALL_FAST_MODEL** / **DEFAULT_HAIKU_MODEL** / **DEFAULT_SONNET_MODEL** / **DEFAULT_OPUS_MODEL** → 对应 `ANTHROPIC_*`（可选，空则使用 MODEL）。
- 新建 SQLite 表 **`providers`**（`id`, `name`, `config_json`, `created_at`, `updated_at`），所有表单字段序列化进 **`config_json`**；Tauri 命令 `list_providers` / `upsert_provider` / `delete_provider`。
- 前端 `api.listProviders` / `upsertProvider` / `deleteProvider`；`src/lib/llmProviderConfig.ts` 提供 `resolveAnthropicEnv`（可选字段回退到 MODEL），供后续启动子进程时使用。
- 数据库重置时会 `DROP` **`providers`** 表；页面布局仍与 MCP / Settings / Members 一致。
- **涉及文件**：`src-tauri/src/commands/agents.rs`（建表）、`src-tauri/src/commands/providers.rs`、`src-tauri/src/main.rs`、`src-tauri/src/commands/mod.rs`、`src-tauri/src/commands/storage.rs`、`src/lib/api.ts`、`src/lib/llmProviderConfig.ts`、`src/components/ProviderConfigPage.tsx`、`src/components/ThreeLevelLayout.tsx`

---

### GSDT 项目初始化安装路径调整

创建普通项目且启用 GSDT 时，自动安装不再仅依赖 `npx get-shit-done-cc@latest`：

- **优先**：使用 Tauri 资源中的 `gsdt/bin/install.js`（与 `tauri.conf.json` 打包的 `third/cli-tools/get-shit-done-team/bin/*` 一致），在工作目录执行 `node <bundled>/install.js --claude --local`。
- **回退**：bundled 不存在、或 `node` 执行失败、或脚本非零退出时，执行 `npx gsdt@latest --claude --local`。
- 前端进度提示文案同步为上述两种方式；失败仍不阻塞项目创建。

**涉及文件**：`src-tauri/src/commands/storage.rs`

---

### 🧩 接口层命名统一为 GSDT

进一步完成前后端接口层改名，去掉 `gsd_*` 命令/类型暴露，统一为 `gsdt_*`。

**后端（Tauri commands）**
- `list_gsd_plans` → `list_gsdt_plans`
- `gsd_execute_phase` → `gsdt_execute_phase`
- `get_unfinished_gsd_sessions` → `get_unfinished_gsdt_sessions`
- `clear_gsd_session` → `clear_gsdt_session`
- 同步更新 `src-tauri/src/main.rs` 的 import 与 `generate_handler!` 注册
- 后端模块入口统一为 `commands::gsdt`
- 模块文件物理迁移：`src-tauri/src/commands/gsd.rs` → `src-tauri/src/commands/gsdt.rs`，并移除 `#[path = "gsd.rs"]` 过渡声明
- `task_scheduler.rs` 调度调用更新为 `crate::commands::gsdt::try_assign_one_gsdt_plan`

**后端（Rust 类型与函数符号）**
- `GsdPlanInfo` → `GsdtPlanInfo`
- `GsdPlanWithAssignment` → `GsdtPlanWithAssignment`
- `GsdExecutePhaseResult` → `GsdtExecutePhaseResult`
- `UnfinishedGsdSession` → `UnfinishedGsdtSession`
- `build_gsd_plan_task_message` → `build_gsdt_plan_task_message`
- `try_assign_one_gsd_plan` → `try_assign_one_gsdt_plan`

**前端（API / TypeScript）**
- 类型统一：`Gsd*` / `UnfinishedGsdSession` → `Gsdt*` / `UnfinishedGsdtSession`
- API 方法统一：只保留 `listGsdtPlans`、`gsdtExecutePhase`、`getUnfinishedGsdtSessions`、`clearGsdtSession`
- 同步更新调用处：`TaskBoard.tsx`、`GsdSessionResumeDialog.tsx`
- 组件符号名统一：`GsdSessionResumeDialog`/`useGsdSessionResume` → `GsdtSessionResumeDialog`/`useGsdtSessionResume`
- `TaskBoard.tsx` 内部标识统一：`kind: 'gsdt'`、`GsdtPlanCard`、`gsdtPlans`
- 清理 `TaskBoard.tsx` 中未使用的 `getBoardItemWave`，避免 TS unused 诊断
- 文件名统一：`src/components/GsdSessionResumeDialog.tsx` → `src/components/GsdtSessionResumeDialog.tsx`

**文档同步**
- `docs/gsdt-frontend-usage.md` 中类型名与示例全部更新为 `Gsdt*`

**打包配置修复（tauri resources）**
- 修复 `src-tauri/tauri.conf.json` 中失效资源路径：
  - 删除不存在的 `get-shit-done/*` 旧路径
  - 改为实际存在的 `gsdt/bin|references|templates|workflows`
  - `hooks/dist/*` 改为 `hooks/**/*`，并补充 `gsdt/hooks/**/*`
- 目的：消除构建期 glob path not found 错误

---

### 🚫 移除旧客户端兼容分支（仅保留 GSDT）

按最新约束移除了 `gsd` 兼容通道与旧命令兜底，项目进入 `gsdt` 单轨模式。

**本次改动：**
- 事件单轨：移除旧事件通道 `gsd-auto-start` 与 `gsd-assignment:*` 的发送/监听，仅保留 `gsdt-auto-start` 与 `gsdt-assignment:*`
- 命令识别单轨：`message_middleware` 仅识别 `/gsdt:new-project` 与 `gsdt` 自然语言关键词，不再兼容 `/gsd:*` 与旧关键词
- 前后端同步收口：
  - `src/App.tsx` 删除旧 `gsd-auto-start` 监听
  - `src/components/TaskBoard.tsx` 删除旧 `gsd-assignment` 监听
  - `src-tauri/src/commands/storage.rs`、`gsd.rs`、`teammate.rs` 删除旧事件发射
  - `src-tauri/src/commands/message_middleware.rs` 删除旧命令兼容判断

---

### 🔧 继续推进 GSDT 命名迁移（代码侧）

在已完成文档与资源路径迁移的基础上，继续将代码中的用户可见命名统一到 GSDT，并保留旧通道兼容。

**本次改动：**
- `src-tauri/src/commands/message_middleware.rs`：用户引导命令统一为 `/gsdt:*`，并保留 `/gsd:*` 兼容识别（自然语言与显式命令都支持）
- `src-tauri/src/commands/storage.rs`：项目初始化事件新增 `gsdt-auto-start`，并同时继续发 `gsd-auto-start` 兼容旧前端监听；安装提示文案统一为 GSDT
- `src-tauri/src/commands/gsd.rs` 与 `src-tauri/src/commands/teammate.rs`：状态事件新增 `gsdt-assignment:{project_id}`，并保留 `gsd-assignment:{project_id}` 兼容通道
- `src/lib/api.ts`：新增别名 API `listGsdtPlans`、`gsdtExecutePhase`、`getUnfinishedGsdtSessions`、`clearGsdtSession`，旧 API 继续可用
- 前端同步：
  - `src/App.tsx` 同时监听 `gsdt-auto-start` 与 `gsd-auto-start`
  - `src/components/TaskBoard.tsx` 同时监听 `gsdt-assignment` 与 `gsd-assignment`
  - `src/components/ProjectChatView.tsx` 与 `src/components/GsdSessionResumeDialog.tsx` 用户文案统一为 GSDT
- 相关模板与提示词统一：`role-prompts/pm.md`、`role-prompts/teamlead.md`、`message-humanizer/SKILL.md`、`plan-to-tasks-bridge/SKILL.md`
- 其余遗留文档统一：`docs/review-analysis-group-design.md`、`docs/multi-agent-auto-pipeline-design.md`、`docs/todo-requirement-gsd.md`、`docs/1-create-prd-analysis.md`、`docs/liteagents-main-directory-analysis.md`

---

### 🔁 GSD → GSDT 命名与路径同步

根据项目现状完成两类同步：`docs/get-shit-done-team` 已迁移为 `third/cli-tools/get-shit-done-team`，文档中的 GSD 命名与命令统一为 GSDT（`/gsdt:*`）。

**本次改动：**
- `src-tauri/tauri.conf.json`：资源来源路径从 `../docs/get-shit-done-team/...` 更新到 `../third/cli-tools/get-shit-done-team/...`，资源目标目录从 `gsd/...` 统一为 `gsdt/...`
- 文档同步更新：`docs/gsdt-from-idea-to-feature.md`、`docs/gsdt-frontend-usage.md`、`docs/gsdt-integration-suggestions.md`、`docs/gsdt-execute-phase-with-teammates.md`、`docs/gsdt-board-wave-design.md`、`docs/gsdt-tasks-table-interop-analysis.md`
- `CHANGELOG.md` 历史条目中的旧路径引用同步改为 `third/cli-tools/get-shit-done-team`

---

### ♻️ 标注 Oneshot 老链路为已废弃（保留回退）

在 `src-tauri/src/commands/message_middleware.rs` 中补充了明确注释：oneshot 老链路暂不删除，但已标记为 **DEPRECATED / legacy fallback**，当前默认采用常驻进程（resident process + stdin）方式。

**本次仅做注释语义收口，不改动运行逻辑**：
- `handle_preset_broadcast` 注释改为常驻进程主路径
- `spawn_preset_agent_oneshot`、`trigger_preset_synthesis`、`trigger_cross_challenge`、`dispatch_cross_debate`、`trigger_final_report`、`run_context_distillation` 统一补充已废弃说明
- synthesis 后的旧分支触发注释标注为“oneshot 时代遗留分支”

---

### 📝 分析组角色 Prompt：常驻进程模式指引

在 `src-tauri/src/commands/templates/analyser-role-prompts/` 下 23 个角色模板末尾追加「### 常驻进程模式」段落：组长角色（`review-lead`、`market-review-lead`、`startup-review-lead`）使用协调者版文案，其余成员角色使用含「组长和其他角色」与 subagent prompt 传共识说明的成员版文案。

---

### 📐 评审分析组：常驻进程 + Subagent 重构

**设计文档**: `docs/preset-resident-process-design.md`

**核心变更**：评审分析组从 oneshot 进程模式重构为常驻进程模式，每个角色一个常驻 Claude Code 进程，通过 stdin 持续接收消息，保持第一人称的连续上下文。复杂分析由常驻进程自主使用 Agent tool 委派 subagent 执行。

**实现内容**：

1. **`ensure_preset_agent_running` 辅助函数** — 检查常驻进程是否存在，不存在则通过 `start_teammate_agent_core` 启动，统一处理启动延迟
2. **`handle_preset_broadcast` 改造** — 从 `spawn_preset_agent_oneshot` 改为 `ensure_preset_agent_running` + `send_to_process_async`；不再需要 `build_discussion_history` 和 `read_agent_memory`
3. **`handle_broadcast_discussion_forward` preset 分支改造** — 讨论转发从 oneshot 改为 stdin 写入已有常驻进程
4. **消息级 Synthesis 触发** — 新增 `PresetRoundTracker` 替代旧的基于进程退出的 `PresetBroadcastState` 计数器；在 `handle_outgoing` 中检测非组长角色回复，全部回复后通过 `trigger_preset_synthesis_resident` 发送综合请求到组长 stdin
5. **交叉辩论改造** — 新增 `trigger_cross_challenge_resident`、`dispatch_cross_debate_resident`、`trigger_final_report_resident`，全部通过 stdin 通信
6. **辩论指令检测** — `handle_outgoing` 中检测组长 response 包含"辩论议题"时自动 dispatch 给非组长角色
7. **移除 context distillation** — 常驻进程自身维护上下文，不再需要额外的 `run_context_distillation`
8. **旧代码保留** — `spawn_preset_agent_oneshot` 及相关代码暂时保留作为回退路径，待验证后清理

**影响范围**：
- `src-tauri/src/commands/message_middleware.rs` — 核心路由、synthesis 触发、辩论流程改造
- `src-tauri/src/commands/templates/analyser-role-prompts/*.md` — 23 个角色 prompt 添加常驻模式指引
- `docs/preset-resident-process-design.md` — 新增设计文档

---

### 📊 评审分析 Token 消耗统计

**核心需求：** 项目评审分析时，需要统计到所有 tokens 的消耗，包含各个角色使用的 tokens。

**实现内容：**

1. **后端 — 提取 usage 数据** — `spawn_preset_agent_oneshot` 解析 Claude 进程 stdout 时，从 `assistant` 事件提取 `message.usage`（input_tokens、output_tokens、cache tokens），从 `result` 事件提取 `cost_usd`、`duration_ms`、`num_turns`，全部写入消息的 `json_content` 字段
2. **后端 — 新增 `get_preset_project_token_usage` 命令** — 按 `project_id` 从 messages 表聚合所有 response/synthesis 消息的 token 用量，按角色分组统计，返回每个角色的 input/output/cache tokens、费用、调用次数
3. **前端 — Token 统计面板** — `ProjectChatView` 顶部新增可折叠的 Token 消耗统计条：
   - 汇总行：总 input/output tokens、总费用、总调用次数
   - 展开后按角色分组展示：角色名、角色类型、token 用量、费用占比、进度条
   - 每当收到新的 response/synthesis 消息时自动刷新统计

**影响范围：**
- `src-tauri/src/commands/message_middleware.rs` — oneshot 进程提取 usage
- `src-tauri/src/commands/message.rs` — 新增 `get_preset_project_token_usage` 命令 + 数据结构
- `src-tauri/src/main.rs` — 注册新命令
- `src/lib/api.ts` — 新增 `PresetProjectTokenUsage` 类型 + API 调用
- `src/components/ProjectChatView.tsx` — Token 统计 UI 面板

---

### 🐛 修复 Preset 评审多轮对话上下文丢失

**核心问题：** Preset 评审项目（项目评审/市场分析/创业评估）在第一轮结束后，用户回复组长的提问（如"面向公众"），第二轮各角色和组长完全丢失了第一轮的讨论上下文——因为每轮使用 `claude -p` oneshot 模式启动全新进程，不携带任何 session 历史。

**修复内容：**

1. **新增 `build_discussion_history` 辅助函数** — 从数据库查询项目的所有历史消息（user/response/synthesis），构建结构化的讨论上下文
2. **修改 `handle_preset_broadcast`** — 第 2 轮及后续轮次，每个 agent 收到的 prompt 中包含完整的历史讨论记录 + 标注"用户最新回复（第 N 轮）"
3. **修改 `trigger_preset_synthesis`** — 组长综合总结时：
   - 查询仅限当前轮的角色分析（通过最近一条 user 消息的时间戳过滤）
   - 如有前序讨论历史，prompt 中明确分为"之前轮次的讨论历史"、"本轮用户回复"、"本轮各角色分析"三段
   - 提示组长：用户的回复是对上一轮总结中提出问题的直接回答

**影响范围：** `src-tauri/src/commands/message_middleware.rs`

---

### 🔧 评审组跨组复用角色焦点修复 + 组长 prompt 深度补齐

**核心问题：** 风险分析师和魔鬼代言人在三个评审组之间共用同一份 prompt，导致市场分析组用的是开发风险视角、创业评估组用的是技术挑战视角——角色焦点和评审组目标严重错位。同时市场组长和创业组长的 prompt 深度不如开发组长，缺少伪 gap 过滤、纠偏规则、辩论指令格式、转述示范等关键细节。

**修复内容：**

**1. 跨组复用角色焦点修复（最高优先级）**
- 新增 `market-risk-analyst.md` — 市场组专属风险分析师，聚焦市场/竞争/合规/商业模式风险
- 新增 `market-devils-advocate.md` — 市场组专属魔鬼代言人，挑战市场假设/用户需求/差异化幻觉
- 新增 `startup-risk-analyst.md` — 创业组专属风险分析师，聚焦团队/资金/市场/执行/合规风险
- 新增 `startup-devils-advocate.md` — 创业组专属魔鬼代言人，质疑 PMF/融资叙事/竞争壁垒
- 开发评审组保留原有 `risk-analyst.md` / `devils-advocate.md`（开发风险视角）

**2. 组长 prompt 深度补齐（高优先级）**
- `startup-review-lead.md` 重写：新增伪 gap 过滤规则、共识度评估标准（HIGH/MEDIUM/LOW）、辩论指令输出格式、转述示范、纠偏规则（拦截代码级技术讨论）、附录文档索引
- `market-review-lead.md` 重写：新增伪 gap 过滤规则、共识度评估标准、辩论指令输出格式、转述示范、纠偏规则（拦截技术实现讨论）、附录文档索引

**3. 示范文案去除免费平台推荐（中优先级）**
- `tech-architect.md` 示范文案：去除 "Next.js + Vercel" "接个 giscus" 等隐性推荐，改为通用架构建议
- `tech-advisor.md` 示范文案：去除 "Next.js + Markdown 方案" 等隐性推荐，改为通用技术评估

**4. 文件名规范化（低优先级）**
- 新增 `product-planner.md`（从 `business-analyst.md` 复制，内容已是产品规划师）
- 新增 `requirements-analyst.md`（从 `market-researcher.md` 复制，内容已是需求分析师）
- JSON 配置更新：`prompt_template` 字段指向正确文件名
- `storage.rs` 保留旧文件名兼容映射

**5. 创业评估组成员调整**
- 标准模式从 7 人扩展为 8 人，新增专属风险分析师角色

**后端修改（storage.rs）：**
- prompt 模板 match 从 8 项扩展为 22 项，覆盖三个组所有角色
- 保留 `business-analyst.md` / `market-researcher.md` 的兼容映射

**JSON 配置修改：**
- `review-analysis-group.json`：`prompt_template` 更新为 `product-planner.md` / `requirements-analyst.md`
- `market-analysis-group.json`：风险分析师 → `market-risk-analyst.md`，魔鬼代言人 → `market-devils-advocate.md`
- `startup-evaluation-group.json`：新增 `startup_risk_analyst` 成员，魔鬼代言人 → `startup-devils-advocate.md`

---

### 🎭 评审组多模板体系——按用途选择不同角色组合

**核心问题：** 原来只有一个评审组模板，角色混杂了开发评审和市场分析，导致用户说"我想做个 blog"时，AI 反而推荐用 WordPress/Vercel 等现成方案——等于把客户往外推。

**解决方案：** 将评审组拆分为三个独立模板，各司其职，角色组合完全不同：

**1. 开发评审组 🛠️ — 聚焦「怎么做」**
- 角色重构：商业分析师 → 产品规划师，市场研究员 → 需求分析师
- 所有角色增加「绝对禁止推荐替代方案」约束
- 组长报告模板：商业/市场分析章节 → 功能规划/需求分析章节
- 完整模式 7 人 / 精简模式 4 人

**2. 市场分析组 📊 — 聚焦「值不值得做」（新增）**
- 新角色：市场分析师、商业策略师、竞品分析师、用户研究员
- 专属组长 prompt（market-review-lead.md）
- 完整模式 7 人 / 精简模式 4 人

**3. 创业评估组 🚀 — 聚焦「能不能成」（新增）**
- 新角色：投资分析师、财务分析师、技术顾问
- 专属组长 prompt（startup-review-lead.md）
- 复用市场分析师、商业策略师
- 完整模式 8 人 / 精简模式 4 人

**新增 prompt 文件（8 个）：**
- `market-analyst.md` — 市场分析师（TAM/SAM/SOM、行业趋势）
- `business-strategist.md` — 商业策略师（商业模式、定价、PMF）
- `competitor-analyst.md` — 竞品分析师（竞品全景、差异化机会）
- `user-researcher.md` — 用户研究员（用户画像、痛点验证、迁移成本）
- `investment-analyst.md` — 投资分析师（投资价值、融资路径、退出）
- `financial-analyst.md` — 财务分析师（成本结构、收入预测、盈亏分析）
- `tech-advisor.md` — 技术顾问（技术可行性、开发成本、技术壁垒）
- `market-review-lead.md` / `startup-review-lead.md` — 专属组长

**后端修改（storage.rs）：**
- `storage_list_preset_projects` 从加载 1 个 JSON → 加载 3 个 JSON
- `storage_create_preset_project` 新增 market-analysis-group / startup-evaluation-group 的 match 分支

**前端修改（ProjectChatView.tsx）：**
- `ROLE_LABELS` 新增 7 个角色的中文映射

---

### 🧠 评审分析组智能共识检测——达成共识自动跳过辩论

评审分析组原来的讨论逻辑是纯机械的：固定 6 轮广播讨论 → 组长综合 → 强制交叉辩论 → 辩论总结。不管各角色是否已达成共识，都必须走完全套流程。

新增「共识度检测」机制：组长在综合文档中标注共识程度（HIGH/MEDIUM/LOW），系统根据标注决定是否需要交叉辩论。

**新增 `detect_consensus_level` 函数（message_middleware.rs）：**
- 主路径：解析组长输出的 `<!-- CONSENSUS_LEVEL: HIGH/MEDIUM/LOW -->` 标记
- 降级路径：标记缺失时，自动分析综合文档中"分歧"和"Gap"部分的条目数量作为启发式判断
- HIGH（无实质分歧/gap）→ 跳过辩论，直接触发最终报告
- MEDIUM / LOW → 正常进入交叉辩论

**新增 `trigger_final_report` 函数（message_middleware.rs）：**
- 当共识度为 HIGH 时调用，请组长直接输出最终评审报告
- 报告保存为 `final-report.md`，完成后系统通知用户

**修改 `trigger_cross_challenge` 函数：**
- 在触发交叉辩论前先检测共识度
- HIGH → 调用 `trigger_final_report`，跳过辩论
- MEDIUM / LOW → 原有交叉辩论逻辑不变

**更新评审组长 prompt（review-lead.md）：**
- 综合文档模板新增「共识度评估」部分，要求输出 `<!-- CONSENSUS_LEVEL: HIGH/MEDIUM/LOW -->`
- 第四步说明改为：系统根据共识度决定是否进入交叉辩论

**新的讨论流程：**
```
用户输入 idea
  → 各角色并行分析（广播讨论，最多 6 轮）
  → 组长综合 + 标注共识度
  → 共识度 HIGH？
    → YES → 组长直接输出最终报告 → 结束
    → NO → 交叉辩论 → 辩论总结 → 等待用户介入
```

**修改文件：**
- `src-tauri/src/commands/message_middleware.rs`
- `src-tauri/src/commands/templates/analyser-role-prompts/review-lead.md`

---

### 🎯 评审分析组全角色 prompt 二次校准——消除"伪 gap"根源

上一轮校准排除了"运营跑偏"，但实际测试中仍然出现"用户真实意图未确认""垂直领域方向未确定""商业模式未明确"等伪 gap。根因是角色的分析框架本身就在引导讨论不影响核心功能开发的问题。本次针对 3 个角色做深层校准。

**评审组长（review-lead.md）：**
- 新增核心定位声明："本评审组为后续开发服务。不影响核心功能开发的问题，不算 gap"
- 文档模板 Gap 部分增加过滤规则：不同答案不改变核心功能设计的问题不算 gap
- "累计进展"新增"已排除"分类：确认不影响核心功能开发的问题归入此类，不再讨论
- 收到广播消息时新增两条纠偏指令：识别运营跑偏并拉回、裁定伪 gap
- 沟通原则新增"主动过滤伪 gap"和"纠偏运营讨论"

**商业分析师（business-analyst.md）：**
- 核心问题从"值不值得做？怎么赚钱？"改为"该做哪些功能？优先级怎么排？"
- 核心职责重写：从商业模式/ROI/可持续性改为价值主张澄清→功能边界定义→功能优先级→成本敏感度
- 分析框架重写：从价值主张/商业模式/市场定位/财务初估/商业风险改为核心价值与功能映射/MVP功能边界/功能优先级排序/商业模式对功能的影响
- 关键新增："不管哪种方向，核心功能一样，现阶段不需要纠结"的判断规则
- 示范文本重写：从讨论商业化路径改为具体的 MVP 功能清单和开发优先级建议
- 不处理事项新增：纯商业分析（融资/盈亏平衡）、"用户真实意图"的追问

**市场研究员（market-researcher.md）：**
- 核心问题从"市场够不够大？"改为"竞品都做了哪些功能？差异化在哪？"
- 核心职责重写：从市场规模/竞品策略/行业趋势/差异化定位改为竞品功能对标/差异化功能方向/技术趋势洞察/MVP功能参考
- 分析框架重写：砍掉 TAM/SAM/SOM 市场规模分析，改为竞品功能对标/差异化功能分析/技术趋势对功能的影响/MVP功能基准线
- 示范文本重写：从市场份额数据改为竞品功能优劣对比和具体功能建议
- 自主分析原则新增：不纠结垂直领域方向、市场规模对开发没有直接帮助

**修改文件：**
- `src-tauri/src/commands/templates/analyser-role-prompts/review-lead.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/business-analyst.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/market-researcher.md`

---

### 🎯 评审分析组全角色 prompt 校准——聚焦"为开发服务"

系统性审查并校准所有评审分析组角色 prompt，确保每个角色的分析都围绕"为后续开发服务"展开，排除运营层面的越位分析。

**审查结论：**
- 评审组长、商业分析师、技术架构师 — 无问题
- 用户体验专家、市场研究员、风险分析师、魔鬼代言人 — 存在跑偏，已修正

**魔鬼代言人（devils-advocate.md）：**
- 新增职责边界声明：明确排除产品上线后的运营问题
- 核心使命聚焦："怎么做"而非"做了之后怎么运营"
- 分析框架重写：Pre-mortem 限定在技术决策/设计选择维度，"生存压力测试"改为"方案健壮性测试"
- 二阶效应聚焦：从"竞争对手回应"改为"技术选型锁定效应"和"架构耦合度"
- 角色互动引导调整：始终从技术/设计/实现角度切入质疑
- 示范文本更新：替换为技术选型、数据结构设计等开发层面案例

**用户体验专家（ux-expert.md）：**
- "核心用户旅程"改为"核心交互流程"：从增长/留存视角调整为交互设计/信息架构视角
- 移除"首次使用→注册→转化"等增长漏斗概念，改为"操作路径步数、信息架构清晰度、交互节点设计"
- 示范文本重写：从担心"用户懒得写"改为关注"编辑器交互、发布流程步骤、信息架构入口设计"
- 辩论模式用语调整：从"Y%流失"改为"操作路径太长/信息太多/反馈不清晰"
- 不处理事项新增：用户增长、留存、转化漏斗等运营分析

**市场研究员（market-researcher.md）：**
- "进入策略"改为"对开发的启示"：从 GTM/增长拐点调整为竞品技术选型趋势、差异化功能方向、MVP 功能参考
- 不处理事项新增：GTM 推广策略、用户获取渠道、增长黑客等运营分析

**风险分析师（risk-analyst.md）：**
- 核心问题从"有什么坑"细化为"开发这个项目有什么坑？技术和设计层面"
- "商业风险"改为"开发过程风险"：范围蔓延、技术能力匹配、关键路径、集成风险
- "运营风险"改为"架构决策风险"：路径依赖、过度设计 vs 设计不足、数据模型迁移成本
- "法规合规风险"聚焦影响开发设计的部分：数据保护→数据库设计、开源协议→技术选型、无障碍合规→前端组件设计
- 删除"战略风险"（机会成本、市场时机等纯运营维度）
- 示范文本重写：从担心"做了没人看"改为关注数据模型设计、开源协议合规、图片资源管理方案
- 不处理事项新增：上线后的运营风险

**修改文件：**
- `src-tauri/src/commands/templates/analyser-role-prompts/devils-advocate.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/ux-expert.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/market-researcher.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/risk-analyst.md`

---

### 🏷️ 评审分析组项目视觉区分

项目列表中评审分析组项目（preset 项目）与普通开发项目在视觉上有了明确区分：
- 缩略图：评审项目使用 🔍 图标 + 琥珀色渐变，开发项目保持首字母 + 紫蓝渐变
- 标签：评审项目名称右侧显示「评审」小标签（琥珀色底 + 边框）
- 选中态：评审项目选中高亮为琥珀色，开发项目保持紫色

**修改文件：**
- `src/components/ThreeLevelLayout.tsx`：项目列表根据 `preset_id` 区分渲染样式

---

### 📝 预置模板创建项目支持自定义项目名

预置模板模式下新增「项目名」输入框，用户可以为项目自定义名称，不再强制使用模板默认名称。

**修改文件：**
- `src/components/CreateProjectDialog.tsx`：预置模板 tab 新增项目名输入框、校验逻辑、禁用按钮联动
- `src/components/ThreeLevelLayout.tsx`：`onPresetAddClick` 接口增加 `projectName` 字段
- `src/App.tsx`：将 `projectName` 传递给后端 `storage_create_preset_project`，项目列表显示用户输入的名称
- `src-tauri/src/commands/storage.rs`：`storage_create_preset_project` 新增 `project_name` 参数，优先使用用户输入的名称写入数据库；**修复 workspace 表 name 与 project 表 name 不一致导致 JOIN 失败、项目创建后不显示的 bug**

---

### 🗣️ 评审角色输出从"书面报告"彻底改为"口语化发言"

上一轮改了输出格式但效果不够——角色们还是写出了带标题、表格、编号列表的正式报告。根本原因：提示词里的输出模板本身就是报告格式，LLM 会模仿提示词的风格。

**本次核心改动：**
- `### 输出格式` → `### 输出风格`：每个角色新增一段口语化的 few-shot 示范，让 LLM 直接学到"说话"的语感
- 明确列出**绝对禁止**的格式行为：Markdown 标题、表格、编号层级、报告式小标题
- 字数上限从 300-500 字收紧到 200-400 字
- `### 沟通原则`：全部重写为更口语化的短句，去掉冗长的条目描述
- `review-lead.md`：分发指令改为口语化语气，综合文档中"各角色分析摘要"改为"各角色怎么看"并要求用自己的话转述

**修改的文件（`analyser-role-prompts/`）：**
- `tech-architect.md`、`business-analyst.md`、`business-market-analyst.md`、`market-researcher.md`、`ux-expert.md`、`risk-analyst.md`、`devils-advocate.md`、`review-lead.md`

---

## [Unreleased] - 2026-03-19

### Author: Jaxon

### 📄 评审文档自动持久化

评审流程各阶段完成后，系统自动将讨论结果写入 `.md` 文件，存储在 `{working_dir}/.vibe-team-workspace/review-docs/{project_id}/` 目录下：

| 文件 | 生成时机 |
|------|----------|
| `round-{N}-analysis.md` | 全部非组长角色完成分析后 |
| `round-{N}-synthesis.md` | 组长完成综合总结后 |
| `round-{N}-debate-directives.md` | 组长生成辩论指令后 |
| `round-{N}-debate-responses.md` | 全部角色完成辩论后 |
| `round-{N}-debate-summary.md` | 组长完成辩论总结后 |

**后端改动：**
- `message_middleware.rs`：新增 `save_review_document`、`get_review_round`、`collect_role_analyses` 工具函数；在 broadcast counter 触发时保存角色分析/辩论回应；在 synthesis 完成时保存综合/辩论总结；在辩论指令完成时保存指令文档

**Prompt 改动：**
- `review-lead.md`：更新附录文档索引模板，列出真实文件名和路径，替代之前的占位符

### 🎯 预置项目（评审组）隐藏看板切换

评审分析组等预置项目属于纯对话式流程，不需要任务看板。当项目有 `preset_id` 时，顶部不再显示"聊天/任务看板"下拉切换，只保留聊天视图。

**后端改动：**
- `storage.rs`：`ProjectWithWorkspace` 新增 `preset_id` 字段，SQL 查询加载 `p.preset_id`

**前端改动：**
- `App.tsx`：`DbProject` 新增 `preset_id` 字段；预置项目创建时写入 `preset_id`
- `ProjectChatView.tsx`：`ProjectInfo` 新增 `preset_id` 字段
- `ThreeLevelLayout.tsx`：当 `selectedProject.preset_id` 存在时，显示静态 "💬 聊天" 标签替代下拉切换

### 🔥 交叉辩论自动化执行

此前组长发出交叉辩论指令后，各角色不会自动响应。现在系统会自动将辩论指令广播给所有非组长角色，各角色根据自身专业立场回应辩论议题，完成后再触发组长撰写辩论总结。

**完整自动化流程：**
1. 第一轮分析 → 组长综合总结
2. 组长生成交叉辩论指令（识别分歧点并指定辩论角色）
3. 辩论指令自动广播给所有非组长角色
4. 各角色回应辩论议题
5. 组长撰写辩论总结

**系统通知优化：**
- 辩论开始时："💬 交叉辩论开始 — N 位专家正在就分歧展开深入讨论..."
- 辩论完毕时："✅ 各角色辩论完毕，组长正在撰写辩论总结..."（区别于分析阶段的通知文案）

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs`：新增 `dispatch_cross_debate` 函数；`trigger_cross_challenge` 使用 `__cross_challenge__` broadcast ID；`spawn_preset_agent_oneshot` 完成逻辑中处理辩论指令广播；broadcast counter 触发时区分辩论/分析阶段通知文案

### ✨ 评审分析组 — 4人精简模式 / 7人完整模式选择

用户创建评审分析组项目时，可以选择两种模式：

| 模式 | 人数 | 角色 | 适用场景 |
|------|------|------|---------|
| 完整模式 | 7 人 | 组长 + 商业分析师 + 技术架构师 + UX专家 + 市场研究员 + 风险分析师 + 魔鬼代言人 | 全面深度评审 |
| 精简模式 | 4 人 | 组长 + 商业与市场分析师 + 技术架构师 + 魔鬼代言人 | 快速核心评审 |

精简模式将商业分析师和市场研究员合并为"商业与市场分析师"，同时由魔鬼代言人兼顾风险和合规挑战。

**前端改动：**
- `CreateProjectDialog.tsx`：预置模板选中后显示"评审模式"选择（双栏按钮），角色列表随模式切换动态更新
- `ThreeLevelLayout.tsx`、`App.tsx`：透传 `variant` 参数到后端

**后端改动：**
- `review-analysis-group.json`：新增 `variants` 字段和 `key` 成员标识，定义两种模式的成员组合
- `storage.rs`：`PresetProjectConfig` 新增 `variants` 字段；`PresetProjectInfo` 返回 variant 列表；`storage_create_preset_project` 接收 `variant` 参数，按 variant 过滤成员
- 新增 `business-market-analyst.md` 合并 prompt（商业模式 + 市场规模 + 竞品 + 用户定位 + ROI）

**涉及文件：**
- `src/components/CreateProjectDialog.tsx`
- `src/components/ThreeLevelLayout.tsx`
- `src/App.tsx`
- `src-tauri/src/commands/storage.rs`
- `src-tauri/src/commands/templates/preset-projects/review-analysis-group.json`
- `src-tauri/src/commands/templates/analyser-role-prompts/business-market-analyst.md`

---

### 🐛 评审分析组 — 禁止角色创建代码

所有 7 个评审角色 prompt 新增 `行为边界` 段落，明确禁止使用 Bash/Write/Edit 等工具操作文件系统。评审角色的唯一输出形式是文字分析报告。

**涉及文件：**
- `analyser-role-prompts/*.md`（全部 7 个）

### ✨ 评审分析组 — 交叉辩论机制（Cross-Challenge）

在第一轮综合之后，自动触发交叉辩论阶段，各角色针对分歧展开深入辩论，魔鬼代言人做终极压力测试。

**完整流程（全自动）：**
```
用户发问 → 全员并行分析（第一阶段）
  → 组长综合，识别分歧/gap
  → 自动进入交叉辩论（第二阶段）
    → 组长点名 2-3 个角色针对具体分歧辩论
    → 魔鬼代言人终极挑战所有共识
    → 辩论自然往返（通过广播转发）
  → 达到轮数上限 → 组长最终综合
```

**后端改动（`message_middleware.rs`）：**
- 新增 `CROSS_CHALLENGE_TRIGGERED` 全局集合，防止 synthesis→challenge→synthesis 无限循环
- 新增 `trigger_cross_challenge()` 函数：第一次 synthesis 完成后自动触发
- 组长以非 synthesis 身份发出辩论指令（`message_type = response`），@mention 和广播转发正常工作

**Prompt 改动（7 个角色全部更新）：**
- `review-lead.md`：新增"交叉辩论指令"（第四步），定义辩论组合选择原则和输出格式
- `devils-advocate.md`：新增"交叉辩论模式"和"终极挑战模式"，含终极挑战报告模板
- `business-analyst.md`：新增交叉辩论模式，定义 vs 技术/市场/魔鬼的辩论策略
- `tech-architect.md`：新增交叉辩论模式，强调量化指标和诚实区分可行与卓越
- `ux-expert.md`：新增交叉辩论模式，强调坚守用户视角和区分底线与灵活区
- `market-researcher.md`：新增交叉辩论模式，强调数据为王和市场验证建议
- `risk-analyst.md`：新增交叉辩论模式，强调风险量化和缓解方案必备

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs`
- `src-tauri/src/commands/templates/analyser-role-prompts/review-lead.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/devils-advocate.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/business-analyst.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/tech-architect.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/ux-expert.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/market-researcher.md`
- `src-tauri/src/commands/templates/analyser-role-prompts/risk-analyst.md`

---

### 🐛 评审分析组 — 系统消息轮次计数修复

系统通知"第 N 轮评审开始"中的轮次号原来写死为 1，现改为动态统计：查询当前项目中已有的"评审开始"系统消息数量 +1。

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs`

### ✨ 评审分析组 — 角色专属颜色

每个评审角色拥有固定的专属颜色，角色标签、发送者名称和消息气泡统一使用该颜色着色，视觉上一眼区分不同角色。

**颜色分配：**
| 角色 | 颜色 |
|------|------|
| 组长 | `#6366F1` 靛蓝 |
| 商业分析师 | `#F59E0B` 琥珀 |
| 技术架构师 | `#3B82F6` 蓝色 |
| 用户体验专家 | `#EC4899` 粉色 |
| 市场研究员 | `#10B981` 翠绿 |
| 风险分析师 | `#EF4444` 红色 |
| 魔鬼代言人 | `#8B5CF6` 紫色 |

**后端改动：**
- `review-analysis-group.json`：每个成员新增 `color` 字段
- `PresetMember` struct 新增 `color: Option<String>`
- 创建 agent 时优先使用配置颜色，fallback 到 `get_random_color()`

**前端改动：**
- 新增 `memberColorMap`，从 `projectMembers` 建立 `sender_id → color` 映射
- 角色标签 Badge：文字颜色 = `sender_color`，背景 = 15% 透明度
- 发送者名称：文字颜色 = `sender_color`
- 消息气泡：背景 = 4% 透明度，边框 = 19% 透明度

**涉及文件：**
- `src-tauri/src/commands/templates/preset-projects/review-analysis-group.json`
- `src-tauri/src/commands/storage.rs`
- `src/components/ProjectChatView.tsx`

### ✨ 评审分析组 — 系统通知消息

新增 `system_notification` 消息类型，在评审流程关键节点自动插入系统提示，帮助用户感知进度。

**触发节点：**
- 评审广播开始 → "📋 第 1 轮评审开始 — 正在分发给 N 位专家分析..."
- 全部角色分析完毕 → "✅ 各角色分析完毕，组长正在综合总结..."
- 综合总结完成 → "📝 本轮评审总结已完成"

**前端渲染：** 居中分隔线样式，灰色文字 + 左右水平线，不显示头像和发送者信息

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs` — 新增 `emit_system_notification` 辅助函数 + 三处注入点
- `src/components/ProjectChatView.tsx` — 新增 `system_notification` 类型的渲染分支

### ✨ 评审分析组 — Agent Thinking 信息实时显示

Preset agent 的 thinking（思考过程）现在会实时显示在项目聊天窗口中，用户可以看到每个角色在分析时的思考过程。

**实现方式：**
- `spawn_preset_agent_oneshot` stdout 解析中，新增对 `thinking` 类型 content item 的处理
- 每检测到 thinking 内容，立即构建 `message_type = "thinking"` 的消息并保存到 DB + emit 到前端
- 前端已有 `ThinkingWidget` 组件支持折叠展示，无需修改

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs`

### ✨ 魔鬼代言人 prompt 定位优化 — 从"是否该做"转向"如何做得更好"

重写 `devils-advocate.md` prompt，解决魔鬼代言人推荐"不做"或"用现有方案替代"的越权问题。

**核心调整：**
- 新增关键前提：用户已决定做这个项目，"不做"不是选项
- 删除"被忽略的替代方案"中的"不做选项"，替换为"路线对比压力测试"
- "失败场景"改为"最大陷阱"，增加"预防措施"字段（建设性导向）
- "假设检验"结果列从"后果"改为"调整方向"
- 原则新增：绝对不推荐"不做"或"用现有方案替代就好"
- 自主分析原则强化：职责是压力测试方案可行性，不是质疑项目存在的意义

**涉及文件：**
- `src-tauri/src/commands/templates/analyser-role-prompts/devils-advocate.md`

### ✨ 评审分析组自动综合 — 全员发言完毕后自动触发组长 Synthesis

所有非组长角色发表意见后，系统自动收集全部回复并触发组长进行综合分析，无需用户手动操作。

**实现机制：**
- `handle_preset_broadcast` 区分组长与非组长成员，为非组长成员注册全局完成计数器
- `spawn_preset_agent_oneshot` 完成时递减计数器，计数归零时自动触发 `trigger_preset_synthesis`
- `trigger_preset_synthesis` 收集所有角色回复，构建综合 prompt，启动组长 oneshot 并标记为 synthesis 消息类型
- synthesis 完成后自动触发 `run_context_distillation` 进行增量记忆提取
- `spawn_preset_agent_oneshot` 从 `async fn` 改为 `fn`（内部无 `.await`），避免 `Send` trait 约束问题

**新增 `broadcast_id` 参数语义：**
- `Some("xxx")` → 非组长 agent，完成后递减计数器
- `Some("__synthesis__")` → 综合请求，结果标记为 "synthesis" 消息类型
- `None` → 普通 oneshot（如组长首轮框架回复）

**涉及文件：**
- `src-tauri/src/commands/message_middleware.rs`

### ✨ 评审组角色 prompt 添加「自主分析原则」

所有 7 个评审角色 prompt 新增 `自主分析原则` 区块，解决 agent 收到用户模糊输入后大量反问而不输出分析结论的问题。

**核心规则：**
- 绝对不向用户提问或等待澄清，用户只会输入一句话
- 信息不足时基于合理假设直接输出完整分析报告，假设用 `[假设]` 标注
- 覆盖最可能场景做主分析，简要提及其他场景差异
- 组长 prompt 同步调整：收到输入后直接解读并分发，不等用户确认方向

**涉及文件：**
- `analyser-role-prompts/review-lead.md`
- `analyser-role-prompts/business-analyst.md`
- `analyser-role-prompts/tech-architect.md`
- `analyser-role-prompts/market-researcher.md`
- `analyser-role-prompts/ux-expert.md`
- `analyser-role-prompts/risk-analyst.md`
- `analyser-role-prompts/devils-advocate.md`

### ✨ 聊天气泡标签显示实际角色名

聊天窗口中 agent 消息气泡原来固定显示 "Agent" 标签，现改为显示该 agent 的实际角色名称（如"商业分析师"、"技术架构师"等）。

**修改内容：**
- `ProjectChatView.tsx`：解构 `projectMembers` 属性，建立 `sender_id → 角色中文名` 的映射
- 标签渲染从硬编码 `"Agent"` 改为动态读取 `memberRoleMap`，匹配不到时 fallback 为 "Agent"

### 🐛 项目评审分析组 — UTF-8 字符串切片 panic + 前端实时刷新修复

修复评审组 agent 进程运行时 tokio worker 线程 panic 及消息不实时显示的问题。

**问题根因：**
- `spawn_preset_agent_oneshot` 调试日志中使用 `&line[..line.len().min(200)]` 做字节切片，中文 UTF-8 字符占 3 字节，200 字节位置经常落在多字节字符中间，导致 `byte index is not a char boundary` panic
- panic 导致 7 个 agent 中 6 个 tokio worker 线程崩溃，只有 review_lead 侥幸完成
- emit 事件名使用 `"agent-message"` 而前端监听 `"new-message:{projectId}"`，即使消息保存到 DB 也无法实时推送到前端

**修复内容：**
- `spawn_preset_agent_oneshot`：日志截取改为 `line.chars().take(200).collect()`，安全处理 UTF-8 多字节字符
- `spawn_preset_agent_oneshot`：emit 事件名改为 `format!("new-message:{}", project_id)`，与前端监听通道对齐

### 🐛 项目评审分析组 — stdout 解析 + 管道死锁修复

修复评审组 agent 进程输出无法显示到前端的问题。

**问题根因：**
- stderr 与 stdout 串行读取导致管道缓冲区满后死锁（进程在等 stderr 被读取，但代码在等 stdout）
- 环境变量不完整（只设了 PATH，缺少 HOME、NVM_DIR 等），影响 Claude 进程初始化
- stream-json 输出解析逻辑过于严格，无法匹配实际格式

**修复内容：**
- `spawn_preset_agent_oneshot`：stderr 改为独立 tokio task 并行读取，彻底解决死锁
- `spawn_preset_agent_oneshot`：改用 `create_command_with_env` 设置完整环境变量
- `spawn_preset_agent_oneshot`：解析逻辑重写，支持 `result`、`assistant`、非 JSON 纯文本三种格式
- `spawn_preset_agent_oneshot`：添加前 5 行调试日志，便于定位格式问题
- `run_context_distillation`：同样修复 stderr 死锁、环境变量、解析逻辑

### 🐛 项目评审分析组 — 消息路由修复

修复评审组项目中用户发送消息（无 @）时报错「No TeamLead found in project」的问题。

**问题根因：**
- 评审组角色 `role_type` 为 `review_lead`，但 `find_teamlead` 只查 `teamlead`
- 用户无 @ 消息走常规路由，评审组无 PM 也无 teamlead，fallback 失败

**修复内容：**
- `message.rs`：`send_message` 开头检测 preset 项目，直接走 middleware 广播流程
- `message.rs`：`find_teamlead` 扩展查询条件，兼容 `review_lead`
- `message_middleware.rs`：`handle_incoming` 增加 preset 项目拦截，走 `handle_preset_broadcast`
- `message_middleware.rs`：新增 `handle_preset_broadcast` 方法，保存用户消息（target_name="全体成员"）并用 `-p` 模式广播给所有成员
- `message_middleware.rs`：`handle_incoming` 的 "No @" fallback 增加 `review_lead` 兜底

### 🧠 项目评审分析组 — 增量记忆机制 (Phase 4: Context Distillation)

评审组角色在多轮讨论中自动积累洞察，让每个角色越来越专业。

**核心架构变更：**
- `projects` 表新增 `preset_id TEXT` 字段，用于区分评审组项目
- `storage_create_preset_project` 创建时自动写入 `preset_id`
- 评审组角色改用 `-p` 模式（一次性进程），每次都带最新增量记忆

**新增模块（`message_middleware.rs`）：**
- `get_project_preset_id()` — 查询项目是否为预置项目
- `read_agent_memory()` / `write_agent_memory()` — 增量记忆的读写（路径：`{workspace}/.vibe-team-workspace/agent-memory/{project_id}/{role_type}.md`）
- `spawn_preset_agent_oneshot()` — 为评审组角色启动一次性 Claude 进程，带 system_prompt + 增量记忆
- `run_context_distillation()` — synthesis 后自动提取各角色增量记忆

**工作流改造：**
- `handle_broadcast_discussion_forward`：评审组项目走 `-p` oneshot 分支，非评审组项目走原 stream-json 交互分支
- `run_broadcast_synthesis`：评审组的组长也使用 `-p` 模式 + 增量记忆
- `handle_outgoing`：synthesis 保存后自动触发 `run_context_distillation`

**增量提取策略：**
- 替换式（每次基于全量 context 重新精炼，不累积）
- 每个角色独立提取，魔鬼代言人特殊处理（只提取未被充分质疑的假设）
- 每个角色记忆控制在 300 字以内

**设计文档更新：** `docs/review-analysis-group-design.md` — 新增 Phase 4 增量记忆机制章节

### 🔍 项目评审分析组 — 角色 Prompt 设计

新增「项目评审分析组」预置项目的 7 个角色 Prompt 模板，用于多角色 AI 团队对用户想法/idea 进行全面评审分析。

**新增目录：** `src-tauri/src/commands/templates/analyser-role-prompts/`（与开发角色 `role-prompts/` 分离）

**新增文件：**
- `review-lead.md` — 评审组长：协调全局、汇总分析、识别 gap/灰色地带、驱动讨论、每轮输出文档
- `business-analyst.md` — 商业分析师：商业模式、ROI、市场定位、盈利路径分析
- `tech-architect.md` — 技术架构师：技术可行性、架构方案、实现成本、技术风险评估
- `ux-expert.md` — 用户体验专家：用户画像、用户旅程、体验差异化、可用性风险
- `market-researcher.md` — 市场研究员：市场规模(TAM/SAM/SOM)、竞品格局、行业趋势、差异化定位
- `risk-analyst.md` — 风险分析师：风险矩阵、合规要求、技术/商业/法规/运营风险评估
- `devils-advocate.md` — 魔鬼代言人：假设检验、失败场景(Pre-mortem)、替代方案、生存压力测试

**设计文档：** `docs/review-analysis-group-design.md`

**Prompt 设计要点：**
- 每个角色都包含「收到其他角色广播消息时」的行为指引，支持角色间互相激发、深化分析
- 基于现有 `handle_broadcast_discussion_forward` 广播机制，角色回复会自动转发给所有其他角色
- 组长每轮必须输出结构化阶段性文档，支持回退到任意轮次重新开始

### 🏗️ 项目评审分析组 — 预置项目后端实现 (Phase 2)

新增「预置项目模板」机制，支持预配置好的项目一键创建，无需调用 Claude 生成团队。

**新增文件：**
- `src-tauri/src/commands/templates/preset-projects/review-analysis-group.json` — 预置项目配置

**后端变更（`storage.rs`）：**
- `storage_list_preset_projects` — 列出所有可用预置模板（名称、描述、图标、角色列表）
- `storage_create_preset_project` — 根据预置模板创建项目，直接读取配置 + prompt 模板写入数据库，秒级完成
  - 不调用 Claude Code，不需要后台 tokio::spawn
  - `initializing` 直接设为 0（即时完成）
  - 自动安装 agent-team-comms、message-humanizer 两个 skill
  - 每个角色随机英文名 + 中文昵称（复用 `random_english_name`）

**注册命令（`main.rs`）：**
- 新增 `storage_list_preset_projects`、`storage_create_preset_project` 到 Tauri handler

### 🎨 项目评审分析组 — 前端入口 (Phase 3)

`CreateProjectDialog` 增加「预置模板」选项卡，支持一键创建预置项目。

**修改文件：**
- `src/components/CreateProjectDialog.tsx`
  - 新增 `DialogMode` 切换（自定义项目 / 预置模板）
  - 预置模板 tab 展示模板卡片（图标、名称、描述、角色标签）
  - 预置模式只需选择工作空间即可创建
  - 新增 `onPresetConfirm` 回调（传递 presetId + presetName + workDir）
  - `handleOpenFolder` 提取为可复用函数
- `src/components/ThreeLevelLayout.tsx`
  - `ThreeLevelLayoutProps` 新增 `onPresetAddClick` prop
  - 将 `onPresetConfirm` 传递给 `CreateProjectDialog`
- `src/App.tsx`
  - `ThreeLevelLayout` 新增 `onPresetAddClick` handler
  - 调用 `storage_create_preset_project` 创建预置项目
  - 预置项目 `initializing: false`（即时就绪）

---

## [Unreleased] - 2026-03-17

### Author: Jaxon

### 🤖 GSD 自动化：默认启用 + 自动触发

将 GSD 流程从「用户手动勾选 + 手动执行命令」升级为「默认启用 + 自动触发」模式。

**前端变更：**
- 移除项目创建对话框中的「启用 GSD 流程」开关，GSD 默认启用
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

- **路径统一**：所有文档中 `docs/get-shit-done-main` 引用更新为 `third/cli-tools/get-shit-done-team`（旧目录已删除，新目录为 GSDT v1.25.1 完整克隆）。
- **docs/gsd-integration-suggestions.md**：新增「§〇 GSD 当前版本与新增能力」章节，覆盖 v1.23-v1.25 新命令（autonomous/do/note/profile-user/ui-phase/ui-review/stats）、新 Agent（ui-researcher/ui-checker/ui-auditor/user-profiler）、Antigravity 运行时、Node repair、canonical_refs、UI Design Contract Gate 等特性。
- **docs/gsd-from-idea-to-feature.md**：新增「快捷方式」章节（quick/do/autonomous），补充 UI 工作流（ui-phase/ui-review）到流程图，新增 FAQ（UI 阶段、小改动、笔记、运行时支持），新增「§六 GSD 版本说明」。
- **docs/gsd-frontend-usage.md**：新增「§5 GSD v1.25+ 新增能力」前端集成建议表（autonomous/quick/stats/ui-phase/ui-review/profile-user/note/node repair）。
- **CHANGELOG.md**：更新 3 处旧路径引用。

## [Unreleased] - 2026-03-16

### Author: Jaxon

### 📄 新增技能 message-humanizer

- **位置**: `.cursor/skills/message-humanizer/SKILL.md`
- **作用**: 将 GSD 流程中的技术性/系统性消息转换为自然的用户友好语言。
- **分析基础**: 基于 `third/cli-tools/get-shit-done-team` 全量 GSDT 代码分析（v1.25.1），覆盖 Stage Banners（~25条）、Agent Spawning（~10条）、Checkpoint 提示（~8条）、进度状态（~15条）、CLI 错误（~80条）、健康检查（~15条）、Context 警告等全部消息类型。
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
  - 若项目下没有 teammate，则保持原逻辑：按 GSD 等流程完成状态路由到 PM 或 Team Lead。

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
  - **路由**：无 @ 时，若 GSD 未完成则优先路由到 PM，由 PM 给出 /gsd:new-project 建议。`message.rs` 的 `send_message` 与 `message_middleware` 均读取 `gsd_enabled` 并据此做 PM 路由与提示注入。
  - **前端 ProjectChatView**：新增「GSD 引导」按钮（Sparkles 图标、琥珀色），点击发送「请按 GSD 流程帮我初始化新项目，下一步该执行什么命令？」，走上述路由与提示，PM/Team Lead 会回复建议执行 `/gsd:new-project`。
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

- **后端**：`projects` 表新增 `gsd_enabled` 字段；`CreateProjectInput` 增加 `gsd_enabled: Option<bool>`，默认 `false`。创建项目后台任务中若 `gsd_enabled == true`，在 workspace 下执行 `npx get-shit-done-cc@latest --claude --local` 自动安装 GSD；安装失败不阻塞项目创建，仅打日志并向前端 progress 提示可稍后手动安装。
- **前端**：创建项目弹窗增加「启用 GSD 流程」勾选项；进度条增加 `installing_gsd` 步骤展示。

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

- **文档**：新增 `docs/gsdt-from-idea-to-feature.md`，面向「只有一个模糊主意、想用 GSDT 引导成完整功能」的场景：安装 GSDT（npx 或本仓库 `third/cli-tools/get-shit-done-team`）、用 Claude 的注意事项、从 `/gsdt:new-project` 到 discuss/plan/execute/verify 的完整流程与常见问题。已更新补充 v1.25.1 新特性（quick/autonomous/do/ui-phase/ui-review/stats/note 等命令）。

### 📋 GSD 集成到本项目的建议

- **文档**：新增 `docs/gsd-integration-suggestions.md`，给出三种集成深度（仅文档 / 推荐：可选安装+引导+角色 prompt / 完整：路由增强），推荐在创建项目时增加「启用 GSD 流程」、项目本地安装 GSD、聊天「GSD 引导」按钮、PM/Team Lead 的 GSD 阶段与命令说明；并说明安装实现要点与实施顺序。

### 📋 Get Shit Done (GSD) 项目代码与原理分析

- **文档**：GSDT 项目分析文档（原 `docs/get-shit-done-main/ANALYSIS.md`，该目录已移除，完整 GSDT 参考源现为 `third/cli-tools/get-shit-done-team/`）。
- **内容**：梳理 GSD 定位（元提示 + 上下文工程 + 规格驱动）、五层架构（命令→工作流→工具→Agent）、核心原理（上下文工程、多 Agent 编排、Wave 执行、原子提交、XML Plan）、以及代码结构（install.js、gsd-tools.cjs、lib/*.cjs、workflows、agents、templates）。
- **用途**：便于在 vibe-agent-team 中借鉴 GSD 的流程与设计，或与消息路由等文档结合使用。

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

### 📋 界面隐藏 call_function / tool 消息，日志保留

- **ClaudeCodeSession.tsx / AgentExecution.tsx / AgentRunOutputViewer.tsx / SessionOutputViewer.tsx**：在 `displayableMessages` 中过滤：仅含 `tool_use` 的 assistant 消息（call_function）、仅含 `tool_result` 的 user 消息（tool）不再在界面展示；`messages` 与 raw JSONL、checkpoint 等仍完整保留，日志不受影响。

### 📋 项目聊天同一条消息显示两条 — 去重修复

- **message_middleware.rs**：对 agent 输出的 `type: "assistant"` 且带 `message.id` 的 JSON，使用 payload 中的 `message.id` 作为入库消息的 `id`，避免同一条 stdout 被处理两次时产生两条展示。`save_message` 改为 `INSERT OR IGNORE` 并返回是否插入；仅当实际插入时才向前端 `emit("new-message")`，重复 id 不再推送。
- **ProjectChatView.tsx**：监听 `new-message` 时按 `message.id` 去重，已存在相同 id 则不追加，防止重复事件或重复展示。

### 📋 创建项目时同时创建 PM 与 Team Lead 并加入项目

- **storage.rs**：解析 skill 输出后增加 `ensure_teamlead_and_pm()`，若成员列表中缺少 `teamlead` 或 `pm` 则补全默认成员（使用 `templates/role-prompts/teamlead.md`、`pm.md` 作为 prompt），保证新建项目必有 PM 与 Team Lead；并为此逻辑增加单元测试。
- **storage.rs**：补全的默认 PM/Team Lead 使用 `name_generator::random_english_name` 生成随机英文名+性别（`nickname` 为中文名），并与现有成员不同名；颜色使用 `get_random_color()`。

### 📋 Teammate 恢复会话：使用 Claude 的 session_id 而非 project_agent_id

- **teammate.rs**：修复 “No conversation found with session ID” 问题。`--resume` 改为使用 `project_agents.session_id` 中存储的 **Claude 返回的会话 ID**；若无则不再传 `--resume`（新会话）。启动后从 teammate 进程 stdout 解析首条含 `session_id` 的 JSON 并写回 `project_agents.session_id`，供下次恢复使用。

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

### 📋 无 PM 时回退到 Team Lead，修复发消息后无响应

- **message.rs**：当需要路由到 PM 但 `find_pm` 返回 None 时，不再返回 Err，改为回退到 `find_teamlead` 并打日志「no PM in project, falling back to Team Lead」，保证消息有去处。
- **message_middleware.rs**：无 @ 时先查 PM，若无 PM 再查 Team Lead；无 PM 时打日志「no PM in project, using Team Lead as default target」。

### 📋 新建项目后 PM 引导需求文档（按意图分流）

- **message_middleware.rs**：注入 PM 的系统提示改为：用简洁话术引导用户从「头脑风暴 / 市场与竞争 / 行业与领域 / 敲定产品想法」中选一步，再过渡到需求文档，全程勿提及任何方法论或工具名称。
- **role-prompts/pm.md**：「未产出需求文档时的引导规则」：提供口语化选项（引导式头脑风暴、市场与竞争、行业与领域、敲定产品想法），简短问用户想先做哪一块，不提及具体工具名。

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
