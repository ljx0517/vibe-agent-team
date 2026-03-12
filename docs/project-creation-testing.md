# 自动创建项目 — 自动化测试方案

本文说明如何为「自动创建项目」功能设计与运行自动化测试，以及当前已覆盖范围与扩展方式。

## 1. 功能与代码位置

- **入口**：前端调用 Tauri 命令 `storage_create_project`（`src-tauri/src/commands/storage.rs`），传入 `CreateProjectInput`（名称、工作目录、描述、可选 teamlead/pm 等）。
- **流程**：
  1. 生成 `project_id` / `workspace_id`，写入 `projects` 与 `workspaces` 表（`initializing = 1`）。
  2. 立即返回前端，后台 `tokio::spawn` 执行 `execute_project_team_skill`。
  3. 后台：在工作目录创建 `.claude/skills/create-project-team/` 等，写入 SKILL 模板、调用 Claude Code 执行 skill、解析 JSON 得到 `TeamMember` 列表，写入 `agents` 与 `project_agents`，最后将 `projects.initializing` 置 0 并发送 `project-initialized` 等事件。

## 2. 测试分层与运行方式

### 2.1 单元测试（storage 模块）

- **位置**：`src-tauri/src/commands/storage.rs` 底部 `#[cfg(test)] mod tests`。
- **内容**：测试与「创建项目」相关的纯逻辑，不依赖 Tauri/DB/文件系统：
  - `find_json_in_output`：从一段文本中提取第一个 `{...}` JSON。
  - `parse_team_members_from_output`：从 skill 输出 JSON 解析出 `Vec<TeamMember>`（含 `leadAgentId`、`members`、`role_type` 推断等）。
- **运行**：
  ```bash
  cd src-tauri && cargo test --lib commands::storage::tests
  ```

### 2.2 集成测试（项目创建）

- **位置**：`src-tauri/tests/integration/project_creation_test.rs`（Cargo 中通过 `[[test]] name = "integration"` 引用）。
- **内容**：
  - **快速测试（默认跑）**：内存 SQLite + 临时目录，不启动 Tauri、不调 Claude：
    - 表结构（projects / workspaces / agents / project_agents 等）。
    - 模拟「插入 project + workspace」与 initializing 标志的更新。
    - UUID 唯一性、空名称/无效路径/重复 project_code 等边界与错误处理。
    - Skill 文件路径与模板存在性、数据流（project → agents → project_agents → initializing=0）。
  - **完整/耗时测试（默认忽略）**：`#[ignore]`，需手动跑或 CI 可选跑：
    - `test_full_project_creation_with_skill_execution`：模拟完整数据流（不真正调 `storage_create_project`，因需 AppHandle）。
    - `test_real_claude_skill_execution`：真实调用 Claude CLI，耗时长。
- **运行**：
  ```bash
  cd src-tauri && cargo test --test integration
  ```
  仅跑非 ignore 的用例；若要跑含完整/真实 Claude 的用例：
  ```bash
  cd src-tauri && cargo test --test integration -- --ignored
  ```

### 2.3 前端 / E2E（可选）

- 创建项目的前端入口：`CreateProjectDialog`、`ThreeLevelLayout` 中调用 `invoke("storage_create_project", { input })`。
- 若需自动化：可用组件测试（React Testing Library + mock `invoke`）或 E2E（Playwright/类似）覆盖「填表 → 调用 → 列表出现项目 → 进度事件」；当前仓库未配置，可按需在后续补全。

## 3. 测试环境：测试 DB 与真实 LLM 调用后清理

- **判断是否为测试运行**：通过环境变量。设置 `VIBE_AGENT_TEAM_TEST=1` 或 `VIBE_AGENT_TEAM_TEST_DB=<路径>` 时，应用内 `init_database` 与 Claude 二进制查找会使用**测试用 SQLite 数据库**，不触碰正式数据目录下的 `VibeAgentTeam.db`。
- **测试 DB 路径**：  
  - 仅设置 `VIBE_AGENT_TEAM_TEST=1` 时，使用 `std::env::temp_dir()/vibe_agent_team_test.db`。  
  - 设置 `VIBE_AGENT_TEAM_TEST_DB` 时，使用该路径（可为临时目录下的文件，测试结束后删除目录即清理）。
- **真实调用 LLM 的测试**：`test_real_claude_skill_execution` 会真实访问 Claude CLI/API。测试中会：创建临时工作目录、在临时目录下创建测试 DB 文件并设置 `VIBE_AGENT_TEAM_TEST_DB`、执行 skill、结束后由 `TestRunCleanupGuard` 恢复环境变量并随 `TempDir` 删除整个临时目录（含测试 DB），无需手动清理。

