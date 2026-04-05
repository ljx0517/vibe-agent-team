# 多 Agent 全自动化流水线设计

> 作者: Jaxon  
> 日期: 2026-03-17  
> 状态: 设计讨论阶段

## 一、项目愿景

多个 Claude 实例并行、全自动完成大型项目。每个角色由对应的 Agent 担任，从 research 到代码实现完全自动化。用户可以提供详细 PRD 或仅一个模糊想法，系统都能自动补全并执行。执行完成后，用户根据实际效果进行人工调优。

### 核心理念

```
先让 AI 全自动跑一版出来，人再介入调优
```

- 不追求"规划 → 审核 → 执行"的传统模式
- AI 写代码的边际成本接近零，跑一版出来比反复讨论规划要快
- 90% 的场景下 AI 能选出跟资深架构师一样的技术方案

## 二、典型项目场景

```
/my-product/                              ← 工作空间 (产品根目录)
├── .planning/                            ← 产品级别的规划
│   ├── PROJECT.md
│   ├── ROADMAP.md
│   ├── STATE.md
│   ├── decisions.md                      ← 系统自动决策记录
│   └── contracts.md                      ← 跨 repo 接口契约
│
├── admin-web/                            ← Web 管理端 (独立 git repo)
│   ├── .git/
│   └── src/
├── api-server/                           ← 服务端 (独立 git repo)
│   ├── .git/
│   └── src/
├── ios-app/                              ← iOS 移动端 (独立 git repo)
│   ├── .git/
│   └── src/
├── android-app/                          ← Android 移动端 (独立 git repo)
│   ├── .git/
│   └── src/
├── user-service/                         ← 微服务 (独立 git repo)
│   ├── .git/
│   └── src/
└── payment-service/                      ← 微服务 (独立 git repo)
    ├── .git/
    └── src/
```

多 Agent (Teammate) 协作模型:

```
                    ┌─────────────────────┐
                    │   System Agent       │  ← 需求解析 + 自动补全 + 任务生成
                    │   (全自动)            │
                    └──────────┬──────────┘
                               │ 自动派发
          ┌────────────────────┼────────────────────┐
          │                    │                     │
    ┌─────▼─────┐      ┌──────▼──────┐      ┌──────▼──────┐
    │ 前端 Agent  │     │ 后端 Agent   │     │ 移动端 Agent  │
    │ admin-web  │      │ api-server  │      │ ios / android│
    └───────────┘      └─────────────┘      └─────────────┘
```

## 三、弹性输入设计

系统支持从"一句话"到"完整 PRD"的任意粒度输入:

### 最少输入
```
"做一个电商平台"
```
→ 系统自己补全所有细节，用行业最成熟方案，跑出一个"标准电商"

### 中等输入
```
"做一个电商平台
 - 后端用 Go
 - 需要 iOS 和 Android 客户端
 - 支持微信支付"
```
→ 系统遵守用户指定的部分，其余自动补全

### 详细输入
```
"做一个跨境电商平台
 目标用户: 东南亚市场
 核心功能: 多语言、多币种、国际物流追踪
 技术要求: 微服务架构, K8s 部署
 团队: 3 个后端 + 2 个前端 + 1 个移动端
 已有代码: github.com/xxx/xxx
 参考产品: Shopee, Lazada"
```
→ 系统几乎不需要猜测，直接执行

### 信息补全策略

```
用户说了的 ──→ 严格遵守 (constraints)
用户没说的 ──→ 用行业最成熟方案自动填充 (gaps → defaults)
用户模糊的 ──→ 选最保守/最主流的选项
```

## 四、全自动化流水线

