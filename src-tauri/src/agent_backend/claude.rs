//! Claude Code CLI 后端实现
//!
//! 实现了 [`AgentBackend`] trait，封装所有 Claude Code 特有的行为：
//! - 二进制查找（支持 NVM、Homebrew、系统 PATH 等）
//! - stream-json 输出格式解析
//! - `~/.claude/projects/` 会话目录管理
//! - `.claude/skills/` skill 安装路径

use super::{AgentBackend, AgentEvent, SpawnOptions};
use log::{debug, info};
use std::path::PathBuf;
use tokio::process::Command;

/// Claude Code CLI 后端
pub struct ClaudeBackend {
    /// 覆盖默认二进制名称（用于 Custom 工具回退到 Claude 协议时）
    custom_binary: Option<String>,
}

impl ClaudeBackend {
    pub fn new() -> Self {
        Self {
            custom_binary: None,
        }
    }

    /// 使用自定义二进制名称，其余行为与 Claude 相同
    pub fn with_custom_binary(binary_name: String) -> Self {
        Self {
            custom_binary: Some(binary_name),
        }
    }
}

impl Default for ClaudeBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentBackend for ClaudeBackend {
    fn tool_name(&self) -> &str {
        self.custom_binary.as_deref().unwrap_or("claude")
    }

    fn find_binary(&self) -> Result<String, String> {
        // 如果指定了自定义二进制，直接用 which 查找
        if let Some(ref name) = self.custom_binary {
            return which::which(name)
                .map(|p| p.to_string_lossy().to_string())
                .map_err(|_| format!("Cannot find '{}' in PATH", name));
        }

        // 委托给现有的 claude_binary 模块（支持 NVM、Homebrew 等复杂场景）
        // 注意：此处无 AppHandle，使用不依赖数据库的发现逻辑
        let installations = crate::claude_binary::discover_claude_installations();
        installations
            .into_iter()
            .next()
            .map(|i| i.path)
            .ok_or_else(|| {
                "Claude Code not found. Please install it via: npm install -g @anthropic-ai/claude-code".to_string()
            })
    }

    fn build_command(&self, binary_path: &str, opts: &SpawnOptions) -> Result<Command, String> {
        // claude_binary::create_command_with_env 返回 std::process::Command，
        // 但 trait 要求 tokio::process::Command，直接重建并复用相同的 env 逻辑。
        let mut cmd = Command::new(binary_path);

        for (key, value) in std::env::vars() {
            if matches!(
                key.as_str(),
                "PATH" | "HOME" | "USER" | "SHELL" | "LANG" | "LC_ALL"
                | "NODE_PATH" | "NVM_DIR" | "NVM_BIN"
                | "HOMEBREW_PREFIX" | "HOMEBREW_CELLAR"
                | "HTTP_PROXY" | "HTTPS_PROXY" | "NO_PROXY" | "ALL_PROXY"
            ) || key.starts_with("LC_")
            {
                cmd.env(&key, &value);
            }
        }

        // 核心参数：非交互式打印模式
        cmd.arg("-p").arg(&opts.task);

        // 系统提示词（可选）
        if let Some(ref sp) = opts.system_prompt {
            cmd.arg("--system-prompt").arg(sp);
        }

        // 模型选择
        cmd.arg("--model").arg(&opts.model);

        // 输出格式：stream-json 便于逐行解析事件
        cmd.arg("--output-format").arg("stream-json");
        cmd.arg("--verbose");

        // 跳过交互式权限确认
        if opts.skip_permissions {
            cmd.arg("--dangerously-skip-permissions");
        }

        // Resume 模式：继续上一个会话
        if let Some(ref session_id) = opts.session_id {
            cmd.arg("--resume").arg(session_id);
        }

        cmd.current_dir(&opts.project_path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());

        info!(
            "[ClaudeBackend] Command built: {} -p <task> --model {} (cwd: {})",
            binary_path, opts.model, opts.project_path
        );

        Ok(cmd)
    }

    fn parse_output_line(&self, line: &str) -> Option<AgentEvent> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }

        // Claude 以 stream-json 格式输出，每行一个 JSON 对象
        let json: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => {
                // 非 JSON 行直接透传（如启动信息、调试日志）
                debug!("[ClaudeBackend] Non-JSON line: {}", line);
                return Some(AgentEvent::Raw {
                    line: line.to_string(),
                });
            }
        };

        let event_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("");

        match event_type {
            // 文本内容块
            "content_block_delta" => {
                let text = json
                    .pointer("/delta/text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if text.is_empty() {
                    None
                } else {
                    Some(AgentEvent::Text { content: text })
                }
            }

            // 工具调用开始
            "content_block_start" => {
                let block_type = json
                    .pointer("/content_block/type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if block_type == "tool_use" {
                    let name = json
                        .pointer("/content_block/name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string();
                    Some(AgentEvent::ToolUse {
                        name,
                        input: serde_json::Value::Null,
                    })
                } else {
                    None
                }
            }

            // 会话元数据（包含 session_id）
            "system" => {
                if let Some(session_id) = json.get("session_id").and_then(|v| v.as_str()) {
                    Some(AgentEvent::SessionId {
                        id: session_id.to_string(),
                    })
                } else {
                    None
                }
            }

            // 消息结束（包含 stop_reason）
            "message_stop" => Some(AgentEvent::Done { exit_code: 0 }),

            // 错误事件
            "error" => {
                let message = json
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown error")
                    .to_string();
                Some(AgentEvent::Error { message })
            }

            // 其他已知但不需要处理的事件类型（心跳、ping 等）
            "ping" | "message_start" | "content_block_stop" | "message_delta" => None,

            // 未知类型透传
            _ => {
                debug!("[ClaudeBackend] Unknown event type '{}': {}", event_type, line);
                Some(AgentEvent::Raw {
                    line: line.to_string(),
                })
            }
        }
    }

    fn sessions_dir(&self) -> Option<PathBuf> {
        // Claude 会话存储在 ~/.claude/projects/
        dirs::home_dir().map(|home| home.join(".claude").join("projects"))
    }

    fn skills_dir(&self, project_path: &str) -> PathBuf {
        // Claude skill 安装在项目根目录的 .claude/skills/
        PathBuf::from(project_path).join(".claude").join("skills")
    }
}
