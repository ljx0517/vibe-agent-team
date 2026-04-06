---
name: plan-to-tasks-bridge
description: >
  将 GSDT 规划产出（PLAN.md / ROADMAP.md）转换为 Vibe Agent Team 的任务系统可执行的
  结构化任务列表。支持跨 repo 多 Agent 并行执行。当 PM/TeamLead Agent 需要将规划拆分
  为多个子项目任务、或用户要求"把规划变成任务"、"开始执行"、"派发任务"时使用。
  Use when converting GSDT planning outputs into structured tasks for multi-agent
  parallel execution across multiple repos.
---

# Plan-to-Tasks 桥接器

将 GSDT 的规划产出转换为 Vibe Agent Team 任务系统的可执行任务，实现从规划到多 Agent 并行执行的自动化桥接。

## 触发条件

以下场景应使用本 Skill：

- 用户说"把规划拆成任务"、"开始执行"、"派发任务给团队"
- PM/TeamLead Agent 需要将 PLAN.md 分配给开发 Agent
- 完成 `/gsdt:plan-phase` 后需要进入执行阶段
- 用户提供了产品需求，需要自动生成跨 repo 任务

## 前置条件

执行本 Skill 前，确认以下信息可用（缺失项按优先级补全）：

| 信息 | 来源 | 必需 | 说明 |
|------|------|------|------|
| 产品目标 / 功能需求 | 用户输入 或 `.planning/ROADMAP.md` | 是 | 要做什么 |
| 子项目清单 | 用户指定 或 `sub-project-profiles.yaml` | 是 | 有哪些 repo、每个的技术栈和职责 |
| 接口契约 | `contracts.md` 或本 Skill 自动生成 | 跨 repo 时必需 | 前后端接口约定 |
| PLAN.md | `.planning/phases/XX/` | 可选 | 如有 GSDT 规划产出则读取；无则根据需求直接生成任务 |

## 执行流程

### Step 1：收集信息

读取以下文件（存在则读，不存在则跳过）：

```
.planning/ROADMAP.md                     — 整体路线图
.planning/phases/XX-*/XX-PLAN.md         — 当前 Phase 的执行计划
.planning/contracts.md                   — 接口契约（如有）
sub-project-profiles.yaml                — 子项目画像（如有）
```

如果用户直接给出了需求描述而没有上述文件，直接从需求描述开始工作。

### Step 2：识别子项目与角色

确定每个任务的目标 repo 和对应 Agent 角色。角色映射：

| role_type | 对应场景 | @mention 标记 |
|-----------|---------|--------------|
| `backend` | 后端 API、服务端逻辑、数据库 | `@BackendDev` |
| `frontend` | Web 前端、管理后台 | `@FrontendDev` |
| `desktop` | macOS / Windows / Linux 桌面客户端 | `@DesktopDev` |
| `mobile` | iOS / Android 移动端 | `@MobileDev` |
| `uiux` | UI/UX 设计相关 | `@UIUXDev` |
| `qa` | 测试、集成验证 | `@QAAgent` |
| `teamlead` | 架构决策、跨领域协调 | `@TeamLead` |

### Step 3：生成接口契约（跨 repo 任务时）

如果任务涉及多个 repo（如后端 + 前端），且 `contracts.md` 不存在，自动生成：

```markdown
# API 接口契约

> 由 Plan-to-Tasks Bridge 自动生成
> 所有 Agent 必须严格按此契约实现/调用接口

## [功能模块名]

### [HTTP方法] [路径]
- Request: { 字段: 类型 }
- Response: { 字段: 类型 }
- 认证: [需要/不需要]
- 说明: ...
```

将此文件写入 `.planning/contracts.md`。

### Step 4：确定 Wave 顺序

按依赖关系分配 Wave 编号：

```
Wave 1: 无依赖的基础设施任务（数据库 schema、后端 API）
Wave 2: 依赖 Wave 1 的任务（前端页面、桌面端页面、移动端页面）
Wave 3: 依赖 Wave 1+2 的集成任务（集成测试、E2E 测试）
```

原则：
- 后端 API 通常是 Wave 1（其他端依赖它）
- 前端、桌面端、移动端通常是 Wave 2（依赖后端接口）
- QA/集成测试通常是 Wave 3（依赖所有开发完成）
- 纯独立任务（如文档、配置）可以是任意 Wave