```
用户输入 (弹性)
    │
    ▼
┌─── Stage 1: Auto Research + 补全 (全自动) ──────────────────┐
│                                                              │
│  PM Agent:                                                   │
│    1. 解析用户输入 → 提取 constraints + 识别 gaps            │
│    2. 对每个 gap 选行业最成熟方案                             │
│    3. 确定子项目结构                                          │
│    7. 记录所有决策 (decisions.md)                             │
│                                                              │
│  架构师 Agent:                                               │
│    4. 技术选型 + 技术架构设计                                 │
│    5. 设计跨 repo 接口契约 (contracts.md)  ← 契约的正主      │
│                                                              │
│  PM Agent (桥接 Skill):                                      │
│    6. 读取规划 + contracts.md → 按 repo 拆分任务             │
│    7. 输出【技术拆分】格式 → 系统自动创建 Task               │
│    8. 确定 Wave 执行顺序                                     │
│                                                              │
│  产出:                                                       │
│    decisions.md       ← PM Agent: 决策记录 (供事后调优)      │
│    contracts.md       ← 架构师 Agent: 接口契约               │
│    【技术拆分】任务    ← PM Agent (桥接 Skill): 自动创建 Task│
└──────────────────────────────────────────────────────────────┘
    │
    ▼ 自动触发，不等人
┌─── Stage 2: Auto Execute (多 Agent 并行) ────────────────────┐
│                                                              │
│  Wave 1: (并行, 无依赖)                                      │
│    后端 Agent → api-server/ → 写代码 → commit                │
│                                                              │
│  Wave 2: (Wave 1 完成后自动触发, 并行)                        │
│    前端 Agent    → admin-web/   → 写代码 → commit            │
│    iOS Agent     → ios-app/     → 写代码 → commit            │
│    Android Agent → android-app/ → 写代码 → commit            │
│                                                              │
│  Wave 3: (自动)                                              │
│    QA Agent → 跑测试, 验证接口一致性                          │
└──────────────────────────────────────────────────────────────┘
    │
    ▼
┌─── Stage 3: 人工调优 (按需) ─────────────────────────────────┐
│                                                              │
│  用户看到:                                                    │
│    ✅ api-server: 17 commits, 用户 CRUD API 完成              │
│    ✅ admin-web: 12 commits, 管理页面完成                      │
│    ✅ ios-app: 8 commits, 登录/注册页面完成                    │
│    ⚠️ android-app: 完成但有 2 个测试失败                      │
│                                                              │
│  用户可以:                                                    │
│    - 直接跑起来看效果                                         │
│    - 对着 decisions.md 调整技术选型                            │
│    - 对某个 Agent 单独下指令修改                               │
│    - 启动下一个 Phase (下一组功能模块)                         │
└──────────────────────────────────────────────────────────────┘
```

## 五、关键产出物

### 5.1 decisions.md — 技术决策记录

自动补全的每个决策都记录下来，方便用户事后调优:

```markdown
## 用户明确指定的
- 产品类型: 电商平台
- 后端语言: Go (用户指定)

## 系统自动决策的
| 决策项 | 选择 | 原因 | 如需调整 |
|--------|------|------|---------|
| 前端框架 | React + Vite | 电商后台最主流选择 | 告诉我你偏好的框架 |
| UI 库 | Ant Design | 电商后台组件覆盖最全 | 如需定制风格，指定 UI 库 |
| 数据库 | PostgreSQL | 电商场景需要事务 | 如有特殊需求告诉我 |
| 认证 | JWT + bcrypt | 电商标配 | 如需 OAuth/SSO，告诉我 |
```

### 5.2 contracts.md — 接口契约

多 Agent 并行的"胶水"，保证各 repo 写出来的代码能拼在一起。

**生成职责**：

| 优先级 | 谁生成 | 场景 |
|--------|--------|------|
| 1 | **架构师 Agent** | 规划阶段（Stage 1）主动设计，质量最高 |
| 2 | 桥接 Skill 兜底 | 规划阶段未产出时，任务拆分时自动补生成 |
| 3 | 用户手动 | 已有接口规范，直接提供 |

**为什么由架构师生成**：接口契约是架构决策（URL 风格、认证方式、错误码规范、数据结构），不是任务拆分时临时定的事。在规划阶段由架构师统一设计，能保证全局一致性。

```markdown
## POST /api/auth/register
Request: { email: string, password: string }
Response: { token: string, user: { id, email } }

## POST /api/auth/login
Request: { email: string, password: string }  
Response: { token: string, user: { id, email } }
```

所有 Agent 的 prompt 中都引用此文件，前后端/跨服务严格按契约实现。

### 5.3 TASK-BRIEF.md — 各 repo 任务简报

每个执行 Agent 收到的任务说明:

