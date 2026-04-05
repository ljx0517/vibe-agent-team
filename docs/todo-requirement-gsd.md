# 需求收集 + GSDT 集成 TODO

## 任务列表

| # | 任务 | 状态 | 说明 |
|---|---|---|---|
| 1 | 设计需求文档模板 | completed | 定义 PM 产出格式，供 GSDT 使用 |
| 2 | 设计数据库表结构 | completed | requirement_states + requirement_reviews |
| 3 | 实现需求意图检测 | completed | 检测用户"我想创建XX"意图 |
| 4 | 实现需求状态管理命令 | completed | Tauri 命令 CRUD |
| 5 | 扩展 PM 需求收集 prompt | completed | PM 自动进入收集模式 |
| 6 | 实现需求评审广播 | completed | @all 触发各角色评估 |
| 7 | 实现 GSDT 触发器 | completed | finalized 后触发 GSDT |
| 8 | 编写数据库迁移脚本 | completed | SQL 建表 |
| 9 | 编写集成测试 | completed | 5 个单元测试通过 |

## 执行顺序

1. **第一阶段**：#1 → #2 → #8（设计 + 数据库）
2. **第二阶段**：#3 → #4（核心逻辑）
3. **第三阶段**：#5 → #6（PM 交互 + 评审）
4. **第四阶段**：#7 → #9（集成 GSDT + 测试）

## 状态流转

```
┌──────────┐    ┌────────────┐    ┌────────────┐    ┌───────────┐
│   init   │───▶│ collecting │───▶│ reviewing  │───▶│ finalized │
└──────────┘    └────────────┘    └────────────┘    └───────────┘
      │              │                 │                 │
      │         用户说"我想         PM发送          TeamLead
      │         创建XX"           @all评审         综合结论
      │                                             │
      │                                             ▼
      │                                      ┌───────────┐
      │                                      │ GSDT 规划  │
      │                                      └───────────┘
```

## 设计文档

### 需求文档模板

```markdown
# [项目名称] 需求文档

## 核心价值 (Core Value)
[一句话描述这个产品最核心的价值]

## 目标用户
[谁会用这个产品，他们的特征]

## v1 功能需求

### 模块 A
- **功能 A1**: [描述]
- **功能 A2**: [描述]

### 模块 B
- **功能 B1**: [描述]

## 约束条件
- **技术栈**: [偏好的技术]
- **预算**: [如有]
- **时间**: [如有]

## 待澄清问题
- [ ] [问题1]
- [ ] [问题2]
---
*Generated at: [timestamp]*
*Contributors: @PM, @Frontend, @Backend, @QA, @TeamLead*
```

### 数据库表

```sql
-- 需求状态表
CREATE TABLE requirement_states (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'init',
    requirements_doc_path TEXT,
    gsd_triggered INTEGER DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (project_id) REFERENCES projects(id)
);

-- 需求评审记录
CREATE TABLE requirement_reviews (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    round INTEGER NOT NULL,
    agent_role TEXT NOT NULL,
    content TEXT NOT NULL,
    created_at TEXT NOT NULL
);
```

---

*Last updated: 2026-03-15*