### Step 5：生成结构化任务输出

使用系统已有的 **【技术拆分】格式** 输出，这是 Vibe Agent Team 任务系统原生支持的批量创建格式：

```
【技术拆分】
需求：[功能模块名称]

子任务：
1. [@BackendDev] [任务标题] — 依赖：无
2. [@DesktopDev] [任务标题] — 依赖：任务 1 完成
3. [@FrontendDev] [任务标题] — 依赖：任务 1 完成
4. [@QAAgent] [任务标题] — 依赖：任务 1、2、3 完成
```

### Step 6：为每个任务生成详细描述

在 【技术拆分】 输出之后，为每个任务附上详细的执行说明。

每个任务描述必须包含：

1. **目标**：一句话说明要实现什么
2. **目标仓库**：在哪个 repo 下工作
3. **接口契约引用**：需要实现或调用的接口（引用 contracts.md）
4. **具体要做的事**：文件创建/修改清单
5. **完成标准**：可验证的完成条件
6. **注意事项**：技术栈约束、编码规范等

模板：

```markdown
## 任务 N：[标题]

**目标仓库**：[repo 名]
**Wave**：[N]
**角色**：[@Role]

### 目标
[一句话描述]

### 接口契约
[引用 contracts.md 中的相关接口，或直接列出]

### 具体任务
1. 创建 [文件路径]：[说明]
2. 修改 [文件路径]：[说明]
3. ...

### 完成标准
- [ ] [可验证的条件 1]
- [ ] [可验证的条件 2]
- [ ] 所有测试通过
- [ ] 接口响应与契约一致

### 技术约束
- 使用 [框架/库]
- 遵循 [编码规范]
```

## 输出规范

最终输出必须包含以下部分，按顺序：

```
1. 接口契约（如需生成）     → 写入 .planning/contracts.md
2. 【技术拆分】格式任务列表  → 系统自动解析为 Task
3. 每个任务的详细描述        → 作为 Task 的 description
4. Wave 执行计划摘要         → 告知用户执行顺序
```

Wave 执行计划摘要格式：

```
## 执行计划

**Wave 1**（并行执行）：
- 任务 1: [标题] → [@BackendDev] → [repo]

**Wave 2**（Wave 1 全部完成后启动，并行执行）：
- 任务 2: [标题] → [@FrontendDev] → [repo]
- 任务 3: [标题] → [@MobileDev] → [repo]

**Wave 3**（Wave 2 全部完成后启动）：
- 任务 4: [标题] → [@QAAgent] → 跨 repo
```

## 完整示例

### 输入

用户需求："给电商平台加用户注册登录功能，后端 api-server 用 Go + Gin，前端 admin-web 用 React"

### 输出

**1. 接口契约**（写入 `.planning/contracts.md`）：

```markdown
# API 接口契约 — 用户认证模块

## POST /api/v1/auth/register
- Request: { "email": "string", "password": "string", "name": "string" }
- Response: { "token": "string", "user": { "id": "string", "email": "string", "name": "string" } }
- 认证: 不需要
- 错误: 409 邮箱已注册, 400 参数校验失败

## POST /api/v1/auth/login
- Request: { "email": "string", "password": "string" }
- Response: { "token": "string", "user": { "id": "string", "email": "string", "name": "string" } }
- 认证: 不需要
- 错误: 401 密码错误, 404 用户不存在

## GET /api/v1/auth/me
- Request: 无 body
- Response: { "id": "string", "email": "string", "name": "string", "created_at": "string" }
- 认证: Bearer Token (header: Authorization)
- 错误: 401 token 无效或过期
```

**2. 技术拆分**：

```
【技术拆分】
需求：用户注册登录功能

子任务：
1. [@BackendDev] 实现用户认证 API（注册、登录、获取当前用户） — 依赖：无
2. [@FrontendDev] 实现登录注册页面与认证状态管理 — 依赖：任务 1 完成
3. [@QAAgent] 用户认证功能集成测试 — 依赖：任务 1、2 完成
```

**3. 任务详细描述**：

