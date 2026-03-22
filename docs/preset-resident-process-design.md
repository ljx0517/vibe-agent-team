# 评审分析组：常驻进程 + Subagent 重构方案

> 作者: Jaxon  
> 日期: 2026-03-20  
> 状态: 待实施  
> 前置文档: [review-analysis-group-design.md](./review-analysis-group-design.md)

---

## 一、背景与动机

当前评审分析组每个成员使用 `-p` 一次性进程（oneshot）模式。每轮分析都 spawn 新进程，进程结束后上下文丢失，靠 `agent-memory` 文件重建记忆——信息有损、链路长、延迟高。

**核心问题**：角色的认知连续性被进程生死打断。

**解决方案**：每个角色改为常驻进程，通过 stdin 持续接收消息，保持第一人称的连续上下文。复杂分析任务由常驻进程自主使用 Claude Code 的 Agent tool 委派给 subagent 执行，避免撑爆上下文窗口。

---

## 二、架构对比

| 维度 | 当前 Oneshot 模式 | 新常驻进程模式 |
|------|------------------|--------------|
| 进程启动 | `spawn_preset_agent_oneshot` + `-p`，stdin=null | `start_teammate_agent_core` + stdin=piped |
| 消息接收 | 每次新进程，prompt 作为 CLI 参数 | `send_to_process_async` 写 stdin |
| 上下文 | 靠 agent-memory 文件重建（有损） | 进程内天然保持（无损） |
| 共识积累 | 拼接到 system_prompt 字符串 | 常驻进程亲历每轮讨论，自然积累 |
| 分析执行 | 进程本身执行后退出 | 常驻进程自主决定直接做 or spawn subagent |
| context distillation | 需额外 spawn Claude 进程提炼记忆 | 不再需要，常驻进程自身即记忆 |
| --resume | 不支持 | 原生支持（崩溃后恢复 session） |

---

## 三、新架构流程

```
用户消息
  │
  ▼
Rust 后端 (handle_preset_broadcast)
  │  1. 检查常驻进程是否已启动
  │     - 未启动 → start_teammate_agent_core
  │     - 已启动 → 复用
  │  2. build_user_message(content)
  │  3. send_to_process_async(stdin)
  │
  ├───────────────┬───────────────┐
  ▼               ▼               ▼
┌──────────┐  ┌──────────┐  ┌──────────┐
│ 常驻进程  │  │ 常驻进程  │  │ 常驻进程  │
│ 商业分析师│  │ 技术架构师│  │ 评审组长  │
│          │  │          │  │          │
│ 自主行为: │  │ 自主行为: │  │ 自主行为: │
│ ·直接分析 │  │ ·直接分析 │  │ ·综合汇总 │
│ ·或spawn  │  │ ·或spawn  │  │ ·或spawn  │
│  subagent│  │  subagent│  │  subagent│
└────┬─────┘  └────┬─────┘  └────┬─────┘
     │             │             │
     ▼             ▼             ▼
  stdout → handle_outgoing → 保存消息 → 前端展示
```

---

## 四、实施计划

### Phase 1：消息路由改造 —— `handle_preset_broadcast`

**目标**：把广播消息从 "spawn oneshot" 改为 "确保常驻进程在跑 + stdin 写入"

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**改动点**:

1. `handle_preset_broadcast` 方法（~L770-930）：
   - 去掉调用 `spawn_preset_agent_oneshot` 的逻辑
   - 改为：对每个成员，检查常驻进程是否存在（`registry.exists` / `registry.find_teammate_run_id`），不存在则 `start_teammate_agent_core` 启动
   - 用 `send_to_process_async` 将消息写入 stdin
   - 不再需要 `build_discussion_history` 拼接历史——常驻进程自己有上下文
   - 不再需要 `read_agent_memory` 注入记忆——常驻进程自己就是记忆

2. `PRESET_BROADCAST_PENDING` 计数机制需调整：
   - 不能再靠进程退出触发计数
   - 改为消息级计数：在 `handle_outgoing` 中检测 response 类型消息，统计本轮已回复的角色数
   - 全部角色回复后触发 synthesis

### Phase 2：讨论转发改造 —— `handle_broadcast_discussion_forward`

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**改动点**:

1. `handle_broadcast_discussion_forward`（~L1545-1590 的 preset 分支）：
   - 去掉 `spawn_preset_agent_oneshot` 调用
   - 改为 `send_to_process_async` 写入已有常驻进程
   - 消息格式不变：`【群聊·{角色名} 的回复】\n\n{内容}`

### Phase 3：Synthesis 触发改造

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**改动点**:

1. `trigger_preset_synthesis`（~L2262-2403）：
   - 组长也是常驻进程，不再 spawn oneshot
   - 改为构造 synthesis prompt → `send_to_process_async` 写入组长 stdin
   - 组长常驻进程已有完整上下文，不需要传 `prior_history`
   - synthesis prompt 简化为："各角色分析已完成，请执行第三步汇总"

2. 新增消息级 synthesis 触发机制：
   - 在 `handle_outgoing` 中，检测 preset 项目的 response 消息
   - 统计本轮非组长角色回复数
   - 全部回复完成 → 触发 synthesis（写消息给组长）

### Phase 4：交叉辩论改造

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**改动点**:

1. `trigger_cross_challenge`（~L2409-2543）：
   - 组长的辩论指令请求改为 stdin 写入
   - 不再 spawn oneshot

2. `dispatch_cross_debate`（~L2548-2679）：
   - 各角色的辩论分发改为 stdin 写入各自常驻进程
   - 辩论完成的计数同样改为消息级触发

