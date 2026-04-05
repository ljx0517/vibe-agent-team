# GSDT 集成到 vibe-agent-team 的建议

> 在现有消息路由 + 项目创建流程基础上，如何把 Get Shit Done Team (GSDT) 集成进本应用。  
> 作者：Jaxon  
> 日期：2025-03-10  
> 更新：2026-04-05（移除对已弃用外部方法论依赖的表述；路径引用 `third/cli-tools/get-shit-done-team`）

---

## 〇、GSDT 当前版本与新增能力（v1.25.1）

自本文档初稿以来，GSDT 已从 v1.22.x 演进到 **v1.25.1**，主要新增：

| 版本 | 新增命令/能力 | 说明 |
|------|-------------|------|
| v1.23 | `/gsdt:ui-phase`, `/gsdt:ui-review`, `/gsdt:stats` | UI 设计契约生成 + 6 维视觉审计 + 项目统计；新增 Copilot 运行时支持 |
| v1.24 | `/gsdt:quick --research`, `inherit` 模型配置 | Quick 模式支持调研；模型配置可继承父级 |
| v1.25 | `/gsdt:autonomous`, `/gsdt:do`, `/gsdt:note`, `/gsdt:profile-user` | 全自动执行剩余阶段；自然语言路由到 GSDT 命令；快速记录笔记；开发者行为画像（8 维度） |
| v1.25 | 新增 Agent | `gsdt-ui-researcher`, `gsdt-ui-checker`, `gsdt-ui-auditor`, `gsdt-user-profiler` |
| v1.25 | Antigravity 运行时 | 新增支持 Antigravity AI agent runtime |
| v1.25 | Node repair | 任务失败时的 RETRY/DECOMPOSE/PRUNE 自动恢复机制 |
| v1.25 | canonical_refs | CONTEXT.md 中强制引用规范，避免上下文漂移 |
| v1.25 | UI Design Contract Gate | plan-phase 中自动检测前端阶段并提示生成 UI-SPEC |

**参考源**：`third/cli-tools/get-shit-done-team/`（与上游 GSDT 包对齐）

---

## 一、现状与 GSDT 的契合点

| 现状 | GSDT 能提供 |
|------|-------------|
| 项目有 `working_dir`，创建时可勾选启用 GSDT | 在 `working_dir` 下安装 GSDT 到 `./.claude/`，Claude 以该目录为 cwd 时识别 `/gsdt:*` |
| Claude 以 `project_path` 为 cwd 启动 | GSDT `--local` 安装到「仅本项目可用」；装到 `~/.claude/` 则全局可用 |
| 聊天有无 @ 时的路由与中间件 | 可对「未初始化 / 进行中」的 GSDT 状态注入系统提示，引导 `/gsdt:new-project` 等 |
| 「GSDT 引导」按钮 | 用户一键发送预设问题，由 PM/Team Lead 建议下一步 `/gsdt:*` |

---

## 二、三种集成深度（建议选「推荐方案」）

### 方案 1：仅文档与手动安装（最小）

- 在项目设置或帮助中说明：在项目根执行 `npx gsdt@latest --claude --local`（或使用应用打包的 `install.js`）。
- 不改 DB、不改创建流程、不改 UI。

### 方案 2：可选安装 + 引导 + 角色 prompt（推荐，已实现方向）

- `projects.gsdt_enabled`：创建项目时可勾选「启用 GSDT」。
- 后台任务在 create-project-team 完成后，若 `gsdt_enabled`，在 `workspace_path` 下执行 GSDT 安装（bundled `install.js` 或 `npx gsdt`，见 `storage.rs`）。
- 聊天工具栏「GSDT 引导」按钮；PM/Team Lead 的 prompt 中含 GSDT 阶段说明。
- 安装失败不阻塞项目创建，仅日志与进度提示。

### 方案 3：强化路由与状态（可选）

- 定义「GSDT 未完成」：`gsdt_enabled` 且缺少 `.planning/PROJECT.md` 或 `ROADMAP.md` 等（与 `message_middleware` 中逻辑一致）。
- 无 @ 时可将未完成立项的消息优先交给 PM，并注入系统提示引导 `/gsdt:new-project`（按产品策略开关）。

---

## 三、技术细节补充

### 3.1 安装到项目本地

- `--claude --local` 写入 `workspace_path/.claude/`（命令、agents、hooks 等）。
- 应用启动 Claude 时已使用项目工作目录为 cwd，一般无需改启动参数。

### 3.2 与 create-project-team skill 的配合

- Skill 只负责生成团队 JSON 与配置；**GSDT 安装在 Rust 后台任务中**按 `gsdt_enabled` 执行，不塞进 skill 输出。

### 3.3 检测「是否已装 GSDT」

- 目录：`workspace_path/.claude/commands/gsdt/` 或等价路径；或结合 DB `gsdt_enabled` 与磁盘是否存在综合判断。

### 3.4 依赖

- Node/npx 用于 `npx gsdt`；离线可用打包的 `bin/install.js`（见 `gsdt_install_js_candidates`）。

---

## 四、小结

| 方案 | 开发量 | 用户体验 |
|------|--------|----------|
| 1 仅文档 | 无 | 需自行安装 |
| 2 可选安装 + 引导 + prompt | 中 | 勾选即装、一键引导 |
| 3 路由增强 | 中高 | 未初始化时更强引导 |

实现上以 **方案 2** 为主；需要更强 onboarding 时再补 **方案 3**。