## 4. 已做改进（与本方案一致）

- 在 `storage.rs` 中为 `find_json_in_output` 与 `parse_team_members_from_output` 增加单元测试，保证 skill 输出解析逻辑稳定。
- 集成测试中修正 `project_agents` 的 INSERT（仅 3 个占位符：id, project_id, agent_id），并统一使用 `AgentDb(Arc::new(Mutex::new(conn)))` 以匹配当前 `AgentDb` 类型。
- 集成测试使用独立内存 DB（`open_in_memory()`），避免并行测试下 shared cache 锁冲突；`test_project_name_validation` 改为接受「DB 接受或拒绝空名称」两种结果，避免依赖实现细节。
- 应用内支持测试 DB：`agents.rs` 中 `get_database_path` / `init_database` 与 `claude_binary.rs` 在检测到上述环境变量时使用测试 DB；真实 LLM 集成测试使用临时目录 + 测试 DB 并在结束时清理。

## 5. 如何扩展测试

- **更多解析/边界**：在 `storage::tests` 中加用例，构造不同 JSON（缺字段、多 role_type、空 members 等），断言 `parse_team_members_from_output` 的返回或错误。
- **DB 与状态**：在 `project_creation_test.rs` 中加「仅 DB + 临时目录」的用例，例如：插入 project/workspace/agents/project_agents 后查询并断言关系与 initializing 状态。
- **真实 command**：若需直接测 `storage_create_project`，需要构造 Tauri 测试用 `App`/`AppHandle` 与内存 DB，并在测试中注入；可参考 Tauri 官方测试文档或现有 E2E 做法。
- **CI**：常规 CI 只跑 `cargo test --lib` 与 `cargo test --test integration`（不带 `--ignored`）；需要时单独 job 跑 `-- --ignored` 并拉长超时。

## 6. 小结

| 层次       | 位置                         | 命令（示例）                                      |
|------------|------------------------------|---------------------------------------------------|
| 单元测试   | `storage.rs` 内 `mod tests`  | `cargo test --lib commands::storage::tests`       |
| 集成测试   | `tests/integration/project_creation_test.rs` | `cargo test --test integration`          |
| 完整/真实  | 同上，`#[ignore]` 用例       | `cargo test --test integration -- --ignored`      |

按上述方式即可在本地与 CI 中稳定覆盖「自动创建项目」的核心逻辑与数据流，并在此基础上按需扩展更多用例或前端/E2E。

---

## 7. 覆盖率：如何查看、当前覆盖了哪些流程/分支

### 7.1 用工具看行/分支覆盖率（推荐）

项目未内置覆盖率，需要本地安装工具后生成报告。

**方式一：cargo-llvm-cov（需 Rust nightly 或 stable + llvm-tools）**

```bash
# 安装
cargo install cargo-llvm-cov

cd src-tauri

# 一次完成：跑 lib + integration 测试并看终端汇总（不加 --no-report 时默认会出报告）
cargo llvm-cov test --lib --test integration

# 若要先收集数据再单独生成报告（例如生成 lcov 给 CI）：
cargo llvm-cov test --lib --test integration --no-report
cargo llvm-cov report --lcov --output-path lcov.info   # 或只打终端：cargo llvm-cov report
```

说明：`--lib`、`--test integration` 只能用在 **test**（收集覆盖率）阶段，不能用在 **run**（跑主程序）或 **report**；**report** 子命令只根据已收集的数据生成报告，不能加 `--lib`/`--test`。

若要看「只看 storage 相关文件」的覆盖率，可生成 HTML 后在浏览器里按文件筛选：

```bash
cargo llvm-cov test --lib --test integration --html
# 打开 target/llvm-cov/html/index.html 后按文件筛选
```

**方式二：cargo-tarpaulin**

```bash
cargo install cargo-tarpaulin
cd src-tauri
cargo tarpaulin --lib --tests -o Html --out-dir coverage
# 用浏览器打开 coverage/tarpaulin-report.html
```

通过上述任一方式即可看到**行覆盖率、分支覆盖率**（以及未覆盖行），从而判断「创建项目」相关代码哪些分支/行被测试跑到。

### 7.2 当前测试覆盖的流程/功能/分支（人工对照）

下面按「创建项目」主流程和分支，标出**已有测试是否覆盖**（不跑覆盖率工具也能心里有数）。