3. `trigger_final_report`（~L2682-2782）：
   - 最终报告请求改为 stdin 写入组长常驻进程

### Phase 5：移除 context distillation

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**改动点**:

1. `run_context_distillation`（~L2784+）：
   - 常驻进程自身即记忆，不再需要额外 spawn Claude 进程提炼 agent-memory
   - 此函数可标记为 deprecated 或直接删除
   - synthesis 完成后不再调用 `run_context_distillation`

### Phase 6：角色 Prompt 更新

**改动文件**: `src-tauri/src/commands/templates/analyser-role-prompts/*.md`（所有 23 个角色文件）

**改动点**:

在每个角色的 system_prompt 末尾增加常驻模式指引：

```markdown
## 工作模式：常驻分析师

你是一个持续运行的分析角色进程。

1. **持续接收**：你会不断收到来自用户、其他角色、组长的消息
2. **认知积累**：记住每轮讨论的要点、你被挑战的论点、达成的共识、仍有的疑虑
3. **自主分析**：收到分析任务时直接回复你的分析结果
4. **上下文管理**：当分析任务特别复杂时，可使用 Agent tool 创建 subagent 执行，
   在 subagent 的 prompt 中传入当前共识和任务要求，subagent 返回摘要后由你整合输出
5. **不要重复**：你已经知道之前讨论过什么，不要重复分析已达成共识的内容
```

### Phase 7：进程生命周期管理

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**新增逻辑**:

1. 辅助函数 `ensure_preset_agent_running`：
   - 检查 registry 中是否存在该角色的常驻进程
   - 不存在 → 调用 `start_teammate_agent_core` 启动
   - 存在 → 返回 run_id
   - 统一处理启动延迟（等 stdin 就绪）

2. 进程异常退出处理：
   - 复用现有 teammate 进程的 `--resume` 机制
   - `project_agents.session_id` 保存 Claude session_id
   - 崩溃后下次消息到达时自动通过 `--resume` 恢复

### Phase 8：清理 oneshot 相关代码

**改动文件**: `src-tauri/src/commands/message_middleware.rs`

**清理点**:

1. `spawn_preset_agent_oneshot` 函数（~L1816-2260）：
   - 待所有调用方改造完成后，标记 deprecated 或删除
   - 约 450 行代码

2. `PRESET_BROADCAST_PENDING` + `PresetBroadcastState`：
   - 改为消息级计数后，基于进程退出的计数器不再需要
   - 替换为新的消息级计数结构

3. `BROADCAST_SYNTHESIS_DONE` / `CROSS_CHALLENGE_TRIGGERED`：
   - 防循环机制仍然需要，保留但可能需要微调触发条件

---

## 五、改动量评估

| Phase | 改动范围 | 预估行数 | 风险 |
|-------|---------|---------|------|
| Phase 1 | handle_preset_broadcast 重写 | ~80 行 | 中 —— 核心路径，需仔细测试 |
| Phase 2 | discussion_forward preset 分支 | ~30 行 | 低 |
| Phase 3 | synthesis 触发改造 | ~100 行 | 中 —— 需要新的消息级计数机制 |
| Phase 4 | 交叉辩论改造 | ~60 行 | 低 —— 逻辑同 Phase 1/2 |
| Phase 5 | 移除 context distillation 调用 | ~10 行 | 低 |
| Phase 6 | 角色 prompt 更新 | 23 个文件各加几行 | 低 |
| Phase 7 | ensure_preset_agent_running | ~50 行 | 低 —— 复用已有基础设施 |
| Phase 8 | 清理 oneshot 代码 | 删除 ~450 行 | 低 —— 最后做 |

**总计**：新增/修改约 330 行，删除约 450 行。净减少代码量。

---

## 六、关键设计决策

### 6.1 Synthesis 触发：消息级计数

```rust
// 新的消息级计数结构
struct PresetRoundTracker {
    project_id: String,
    round_id: String,
    expected_count: usize,     // 非组长成员数
    received: HashSet<String>, // 已回复的 agent_id
}

// 在 handle_outgoing 中检测：
// 1. 是 preset 项目
// 2. message_type == "response"
// 3. sender 不是组长
// 4. 是本轮的回复（created_at > 本轮用户消息时间）
// → received.insert(agent_id)
// → if received.len() == expected_count → trigger synthesis
```

### 6.2 常驻进程首次启动时机

用户第一条消息到达时批量启动所有角色的常驻进程。不在项目创建时启动（避免空闲资源浪费）。

### 6.3 Subagent 使用策略

由常驻进程自主决定，不由后端编排。system_prompt 中给出建议：
- 上下文充裕时 → 直接分析
- 复杂/长篇分析 → spawn subagent，只收摘要
- 辩论 → 直接参与（需要快速交互）

### 6.4 不需要 Skill 文件

常驻进程通过 stdin 接收消息，自然理解任务，不需要预先定义 Skill。Agent tool 是 Claude Code 原生支持的，常驻进程可直接使用。

---

## 七、测试计划

1. **基础流程**：创建评审组 → 发送想法 → 验证 7 个常驻进程启动 → 验证各角色回复
2. **多轮连续性**：第二轮发消息 → 验证常驻进程记得第一轮讨论
3. **synthesis 触发**：所有非组长角色回复后 → 验证组长收到 synthesis 请求
4. **交叉辩论**：synthesis 后 → 验证辩论流程通过 stdin 正常运转
5. **进程恢复**：手动 kill 一个进程 → 下次消息到达 → 验证 --resume 恢复
6. **subagent 使用**：观察常驻进程是否在需要时自主使用 Agent tool
