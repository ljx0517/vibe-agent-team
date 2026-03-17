# 2-generate-tasks 如何判断「PRD 根本性不完整」并升级到 1-create-prd

> 基于 `docs/liteagents-main` 中 2-generate-tasks 的流程与「Handling PRD Gaps」整理。

## 一、文档里写了什么

2-generate-tasks 的约定只有两条明确动作：

1. **只对「关键缺口」向用户提问**：用 A/B/C/D + 推荐项，问清楚后继续在本 agent 内推进。
2. **若 PRD 根本性不完整（fundamentally broken）**：不继续追问，直接 **escalate 到 1-create-prd**。

文档**没有**给出「根本性不完整」的硬性 checklist（例如「满足条件 A 且 B 则必须 escalate」），也没有和「关键缺口」的严格区分公式。判断依赖 agent 对当前 PRD 的**理解与裁量**。

---

## 二、缺口类型与动作（文档定义）

| 类型 | 定义 | 动作 |
|------|------|------|
| **Minor** | 实现细节级、不影响拆任务 | 记入 Notes、选合理默认、**继续生成任务** |
| **CRITICAL** | 阻碍理解 / 阻碍拆任务 | **STOP，向用户提问**（A/B/C/D + 推荐），等用户回复后 **重新 analyze，仍在 2-generate-tasks 内** |
| **Fundamentally broken** | 文档未形式化定义 | **不追问，直接 escalate 到 1-create-prd** |

文档中给出的 CRITICAL 示例：  
*"Missing auth method, conflicting requirements, no acceptance criteria"*  

以及 Process 第 3 步的举例：  
*"e.g., no clear scope, conflicting requirements, missing core functionality"*  

这些既可能被当作「可追问的关键缺口」，也可能在程度严重时被当作「根本性不完整」而升级。

---

## 三、原理归纳：如何「发现」根本性不完整

本质是**程度判断**，而不是多步自动检测：

1. **2-generate-tasks 先做**：Read & validate PRD → Analyze PRD（提取需求、用户故事、验收标准、依赖）→ **Check for CRITICAL gaps**。
2. **若存在阻碍拆任务的缺口**，agent 需要判断：
   - **能否通过 1～2 轮、少量封闭式问题（A/B/C/D）补全？**  
     - 能 → 按 **CRITICAL** 处理：向用户提问，拿到答案后回到 Analyze，继续在本 agent 生成任务。
   - **是否严重到「补几道题也救不回来」？**  
     - 是 → 视为 **fundamentally broken**，**escalate 到 1-create-prd**。

因此，「发现 PRD 根本性不完整」的**原理**可以概括为：

- **输入**：当前 PRD 文本 + 2-generate-tasks 的流程与规则（含「关键缺口→提问」「根本性不完整→升级」）。
- **判断**：在「提取需求并尝试拆任务」的思维过程中，形成结论——  
  - 要么「缺口可被有限轮次、封闭式澄清解决」→ 留在 2-generate-tasks 提问；  
  - 要么「缺口过多 / 结构性问题 / 矛盾严重，需要重新做需求与范围」→ 判定为根本性不完整并升级。
- **输出**：要么发起对用户的澄清问题，要么建议/执行「交给 1-create-prd 重新产出 PRD」。

文档没有规定「最多问几轮就必须升级」或「缺了哪几项就一律升级」，所以**没有固定算法**，是**基于语义的启发式判断**。

---

## 四、何时倾向「追问」vs「升级」的实用区分

可归纳为两条轴：

| 维度 | 留在 2-generate-tasks 追问（CRITICAL） | 升级到 1-create-prd（fundamentally broken） |
|------|----------------------------------------|---------------------------------------------|
| **缺口数量/范围** | 少量、局部（如缺一种 auth 方式、缺验收标准） | 大量或全局（如几乎没有清晰范围、核心能力都没定义） |
| **修复方式** | 用几道 A/B/C/D 能说清、且不推翻现有 PRD 结构 | 需要重新界定目标、范围或用户故事，相当于重写 PRD |

典型「升级」情境（符合文档意图的合理推断）：

- **没有清晰 scope**：无法从 PRD 推断「做哪些、不做哪些」，不是补一两句能解决的。
- **需求互相矛盾**：例如两处对同一能力描述冲突，需要产品级决策而不是选一个选项。
- **核心功能缺失**：PRD 连「用户要能做什么」都没写清，需要 1-create-prd 的完整 elicitation（问题域、用户、核心行动等）重新来一遍。

典型「追问」情境：

- 缺认证方式、缺验收标准、某处表述模糊但整体结构和目标清楚 → 用 1～2 轮 A/B/C/D 澄清后继续拆任务。

---

## 五、流程在文档中的对应关系

2-generate-tasks 的流程图里：

- `check_gaps`（Critical gaps in PRD?）
  - **Yes - blocking** → `ask_user` → 用户回复后回到 `analyze`（仍在本 agent）。
  - **No / minor** → `assess_codebase` → 生成任务。

文档没有在流程图里单独画「fundamentally broken → escalate」分支，但 CRITICAL BEHAVIOR 和 Process 第 3 步的文案明确要求：  
若判定为**根本性不完整**，则**不要**走「ask_user」循环，而是**直接交给 1-create-prd**。  
因此可以理解为：**在 check_gaps 时，agent 先做「可追问 vs 根本性不完整」的二选一，再决定是 ask_user 还是 escalate**。

---

## 六、总结

- **发现方式**：2-generate-tasks 在「Read & validate PRD → Analyze PRD → Check for CRITICAL gaps」步骤中，基于对 PRD 的语义理解做判断。
- **原理**：不是用规则引擎或硬编码条件「发现」根本性不完整，而是由 agent 在「能否通过有限轮次封闭式提问修复」与「是否必须重做需求/范围」之间做**程度判断**；选后者即视为根本性不完整并升级到 1-create-prd。
- **文档设计**：刻意不写死「满足哪几条就 escalate」，把「严重到什么程度算根本性不完整」留给模型在上下文中裁量，以兼顾不同领域、不同写法的 PRD。
