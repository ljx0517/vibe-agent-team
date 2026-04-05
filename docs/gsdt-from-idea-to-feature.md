# 从模糊主意到完整功能：GSDT 安装与使用指引

> 你只有一个模糊的想法，想通过 GSDT 一步步被引导成可交付的功能。本文说明：如何安装 GSDT，以及从「主意」到「功能」的完整路径。  
> 作者：Jaxon

---

## 一、安装 GSDT（二选一）

在**你要做这个功能的那个项目目录**下操作（即项目根目录，将来 Claude 会以这里为工作目录）。

### 方式 A：用 npx（推荐，需有 Node.js）

在项目根目录打开终端，执行：

```bash
cd /path/to/your-project
npx get-shit-done-cc@latest --claude --local
```

- 会往**当前目录**下的 `.claude/` 安装 GSDT（命令、工作流、agents）。
- 仅此项目能用这些命令；其他项目不受影响。
- 若提示选择 runtime / location，选 **Claude Code**、**Local** 即可（或已用上面参数跳过选择）。

### 方式 B：用本仓库自带的 GSDT（不依赖 npx）

本仓库已有一份 GSDT 参考副本在 `third/cli-tools/get-shit-done-team/`。在**你的项目根目录**执行：

```bash
cd /path/to/your-project
node /path/to/vibe-agent-team/main/third/cli-tools/get-shit-done-team/bin/install.js --claude --local
```

（把 `/path/to/vibe-agent-team/main` 换成你本机上的实际路径。）

- 效果同样是：在当前项目下生成 `.claude/`，仅当前项目可用。

**验证安装：** 在**同一项目目录**下用 Claude Code 打开该项目，在对话里输入 `/gsdt:help`，若能看到 GSDT 命令列表说明安装成功。

---

## 二、用 Claude 时要注意的两点

1. **工作目录**  
   一定要在**该项目的根目录**下启动 Claude（或在本应用中把该目录设为项目路径）。这样 Claude 才能读到 `./.claude/` 里的 GSDT 命令和 `.planning/` 里的状态。

2. **权限**  
   GSDT 会频繁执行 `git`、`date`、读写文件等，建议以「跳过权限确认」方式跑 Claude，例如：
   ```bash
   claude --dangerously-skip-permissions
   ```
   否则会反复弹确认，体验很差。

---

## 三、从「模糊主意」到「完整功能」的流程

整体就是：**先装 GSDT → 用一条命令把「主意」变成「项目设定 + 需求 + 路线图」→ 按阶段讨论、规划、执行、验收**。你只需要会发几条命令、按提示回答即可。

### 第 1 步：把模糊主意「立项」——`/gsdt:new-project`

在项目里打开 Claude，输入：

```
/gsdt:new-project
```

然后**用自然语言描述你的模糊想法**，例如：

- 「我想做一个在侧边栏里能快速记待办、支持分类的小工具」
- 「我想给当前后台加一个导出报表为 Excel 的功能，按筛选条件导出」
- 「我想有一个简单的接口 Mock 服务，能按 URL 返回我配置的 JSON」

**GSDT 会：**

1. **提问**——不断问你目标、边界、技术偏好、异常情况，直到把「模糊主意」澄清清楚。
2. **（可选）调研**——派子 Agent 查技术栈、常见做法、坑，写进 `.planning/research/`。
3. **产出需求与路线图**——生成：
   - `.planning/PROJECT.md`（项目愿景与约束）
   - `.planning/REQUIREMENTS.md`（v1 / v2 / 不做）
   - `.planning/ROADMAP.md`（分阶段：Phase 1、Phase 2…）
   - `.planning/STATE.md`（后续状态与决策）
   - `.planning/config.json`（工作流偏好）

你**确认路线图**后，就完成了「从主意到可执行阶段」的拆解。

---

### 第 2 步：按「阶段」循环做下去

路线图里会有一个个 **Phase**（阶段）。每个阶段都走下面四小步（顺序固定）：

| 顺序 | 命令 | 作用 |
|------|------|------|
| ① | `/gsdt:discuss-phase N` | 和 GSDT 讨论「这个阶段你具体想做成什么样」（交互、接口、内容等），锁定偏好，生成该阶段的 `CONTEXT.md`。 |
| ② | `/gsdt:plan-phase N` | 根据 CONTEXT 做调研 + 制定该阶段的执行计划（若干 PLAN），并做校验，保证计划能达成阶段目标。 |
| ③ | `/gsdt:execute-phase N` | 按计划执行：子 Agent 写代码、按 task 提交、生成 SUMMARY；你基本可以等着看结果。 |
| ④ | `/gsdt:verify-work N` | 你自己验收：按 GSDT 列出的可测点逐项试，通过就打勾；有问题 GSDT 会帮你生成修复计划，再执行即可。 |

**N** 是阶段编号（1、2、3…）。例如第一个阶段就是：

```
/gsdt:discuss-phase 1
/gsdt:plan-phase 1
/gsdt:execute-phase 1
/gsdt:verify-work 1
```

然后 Phase 2、Phase 3… 重复同样四步，直到路线图里的阶段都做完。

---

### 快捷方式：小任务不想走完整流程？

#### `/gsdt:quick` — 快速执行小任务

```
/gsdt:quick 帮我加一个暗黑模式切换按钮
```

跳过可选的 Agent（如 plan-checker、verifier），直接 plan → execute。适合小改动、bug fix 等无需完整流程的任务。可选 `--discuss`（先讨论）、`--research`（先调研）、`--full`（完整流程含校验）。

