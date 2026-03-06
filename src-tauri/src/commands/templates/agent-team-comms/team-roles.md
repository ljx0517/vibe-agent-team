# 团队角色定义

## 角色类型

本项目使用两种 Agent 角色类型（`role_type` 字段）：

| role_type | 说明 |
|-----------|------|
| `teamlead` | 团队负责人，接收无 @mention 的默认消息，负责跨团队协调 |
| `teammate` | 团队成员，需要通过 @mention 接收消息 |

---

## 典型团队配置示例

### 全栈开发团队

```
TeamLead：    @ArchitectAgent     架构师，处理跨领域决策
Teammate：    @FrontendDev        前端开发，负责组件实现
Teammate：    @BackendDev         后端开发，负责 API 和数据层
Teammate：    @PM                 产品经理，负责需求和优先级
Teammate：    @UIUXAgent          UI/UX 设计师，负责交互设计和视觉规范
Teammate：    @QAAgent            测试工程师，负责质量保障
```

### 快速找到 Agent 名称

Agent 名称（用于 @mention）就是创建 Agent 时设置的 `name` 字段，**大小写敏感**。
可在项目聊天界面的成员列表中查看所有可用 Agent 名称。

---

## 角色职责边界

### PM Agent
- 接收业务需求，拆分为开发任务
- 协调优先级冲突
- **不处理**：具体技术实现、代码调试

### TeamLead（架构师）
- 技术方案决策
- 跨领域技术协调
- **不处理**：日常开发任务（交给 Teammate）

### Frontend Agent
- UI 组件开发
- 前端状态管理
- 调用后端 API
- **不处理**：后端业务逻辑、数据库设计

### Backend Agent
- REST/GraphQL API 设计与实现
- 数据库设计和迁移
- 服务端业务逻辑
- **不处理**：前端渲染逻辑、UI 样式

### UIUX Agent
- 交互设计方案和规范输出
- 设计系统维护（组件规范、色彩/字体标准）
- 用户体验评审和可用性建议
- **不处理**：具体组件代码实现（交给 Frontend Agent）
- **不处理**：业务需求定义（交给 PM Agent）

### QA Agent
- 测试用例设计
- 自动化测试实现
- Bug 报告与跟踪
- **不处理**：功能开发（但可提 @mention 请求修复）
