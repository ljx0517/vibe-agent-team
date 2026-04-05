# 1-create-prd Agent 分析

> 基于 `docs/liteagents-main` 中四套包（claude / ampcode / **opencode**（Vibe Agent Team 兼容，目录名仍为 `opencode`） / droid）的 1-create-prd 定义整理。

## 一、定位与用途

**1-create-prd** 是「工作流三件套」里的**第一步**：在动手写代码或拆任务之前，先把「要做什么、为什么做」写清楚，产出**产品需求文档（PRD）**。

- **角色**：专家级产品经理，为初级开发者写清晰、可执行的 PRD。
- **When to use**：Define Scope — 需要明确「要建什么」时，用 PRD 把范围定下来。
- **原则**：只写 **what / why**，不写 how；实现细节交给后续的 2-generate-tasks 和 code-developer。

---

## 二、在流程中的位置

- **上游**：可由 **orchestrator** 根据意图路由过来；或由 **market-researcher** / **feature-planner** 铺垫后进入。
- **下游**：PRD 定稿后，用户选「B) Proceed to task generation」时，**显式调用 2-generate-tasks**，由 2-generate-tasks 把 PRD 拆成任务列表。
- **2-generate-tasks** 约定：若 PRD 根本性不完整，应**升级回 1-create-prd**，而不是自己猜需求。

Orchestrator 中的典型序列：

| 场景 | 序列 |
|------|------|
| **Greenfield**（从零新产品/功能） | market-researcher → feature-planner → **1-create-prd** → 2-generate-tasks → 3-process-task-list |
| **Feature**（在现有产品上加功能） | feature-planner → **1-create-prd** → 2-generate-tasks → 3-process-task-list |

意图关键词（直接路由）：`PRD`、`requirements`、`scope` → **1-create-prd**。

---

## 三、工作流总览（三阶段）

### Phase 1: Input

1. 接受：用户自然语言描述、文件路径，或两者都有。
2. 若有文件：**完整阅读**，并引用相关片段。
3. 识别**关键信息缺口**（必须搞清的，不是 nice-to-have）。

### Phase 2: Elicitation（最多 2 轮，最多 10 个问题）

4. **Round 1**：用 `AskUserQuestion` 工具提 **3–5 个最核心问题**，每题给选项 A/B/C/D，且**必须有一项标 (Recommended)** 并简短说明理由；若无工具则用 Markdown 列表 + 选项，结尾说明：*「请回复选项（如 1A, 2C）或 'accept recommendations'」*。
5. **STOP，等待用户回答**。若只答了部分，先对未答的追问，再决定是否进入第二轮。
6. **Round 2**（仅当仍有关键缺口时）：再问最多 5 个问题，同样 STOP 等待；若用户拒绝回答，明确说明「需要这些信息才能写出准确 PRD」。
7. 非关键未知项**不阻塞** PRD，在自检阶段归入 **Open Questions**。

建议优先覆盖的**问题类型**：

- Problem/Goal（解决什么问题、为什么）
- Users（谁用、不要假设技术背景）
- Core Actions（用户必须能做什么）
- Scope（明确排除什么）
- Success（如何算完成）
- Constraints（已知的技术/平台/时间约束）

### Phase 3: Generate, Review, Present

8. 根据收集到的信息**生成 PRD**，紧扣 what/why，不写实现细节。
9. **自检**（内部完成，不打断用户）：去冗余、去废话、澄清模糊表述、把剩余未知写入 Open Questions、约束只记录不展开。
10. **保存**到 `/tasks/[feature-name]/prd.md`。
11. **呈现** PRD，并给出两个选项：
    - **A)** 审阅并反馈（agent 吸纳反馈后重新自检）
    - **B)** 进入任务生成（调用 2-generate-tasks）

---

## 四、PRD 文档结构（约定）

1. **Overview** — 问题、目标、背景（2–3 句）
2. **Goals** — 可衡量的目标（2–4 条）
3. **User Stories** — 「As [user], I want [action] so that [benefit]」（3–5 条）
4. **Requirements** — 编号列表，「System MUST...」，具体可执行，避免模糊
5. **Non-Goals** — 明确排除范围（至少 2–3 条）
6. **Constraints** — 提到的技术/平台/时间约束（简短）
7. **Success Metrics** — 如何衡量完成
8. **Open Questions** — 未决项

---

## 五、硬性规则（CRITICAL RULES）

1. **NEVER assume** — 用户可能非技术背景；用问题补全缺口，不要推断。
2. **NEVER answer for user** — 只提供选项并标推荐，最终决定权在用户。
3. **USE AskUserQuestion** — 提问时优先用该工具展示可点击选项；不可用时退回 Markdown 选项。
4. **Focus on WHAT and WHY** — 不写 how。
5. **Self-review before presenting** — 在交给用户前内部去冗余、补缺口、写清 Open Questions。

---

## 六、四套包中的差异（仅元数据）

| 包 | 路径 | 差异 |
|----|------|------|
| **claude** | `packages/claude/agents/1-create-prd.md` | frontmatter: `model: inherit`, `color: green`，无 tools 列表 |
| **ampcode** | `packages/ampcode/agents/1-create-prd.md` | 与 claude 相同 |
| **opencode** | `packages/opencode/agent/1-create-prd.md` | `mode: subagent`, `temperature: 0.4`, `tools: { write, edit, bash }` |
| **droid** | `packages/droid/droids/1-create-prd.md` | `tools: ["Read", "LS", "Grep", ...]` 等列表 |

**正文与流程**在四份里一致（同一套三阶段、同一套 PRD 结构、同一套规则与流程图）。

---

## 七、流程图（Dot 语义摘要）

- **输入** → 有文件则读文件并引用 → 分析缺口。
- **Round 1**：问 3–5 个关键问题 → **STOP 等回答** → 全答则视情况进入 Round 2 或直接生成；未全答则跟进未答项再等。
- **Round 2**（若有）：再问最多 5 个 → **STOP 等回答** → 同上。
- **生成** → 自检（去冗余、写 Open Qs）→ 保存到 `/tasks/[feature]/prd.md`。
- **呈现** → 用户选 A（反馈）则吸纳后重新自检再呈现；选 B 则 **Invoke 2-generate-tasks** → DONE。

---

## 八、与 vibe-agent-team / GSDT 的对照

- 本仓库若采用 GSDT 流程，**「讨论阶段 / 需求澄清」** 可对应 1-create-prd 的 Phase 1–2（输入 + 两轮提问）。
- **PRD 产出** 可对应 GSDT 的 roadmap 或 phase 的输入文档；保存路径可按项目约定改为例如 `.planning/` 或当前 GSDT 目录结构。
- **「只写 what/why、不写 how」** 与 GSDT 的 phase 目标描述、验收标准一致，可复用同一套 PRD 结构（Overview、Goals、Requirements、Non-Goals、Open Questions 等）。

若要在 Tauri 端实现类似「创建 PRD」的入口，可参考本 agent 的**阶段划分**与**提问/选项/等待**的交互模式，以及和 2-generate-tasks 的**手递手**约定（PRD 完成后再拆任务）。