```markdown
---
source_phase: "Phase 1: 用户认证系统"
target_repo: api-server
agent_role: 后端开发
wave: 1
depends_on: []
downstream: [admin-web, ios-app, android-app]
---

## 目标
实现用户认证 API

## 接口契约
见 ../contracts.md

## 具体任务
1. 创建 src/auth/controller.ts
2. 创建 src/auth/service.ts
3. 编写单元测试

## 完成标准
- 所有 API 端点可通过 curl 测试
- 单元测试通过
- 接口与 contracts.md 一致
```

## 六、Vibe Agent Team 已有能力盘点

| 能力 | 状态 | 已有实现 |
|------|------|----------|
| 多 Claude 实例并行 | ✅ 已有 | ProcessRegistry + 多 Tab 多 Session |
| Agent 定义与管理 | ✅ 已有 | CCAgents.tsx + agents.rs |
| Agent 角色区分 | ✅ 已有 | role_type, work_dir, git_repo 字段 |
| Agent 间通信 | ✅ 已有 | @mention 路由 + send_message + stdin 转发 |
| 任务看板 | ✅ 已有 | tasks.rs — create/assign/confirm/interrupt |
| 自动任务分配 | ✅ 已有 | task_scheduler.rs — try_auto_assign_tasks |
| 文件冲突检测 | ✅ 已有 | has_file_conflict |
| 目标 Agent 自动启动 | ✅ 已有 | 发消息时未运行的 Agent 自动拉起 |
| 升级机制 | ✅ 已有 | agent-team-comms Skill |

**已完成约 60-70% 的基础设施。**

## 七、待构建能力 — 优先级排序

| 优先级 | 做什么 | 说明 |
|--------|--------|------|
| **P0** | 输入解析器 | 解析用户输入 → constraints + gaps |
| **P0** | 自动补全引擎 | 对 gaps 用行业最佳实践自动填充，产出 decisions.md |
| **P0** | 契约 + 任务自动生成 | 从完整信息自动生成 contracts.md + TASK-BRIEF |
| **P0** | 一键并行启动 | 批量 spawn 多个 Claude 进程，各自在自己的 repo 执行 |
| **P1** | Wave 调度器 | 同 wave 并行，跨 wave 串行 (Wave 1 全完成 → 启动 Wave 2) |
| **P1** | 执行进度 Dashboard | 多 Agent 状态实时展示 |
| **P2** | 调优入口 | 用户对着 decisions.md 或效果给某个 Agent 追加指令 |

## 八、规划层与执行层的依赖关系

### 8.1 核心原则

主目录的规划和子目录的执行通过**文件传递数据，没有运行时耦合**。
两者的信息需求粒度完全不同：

```
主目录规划层: 需要"子项目画像" — 技术特征摘要，5-10 行
子目录执行层: 需要"代码级细节" — 目录结构、命名约定、测试框架
```

### 8.2 主目录规划对子目录的依赖

**唯一依赖：子项目画像 (Sub-Project Profile)**

| 规划需要回答的问题 | 依赖子目录吗 | 说明 |
|-------------------|------------|------|
| 做什么功能 | 否 | 来自用户需求 |
| 分几个阶段 | 否 | 功能间逻辑关系 |
| 涉及哪些 repo | **是** | 子项目的存在和职责定位 |
| repo 间的依赖 | **是** | 谁调用谁、数据流向 |
| 接口怎么定 | **是(Brownfield)** | 现有技术栈和接口风格 |
| 任务粒度评估 | **是(Brownfield)** | 现有代码复杂度 |

### 8.3 区分 Greenfield vs Brownfield

**Greenfield（全新项目）**：主目录对子目录的依赖为零。
子目录还不存在，所有信息来自规划自身的决策。规划过程创造子目录的定义。

**Brownfield（已有项目）**：主目录对子目录有有限依赖。
需要知道各子项目的技术栈、现有能力、接口风格等，但不需要代码级细节。

### 8.4 子项目画像 (Sub-Project Profile)

主目录规划唯一需要的子目录信息，精炼为技术特征摘要：