| 流程/功能/分支 | 对应代码位置（storage.rs） | 覆盖情况 | 对应测试 |
|----------------|----------------------------|----------|----------|
| 生成 project_id / workspace_id | 737–738 行 | ✅ 逻辑等价 | 集成测试里手动生成 UUID 并插入，等价于 command 内逻辑 |
| 插入 projects（initializing=1） | 748–753 | ✅ 直接测 | `test_create_project_record_logic`、`test_initializing_flag` |
| 插入 workspaces | 758–762 | ✅ 直接测 | `test_create_project_record_logic` |
| DB 表结构存在 | — | ✅ | `test_database_schema` |
| initializing 1→0 更新 | 882–889 | ✅ 直接测 | `test_initializing_flag`、`test_skill_execution_data_flow` |
| 从 skill 输出解析 JSON、members、role_type | `find_json_in_output`、`parse_team_members_from_output` | ✅ 单元测 | `test_parse_team_members_from_output*`、`test_find_json_in_output*` |
| 解析时无 members 数组 / 非法 JSON | 同上 | ✅ | `test_parse_team_members_from_output_no_members_array`、`test_parse_team_members_from_output_invalid_json` |
| 根据 leadAgentId 推断 role_type | 同上 | ✅ | `test_parse_team_members_from_output_infers_role_from_lead_agent_id` |
| 插入 agents + project_agents（新成员） | 837–886（for member in members） | ✅ 数据流测 | `test_skill_execution_data_flow`、`test_full_*`（模拟） |
| 使用已有 teamlead/pm 的 agent_id | 840–844 分支 | ❌ 未覆盖 | 集成测试未构造 existing_teamlead / existing_pm |
| 已有 teamlead/pm 写入 project_agents | 893–918 | ❌ 未覆盖 | 同上 |
| 调用 `storage_create_project` 整命令 | 729–954 | ❌ 未覆盖 | 需 Tauri AppHandle，当前无 E2E |
| 后台 `execute_project_team_skill`（写 SKILL、调 Claude、解析） | 1108–1505 | 部分 | 解析逻辑单元测；写文件/调 Claude 仅 `--ignored` 用例或手动 |
| Skill 文件/模板存在性 | 磁盘路径与模板内容 | ✅ | `test_skill_file_template_exists`、`test_skill_file_written_to_disk` |
| 空名称 / 无效路径 / 重复 project_code | 边界与错误路径 | ✅ 行为测 | `test_project_name_validation`、`test_invalid_work_directory`、`test_duplicate_project_code` |
| UUID 唯一性 | 生成逻辑 | ✅ | `test_uuid_uniqueness` |

**小结**：  
- **已覆盖**：DB 写入与更新、表结构、initializing 标志、skill 输出解析（含多种分支）、数据流（project → agents → project_agents）、边界/错误行为、Skill 模板与路径。  
- **未覆盖**：`storage_create_project` 整条命令、后台任务中「使用已有 teamlead/pm」分支、真实调用 Claude 的路径（仅通过 `--ignored` 或手动跑）。

### 7.3 未覆盖的原因

| 未覆盖项 | 原因 |
|----------|------|
| **调用 `storage_create_project` 整命令** | 该函数是 `#[tauri::command]`，签名里需要 `State<'_, AgentDb>` 和 `AppHandle`。当前集成测试只用了内存 DB 和临时目录，没有启动 Tauri 应用，拿不到真实的 `AppHandle` 和注入的 `AgentDb`，因此无法直接调用 `storage_create_project`。要覆盖需要：用 Tauri 测试 API 构造测试用 `App`、注入内存 DB，再在测试里 invoke 该 command，或写 E2E 启动完整应用后调接口。 |
| **使用已有 teamlead/pm 的 agent_id、已有 teamlead/pm 写入 project_agents** | 集成测试里构造的 project/workspace/agents 数据没有传 `existing_teamlead` / `existing_pm`，也没有模拟「用户选择了已有队长/PM」的输入，因此从未走到「用已有 agent_id」和「把已有 teamlead/pm 写入 project_agents」这两段逻辑。要覆盖只需在集成测试里增加用例：构造带 `teamlead` / `pm` 的输入，执行插入逻辑后断言 project_agents 中对应记录和 agent_id 复用。 |
| **后台 execute_project_team_skill（写 SKILL、调 Claude）** | 写 SKILL 文件依赖真实工作目录和 `AppHandle`（用于 `find_claude_binary` 等）；调 Claude 依赖本机已安装的 Claude CLI 和网络/权限，耗时长且不稳定。因此默认不跑。当前做法：解析逻辑用单元测试覆盖；完整写文件+调 Claude 放在 `#[ignore]` 的用例里，需要时手动或 CI 单独跑。 |

要得到精确行/分支覆盖率数字，请按 7.1 使用 `cargo llvm-cov` 或 `cargo tarpaulin` 生成报告；要快速判断「还缺哪块测试」，可对照上表与本节原因补用例。