#### `/gsdt:do` — 自然语言路由

```
/gsdt:do 我想看看项目进度
```

不用记具体命令名——用自然语言描述你的意图，GSDT 会自动路由到合适的命令。

#### `/gsdt:autonomous` — 全自动执行

```
/gsdt:autonomous
```

自动执行剩余所有阶段：discuss → plan → execute，一路到底。可选 `--from N` 从指定阶段开始。

---

### 第 3 步：随时查看进度——`/gsdt:progress`

中途忘了「做到哪了」或「下一步该干啥」，在对话里输入：

```
/gsdt:progress
```

GSDT 会根据 `.planning/` 里的内容告诉你：当前阶段、各阶段完成情况、建议的下一步命令。

也可以用 `/gsdt:stats` 查看更详细的项目统计（阶段数、计划数、需求覆盖率、git 提交等）。

---

### 第 4 步：阶段都做完了——收尾

当所有 Phase 都 **discuss → plan → execute → verify** 过一遍后：

- 用 `/gsdt:audit-milestone` 做一次整体检查（看是否还有缺口）。
- 用 `/gsdt:complete-milestone` 归档当前里程碑、打 tag，本版本就收尾了。
- 若要接着做「下一版」功能，用 `/gsdt:new-milestone` 再开一个新里程碑，继续用 discuss → plan → execute → verify 循环。

---

## 四、一张图串起来

```
模糊主意
    │
    ▼
/gsdt:new-project   ← 你描述想法，GSDT 提问、调研、产出 PROJECT / REQUIREMENTS / ROADMAP
    │
    ▼
确认路线图后，对每个 Phase N：
    │
    ├─► /gsdt:discuss-phase N   （讨论「这个阶段要做成啥样」）
    ├─► /gsdt:ui-phase N        （可选：有 UI 的阶段生成 UI-SPEC.md）
    ├─► /gsdt:plan-phase N      （出计划并校验）
    ├─► /gsdt:execute-phase N   （自动执行、提交、写 SUMMARY）
    ├─► /gsdt:verify-work N     （你验收，有问题就修再验）
    └─► /gsdt:ui-review N       （可选：UI 审计）
    │
    ▼
/gsdt:progress | /gsdt:stats  （随时可查「做到哪了、下一步干啥」）
    │
    ▼
/gsdt:audit-milestone → /gsdt:complete-milestone   （全部阶段做完后收尾）

━━━ 快捷方式 ━━━
/gsdt:quick "小任务"   ← 跳过完整流程，直接 plan → execute
/gsdt:autonomous       ← 全自动执行所有剩余阶段
/gsdt:do "自然语言"    ← 不用记命令名，GSDT 自动路由
```

---

## 五、常见问题

**Q：我只有一句话想法，说不细怎么办？**  
A：没关系。直接 `/gsdt:new-project` 后把那句话发出去。GSDT 会通过**提问**帮你把目标、范围、技术偏好、边界都问清楚，你再按问题回答即可。

**Q：必须一次把需求想全吗？**  
A：不用。`/gsdt:new-project` 会帮你把「第一版要做啥」和「以后再做啥」拆开（v1 / v2 / 不做）。先做 v1，后面用 `/gsdt:new-milestone` 再加新功能。

**Q：装 GSDT 是每个项目装一次吗？**  
A：若用 `--local`，是「每个项目装一次」：在该项目根执行安装，只会在这个项目下出现 `.claude/` 和 GSDT 命令。若用 `--global`，则是装到 `~/.claude/`，所有项目共用（不推荐和他人协作时混用，除非你们说好）。

**Q：已有代码的项目能用吗？**  
A：能。先在该项目根安装 GSDT（`--local`），然后可先跑一次 `/gsdt:map-codebase` 让 GSDT 分析现有代码库，再跑 `/gsdt:new-project`，GSDT 会基于现有结构问你「要加什么、改什么」，需求会更有针对性。

**Q：有前端 UI 的阶段怎么办？**  
A：GSDT v1.23+ 新增了 UI 设计工作流。在 plan-phase 之前，可以先跑 `/gsdt:ui-phase N` 生成 UI 设计规范（`UI-SPEC.md`），然后 plan-phase 和 execute-phase 会自动参考该规范。执行完后可用 `/gsdt:ui-review N` 做 6 维度的视觉审计。

**Q：只想做一个小改动，不想走完整流程？**  
A：用 `/gsdt:quick 你想做的事`，GSDT 会跳过可选步骤直接 plan → execute。加 `--full` 走完整流程含校验。

**Q：想记个临时想法或待办？**  
A：用 `/gsdt:note 你的想法`，GSDT 会记录下来。之后可以用 `/gsdt:note list` 查看所有笔记，`/gsdt:note promote N` 把某条笔记升级为正式待办。

**Q：GSDT 支持哪些 AI 运行时？**  
A：Claude Code、Vibe Agent Team、Gemini CLI、Codex、Copilot、Antigravity。

---

按上面步骤：**先安装 GSDT（二选一）→ 项目里用 `/gsdt:new-project` 把模糊主意变成路线图 → 每个阶段 discuss → plan → execute → verify**，就能在 GSDT 的引导下，把一个模糊主意落实成完整功能。

---

## 六、GSDT 版本说明

本文档基于 **GSDT v1.25.1**（参考源：`third/cli-tools/get-shit-done-team/`）。GSDT 持续迭代，完整命令参考请见 `/gsdt:help` 或 `third/cli-tools/get-shit-done-team/docs/COMMANDS.md`。