```yaml
# sub-project-profiles.yaml

api-server:
  type: backend
  stack: Go, Gin, PostgreSQL, GORM
  status: existing           # existing | new
  api_style: REST, JSON, /api/v1/
  auth: JWT middleware
  existing_modules: [users, products, orders]

admin-web:
  type: frontend
  stack: React 18, Vite, Ant Design 5, Zustand
  status: existing
  existing_pages: [用户管理, 商品管理, 订单管理]

ios-app:
  type: mobile
  stack: SwiftUI, Alamofire
  status: new

android-app:
  type: mobile
  stack: Kotlin, Jetpack Compose
  status: new
```

### 8.5 画像的来源

| 方式 | 适用场景 | 说明 |
|------|---------|------|
| 用户手动写 | 用户清楚自己的项目 | 最快，几分钟搞定 |
| System Agent 自动扫描 | Brownfield，已有代码 | 扫 package.json/go.mod/目录结构，提取关键信息 |
| 规划过程自动生成 | Greenfield，全新项目 | 规划过程中决定技术选型时同步产出 |

自动扫描不需要 GSDT 的 `map-codebase`（产出太细），只需简单扫描依赖文件：

```
扫 api-server/go.mod       → Go 项目
扫 api-server/go.sum       → 提取 gin, gorm 等主要依赖
扫 admin-web/package.json  → React, Ant Design, Vite
扫 ios-app/Package.swift   → SwiftUI
扫目录结构                  → 有哪些模块
```

### 8.6 子目录执行对主目录的依赖

| 依赖项 | 来源 | 说明 |
|--------|------|------|
| TASK-BRIEF.md | 主目录规划产出 | 具体要实现什么功能 |
| contracts.md | 主目录规划产出 | 接口契约，保证跨 repo 一致 |
| 完成标准 | TASK-BRIEF 内定义 | 什么算"做完了" |
| 依赖关系 | Wave 编号 | 等哪个 repo 先完成 |

### 8.7 完整依赖链

```
主目录规划 ──依赖──→ 子项目画像 (Sub-Project Profile)
                      ├── 技术栈 (framework, language, db)
                      ├── 当前状态 (new / existing)
                      ├── 现有能力 (已有哪些模块/页面)
                      └── 接口风格 (REST/GraphQL, 命名规范)

子目录执行 ──依赖──→ TASK-BRIEF + contracts.md
                      ├── 目标 (实现什么功能)
                      ├── 接口契约 (严格按契约实现/调用)
                      ├── 完成标准
                      └── 依赖关系 (等谁先完成)

两者通过文件传递，没有运行时耦合。
```

### 8.8 map-codebase 的定位

| 层级 | 用不用 map-codebase | 原因 |
|------|-------------------|------|
| 主目录规划层 | 不用 | 规划只需要画像级摘要，map-codebase 太细 |
| 子目录执行层 | **用** | 执行 Agent 在自己的 repo 内跑 map-codebase，了解代码结构后再编码（Brownfield 场景） |

子目录的 map-codebase 产出留在子目录内，**不回传主目录**。
如果主目录需要子项目的技术概况，通过子项目画像获取，而非 codebase 文档。

## 九、与 GSDT 的关系

### 可复用的 GSDT 能力
- 规划阶段: new-project, discuss-phase, research 能力
- 模板系统: PROJECT.md, ROADMAP.md 等模板
- CLI 工具: gsd-tools 的 state 管理

### 不使用的 GSDT 能力
- execute-phase: GSDT 假定单 repo，改造成本高
- map-codebase(主目录): 在主目录执行会扫描所有子项目，范围过大

### 不改造 GSDT 源码的理由
- GSDT 的 gsd-tools.cjs 及所有 lib 模块被规划和执行共用，无"纯规划"或"纯执行"模块
- quick、verify-work、complete-milestone 等命令同时依赖规划和执行能力
- 改造后需持续跟进上游更新（当前 v1.25.1），维护成本高
- 在 GSDT 上层建桥接层比改造 GSDT 内部工作量小、风险低、灵活性高

### 策略
- 主目录完整安装 GSDT，使用其规划能力
- 执行层用 Vibe Agent Team 自己的 Agent 系统
- 通过"桥接层"连接 GSDT 规划产出和 Agent 执行系统
- 子 repo 可选安装 GSDT 用于 map-codebase 等辅助功能

### 桥接层架构

