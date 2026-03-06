//! Agent 工具后端抽象层
//!
//! 该模块定义了统一的 [`AgentBackend`] trait，屏蔽不同 CLI 工具
//! （claude、cursor、codex 等）在命令格式、输出结构、会话管理上的差异。
//!
//! # 架构说明
//!
//! ```text
//! agents.rs / storage.rs  (上层业务逻辑)
//!          │
//!          │ create_backend(AgentTool)
//!          ▼
//!   AgentBackend (trait)
//!    ├── ClaudeBackend  ← 完整实现，当前默认
//!    ├── CursorBackend  ← 骨架，待实现
//!    └── CodexBackend   ← 骨架，待实现
//! ```
//!
//! 上层代码只与 `AgentBackend` trait 交互，切换工具时无需修改业务逻辑。

pub mod claude;
pub mod codex;
pub mod cursor;

use crate::claude_binary::AgentTool;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// 统一输入：进程启动选项
// ---------------------------------------------------------------------------

/// 启动 Agent 进程所需的统一参数
///
/// 各 backend 根据自身工具的 CLI 约定，将这些参数转换为对应的命令行参数。
#[derive(Debug, Clone)]
pub struct SpawnOptions {
    /// 项目工作目录（进程的 cwd）
    pub project_path: String,
    /// 用户任务 / 提示词
    pub task: String,
    /// Agent 系统提示词（部分工具可能不支持）
    pub system_prompt: Option<String>,
    /// 模型名称（如 "claude-opus-4-5"）
    pub model: String,
    /// 会话 ID，用于 resume 或 continue 模式
    pub session_id: Option<String>,
    /// 是否跳过交互式权限确认
    pub skip_permissions: bool,
}

// ---------------------------------------------------------------------------
// 统一输出：Agent 事件
// ---------------------------------------------------------------------------

/// Agent 进程输出的统一事件类型
///
/// 各 backend 负责将工具的原始输出行解析为该枚举，
/// 上层代码只需处理这一套统一结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// 流式文本片段
    Text { content: String },
    /// 工具调用（如文件读写、命令执行）
    ToolUse {
        name: String,
        input: serde_json::Value,
    },
    /// 工具执行结果
    ToolResult {
        tool_use_id: String,
        content: String,
    },
    /// 后台工具返回的会话 ID（用于 resume）
    SessionId { id: String },
    /// 进程正常结束
    Done { exit_code: i32 },
    /// 可预期的错误（如权限拒绝、超时）
    Error { message: String },
    /// 无法解析的原始行（透传，方便调试）
    Raw { line: String },
}

// ---------------------------------------------------------------------------
// 核心 Trait
// ---------------------------------------------------------------------------

/// Agent 工具后端接口
///
/// 每种支持的 CLI 工具都需要实现该 trait，将工具特有的行为
/// 适配为框架统一的接口。
pub trait AgentBackend: Send + Sync {
    /// 工具标识名（与 `AgentTool::binary_name()` 对应）
    fn tool_name(&self) -> &str;

    /// 定位可执行文件的完整路径
    ///
    /// 实现应处理：PATH 查找、版本选择、数据库中存储的自定义路径等。
    fn find_binary(&self) -> Result<String, String>;

    /// 根据 [`SpawnOptions`] 构建进程启动命令
    ///
    /// 返回的 `tokio::process::Command` 已设置好所有参数、环境变量和 cwd，
    /// 调用方直接 `.spawn()` 即可。
    fn build_command(
        &self,
        binary_path: &str,
        opts: &SpawnOptions,
    ) -> Result<tokio::process::Command, String>;

    /// 解析进程 stdout 的一行输出，转换为 [`AgentEvent`]
    ///
    /// - 返回 `Some(event)` 表示成功解析出有意义的事件
    /// - 返回 `None` 表示该行可忽略（如空行、心跳等）
    fn parse_output_line(&self, line: &str) -> Option<AgentEvent>;

    /// 会话历史记录的存储目录（`None` 表示该工具不持久化会话）
    fn sessions_dir(&self) -> Option<PathBuf>;

    /// Skill 文件的安装目录（相对项目根目录）
    ///
    /// 用于 `create_project_team_skill` 等功能确定写入位置。
    fn skills_dir(&self, project_path: &str) -> PathBuf;
}

// ---------------------------------------------------------------------------
// 工厂函数
// ---------------------------------------------------------------------------

/// 根据 [`AgentTool`] 创建对应的后端实例
///
/// # 示例
/// ```rust
/// let backend = create_backend(&AgentTool::Claude);
/// let binary = backend.find_binary()?;
/// ```
pub fn create_backend(tool: &AgentTool) -> Box<dyn AgentBackend> {
    match tool {
        AgentTool::Claude => Box::new(claude::ClaudeBackend::new()),
        AgentTool::Cursor => Box::new(cursor::CursorBackend::new()),
        AgentTool::Codex => Box::new(codex::CodexBackend::new()),
        AgentTool::Custom(name) => {
            // 自定义工具回退到 Claude 协议作为起点，binary name 替换
            Box::new(claude::ClaudeBackend::with_custom_binary(name.clone()))
        }
    }
}

/// 使用默认工具（Claude）创建后端
pub fn create_default_backend() -> Box<dyn AgentBackend> {
    create_backend(&AgentTool::Claude)
}
