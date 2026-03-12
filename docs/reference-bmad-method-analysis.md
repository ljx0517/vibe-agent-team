# BMAD-METHOD 参考项目分析

> 对 `reference/BMAD-METHOD-main` 的结构、架构与可借鉴点做系统梳理，便于与当前 Vibe Agent Team 项目对照与复用思路。

**分析日期**: 2026-03-08  
**参考路径**: `reference/BMAD-METHOD-main`

---

## 1. 项目定位与价值主张

- **全称**: BMad Method — Build More Architect Dreams  
- **一句话**: 面向 AI IDE（Claude Code、Cursor 等）的 **AI 驱动敏捷开发框架**，通过「专家协作式」工作流和多种域专家 Agent，从头脑风暴到交付覆盖完整开发生命周期。  
- **特点**: 免费开源、无付费墙；强调「AI 引导你思考」而非「AI 替你做决定」；支持规模自适应（从修 bug 到企业级系统）。

---

## 2. 技术栈与入口

| 项目 | 说明 |
|------|------|
| **运行时** | Node.js ≥ 20 |
| **包管理** | npm，通过 `npx bmad-method install` 安装到用户项目 |
| **入口** | `tools/cli/bmad-cli.js`，bin 为 `bmad` / `bmad-method`（经 `tools/bmad-npx-wrapper.js`） |
| **核心依赖** | commander、@clack/prompts、chalk/picocolors、js-yaml、fs-extra、glob、csv-parse 等 |
| **文档站点** | Astro + Starlight，`website/`，构建脚本 `tools/build-docs.mjs` |

安装后会在用户项目里创建 `_bmad/` 目录，注入模块（如 BMM）的 agents、workflows、config 等，并可选配置 IDE（如 Claude Code、Cursor）的规则与命令。

---

## 3. 核心架构概念

### 3.1 模块（Module）

- **定义**: 以 `module.yaml` 描述的一个可安装单元，包含模块变量（如 `project_name`、`user_skill_level`、`planning_artifacts`）、安装时交互、创建的目录等。  
- **BMM 模块**（`src/bmm/module.yaml`）: 核心敏捷-AI 模块，默认选中；定义规划产物目录、实现产物目录、项目知识目录等。  
- **扩展**: 可与 BMB、TEA、BMGD、CIS 等官方模块组合安装。

### 3.2 Agent（智能体）

- **格式**: 每个 Agent 一个 YAML 文件（如 `pm.agent.yaml`、`dev.agent.yaml`），结构大致为：  
  - **metadata**: id、name、title、icon、module、capabilities、hasSidecar  
  - **persona**: role、identity、communication_style、principles（多行）  
  - **critical_actions**（可选）: 必须遵守的行动清单（如 Dev 的「先读完整 story 再实现」「按任务顺序执行」）  
  - **menu**: 一组 `trigger`（如 `CP` 或模糊匹配 `create-prd`）+ `exec`/`workflow`（指向 markdown 或 yaml 工作流）+ `description`  
- **编译与注入**: 安装时通过 `tools/cli/lib/agent/compiler.js` 等将 YAML 编译为 IDE 可用的形式（如 Cursor 规则、Claude Code 命令），并支持自定义覆盖。  
- **BMM 内置 Agent 示例**: Analyst、Architect、Dev、PM、QA、Scrum Master、UX Designer、Quick Flow Solo Dev、Tech Writer 等；另有 CIS 等模块的 Brainstorming Coach、Design Thinking 等。

### 3.3 工作流（Workflow）

- **两种形态**:  
  - **Markdown 工作流**（如 `workflow.md`）: 以步骤文件（step-01-init.md 等）组织，强调「单步加载、顺序执行、状态记录在产出物 frontmatter」。  
  - **YAML 工作流**（如 `workflow.yaml`）: 声明 name、description、config 变量、installed_path、instructions（XML）、validation（如 checklist.md）等，更偏「配置驱动」。  
- **阶段划分**（见 `module-help.csv`）:  
  - **anytime**: 文档项目、生成项目上下文、Quick Spec/Quick Dev、Correct Course、Tech Writer 相关、Adversarial Review 等  
  - **1-analysis**: 头脑风暴、市场/领域/技术研究、Create Brief  
  - **2-planning**: Create/Validate/Edit PRD、Create UX  
  - **3-solutioning**: Create Architecture、Create Epics and Stories、Check Implementation Readiness  
  - **4-implementation**: Sprint Planning、Sprint Status、Create/Validate Story、Dev Story、Code Review、QA Automation、Retrospective  

### 3.4 Skill 与 bmad-skill-manifest

- **Skill**: 可被工作流或帮助系统引用的能力单元，用 `skill:<canonicalId>` 引用（如 `skill:bmad-quick-dev-new-preview`），对应目录下的 `bmad-skill-manifest.yaml`。  
- **bmad-skill-manifest.yaml**: 描述 `canonicalId`、`type`（agent/workflow 等）、`description`，便于发现与路由。

### 3.5 帮助系统（module-help.csv）

- **作用**: 驱动「下一步建议」与 `/bmad-help` 等行为；每行对应一个工作流/命令，字段包括 module、phase、name、code、sequence、workflow-file、command、required、agent、options、description、output-location、outputs。  
- **BMM 的 phase**: anytime、1-analysis、2-planning、3-solutioning、4-implementation；同一 phase 内用 sequence 排序（如 10、20、30）。

---

## 4. 安装与 IDE 集成