```
┌─────────────┐
│   GSDT       │ ← 完整安装在主目录，只用规划功能
│   (不改源码)  │ ← 产出: PLAN.md, ROADMAP.md, etc
└──────┬──────┘
       │ .planning/ 文件
       ▼
┌─────────────┐
│  Bridge      │ ← Skill: plan-to-tasks-bridge
│  (桥接层)    │ ← 读规划 → 生成契约 → 输出【技术拆分】格式
└──────┬──────┘
       │ 系统自动解析为 Task → task_scheduler 分配
       ▼
┌─────────────┐
│ Vibe Agent   │ ← 已有的 Agent 系统
│ Team         │ ← 多 Claude 并行执行
│ (不改源码)   │ ← 各 Agent 在各自 repo 内工作（work_dir）
└─────────────┘
```

### 桥接层实现方案

**实现方式：Skill (Prompt) + 已有代码，不需要新增后端代码。**

| 组件 | 实现方式 | 说明 |
|------|---------|------|
| 任务拆分与生成 | Skill `plan-to-tasks-bridge` | PM/TeamLead Agent 执行，读规划 → 生成【技术拆分】格式 |
| 接口契约生成 | 同上 Skill | 跨 repo 时自动生成 contracts.md |
| 任务批量创建 | 已有 `parse_and_create_tasks_internal` | 解析【技术拆分】格式 → 批量 INSERT tasks 表 |
| Agent 自动分配 | 已有 `try_auto_assign_tasks` | 按 role_type 匹配 Agent → start_task_subagent |
| 不同 repo 执行 | 已有 `project_agents.work_dir` | 每个 Agent 的 work_dir 指向各自的 repo |
| 任务消息发送 | 已有 `build_task_message` | title + description 发送给 Agent |

**唯一需要的代码扩展：Task 表增加 wave 字段 + task_scheduler 支持 Wave 调度。**

Skill 文件位置：`.cursor/skills/plan-to-tasks-bridge/SKILL.md`

## 十、GSDT 多层级嵌套分析结论

### 方案对比

| 方案 | 描述 | 结论 |
|------|------|------|
| 双层 GSDT | 主目录 + 每个子目录都安装 GSDT | 可行但有 CWD 混淆风险 |
| 主目录 GSDT + 子 Agent 执行 | 只在主目录装 GSDT 规划，子 Agent 在 repo 内执行 | 推荐方案 |
| 改造 GSDT 源码拆分 | 规划部分装主目录，执行部分装子目录 | 不推荐，耦合太深、维护成本高 |
| 三层拆分 | L1 产品战略 + L2 任务编排 + L3 执行 | 过于复杂 |
| **弹性输入 + 全自动流水线 + 桥接层** | **System Agent 自动补全 + 桥接层 + 多 Agent 并行执行** | **最终采纳方案** |

### GSDT 核心限制 (基于代码分析)
- 项目根完全依赖 `process.cwd()`，无向上查找机制
- 设计假设: 一个项目 = 一个 repo = 一个 `.planning/`
- `map-codebase` 会扫描 cwd 下全部目录树
- git 操作在 cwd 下执行，跨 repo 需各自独立 commit
- Agent workflow 未显式传递 `--cwd`，子 Agent cwd 由运行时决定
- gsd-tools 所有 lib 模块被规划与执行共用，无法干净拆分

## 十一、下一步行动

1. ~~**构建桥接层**~~: ✅ 已完成 — `.cursor/skills/plan-to-tasks-bridge/SKILL.md`

2. ~~**实现 Wave 调度**~~: ✅ 已完成 — tasks 表 + task_scheduler.rs + task_parser.rs

3. **验证模式**: 用现有 Vibe Agent Team 手动跑通一次全流程
   - 创建多个 Agent（后端、前端），配置不同 work_dir
   - 用桥接 Skill 生成【技术拆分】任务（含 wave 标记）
   - 观察 task_scheduler 能否按 wave 顺序正确分配到对应 Agent
   - 验证各 Agent 在各自 repo 内的执行效果

4. **设计 System Agent Prompt**: 实现"弹性输入 → 自动 research → 自动补全 → 自动触发桥接 Skill"的全自动链路

5. **实现一键并行启动**: UI 上一个按钮，批量 confirm 所有 draft 任务，触发多 Agent 并行执行
