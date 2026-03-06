# Git 协作工作流

多成员（含多 Agent）在同一 Git 仓库协作时的标准流程与规范。

---

## 核心原则

**永远不在 `main` 上直接工作。** 每个成员/Agent 在独立功能分支上开发，通过 PR 合并进 `main`。

---

## 分支结构

```
main（受保护，只接受 PR 合并）
  ├── feature/uiux/login-page-design      ← UIUXAgent
  ├── feature/frontend/login-component    ← FrontendDev
  ├── feature/backend/auth-api            ← BackendDev
  └── fix/backend/email-case-insensitive  ← Bug 修复分支
```

---

## 分支命名规范

格式：`类型/角色/任务描述`

```bash
feature/frontend/user-profile-ui
feature/backend/jwt-auth-api
fix/backend/email-case-bug
docs/uiux/design-system-v2
refactor/frontend/state-management
chore/deps/upgrade-react-19
```

| 前缀 | 用途 |
|---|---|
| `feature/` | 新功能开发 |
| `fix/` | Bug 修复 |
| `docs/` | 文档更新 |
| `refactor/` | 代码重构 |
| `chore/` | 依赖/配置变更 |

---

## 日常工作流（每个成员/Agent）

```bash
# 1. 从最新 main 创建分支
git checkout main && git pull
git checkout -b feature/frontend/login-component

# 2. 小步原子提交（每个提交只做一件事）
git add .
git commit -m "feat: add login form layout"
git commit -m "feat: integrate with auth API"
git commit -m "fix: handle empty password validation"

# 3. 推送到远程
git push -u origin feature/frontend/login-component
```

---

## 合并流程（PR 驱动）

```
成员完成开发
     ↓
开 Pull Request（目标分支：main）
     ↓
@mention 相关成员 Review（见下方通知模板）
     ↓
Review 通过 → Squash Merge 到 main
     ↓
删除功能分支
     ↓
通知相关 Agent rebase 更新自己的分支
```

**为什么用 Squash Merge？**

```
# 不用 squash（历史分散，难以追溯）：
main: A - B - C - D - E - F - G

# 用 squash（每个功能一条清晰记录）：
main: A ─ [feat: login component] ─ [feat: auth api] ─ [fix: email bug]
```

---

## 冲突处理

当多个成员改了同一个文件时，在自己的分支上 rebase main：

```bash
git checkout feature/frontend/login-component
git fetch origin
git rebase origin/main   # 用 rebase，保持线性历史（不要 merge main 进来）

# 处理冲突后
git add <resolved-files>
git rebase --continue

# force push 自己的功能分支（安全）
git push --force-with-lease
```

> `rebase` 用于整理自己的分支；`merge` 只用于 PR 合并进 main。

---

## Agent 间 Git 协作通信模板

### 开始工作时：提前声明改动范围，避免冲突

```
@FrontendDev

**开工通知**
- 我（UIUXAgent）已创建分支：feature/uiux/login-design
- 预计改动：design-system.md、Button 组件规范
- 若你的分支也涉及 Button 组件，请提前告知，我们提前对齐
```

### 完成后：通知 Reviewer 开 PR

```
@TeamLead

**PR 待 Review**
- 分支：feature/backend/auth-api → main
- PR 链接：#42
- 改动摘要：新增 JWT 登录接口，含单元测试
- 依赖：无阻塞依赖，可独立合并
```

### 合并后：通知下游成员更新分支

```
@FrontendDev

**main 已更新**
- feature/backend/auth-api 已合并，PR #42
- 涉及接口：POST /api/auth/login（返回 JWT token）
- 请 rebase 你的分支以获取最新接口，API 文档已同步更新
```

---

## main 分支保护规则（GitHub/GitLab 设置）

```
✅ Require pull request reviews（至少 1 人审核）
✅ Require status checks to pass（CI 必须通过）
✅ Restrict direct push（只有 TeamLead 可紧急直推）
✅ Do not allow force pushes to main
```

---

## 完整流程总览

```
PM 分配任务
    ↓
各 Agent 从 main 创建功能分支，@mention 声明改动范围
    ↓
小步原子提交 + push
    ↓
开 PR → @mention TeamLead Review
    ↓
Review 通过 → Squash Merge 到 main
    ↓
@mention 下游 Agent 通知 main 已更新
    ↓
其他 Agent rebase main，更新自己的分支
```
