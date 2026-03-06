//! Cursor CLI 后端（骨架，待实现）
//!
//! # 实现说明
//!
//! Cursor 的 CLI 接口、输出格式和会话管理与 Claude 存在差异，
//! 在官方 CLI 文档确认后，将逐步填充以下各方法的具体逻辑。
//!
//! ## 待确认的差异点
//!
//! - [ ] CLI 二进制名称及安装位置
//! - [ ] 非交互式调用参数（对应 claude 的 `-p`/`--print`）
//! - [ ] 输出格式（JSON stream？纯文本？）
//! - [ ] 会话持久化机制（是否有类似 `~/.cursor/projects/` 的目录）
//! - [ ] Skill / 规则注入方式（cursor rules？）

use super::{AgentBackend, AgentEvent, SpawnOptions};
use std::path::PathBuf;
use tokio::process::Command;

/// Cursor CLI 后端
///
/// **当前状态**：骨架实现，所有方法均返回 `Err("not yet implemented")`。
/// 不影响默认 Claude 工具的正常运行。
pub struct CursorBackend;

impl CursorBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CursorBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentBackend for CursorBackend {
    fn tool_name(&self) -> &str {
        "cursor"
    }

    fn find_binary(&self) -> Result<String, String> {
        // TODO: 实现 Cursor CLI 二进制查找
        // 可能路径：~/.cursor/bin/cursor、/usr/local/bin/cursor 等
        Err("CursorBackend: find_binary not yet implemented".to_string())
    }

    fn build_command(&self, _binary_path: &str, _opts: &SpawnOptions) -> Result<Command, String> {
        // TODO: 确认 Cursor CLI 的非交互式调用参数后实现
        // 参考文档：https://docs.cursor.com/cli（假设路径，需核实）
        Err("CursorBackend: build_command not yet implemented".to_string())
    }

    fn parse_output_line(&self, _line: &str) -> Option<AgentEvent> {
        // TODO: 实现 Cursor 输出格式解析，转换为 AgentEvent
        None
    }

    fn sessions_dir(&self) -> Option<PathBuf> {
        // TODO: 确认 Cursor 是否有本地会话持久化机制
        None
    }

    fn skills_dir(&self, project_path: &str) -> PathBuf {
        // TODO: Cursor 使用 .cursor/rules/ 作为规则目录，
        //       待确认最终安装路径后调整
        PathBuf::from(project_path).join(".cursor").join("rules")
    }
}
