---
name: plan-dev-team
description: 分析项目需求，先由 AI 判断产品形态与职责，再返回可自动创建 teammate 的角色蓝图
argument-hint: <project-name> <project-description>
disable-model-invocation: false
user-invocable: true
---

# Plan Dev Team

分析项目需求，返回所需的**额外开发角色蓝图**。输出会被宿主系统解析，并可直接用于自动创建 teammate。

**边界说明**：
- 本 skill 只规划额外的专业开发角色
- **不要返回** `teamlead` 或 `pm`，这两个核心角色由 `create-project-team` 预置
- 先让 AI 根据**产品形态、交付物、职责边界、当前阶段**做判断，再映射到系统支持的标准 `role_type`
- 为了让系统后续自动建人、分配任务和消息路由稳定，最终 `roles` **必须落在受支持的标准集合中**，不要发明自由文本角色名
- `roles` 应尽量遵循**最小可行团队**原则：先满足当前需求，再决定是否增加更多角色

## 输入参数

- `$0` = project-name（项目名称）
- `$1` = project-description（项目描述，用于分析需要哪些角色）

## 支持的角色类型

| 角色 | 说明 | 角色类型标识 |
|------|------|-------------|
| frontend | 浏览器端 Web 前端、官网、管理后台、H5 | `frontend` |
| desktop | 原生或跨平台桌面应用（macOS / Windows / Linux） | `desktop` |
| backend | 后端服务、API、业务逻辑、数据库 | `backend` |
| mobile | 移动端开发（iOS / Android / RN / Flutter） | `mobile` |
| uiux | UI/UX 设计师 | `uiux` |
| qa | 测试工程师 | `qa` |
| devops | DevOps / 基础设施工程师 | `devops` |
| data | 数据工程师 / 分析师 | `data` |

## AI 分析方法

根据 `$1`（project-description）分析项目需要哪些角色。**不要只按关键词机械匹配**，而是按下面步骤思考：

### 第一步：先判断主要交付物是什么
- 如果主要交付物是**浏览器页面、官网、运营后台、Web 控制台**，优先考虑 `frontend`
- 如果主要交付物是**桌面客户端**，尤其出现 **macOS、Windows、Linux、桌面端、桌面客户端、Tauri、Electron、SwiftUI、AppKit、WPF、Qt** 等信息，优先考虑 `desktop`
- 如果主要交付物是**手机 App**，尤其出现 **iOS、Android、React Native、Flutter、小程序式移动体验** 等信息，优先考虑 `mobile`
- 如果主要交付物是**API、服务、自动化、CLI、爬虫、数据流水线、批处理、后台任务**，可以只返回 `backend` / `data` / `devops`，不强行加入界面角色

### 第二步：再判断是否需要服务端支撑
- 需要账号体系、云同步、多人协作、远程存储、权限、支付、复杂业务规则时，通常需要 `backend`
- 完全离线、本地优先、单机工具、只操作本地文件且无服务端依赖时，可以不返回 `backend`

### 第三步：按职责补充专业角色
- **复杂交互、视觉要求高、需要设计系统** → 添加 `uiux`
- **需要系统验收、回归测试、跨端联调、发布前把关** → 添加 `qa`
- **需要部署、云资源、CI/CD、环境管理、证书、监控、发布自动化** → 添加 `devops`
- **需要埋点、指标、数据建模、报表、实验分析、ETL** → 添加 `data`

### 第四步：处理多端/多界面组合
- **Web + 桌面客户端** → 同时考虑 `frontend` + `desktop`
- **移动端 + Web 后台** → 同时考虑 `mobile` + `frontend`
- **桌面客户端 + 后端服务** → 通常是 `desktop` + `backend`
- **桌面客户端但只是 Web 壳**：如果需求明确强调桌面集成能力（本地文件、系统托盘、原生菜单、签名/打包、系统权限），仍优先 `desktop`，不要误归到 `mobile`

### 第五步：需求不清时的策略
- 若只写了 “App” 但没说平台，不要默认判成 `mobile`
- 若上下文更像桌面生产力工具、开发工具、本地 AI 助手、原生 mac 客户端，则优先 `desktop`
- 若仍无法确定，优先返回**最小必要角色**，不要为了“看起来完整”而堆角色

## 关键判断准则

- **Web 前端 ≠ 桌面端 ≠ 移动端**
- `frontend` 只代表**浏览器端界面**
- `desktop` 代表**桌面程序开发**，包括原生桌面与跨平台桌面壳应用
- `mobile` 代表**手机/平板端 App**
- “有 UI” 不等于一定是 `frontend`；先判断 UI 运行在哪里

## 示例判断

