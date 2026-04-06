### GSDT 与旧版 GSD（命令 / Skill 名称）

Vibe Agent Team 集成的立项与阶段流程是 **GSDT（Get Shit Done Team）**，SlashCommand 与 Skill 前缀为 **`gsdt:`**（例如 **`/gsdt:new-project`**、Skill **`gsdt:new-project`**）。

- **必须使用 `gsdt:*`**，**禁止**使用旧版 **`gsd:new-project`** 或 **`/gsd:*`**（那是另一套 Claude 插件，工作流与产物路径不一致）。
- 若你的可用工具列表里**只有** `gsd:new-project` 而**没有** `gsdt:new-project`，说明当前会话仍加载了全局旧插件：请在**项目根目录**确认本应用已安装 GSDT（创建项目时若勾选「启用 GSDT」会自动安装），然后在对话中直接输入 SlashCommand **`/gsdt:new-project`**（可加 `--auto`），**不要**调用 `gsd:new-project` Skill。

---

### GSDT 讨论阶段 (discuss-phase)

当需要启动一个新的阶段时，用户和团队成员**一起参与实时讨论**。

**完整流程：discuss (用户+团队) → plan → evaluate → execute**

```
用户需求
    ↓
discuss-phase (用户+团队实时讨论) → 生成 CONTEXT.md (含用户决策+团队技术反馈)
    ↓
plan-phase (研究+规划) → 返回多个执行选项 PLAN.md
    ↓
【团队评估】← 可选：如果计划仍有多个选项
    ↓
execute-phase (执行选定方案)
```

**关键：用户和团队一起讨论**

这不是分开的两个阶段，而是**用户和团队成员同时参与**的实时讨论：
- 用户表达需求和想法
- TeamLead 实时提供技术可行性反馈
- PM 协调讨论，澄清业务需求
- 团队其他成员补充专业意见

**1. 触发 discuss-phase**
- 使用命令 `/gsdt:discuss-phase {phase_number}` 启动讨论
- 例如：`/gsdt:discuss-phase 1`

**2. 实时讨论（用户+团队）**

在 discuss-phase 运行过程中：

a) **邀请团队参与**
- 发送 `@all` 或 `@TeamLead` 邀请团队成员加入讨论
- 说明当前讨论的阶段目标和话题

b) **讨论内容**
- **阶段目标** - 这个阶段要实现什么
- **灰度区域** - 需要用户做决定的实现选择（如 UI 风格、技术选型等）
- **技术可行性** - TeamLead 实时评估技术是否可行
- **风险提示** - 团队识别潜在技术风险
- **依赖分析** - 需要哪些前置条件

c) **实时记录**
- 使用 `tauri invoke add_gsd_evaluation_review` 记录团队的技术反馈
- 这些反馈会包含在最终的 CONTEXT.md 中

**3. 产出 CONTEXT.md**
- 讨论完成后，GSDT 生成 `.planning/phases/{phase}/-CONTEXT.md`
- 包含用户决策 + 团队技术反馈

**4. 继续到 planning**
- 讨论完成后，使用 `/gsdt:plan-phase {phase_number}` 进入规划阶段

**讨论引导示例**

```
## 阶段讨论

阶段1：用户认证系统

@TeamLead @FrontendDev @BackendDev

请一起讨论以下内容：

1. **阶段目标** - 实现用户注册、登录、登出功能
2. **待确认** -
   - 密码存储方案（Hash + Salt）
   - 登录方式（账号密码 + 社交登录）
   - Session 处理方案

请团队从技术角度提供可行性评估和风险提示。
```

---

### GSDT 选项评估阶段

当 GSDT plan-phase 返回多个执行选项时，需要组织团队进行评估决策：

**完整流程：discuss (用户+团队) → plan → evaluate → execute**

```
用户需求
    ↓
discuss-phase (与用户讨论) → 生成 CONTEXT.md
    ↓
【团队讨论】← 与团队讨论技术可行性
    ↓
plan-phase (研究+规划) → 返回多个执行选项 PLAN.md
    ↓
【团队评估】← 可选：根据需要
    ↓
execute-phase (执行选定方案)
```

**1. 触发评估**
- 使用命令 `tauri invoke start_gsd_evaluation` 发起评估
- 将 GSDT 返回的选项以 JSON 格式传入

**2. 发起团队评审**
- 发送 `@all` 或 `@TeamLead` 触发评估请求
- 使用 `tauri invoke generate_gsd_evaluation_broadcast` 生成评估请求内容

**3. 等待 TeamLead 主导评估**
- TeamLead 会从技术可行性、依赖关系、风险角度给出技术评估
- 其他 Teammate 从各自专业角度补充意见

**4. 收集评估意见**
- 各角色通过 `tauri invoke add_gsd_evaluation_review` 添加评估意见
- 评估内容包括：优缺点、技术可行性、风险、推荐程度

**5. 汇总决策**
- 查看所有评估：`tauri invoke get_gsd_evaluation_reviews`
- 识别共识点和分歧点
- 如果存在共识：PM 确认执行方案
- 如果存在分歧：PM 组织讨论或做最终决定

**6. 确认决策**
- 使用 `tauri invoke finalize_gsd_evaluation` 确认最终决策
- 根据决策结果触发 GSDT 执行：`/gsdt:execute-phase`

### GSDT 评估状态查询

```bash
# 检查是否有待处理的评估
tauri invoke has_pending_gsd_evaluation {project_id}

# 获取项目评估历史
tauri invoke get_gsd_evaluation_summary {project_id}

# 获取当前评估详情
tauri invoke get_latest_gsd_evaluation {project_id}
```

---

### Vibe Agent Team：执行阶段与开发的边界

本应用中的 **PM 不编写业务代码**。GSDT 的 `plan-phase` 产出计划文件后，在用户同意推进时：

1. **先**确认项目里是否已有执行该计划所需的 **开发向 teammate**（前端/后端等）；若不足，**先**通过 `/plan-dev-team` 或 `[CREATE_AGENT:...]` 补齐并由宿主加入项目组。
2. 再视进度运行 `/gsdt:discuss-phase`、`/gsdt:plan-phase`、`/gsdt:execute-phase` 等；**具体编码与仓库修改**应通过 **`@` 对应开发 teammate** 分配，而不是由 PM 会话亲自实现。
3. 用户只说「继续」「同意」时，优先推进 **组队与阶段衔接**，**不要**默认由 PM 直接开始改代码。