- **安装流程**（`tools/cli/commands/install.js`）:  
  - 解析参数（--directory、--modules、--tools、--yes 等）或通过 @clack/prompts 交互收集配置。  
  - 使用 `Installer`（`tools/cli/installers/lib/core/installer.js`）执行：解析模块、解析 IDE 列表、收集/合并配置、创建目录、复制/编译 agent 与 workflow、为所选 IDE 生成规则与命令。  
- **IDE 抽象**（`tools/cli/installers/lib/ide/_base-ide.js`）:  
  - 基类定义 `setup()`、`cleanup()`、`installCustomAgentLauncher()` 等；各 IDE（如 Claude Code、Cursor）继承并实现具体路径与格式。  
  - 将 Agent 的 menu 转为 IDE 可用的命令/规则，并注入到项目下的 IDE 配置目录（如 `.cursor/rules` 或 Claude Code 对应目录）。

### 4.1 配置与路径解析

- 安装后生成 `_bmad/bmm/config.yaml` 等，其中包含 `user_name`、`communication_language`、`document_output_language`、`output_folder`、`planning_artifacts`、`implementation_artifacts`、`project_knowledge` 等。  
- 工作流中通过占位符引用，如 `{project-root}/_bmad/bmm/config.yaml`、`{config_source}:user_name`，由运行时或 IDE 侧解析。

---

## 5. Party Mode 与团队配置

- **default-party.csv**: 列出可参与「派对」的 Agent（name、displayName、title、icon、role、identity、communicationStyle、principles、module、path）。  
- **用途**: 多 Agent 同场协作、讨论；与「单 Agent + 工作流」形成互补。

---

## 6. 工作流设计模式（可借鉴）

1. **步骤文件架构**（create-product-brief 等）: 每步一个 md，禁止同时加载多步；步骤内可含菜单，等用户选「Continue」再进入下一步；状态用产出物 frontmatter 的 `stepsCompleted` 记录。  
2. **配置驱动**（dev-story 等）: workflow.yaml 中声明 config_source、instructions（XML）、validation（checklist），实现与内容分离。  
3. **阶段 + 顺序**: 用 phase + sequence 控制「建议顺序」和帮助文案，便于「你现在该做哪一步」。  
4. **Skill 引用**: 工作流可挂到 skill manifest，通过 `skill:xxx` 被统一发现和调用，便于扩展。

---

## 7. 与 Vibe Agent Team 的对照与可借鉴点

| 维度 | BMAD-METHOD | Vibe Agent Team（当前） |
|------|-------------|--------------------------|
| **部署形态** | npm 包 + 安装到项目 `_bmad/` | Tauri 桌面应用 + 可选 Web 服务 |
| **Agent 定义** | 项目内 YAML，安装时编译进 IDE | 应用内配置 + 项目团队（teammate） |
| **工作流** | 文件系统上的 md/yaml + 步骤文件 | 会话/任务驱动，消息路由与 MCP 等 |
| **多 Agent 协作** | Party Mode（多人在场）、菜单触发不同工作流 | 消息路由、@mention、Team Lead 兜底 |
| **生命周期** | 分析→规划→方案→实现，阶段清晰 | 更偏「会话 + 任务」流，可引入阶段概念 |

**可借鉴点摘要**:

- **Agent 元数据与 persona 结构**: role、identity、communication_style、principles、critical_actions 的分层，可用于统一 teammate/role 的 prompt 模板与约束。  
- **Menu/Trigger 与命令映射**: 将「缩写 + 模糊匹配」映射到具体工作流，可类比为「快捷指令」或「路由意图」到具体 handler。  
- **module-help 与阶段顺序**: 用 CSV 维护「阶段 + 顺序 + 产出物」，便于实现「下一步建议」或 onboarding 引导。  
- **步骤文件 + 状态**: 复杂多步流程用「单步单文件 + 显式状态」可降低 LLM 一次承载量，并利于断点续做。  
- **Skill manifest**: 用统一 manifest 描述能力与类型，便于发现、路由和扩展。

---

## 8. 文件结构速览

```
reference/BMAD-METHOD-main/
├── package.json              # 入口 bin、脚本、依赖
├── README.md
├── tools/
│   ├── bmad-npx-wrapper.js   # npx 入口
│   ├── cli/
│   │   ├── bmad-cli.js       # 主 CLI
│   │   ├── commands/         # install / status / uninstall
│   │   ├── installers/       # 安装核心 + 各 IDE 实现
│   │   └── lib/              # agent 编译、模板、路径、prompts
│   └── ...
├── src/
│   ├── bmm/                  # 核心模块
│   │   ├── module.yaml
│   │   ├── module-help.csv
│   │   ├── agents/           # *.agent.yaml + bmad-skill-manifest
│   │   ├── workflows/        # 1-analysis, 2-plan-workflows, 3-solutioning, 4-implementation, ...
│   │   ├── teams/           # default-party.csv, team-fullstack.yaml
│   │   └── data/             # 模板等
│   └── core/                 # 核心 workflow/agents（如 brainstorming、party-mode）
├── website/                  # 文档（Astro + Starlight）
└── test/                     # schema、安装、引用等测试
```

---

## 9. 小结

BMAD-METHOD 是一个「**以文件和配置为中心**」的 AI 敏捷框架：通过模块、Agent YAML、步骤化工作流和 IDE 安装器，把一整套生命周期和专家角色「安装」进用户项目，并与 Claude Code/Cursor 等深度集成。  

对 Vibe Agent Team 而言，可重点吸收其 **Agent 与工作流的建模方式**、**阶段与帮助顺序**、**步骤化执行与状态管理** 以及 **Skill/Manifest 的扩展思路**，在保持自身「实时会话 + 消息路由 + 桌面/Web」形态的前提下，增强结构化和可引导性。