- "电商网站" → `["frontend", "backend", "qa"]`
- "社交移动 App" → `["mobile", "backend", "uiux", "qa"]`
- "数据可视化平台" → `["frontend", "backend", "data", "qa"]`
- "原生 macOS 桌面应用" → `["desktop", "qa"]`
- "Tauri 桌面端 AI 助手，支持本地文件与云同步" → `["desktop", "backend", "qa"]`
- "桌面端客户端 + Web 管理后台" → `["desktop", "frontend", "backend", "qa"]`
- "纯后端 API 服务" → `["backend", "qa", "devops"]`
- "离线数据处理流水线" → `["backend", "data", "devops"]`
- "本地单机 Markdown 编辑器" → `["desktop", "qa"]`

## 输出格式

**必须**将分析结果放在 Markdown 代码块中输出：

```json
{
  "kind": "plan-dev-team",
  "project": "{{project-name}}",
  "roles": ["desktop", "backend", "qa"],
  "teammates": [
    {
      "role_type": "desktop",
      "name": "Ivy",
      "nickname": "艾薇",
      "gender": "女",
      "role_name": "Desktop Developer",
      "model": "sonnet",
      "color": "#45B7D1",
      "tools": ["Read", "Glob", "WebFetch"],
      "settings": {
        "max_turns": 8,
        "background": true,
        "memory": "project"
      },
      "hooks": {
        "pre_tool_use": [
          {
            "matcher": "Write",
            "hooks": [
              { "type": "command", "command": "echo pre-write" }
            ]
          }
        ]
      },
      "enable_file_read": true,
      "enable_file_write": true,
      "enable_network": true,
      "prompt": "你是该项目的桌面端开发工程师，负责 macOS / Windows / Linux 桌面客户端实现、原生系统集成、打包签名与发布准备，并与 Backend / QA / UIUX 协作完成桌面端 MVP。"
    },
    {
      "role_type": "backend",
      "name": "James",
      "nickname": "詹姆斯",
      "gender": "男",
      "role_name": "Backend Developer",
      "model": "sonnet",
      "prompt": "你是该项目的后端工程师，负责 API、业务逻辑、数据模型与同步能力实现，并与 Desktop Developer / QA 对齐接口契约与验收标准。"
    },
    {
      "role_type": "qa",
      "name": "Ava",
      "nickname": "艾娃",
      "gender": "女",
      "role_name": "QA Engineer",
      "model": "sonnet",
      "prompt": "你是该项目的测试工程师，负责桌面端与后端联调、回归、发布前验收和问题跟踪，重点关注平台差异、安装包、升级与兼容性。"
    }
  ]
}
```

- `kind` 必须固定为 `plan-dev-team`，供宿主识别并自动创建成员
- `roles` 用于保留精简角色列表，便于人类阅读与兼容旧流程
- `teammates` 才是宿主自动创建成员时应使用的蓝图
- `teammates[].prompt` 必须是**已经结合当前项目上下文**的完整角色 prompt，而不是一句空泛的岗位定义
- `teammates[].name` / `nickname` / `gender` / `model` / `color` 为可选字段；若缺省，由宿主自动补齐合理默认值
- `teammates[].tools` / `settings` / `hooks` / `enable_file_read` / `enable_file_write` / `enable_network` 也可以输出，用于更精细地控制 teammate 的运行能力；若缺省，由宿主继续使用默认配置

## 输出要求

1. 整个 stdout **只能包含一个 JSON 代码块**
2. JSON 必须包含 `kind`、`project`、`roles`、`teammates` 字段
3. `roles` 是角色类型标识的数组；`teammates` 是详细角色蓝图数组
4. `teammates[]` 中每个对象至少包含 `role_type`、`role_name`、`prompt`
5. 如能稳定推导，也可以输出 `name`、`nickname`、`gender`、`model`、`color`，让结果更接近最终 `config.json.members[]`
6. 如确有必要，也可以输出 `tools`、`settings`、`hooks` 与权限布尔值，让成员更接近“可直接运行的 teammate 实例”
7. `prompt` 需要体现：角色定位、当前项目目标、MVP 范围、协作对象与沟通边界
8. 若你对成员人名没有把握，可以省略 `name` / `nickname`，交给宿主生成；不要为了凑字段而编造低质量人名
9. 若你对 `tools/settings/hooks` 没把握，则宁可省略，也不要拼出无效 JSON 或彼此冲突的权限配置
10. 不要在代码块前后添加任何说明文字
11. 分析要有依据，roles / teammates 组合要符合项目实际需求
12. **不要输出** `teamlead`、`pm`
13. `roles` 数组需去重，且仅包含受支持的角色类型标识；`teammates[].role_type` 也必须满足同样约束