```markdown
## 任务 1：实现用户认证 API

**目标仓库**：api-server
**Wave**：1
**角色**：@BackendDev

### 目标
实现用户注册、登录和获取当前用户信息的 RESTful API

### 接口契约
严格按 contracts.md 中定义的以下接口实现：
- POST /api/v1/auth/register
- POST /api/v1/auth/login
- GET /api/v1/auth/me

### 具体任务
1. 创建 `internal/model/user.go`：User 模型定义
2. 创建 `internal/handler/auth.go`：注册、登录、获取用户 handler
3. 创建 `internal/service/auth.go`：业务逻辑（密码加密、JWT 签发）
4. 创建 `internal/middleware/auth.go`：JWT 认证中间件
5. 更新 `internal/router/router.go`：注册路由
6. 创建 `migrations/001_create_users.sql`：用户表 migration
7. 创建 `internal/handler/auth_test.go`：单元测试

### 完成标准
- [ ] 三个接口均可通过 curl 测试
- [ ] 密码使用 bcrypt 加密存储
- [ ] JWT token 包含 user_id 和过期时间
- [ ] 单元测试覆盖注册、登录、token 验证
- [ ] 响应格式与 contracts.md 完全一致

### 技术约束
- Go + Gin 框架
- PostgreSQL 数据库
- JWT 认证
- bcrypt 密码加密
```

```markdown
## 任务 2：实现登录注册页面与认证状态管理

**目标仓库**：admin-web
**Wave**：2
**角色**：@FrontendDev

### 目标
实现登录页、注册页，以及全局认证状态管理

### 接口契约
严格按 contracts.md 调用以下接口：
- POST /api/v1/auth/register
- POST /api/v1/auth/login
- GET /api/v1/auth/me

### 具体任务
1. 创建 `src/pages/Login.tsx`：登录页面
2. 创建 `src/pages/Register.tsx`：注册页面
3. 创建 `src/stores/authStore.ts`：Zustand 认证状态管理
4. 创建 `src/lib/api/auth.ts`：认证 API 封装
5. 更新 `src/App.tsx`：添加路由和认证守卫
6. 创建 `src/components/ProtectedRoute.tsx`：路由保护组件

### 完成标准
- [ ] 登录/注册页面 UI 完整
- [ ] token 持久化到 localStorage
- [ ] 未登录自动跳转登录页
- [ ] 登录后自动获取用户信息
- [ ] API 请求自动附带 Authorization header
- [ ] 请求/响应格式与 contracts.md 一致

### 技术约束
- React 18 + TypeScript
- Zustand 状态管理
- 使用项目现有的 UI 组件库
```

```markdown
## 任务 3：用户认证功能集成测试

**目标仓库**：跨 repo
**Wave**：3
**角色**：@QAAgent

### 目标
验证前后端认证流程端到端可用

### 测试用例
1. 注册新用户 → 返回 token 和 user 信息
2. 使用已注册邮箱再次注册 → 返回 409
3. 正确密码登录 → 返回 token
4. 错误密码登录 → 返回 401
5. 使用 token 获取用户信息 → 返回 user
6. 前端登录页 → 输入凭据 → 跳转到首页
7. 前端无 token → 访问受保护页面 → 跳转到登录页

### 完成标准
- [ ] 所有测试用例通过
- [ ] 前后端接口响应格式一致
- [ ] 错误场景正确处理
```

**4. 执行计划摘要**：

```
## 执行计划

**Wave 1**（先行启动）：
- 任务 1: 实现用户认证 API → @BackendDev → api-server

**Wave 2**（Wave 1 完成后并行启动）：
- 任务 2: 实现登录注册页面 → @FrontendDev → admin-web

**Wave 3**（Wave 2 完成后启动）：
- 任务 3: 集成测试 → @QAAgent → 跨 repo

预计总执行时间：Wave 1 + Wave 2 + Wave 3（串行），Wave 内并行。
```

## 注意事项

1. **契约优先**：跨 repo 任务必须先生成 contracts.md 再生成任务，确保所有 Agent 基于同一份契约工作
2. **role_type 匹配**：任务的 role_type 必须与项目中已有的 Agent 角色匹配，否则 task_scheduler 无法分配
3. **description 完整性**：每个任务的 description 必须包含足够的上下文，因为执行 Agent 只能看到 title + description
4. **接口契约引用**：在 description 中明确引用 contracts.md 的具体接口，而非只说"见契约文件"
5. **Greenfield vs Brownfield**：
   - Greenfield：直接按最佳实践生成文件路径和架构
   - Brownfield：先了解现有代码结构（可让执行 Agent 先跑 map-codebase），再基于现有架构设计任务
