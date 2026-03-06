//! OpenAI Codex CLI 后端（骨架，待实现）
//!
//! # 实现说明
//!
//! 对应 OpenAI 的 `codex` CLI 工具（`npm install -g @openai/codex`），
//! 其接口和数据结构与 Claude Code 存在根本性差异。
//!
//! ## 待确认的差异点
//!
//! - [ ] CLI 参数格式（是否支持非交互式 `-q`/`--quiet` 等）
//! - [ ] 输出格式（OpenAI 的流式格式与 Anthropic 的 stream-json 不同）
//! - [ ] 会话 / 上下文管理方式
//! - [ ] 工具调用（function calling）的 JSON 结构差异
//! - [ ] Skill 注入方式（AGENTS.md？系统提示？）

use super::{AgentBackend, AgentEvent, SpawnOptions};
use std::path::PathBuf;
use tokio::process::Command;

/// OpenAI Codex CLI 后端
///
/// **当前状态**：骨架实现，所有方法均返回 `Err("not yet implemented")`。
/// 不影响默认 Claude 工具的正常运行。
pub struct CodexBackend;

impl CodexBackend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for CodexBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentBackend for CodexBackend {
    fn tool_name(&self) -> &str {
        "codex"
    }

    fn find_binary(&self) -> Result<String, String> {
        // TODO: 实现 Codex CLI 二进制查找
        // npm global 安装路径：~/.npm-global/bin/codex 或 /usr/local/bin/codex
        Err("CodexBackend: find_binary not yet implemented".to_string())
    }

    fn build_command(&self, _binary_path: &str, _opts: &SpawnOptions) -> Result<Command, String> {
        // TODO: 实现 Codex CLI 命令构建
        // Codex 的非交互模式参数与 Claude 不同，需参考官方文档实现
        Err("CodexBackend: build_command not yet implemented".to_string())
    }

    fn parse_output_line(&self, _line: &str) -> Option<AgentEvent> {
        // TODO: 实现 Codex 输出解析
        // Codex 使用 OpenAI 的 SSE/stream 格式，与 Claude 的 stream-json 结构不同
        None
    }

    fn sessions_dir(&self) -> Option<PathBuf> {
        // TODO: 确认 Codex 是否持久化会话历史
        None
    }

    fn skills_dir(&self, project_path: &str) -> PathBuf {
        // TODO: Codex 使用 AGENTS.md 注入指令，
        //       待确认最终 skill 注入机制后调整路径
        PathBuf::from(project_path).join(".codex")
    }
}
