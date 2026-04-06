use log::{debug, error, info, warn};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};
use tokio::io::AsyncBufReadExt;
use tokio::process::Command;

use crate::claude_binary::find_claude_binary;
use crate::commands::agents::{
    Agent, AgentDb, SPECIALIST_TEAMMATE_ROLE_TYPES, specialist_role_prompt,
};
use crate::commands::message::Message;
use crate::commands::name_generator::{
    get_all_english_names, get_random_color, random_english_name,
};
use crate::process::{ProcessRegistry, ProcessRegistryState};

/// Member status stored in memory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberStatus {
    pub project_agent_id: String,
    pub status: String, // "pending", "running", "completed", "stopped", "error"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AnsweredToolUseRecord {
    pub session_id: String,
    pub tool_use_id: String,
}

fn record_answered_tool_use(
    conn: &rusqlite::Connection,
    project_id: &str,
    session_id: &str,
    tool_use_id: &str,
    result_content: &str,
    is_error: bool,
) -> Result<(), String> {
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO answered_tool_uses (project_id, session_id, tool_use_id, result_content, is_error, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(project_id, session_id, tool_use_id)
         DO UPDATE SET result_content = excluded.result_content, is_error = excluded.is_error, created_at = excluded.created_at",
        params![
            project_id,
            session_id,
            tool_use_id,
            result_content,
            if is_error { 1 } else { 0 },
            now,
        ],
    )
    .map_err(|e| format!("Failed to persist answered tool use: {}", e))?;
    Ok(())
}

fn list_answered_tool_uses(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<Vec<AnsweredToolUseRecord>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT session_id, tool_use_id
             FROM answered_tool_uses
             WHERE project_id = ?1
             ORDER BY created_at ASC",
        )
        .map_err(|e| format!("Failed to prepare answered tool use query: {}", e))?;

    stmt.query_map(params![project_id], |row| {
        Ok(AnsweredToolUseRecord {
            session_id: row.get(0)?,
            tool_use_id: row.get(1)?,
        })
    })
    .map_err(|e| format!("Failed to query answered tool uses: {}", e))?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| format!("Failed to read answered tool uses: {}", e))
}

fn extract_project_agent_id_from_session_id(session_id: &str) -> &str {
    if let Some(rest) = session_id.strip_prefix(TASK_SUBAGENT_RUN_ID_PREFIX) {
        rest.split(':').next().unwrap_or(session_id)
    } else {
        session_id
    }
}

/// Resolve which registry run_id should receive stdin for AskUserQuestion `tool_result`.
/// Main teammate uses `run_id == project_agent_id`; task subagents use `task:{project_agent_id}:{task_id}`.
fn resolve_teammate_stdin_run_id(
    registry: &ProcessRegistry,
    session_id: &str,
) -> Result<String, String> {
    if registry.exists(session_id)? {
        return Ok(session_id.to_string());
    }
    if session_id.starts_with(TASK_SUBAGENT_RUN_ID_PREFIX) {
        return Err("Process not found".to_string());
    }
    let subs = registry.find_task_subagent_run_ids_for_project_agent(session_id)?;
    match subs.len() {
        0 => Err("Process not found".to_string()),
        1 => Ok(subs[0].clone()),
        _ => Err(
            "多个子任务进程同时运行，无法确定将答案发往哪一个；请结束多余任务后重试，或刷新后再试".to_string(),
        ),
    }
}

fn build_ask_user_question_receipt_text(result_content: &str) -> String {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(result_content) else {
        return "已提交选择".to_string();
    };
    let questions = json
        .get("questions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let answers = json
        .get("answers")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let mut lines: Vec<String> = Vec::new();
    for question in questions {
        let question_text = question
            .get("question")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if question_text.is_empty() {
            continue;
        }
        let answer_text = answers
            .get(question_text)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if answer_text.is_empty() {
            continue;
        }
        let title = question
            .get("header")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or(question_text);
        let normalized_answer = answer_text.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(format!("- {}：{}", title, normalized_answer));
    }

    if lines.is_empty() {
        "已提交选择".to_string()
    } else {
        format!("已选择：\n{}", lines.join("\n"))
    }
}

fn save_ask_user_question_receipt_message(
    conn: &rusqlite::Connection,
    project_id: &str,
    session_id: &str,
    tool_use_id: &str,
    result_content: &str,
) -> Result<Option<Message>, String> {
    let project_agent_id = extract_project_agent_id_from_session_id(session_id);
    let (target_id, target_name) = get_agent_info_by_project_agent_id(conn, project_id, project_agent_id)
        .unwrap_or_else(|_| (project_agent_id.to_string(), "Agent".to_string()));

    let message = Message {
        id: format!("ask-user-receipt:{}:{}", session_id, tool_use_id),
        project_id: project_id.to_string(),
        sender_id: "user".to_string(),
        sender_name: "You".to_string(),
        sender_avatar: None,
        sender_color: None,
        target_id,
        target_name: Some(target_name),
        content: build_ask_user_question_receipt_text(result_content),
        json_content: None,
        message_type: "user_receipt".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    conn.execute(
        "INSERT OR REPLACE INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, json_content, message_type, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            &message.id,
            &message.project_id,
            &message.sender_id,
            &message.sender_name,
            &message.target_id,
            &message.target_name,
            &message.content,
            &message.json_content,
            &message.message_type,
            &message.created_at,
        ],
    )
    .map_err(|e| format!("Failed to save ask-user receipt message: {}", e))?;

    Ok(Some(message))
}

/// Update member status in memory and emit event
fn update_member_status(app: &AppHandle, project_id: &str, project_agent_id: &str, status: &str) {
    let mut statuses = MEMBER_STATUS.lock().unwrap();
    let project_statuses = statuses
        .entry(project_id.to_string())
        .or_insert_with(HashMap::new);

    project_statuses.insert(
        project_agent_id.to_string(),
        MemberStatus {
            project_agent_id: project_agent_id.to_string(),
            status: status.to_string(),
        },
    );

    // Emit event to frontend
    let _ = app.emit(&format!("member-status-update:{}", project_id), ());
    let _ = app.emit("member-status-update", project_id);
}

// Global member status storage (lazily initialized)
lazy_static::lazy_static! {
    pub(crate) static ref MEMBER_STATUS: Arc<Mutex<HashMap<String, HashMap<String, MemberStatus>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Extract the final result from Claude's JSON output
fn extract_result_from_output(output: &str) -> Option<String> {
    // Look for the last JSON line with "result" field
    for line in output.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Try to parse as JSON and extract "result" field
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(result) = json.get("result").and_then(|v| v.as_str()) {
                if !result.is_empty() {
                    return Some(result.to_string());
                }
            }
            // Also check for "text" field in message content
            if let Some(msg) = json.get("message") {
                if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                    for item in content {
                        if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                            if !text.is_empty() {
                                return Some(text.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    // Fallback: return last non-empty line
    output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|s| s.to_string())
}

/// Extract all messages from output (thinking and response)
fn extract_all_messages(output: &str) -> Vec<(String, String)> {
    // message_type can be: "thinking", "result", "response"
    let mut messages = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
            // Check for "type" field to determine message type
            let msg_type = json
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("response");

            // Extract content based on message type
            let content = if msg_type == "thinking" {
                // For thinking, get the thinking content
                json.get("thinking")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                // For result/response, get the result or message text
                json.get("result")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| {
                        if let Some(msg) = json.get("message") {
                            if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                                for item in content {
                                    if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                                        if !text.is_empty() {
                                            return Some(text.to_string());
                                        }
                                    }
                                }
                            }
                        }
                        None
                    })
            };

            if let Some(text) = content {
                if !text.trim().is_empty() {
                    let message_type = if msg_type == "thinking" {
                        "thinking"
                    } else {
                        "response"
                    };
                    messages.push((message_type.to_string(), text));
                }
            }
        }
    }

    messages
}

/// Truncate very long stream lines for `debug!` so logs stay usable (character-based).
const TEAMMATE_LOG_RAW_MAX_CHARS: usize = 8192;

fn truncate_for_teammate_log(s: &str, max_chars: usize) -> String {
    let n = s.chars().count();
    if n <= max_chars {
        return s.to_string();
    }
    let head: String = s.chars().take(max_chars).collect();
    format!(
        "{}… [truncated to {} chars of {} total]",
        head, max_chars, n
    )
}

/// Best-effort one-line summary for Claude Code `stream-json` stdout (for `info!` without dumping megabytes).
fn summarize_claude_stream_line(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return "empty_line".to_string();
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return format!("non_json bytes={}", trimmed.len());
    };
    let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("?");
    let mut parts: Vec<String> = vec![format!("type={}", ty)];
    if let Some(s) = v.get("subtype").and_then(|x| x.as_str()) {
        parts.push(format!("sub={}", s));
    }
    if let Some(s) = v.get("session_id").and_then(|x| x.as_str()) {
        let sid = if s.len() > 20 {
            format!("{}…{}", &s[..8], &s[s.len() - 6..])
        } else {
            s.to_string()
        };
        parts.push(format!("sid={}", sid));
    }
    match ty {
        "assistant" => {
            if let Some(msg) = v.get("message") {
                if let Some(arr) = msg.get("content").and_then(|c| c.as_array()) {
                    for item in arr {
                        let it = item.get("type").and_then(|x| x.as_str()).unwrap_or("");
                        match it {
                            "thinking" => parts.push("chunk=thinking".to_string()),
                            "text" => {
                                let t = item.get("text").and_then(|x| x.as_str()).unwrap_or("");
                                let snippet: String = t
                                    .chars()
                                    .map(|c| if c == '\n' { ' ' } else { c })
                                    .take(48)
                                    .collect();
                                if !snippet.is_empty() {
                                    parts.push(format!("text~={}", snippet));
                                }
                            }
                            "tool_use" => {
                                let name = item.get("name").and_then(|x| x.as_str()).unwrap_or("?");
                                parts.push(format!("tool={}", name));
                            }
                            _ => parts.push(format!("chunk={}", it)),
                        }
                    }
                }
            }
        }
        "result" => {
            if let Some(sr) = v.get("stop_reason").and_then(|x| x.as_str()) {
                parts.push(format!("stop={}", sr));
            }
            if let Some(c) = v.get("total_cost_usd") {
                parts.push(format!("cost_usd={}", c));
            }
            if let Some(turns) = v.get("num_turns") {
                parts.push(format!("num_turns={}", turns));
            }
            if let Some(e) = v.get("is_error").and_then(|x| x.as_bool()) {
                parts.push(format!("is_error={}", e));
            }
        }
        "user" => {
            parts.push("stream_role=user".to_string());
        }
        "system" => {}
        _ => {}
    }
    parts.join(" | ")
}

/// Get agent info by project_agent_id
fn get_agent_info_by_project_agent_id(
    conn: &rusqlite::Connection,
    project_id: &str,
    project_agent_id: &str,
) -> Result<(String, String), String> {
    let mut stmt = conn
        .prepare(
            "SELECT pa.agent_id, a.name
             FROM project_agents pa
             INNER JOIN agents a ON pa.agent_id = a.id
             WHERE pa.project_id = ?1 AND pa.id = ?2",
        )
        .map_err(|e| e.to_string())?;

    stmt.query_row(params![project_id, project_agent_id], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })
    .map_err(|e| format!("Agent not found for project_agent_id: {}", e))
}

/// Agent settings parsed from JSON
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentSettings {
    /// Maximum number of agentic turns before the subagent stops
    #[serde(default)]
    pub max_turns: Option<u32>,
    /// Background mode - run as background task
    #[serde(default)]
    pub background: Option<bool>,
    /// Memory scope: "user", "project", or "local"
    #[serde(default)]
    pub memory: Option<String>,
    /// Custom skills to preload
    #[serde(default)]
    pub skills: Option<Vec<String>>,
    /// MCP servers available to this agent
    #[serde(default)]
    pub mcp_servers: Option<serde_json::Value>,
}

/// Hook configuration parsed from JSON
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentHooks {
    /// PreToolUse hooks
    #[serde(default)]
    pub pre_tool_use: Option<Vec<HookConfig>>,
    /// PostToolUse hooks
    #[serde(default)]
    pub post_tool_use: Option<Vec<HookConfig>>,
    /// Stop hook
    #[serde(default)]
    pub stop: Option<Vec<HookConfig>>,
}

/// Hook configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookConfig {
    /// Event matcher
    #[serde(default)]
    pub matcher: Option<String>,
    /// Hooks to run
    #[serde(default)]
    pub hooks: Vec<HookDefinition>,
}

/// Hook definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookDefinition {
    /// Hook type: "command"
    #[serde(default)]
    pub r#type: Option<String>,
    /// Command to run
    #[serde(default)]
    pub command: Option<String>,
}

/// Represents a running teammate agent session
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TeammateSession {
    pub session_id: String, // same as project_agent_id
    pub agent_id: String,
    pub agent_name: String,
    pub project_path: String,
    pub model: String,
    pub status: String, // 'running', 'stopped'
}

/// Determine permission mode based on agent configuration
pub(crate) fn get_permission_mode(
    enable_file_read: bool,
    enable_file_write: bool,
    enable_network: bool,
    skip_permissions: bool,
) -> String {
    if skip_permissions {
        "bypassPermissions".to_string()
    } else if enable_file_write {
        "acceptEdits".to_string()
    } else if enable_file_read && !enable_network {
        "plan".to_string()
    } else {
        "default".to_string()
    }
}

/// Build disallowed tools list based on permissions
pub(crate) fn get_disallowed_tools(
    enable_file_read: bool,
    enable_file_write: bool,
    enable_network: bool,
) -> Vec<String> {
    let mut disallowed = Vec::new();

    if !enable_file_read {
        disallowed.push("Read".to_string());
    }
    if !enable_file_write {
        disallowed.push("Write".to_string());
        disallowed.push("Edit".to_string());
        disallowed.push("Create".to_string());
        disallowed.push("Delete".to_string());
    }
    if !enable_network {
        disallowed.push("Bash".to_string());
        disallowed.push("WebFetch".to_string());
        disallowed.push("WebSearch".to_string());
    }

    disallowed
}

/// Parse agent settings from JSON string
pub(crate) fn parse_agent_settings(settings_json: &Option<String>) -> AgentSettings {
    match settings_json {
        Some(json) => serde_json::from_str(json).unwrap_or_default(),
        None => AgentSettings::default(),
    }
}

/// Parse agent hooks from JSON string
pub(crate) fn parse_agent_hooks(hooks_json: &Option<String>) -> AgentHooks {
    match hooks_json {
        Some(json) => serde_json::from_str(json).unwrap_or_default(),
        None => AgentHooks::default(),
    }
}

/// Find and return the claude binary path
pub(crate) fn find_claude_bin(app_handle: &AppHandle) -> Result<String, String> {
    find_claude_binary(app_handle)
}

/// Create a command with proper environment variables
pub(crate) fn create_command_with_env(program: &str) -> Command {
    let mut cmd = Command::new(program);

    // Copy environment variables
    for (key, value) in std::env::vars() {
        if key == "PATH"
            || key == "HOME"
            || key == "USER"
            || key == "SHELL"
            || key == "LANG"
            || key == "LC_ALL"
            || key.starts_with("LC_")
            || key == "NODE_PATH"
            || key == "NVM_DIR"
            || key == "NVM_BIN"
            || key == "HOMEBREW_PREFIX"
            || key == "HOMEBREW_CELLAR"
        {
            cmd.env(&key, &value);
        }
    }

    // Add NVM support
    if program.contains("/.nvm/versions/node/") {
        if let Some(node_bin_dir) = std::path::Path::new(program).parent() {
            let current_path = std::env::var("PATH").unwrap_or_default();
            let node_bin_str = node_bin_dir.to_string_lossy();
            if !current_path.contains(&node_bin_str.as_ref()) {
                let new_path = format!("{}:{}", node_bin_str, current_path);
                cmd.env("PATH", new_path);
            }
        }
    }

    // Ensure PATH contains common Homebrew locations
    if let Ok(existing_path) = std::env::var("PATH") {
        let mut paths: Vec<&str> = existing_path.split(':').collect();
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].iter() {
            if !paths.contains(p) {
                paths.push(p);
            }
        }
        let joined = paths.join(":");
        cmd.env("PATH", joined);
    } else {
        cmd.env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin");
    }

    cmd
}

/// Inner core of start_teammate_agent — takes raw Arc types so it can be called
/// from both the Tauri command and from message_middleware's auto-start logic.
/// This is a regular (non-async) function: all operations are synchronous or fire-and-forget
/// tokio::spawn calls, so the return value is a plain Result (Send).
pub fn start_teammate_agent_core(
    app: AppHandle,
    project_agent_id: String,
    agent_id: String,
    project_path: String,
    project_id: String,
    model: Option<String>,
    db: std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    registry: std::sync::Arc<crate::process::ProcessRegistry>,
) -> Result<String, String> {
    info!(
        "Starting teammate agent (core): {} (project_agent_id: {}) caller cwd hint: {}",
        agent_id, project_agent_id, project_path
    );

    // Canonical cwd: `COALESCE(project_agents.work_dir, projects.working_dir)` — must not trust the
    // caller's path (UI may pass a stale workspace_path). Claude's process cwd drives relative Write/Bash paths.
    let project_path_hint = project_path.clone();
    let project_path = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            &project_agent_id,
        ) {
            Ok(p) => {
                if p != project_path_hint {
                    info!(
                        "Teammate cwd: resolved from DB (overrides caller hint): db={} hint={}",
                        p, project_path_hint
                    );
                }
                p
            }
            Err(e) => {
                warn!(
                    "Teammate cwd: DB resolve failed ({}), using caller hint: {}",
                    e, project_path_hint
                );
                project_path_hint
            }
        }
    };

    // Query agent from DB (synchronous — this is a regular fn, no async concerns)
    let agent = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, \
             enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at \
             FROM agents WHERE id = ?1",
            rusqlite::params![&agent_id],
            |row| {
                Ok(crate::commands::agents::Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get::<_, String>(9).unwrap_or_else(|_| "sonnet".to_string()),
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| format!("Failed to get agent {}: {}", agent_id, e))?
    };

    let gsdt_enabled: bool = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT COALESCE(gsdt_enabled, 0) FROM projects WHERE id = ?1",
            params![&project_id],
            |row| Ok(row.get::<_, i32>(0)? != 0),
        )
        .unwrap_or(false)
    };
    let role_for_gsdt = agent.role_type.as_deref().unwrap_or("");
    let effective_system_prompt = crate::commands::agents::apply_gsdt_policy_to_stored_prompt(
        &agent.system_prompt,
        role_for_gsdt,
        gsdt_enabled,
    );

    // Query project info (name and description) for injecting into system prompt
    let (project_name, project_description) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT name, description FROM projects WHERE id = ?1",
            params![&project_id],
            |row| {
                let name: String = row.get(0)?;
                let description: Option<String> = row.get(1)?;
                Ok((name, description))
            },
        )
        .unwrap_or_else(|_| (project_path.clone(), None))
    };

    // Build enhanced system prompt with project context
    let enhanced_system_prompt = if effective_system_prompt.is_empty() {
        effective_system_prompt.clone()
    } else {
        let project_context = format!(
            "\n\n### 当前项目信息\n- **项目名称**: {}\n- **项目描述**: {}\n",
            project_name,
            project_description.as_deref().unwrap_or("(暂无描述)")
        );
        format!("{}{}", effective_system_prompt, project_context)
    };

    // Determine model to use
    let execution_model = model.unwrap_or_else(|| agent.model.clone());

    // Parse settings and hooks
    let settings = parse_agent_settings(&agent.settings);
    let hooks = parse_agent_hooks(&agent.hooks);

    // Registry key: use project_agent_id so we can route messages to this process
    let session_id = project_agent_id.clone();

    // Claude --resume expects Claude's own conversation ID, not our project_agent_id.
    // Only pass --resume when we have a stored Claude session_id from a previous run.
    let claude_session_id: Option<String> = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT session_id FROM project_agents WHERE id = ?1",
            params![&project_agent_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
    };
    let resume_id = claude_session_id.as_deref().filter(|s| !s.is_empty());

    // Check if already running
    if registry.exists(&session_id)? {
        return Err(format!(
            "Session ID {} is already in use by a running process. Please stop the existing agent first.",
            session_id
        ));
    }

    let skip_permissions = true;
    let permission_mode = get_permission_mode(
        agent.enable_file_read,
        agent.enable_file_write,
        agent.enable_network,
        skip_permissions,
    );
    let disallowed_tools = get_disallowed_tools(
        agent.enable_file_read,
        agent.enable_file_write,
        agent.enable_network,
    );

    let tools: Vec<String> = agent
        .tools
        .as_ref()
        .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
        .unwrap_or_default();

    let mut agent_config = serde_json::json!({
        "description": agent.default_task.clone().unwrap_or_else(|| format!("Teammate agent: {}", agent.name)),
        "prompt": enhanced_system_prompt.clone(),
        "tools": tools,
        "model": execution_model.clone(),
        "permissionMode": permission_mode,
    });

    if !disallowed_tools.is_empty() {
        agent_config["disallowedTools"] = serde_json::json!(disallowed_tools);
    }
    if let Some(max_turns) = settings.max_turns {
        agent_config["maxTurns"] = serde_json::json!(max_turns);
    }
    if let Some(background) = settings.background {
        agent_config["background"] = serde_json::json!(background);
    }
    if let Some(memory) = settings.memory {
        agent_config["memory"] = serde_json::json!(memory);
    }
    if let Some(skills) = settings.skills {
        agent_config["skills"] = serde_json::json!(skills);
    }
    if let Some(mcp_servers) = settings.mcp_servers {
        agent_config["mcpServers"] = mcp_servers;
    }

    let has_hooks = hooks.pre_tool_use.as_ref().map_or(false, |v| !v.is_empty())
        || hooks
            .post_tool_use
            .as_ref()
            .map_or(false, |v| !v.is_empty())
        || hooks.stop.is_some();

    if has_hooks {
        let mut hooks_config = serde_json::json!({});
        let mut has_any_hook = false;
        if let Some(pre_tool_use) = hooks.pre_tool_use {
            if !pre_tool_use.is_empty() {
                hooks_config["PreToolUse"] = serde_json::json!(pre_tool_use);
                has_any_hook = true;
            }
        }
        if let Some(post_tool_use) = hooks.post_tool_use {
            if !post_tool_use.is_empty() {
                hooks_config["PostToolUse"] = serde_json::json!(post_tool_use);
                has_any_hook = true;
            }
        }
        if let Some(stop) = hooks.stop {
            if !stop.is_empty() {
                hooks_config["Stop"] = serde_json::json!(stop);
                has_any_hook = true;
            }
        }
        if has_any_hook {
            agent_config["hooks"] = hooks_config;
        }
    }

    let mut args = vec![];
    if let Some(sid) = resume_id {
        args.push("--resume".to_string());
        args.push(sid.to_string());
    }
    args.push("--output-format".to_string());
    args.push("stream-json".to_string());
    args.push("--input-format".to_string());
    args.push("stream-json".to_string());
    args.push("--verbose".to_string());

    if !enhanced_system_prompt.is_empty() {
        args.push("--system-prompt".to_string());
        args.push(enhanced_system_prompt.clone());
    }
    if !execution_model.is_empty() {
        args.push("--model".to_string());
        args.push(execution_model.clone());
    }
    // No in-process `canUseTool` (Agent SDK user-input flow). Explicitly allow AskUserQuestion before
    // `--dangerously-skip-permissions` so headless stream-json can surface questions; answers go via stdin
    // `tool_result` using the same `{ questions, answers }` shape as SDK `updated_input`.
    args.push("--allowedTools".to_string());
    args.push("AskUserQuestion".to_string());
    if permission_mode == "bypassPermissions" {
        args.push("--dangerously-skip-permissions".to_string());
    }

    let claude_path = find_claude_bin(&app).map_err(|e| {
        error!("Failed to find claude binary: {}", e);
        e
    })?;

    info!("Claude args (core): {:?}", args);
    info!(
        "Teammate spawn context (core): project_agent_id={} project_id={} cwd={} claude_bin={} resume_claude_session={} model={} permission_mode={} tools_count={} disallowed_tools_count={}",
        project_agent_id,
        project_id,
        project_path,
        claude_path,
        resume_id.is_some(),
        execution_model,
        permission_mode,
        tools.len(),
        disallowed_tools.len()
    );

    let mut cmd = create_command_with_env(&claude_path);
    if std::env::var("API_TIMEOUT_MS").is_err() {
        cmd.env("API_TIMEOUT_MS", "600000");
    }
    if std::env::var("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").is_err() {
        cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    // Resident teammate orchestration is owned by the host app; do not expose
    // Claude's internal Agent tool inside teammate processes.
    cmd.env_remove("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS");

    cmd.args(&args)
        .current_dir(&project_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    info!("Spawning teammate agent process (core)...");
    let mut child = cmd.spawn().map_err(|e| {
        error!("Failed to spawn Claude process: {}", e);
        format!("Failed to spawn Claude: {}", e)
    })?;

    let stdout = child.stdout.take().ok_or("Failed to get stdout")?;
    let stderr = child.stderr.take().ok_or("Failed to get stderr")?;
    let stdin = child.stdin.take().ok_or("Failed to get stdin")?;
    let pid = child.id().unwrap_or(0);
    info!("Teammate agent process spawned with PID: {} (core)", pid);

    let app_handle = app.clone();
    let registry_clone = registry.clone();
    let session_id_clone = session_id.clone();
    let project_path_for_middleware = project_path.clone();
    let project_id_for_middleware = project_id.clone();
    let db_for_output = db.clone();

    let stdout_task = tokio::spawn(async move {
        let stdout_reader = tokio::io::BufReader::new(stdout);
        let mut lines = stdout_reader.lines();
        let mut line_count: u64 = 0;

        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    line_count += 1;
                    let summary = summarize_claude_stream_line(&line);
                    info!(
                        "Teammate stdout (core) project_agent_id={} line#={} bytes={} {}",
                        session_id_clone,
                        line_count,
                        line.len(),
                        summary
                    );
                    debug!(
                        "Teammate stdout (core) project_agent_id={} raw: {}",
                        session_id_clone,
                        truncate_for_teammate_log(&line, TEAMMATE_LOG_RAW_MAX_CHARS)
                    );

                    // Persist Claude's session_id when we see it so next run can use --resume
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                        if let Some(sid) = json.get("session_id").and_then(|v| v.as_str()) {
                            if !sid.is_empty() {
                                if let Ok(conn) = db_for_output.lock() {
                                    match conn.execute(
                                        "UPDATE project_agents SET session_id = ?1, updated_at = datetime('now') WHERE id = ?2",
                                        params![sid, session_id_clone.as_str()],
                                    ) {
                                        Ok(rows) => info!(
                                            "Persisted Claude session_id for project_agent {}: {} (rows_affected={})",
                                            session_id_clone,
                                            sid,
                                            rows
                                        ),
                                        Err(e) => warn!(
                                            "Failed to persist session_id for project_agent {}: {}",
                                            session_id_clone,
                                            e
                                        ),
                                    }
                                } else {
                                    warn!(
                                        "Persist session_id: DB lock failed for project_agent {}",
                                        session_id_clone
                                    );
                                }
                            }
                        }
                    }

                    let line_for_mw = line.clone();
                    let _ = registry_clone.append_live_output(session_id_clone.clone(), &line);
                    let _ =
                        app_handle.emit(&format!("teammate-output:{}", session_id_clone), &line);

                    let db_clone = db_for_output.clone();
                    let registry_mw = registry_clone.clone();
                    let session_id_mw = session_id_clone.clone();
                    let project_id_mw = project_id_for_middleware.clone();
                    let app_clone = app_handle.clone();

                    tokio::spawn(async move {
                        let middleware =
                            crate::commands::message_middleware::MessageMiddleware::new(
                                db_clone,
                                registry_mw,
                            );
                        if let Err(e) = middleware
                            .handle_outgoing(app_clone, session_id_mw, project_id_mw, line_for_mw)
                            .await
                        {
                            debug!("Message middleware error (core, non-fatal): {}", e);
                        }
                    });
                }
                Ok(None) => {
                    info!(
                        "Teammate stdout (core): EOF project_agent_id={} total_lines={}",
                        session_id_clone, line_count
                    );
                    break;
                }
                Err(e) => {
                    error!(
                        "Teammate stdout (core): read error project_agent_id={} lines_so_far={}: {}",
                        session_id_clone, line_count, e
                    );
                    break;
                }
            }
        }
        info!(
            "Teammate stdout reader finished (core) project_agent_id={} total_lines={}",
            session_id_clone, line_count
        );
    });

    let app_handle_stderr = app.clone();
    let session_id_stderr = session_id.clone();
    let stderr_task = tokio::spawn(async move {
        let stderr_reader = tokio::io::BufReader::new(stderr);
        let mut lines = stderr_reader.lines();
        let mut stderr_line_count: u64 = 0;
        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    stderr_line_count += 1;
                    error!(
                        "Teammate stderr (core) project_agent_id={} line#={} bytes={}: {}",
                        session_id_stderr,
                        stderr_line_count,
                        line.len(),
                        line
                    );
                    let _ = app_handle_stderr
                        .emit(&format!("teammate-error:{}", session_id_stderr), &line);
                    let _ = app_handle_stderr.emit("teammate-error", &line);
                }
                Ok(None) => {
                    info!(
                        "Teammate stderr (core): EOF project_agent_id={} total_lines={}",
                        session_id_stderr, stderr_line_count
                    );
                    break;
                }
                Err(e) => {
                    error!(
                        "Teammate stderr (core): read error project_agent_id={} lines_so_far={}: {}",
                        session_id_stderr, stderr_line_count, e
                    );
                    break;
                }
            }
        }
        info!(
            "Teammate stderr reader finished (core) project_agent_id={} total_lines={}",
            session_id_stderr, stderr_line_count
        );
    });

    registry
        .register_teammate_agent(
            session_id.clone(),
            agent_id.clone(),
            agent.name.clone(),
            pid,
            project_path.clone(),
            String::new(),
            execution_model.clone(),
            child,
            stdin,
        )
        .map_err(|e| format!("Failed to register teammate agent: {}", e))?;

    info!(
        "Registered teammate agent with session_id: {} (core)",
        session_id
    );

    update_member_status(&app, &project_id, &project_agent_id, "running");

    let app_handle_monitor = app.clone();
    let registry_monitor = registry.clone();
    let session_id_monitor = session_id.clone();
    let project_id_for_event = project_id.clone();
    let project_agent_id_for_monitor = project_agent_id.clone();
    let db_monitor = db.clone();
    tokio::spawn(async move {
        let out_res = stdout_task.await;
        let err_res = stderr_task.await;
        info!(
            "Teammate agent I/O tasks joined (core) project_agent_id={} stdout_task_ok={} stderr_task_ok={}",
            session_id_monitor,
            out_res.is_ok(),
            err_res.is_ok()
        );
        if let Err(ref e) = out_res {
            warn!(
                "Teammate stdout task panicked or cancelled (core) project_agent_id={}: {:?}",
                session_id_monitor, e
            );
        }
        if let Err(ref e) = err_res {
            warn!(
                "Teammate stderr task panicked or cancelled (core) project_agent_id={}: {:?}",
                session_id_monitor, e
            );
        }
        info!("Teammate agent {} finished (core)", session_id_monitor);

        // 1. 在 unregister 之前：捕获退出码 + 读取重启元数据
        let exit_code = registry_monitor.try_get_exit_code(&session_id_monitor);
        let proc_info = registry_monitor.get_process_info(&session_id_monitor);
        info!(
            "Teammate process exit snapshot (core) project_agent_id={} exit_code={:?} proc_info_present={}",
            session_id_monitor,
            exit_code,
            proc_info.is_some()
        );

        // 2a. GSD plan subagent: run_id like "task:pa:gsd:01-02" → update gsd_assignments only
        if session_id_monitor.contains(":gsd:") {
            let (gsd_project_id, gsd_plan_id) = {
                let conn = db_monitor.lock().ok();
                let r = conn.and_then(|c| {
                    c.query_row(
                        "SELECT project_id, plan_id FROM gsd_assignments WHERE session_id = ?1",
                        rusqlite::params![&session_id_monitor],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .ok()
                });
                match r {
                    Some((pid, plan_id)) => (pid, plan_id),
                    None => (String::new(), String::new()),
                }
            };
            if !gsd_project_id.is_empty() {
                let new_status = if exit_code == Some(0) {
                    "testing"
                } else {
                    "open"
                };
                {
                    let conn = db_monitor.lock().ok();
                    conn.map(|c| {
                        let _ = c.execute(
                            "UPDATE gsd_assignments SET status = ?1,
                             assignee_project_agent_id = NULL, assignee_agent_id = NULL,
                             assignee_agent_name = NULL, assignee_agent_icon = NULL, session_id = NULL,
                             updated_at = datetime('now') WHERE session_id = ?2",
                            rusqlite::params![&new_status, &session_id_monitor],
                        );
                    });
                }
                let payload = serde_json::json!({
                    "plan_id": gsd_plan_id,
                    "status": new_status,
                    "session_id": null
                });
                let _ = app_handle_monitor
                    .emit(&format!("gsdt-assignment:{}", gsd_project_id), payload);
                update_member_status(
                    &app_handle_monitor,
                    &gsd_project_id,
                    &project_agent_id_for_monitor,
                    "stopped",
                );
                let _ = registry_monitor.unregister_process(session_id_monitor.clone());
                return;
            }
        }

        // 2. 用 assignee_project_agent_id + session_id 定位当前活跃 task（仅主进程自己跑的任务；subagent 任务 session_id = run_id）
        //    session_id IS NULL OR session_id = project_agent_id 表示任务在主进程执行；subagent 时 session_id = "task:pa:task_id"
        let task_opt = {
            db_monitor.lock().ok().and_then(|c| {
                c.query_row(
                    "SELECT id, project_id, crash_count, qa_crash_count, status
                     FROM tasks
                     WHERE assignee_project_agent_id = ?1 AND status IN ('in_progress', 'testing')
                       AND (session_id IS NULL OR session_id = ?1)",
                    rusqlite::params![&project_agent_id_for_monitor, &project_agent_id_for_monitor],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i32>(2)?,
                            row.get::<_, i32>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    },
                )
                .ok()
            })
        };

        // 提前保存（避免 task_opt move 后无法访问）
        let task_project_id_for_cleanup = task_opt.as_ref().map(|(_, pid, _, _, _)| pid.clone());
        let task_status_for_cleanup = task_opt.as_ref().map(|(_, _, _, _, s)| s.clone());

        let mut did_restart = false;

        if let Some((task_id, task_project_id, crash_count, qa_crash_count, task_status)) = task_opt
        {
            info!(
                "[PIPELINE] main_process_exit: task_id={}, status={}, crash_count={}, exit_code={:?}",
                task_id, task_status, crash_count, exit_code
            );
            match exit_code {
                Some(0) => {
                    if task_status == "in_progress" {
                        // 开发正常完成 → testing，清空 assignee
                        {
                            let conn = db_monitor.lock().ok();
                            conn.map(|c| {
                                c.execute(
                                    "UPDATE tasks SET status='testing',
                                 assignee_agent_id=NULL, assignee_project_agent_id=NULL,
                                 assignee_agent_name=NULL, assignee_agent_icon=NULL
                                 WHERE id=?1",
                                    rusqlite::params![&task_id],
                                )
                                .ok()
                            });
                        }
                        let _ = app_handle_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": "in_progress"}),
                        );
                    } else {
                        // QA 正常完成 → 只清空 assignee，保持 testing，等用户点按钮
                        {
                            let conn = db_monitor.lock().ok();
                            conn.map(|c| {
                                c.execute(
                                    "UPDATE tasks SET assignee_agent_id=NULL,
                                 assignee_project_agent_id=NULL,
                                 assignee_agent_name=NULL, assignee_agent_icon=NULL
                                 WHERE id=?1",
                                    rusqlite::params![&task_id],
                                )
                                .ok()
                            });
                        }
                        let _ = app_handle_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": "testing"}),
                        );
                    }
                }
                _ => {
                    // 崩溃：按 task_status 选正确计数字段和当前计数值
                    let (count_field, current_count) = if task_status == "in_progress" {
                        ("crash_count", crash_count)
                    } else {
                        ("qa_crash_count", qa_crash_count)
                    };

                    if current_count < 3 {
                        // 先 unregister 旧进程（否则 start_teammate_agent_core 里 exists() 返回 true）
                        let _ = registry_monitor.unregister_process(session_id_monitor.clone());
                        update_member_status(
                            &app_handle_monitor,
                            &task_project_id,
                            &project_agent_id_for_monitor,
                            "stopped",
                        );

                        // 更新崩溃计数（锁在块尾释放）
                        {
                            let conn = db_monitor.lock().ok();
                            conn.map(|c| {
                                c.execute(
                                    &format!(
                                        "UPDATE tasks SET {} = {} + 1 WHERE id=?1",
                                        count_field, count_field
                                    ),
                                    rusqlite::params![&task_id],
                                )
                                .ok()
                            });
                        }

                        // 自动重启（proc_info 为 None 时跳过，走正常清理）
                        if let Some(info) = proc_info {
                            start_teammate_agent_core(
                                app_handle_monitor.clone(),
                                project_agent_id_for_monitor.clone(),
                                info.agent_id,
                                info.project_path,
                                task_project_id,
                                Some(info.model),
                                db_monitor.clone(),
                                registry_monitor.clone(),
                            )
                            .ok();
                            // send_to_process_async 是 await 点，此时 db 锁已释放
                            registry_monitor
                                .send_to_process_async(
                                    &project_agent_id_for_monitor,
                                    &crate::process::registry::build_user_message(
                                        "你的上一次执行被意外中断，请继续完成之前的任务。",
                                    ),
                                )
                                .await
                                .ok();
                            did_restart = true;
                        }
                    } else {
                        // 连续崩溃 3 次 → interrupted，人工介入
                        {
                            let conn = db_monitor.lock().ok();
                            conn.map(|c| {
                                c.execute(
                                    "UPDATE tasks SET status='interrupted',
                                 assignee_agent_id=NULL, assignee_project_agent_id=NULL
                                 WHERE id=?1",
                                    rusqlite::params![&task_id],
                                )
                                .ok()
                            });
                        }
                        let _ = app_handle_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": &task_status}),
                        );
                    }
                }
            }
        }

        // 仅在未自动重启时执行清理（did_restart=true 时进程已重新注册，不能 unregister）
        if !did_restart {
            let _ = registry_monitor.unregister_process(session_id_monitor.clone());
            // ① 先更新 MEMBER_STATUS（agent 标记为空闲）
            update_member_status(
                &app_handle_monitor,
                &project_id_for_event,
                &project_agent_id_for_monitor,
                "stopped",
            );
            let _ =
                app_handle_monitor.emit(&format!("teammate-stopped:{}", session_id_monitor), ());
            let _ = app_handle_monitor.emit("teammate-stopped", &session_id_monitor);

            // ② 再扫描 open+testing 任务（MEMBER_STATUS 已是 stopped，agent 可被识别为空闲）
            //    仅开发 agent 正常完成时触发；QA 完成等用户手动判定
            if exit_code == Some(0) && task_status_for_cleanup.as_deref() == Some("in_progress") {
                if let Some(pid) = task_project_id_for_cleanup {
                    crate::commands::task_scheduler::try_auto_assign_tasks(
                        pid,
                        db_monitor.clone(),
                        registry_monitor.clone(),
                        app_handle_monitor.clone(),
                    )
                    .await;
                }
            }
        }
    });

    Ok(session_id)
}

/// Run_id prefix for task subagent processes. run_id = "task:{project_agent_id}:{task_id}"
pub const TASK_SUBAGENT_RUN_ID_PREFIX: &str = "task:";

/// Start a subagent process to execute a single task. The main teammate process (if any) stays free to receive other input.
/// Returns the subagent run_id (format: "task:{project_agent_id}:{task_id}"). Caller must send task message and update task row (session_id = run_id).
pub fn start_task_subagent(
    app: AppHandle,
    project_agent_id: String,
    agent_id: String,
    project_path: String,
    project_id: String,
    task_id: String,
    model: Option<String>,
    db: std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    registry: std::sync::Arc<crate::process::ProcessRegistry>,
) -> Result<String, String> {
    let run_id = format!(
        "{}{}:{}",
        TASK_SUBAGENT_RUN_ID_PREFIX, project_agent_id, task_id
    );
    info!(
        "[PIPELINE] start_task_subagent: run_id={}, task_id={}, agent_id={}, project_agent_id={}, caller cwd hint={}",
        run_id, task_id, agent_id, project_agent_id, project_path
    );

    let project_path_hint = project_path.clone();
    let project_path = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            &project_agent_id,
        ) {
            Ok(p) => {
                if p != project_path_hint {
                    info!(
                        "Task subagent cwd: resolved from DB (overrides hint): db={} hint={}",
                        p, project_path_hint
                    );
                }
                p
            }
            Err(e) => {
                warn!(
                    "Task subagent cwd: DB resolve failed ({}), using hint: {}",
                    e, project_path_hint
                );
                project_path_hint
            }
        }
    };

    let agent = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, \
             enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at \
             FROM agents WHERE id = ?1",
            rusqlite::params![&agent_id],
            |row| {
                Ok(crate::commands::agents::Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get::<_, String>(9).unwrap_or_else(|_| "sonnet".to_string()),
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| format!("Failed to get agent {}: {}", agent_id, e))?
    };

    let gsdt_enabled: bool = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT COALESCE(gsdt_enabled, 0) FROM projects WHERE id = ?1",
            params![&project_id],
            |row| Ok(row.get::<_, i32>(0)? != 0),
        )
        .unwrap_or(false)
    };
    let role_for_gsdt = agent.role_type.as_deref().unwrap_or("");
    let system_prompt = crate::commands::agents::apply_gsdt_policy_to_stored_prompt(
        &agent.system_prompt,
        role_for_gsdt,
        gsdt_enabled,
    );

    let execution_model = model.unwrap_or_else(|| agent.model.clone());
    let settings = parse_agent_settings(&agent.settings);
    let hooks = parse_agent_hooks(&agent.hooks);

    if registry.exists(&run_id)? {
        return Err(format!("Subagent for task {} already running", task_id));
    }

    let skip_permissions = true;
    let permission_mode = get_permission_mode(
        agent.enable_file_read,
        agent.enable_file_write,
        agent.enable_network,
        skip_permissions,
    );
    let disallowed_tools = get_disallowed_tools(
        agent.enable_file_read,
        agent.enable_file_write,
        agent.enable_network,
    );

    let tools: Vec<String> = agent
        .tools
        .as_ref()
        .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
        .unwrap_or_default();

    let mut agent_config = serde_json::json!({
        "description": agent.default_task.clone().unwrap_or_else(|| format!("Task subagent: {}", agent.name)),
        "prompt": system_prompt.clone(),
        "tools": tools,
        "model": execution_model.clone(),
        "permissionMode": permission_mode,
    });

    if !disallowed_tools.is_empty() {
        agent_config["disallowedTools"] = serde_json::json!(disallowed_tools);
    }
    if let Some(max_turns) = settings.max_turns {
        agent_config["maxTurns"] = serde_json::json!(max_turns);
    }
    if let Some(background) = settings.background {
        agent_config["background"] = serde_json::json!(background);
    }
    if let Some(memory) = settings.memory {
        agent_config["memory"] = serde_json::json!(memory);
    }
    if let Some(skills) = settings.skills {
        agent_config["skills"] = serde_json::json!(skills);
    }
    if let Some(mcp_servers) = settings.mcp_servers {
        agent_config["mcpServers"] = mcp_servers;
    }

    let has_hooks = hooks.pre_tool_use.as_ref().map_or(false, |v| !v.is_empty())
        || hooks
            .post_tool_use
            .as_ref()
            .map_or(false, |v| !v.is_empty())
        || hooks.stop.is_some();

    if has_hooks {
        let mut hooks_config = serde_json::json!({});
        let mut has_any_hook = false;
        if let Some(pre_tool_use) = hooks.pre_tool_use {
            if !pre_tool_use.is_empty() {
                hooks_config["PreToolUse"] = serde_json::json!(pre_tool_use);
                has_any_hook = true;
            }
        }
        if let Some(post_tool_use) = hooks.post_tool_use {
            if !post_tool_use.is_empty() {
                hooks_config["PostToolUse"] = serde_json::json!(post_tool_use);
                has_any_hook = true;
            }
        }
        if let Some(stop) = hooks.stop {
            if !stop.is_empty() {
                hooks_config["Stop"] = serde_json::json!(stop);
                has_any_hook = true;
            }
        }
        if has_any_hook {
            agent_config["hooks"] = hooks_config;
        }
    }

    let mut args = vec![];
    args.push("--output-format".to_string());
    args.push("stream-json".to_string());
    args.push("--input-format".to_string());
    args.push("stream-json".to_string());
    args.push("--verbose".to_string());

    if !system_prompt.is_empty() {
        args.push("--system-prompt".to_string());
        args.push(system_prompt.clone());
    }
    if !execution_model.is_empty() {
        args.push("--model".to_string());
        args.push(execution_model.clone());
    }
    args.push("--allowedTools".to_string());
    args.push("AskUserQuestion".to_string());
    if permission_mode == "bypassPermissions" {
        args.push("--dangerously-skip-permissions".to_string());
    }

    let claude_path = find_claude_bin(&app).map_err(|e| {
        error!("Failed to find claude binary: {}", e);
        e
    })?;

    info!("Claude args (subagent run_id={}): {:?}", run_id, args);
    info!(
        "Teammate spawn context (subagent): run_id={} task_id={} project_agent_id={} project_id={} cwd={} claude_bin={} model={} permission_mode={} tools_count={} disallowed_tools_count={}",
        run_id,
        task_id,
        project_agent_id,
        project_id,
        project_path,
        claude_path,
        execution_model,
        permission_mode,
        tools.len(),
        disallowed_tools.len()
    );

    let mut cmd = create_command_with_env(&claude_path);
    if std::env::var("API_TIMEOUT_MS").is_err() {
        cmd.env("API_TIMEOUT_MS", "600000");
    }
    if std::env::var("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").is_err() {
        cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    // Task execution also stays on the host-managed teammate pipeline rather than
    // Claude's internal Agent tool.
    cmd.env_remove("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS");

    cmd.args(&args)
        .current_dir(&project_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        error!("Failed to spawn task subagent: {}", e);
        format!("Failed to spawn task subagent: {}", e)
    })?;

    let stdout = child.stdout.take().ok_or("Failed to get stdout")?;
    let stderr = child.stderr.take().ok_or("Failed to get stderr")?;
    let stdin = child.stdin.take().ok_or("Failed to get stdin")?;
    let pid = child.id().unwrap_or(0);
    info!(
        "Task subagent spawned run_id={} PID={} project_id={} project_agent_id={}",
        run_id, pid, project_id, project_agent_id
    );
    debug!(
        "Subagent session_id persist rule: only when run_id does NOT start with {:?}; this run_id starts_with_prefix={} (persist from stdout {})",
        TASK_SUBAGENT_RUN_ID_PREFIX,
        run_id.starts_with(TASK_SUBAGENT_RUN_ID_PREFIX),
        if run_id.starts_with(TASK_SUBAGENT_RUN_ID_PREFIX) {
            "skipped"
        } else {
            "may run"
        }
    );

    let app_handle = app.clone();
    let registry_clone = registry.clone();
    let run_id_stdout = run_id.clone();
    let project_path_mw = project_path.clone();
    let project_id_mw = project_id.clone();
    let db_for_output = db.clone();

    let stdout_task = tokio::spawn(async move {
        let stdout_reader = tokio::io::BufReader::new(stdout);
        let mut lines = stdout_reader.lines();
        let mut line_count: u64 = 0;

        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    line_count += 1;
                    let summary = summarize_claude_stream_line(&line);
                    info!(
                        "Subagent stdout run_id={} line#={} bytes={} {}",
                        run_id_stdout,
                        line_count,
                        line.len(),
                        summary
                    );
                    debug!(
                        "Subagent stdout run_id={} raw: {}",
                        run_id_stdout,
                        truncate_for_teammate_log(&line, TEAMMATE_LOG_RAW_MAX_CHARS)
                    );

                    if !run_id_stdout.starts_with(TASK_SUBAGENT_RUN_ID_PREFIX) {
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                            if let Some(sid) = json.get("session_id").and_then(|v| v.as_str()) {
                                if !sid.is_empty() {
                                    if let Ok(conn) = db_for_output.lock() {
                                        match conn.execute(
                                            "UPDATE project_agents SET session_id = ?1, updated_at = datetime('now') WHERE id = ?2",
                                            params![sid, run_id_stdout.as_str()],
                                        ) {
                                            Ok(rows) => info!(
                                                "Persisted Claude session_id (subagent) run_id={} rows_affected={}",
                                                run_id_stdout, rows
                                            ),
                                            Err(e) => warn!(
                                                "Failed persist session_id (subagent) run_id={}: {}",
                                                run_id_stdout, e
                                            ),
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let line_for_mw = line.clone();
                    let _ = registry_clone.append_live_output(run_id_stdout.clone(), &line);
                    let _ = app_handle.emit(&format!("teammate-output:{}", run_id_stdout), &line);

                    let db_clone = db_for_output.clone();
                    let registry_mw = registry_clone.clone();
                    let session_id_mw = run_id_stdout.clone();
                    let project_id_mw = project_id_mw.clone();
                    let app_clone = app_handle.clone();

                    tokio::spawn(async move {
                        let middleware =
                            crate::commands::message_middleware::MessageMiddleware::new(
                                db_clone,
                                registry_mw,
                            );
                        if let Err(e) = middleware
                            .handle_outgoing(app_clone, session_id_mw, project_id_mw, line_for_mw)
                            .await
                        {
                            debug!("Message middleware error (subagent, non-fatal): {}", e);
                        }
                    });
                }
                Ok(None) => {
                    info!(
                        "Subagent stdout: EOF run_id={} total_lines={}",
                        run_id_stdout, line_count
                    );
                    break;
                }
                Err(e) => {
                    error!(
                        "Subagent stdout: read error run_id={} lines_so_far={}: {}",
                        run_id_stdout, line_count, e
                    );
                    break;
                }
            }
        }
        info!(
            "Task subagent stdout reader finished run_id={} total_lines={}",
            run_id_stdout, line_count
        );
    });

    let app_handle_stderr = app.clone();
    let run_id_stderr = run_id.clone();
    let stderr_task = tokio::spawn(async move {
        let stderr_reader = tokio::io::BufReader::new(stderr);
        let mut lines = stderr_reader.lines();
        let mut stderr_line_count: u64 = 0;
        loop {
            match lines.next_line().await {
                Ok(Some(line)) => {
                    stderr_line_count += 1;
                    error!(
                        "Subagent stderr run_id={} line#={} bytes={}: {}",
                        run_id_stderr,
                        stderr_line_count,
                        line.len(),
                        line
                    );
                    let _ =
                        app_handle_stderr.emit(&format!("teammate-error:{}", run_id_stderr), &line);
                    let _ = app_handle_stderr.emit("teammate-error", &line);
                }
                Ok(None) => {
                    info!(
                        "Subagent stderr: EOF run_id={} total_lines={}",
                        run_id_stderr, stderr_line_count
                    );
                    break;
                }
                Err(e) => {
                    error!(
                        "Subagent stderr: read error run_id={} lines_so_far={}: {}",
                        run_id_stderr, stderr_line_count, e
                    );
                    break;
                }
            }
        }
        info!(
            "Task subagent stderr reader finished run_id={} total_lines={}",
            run_id_stderr, stderr_line_count
        );
    });

    registry
        .register_teammate_agent(
            run_id.clone(),
            agent_id.clone(),
            agent.name.clone(),
            pid,
            project_path.clone(),
            String::new(),
            execution_model.clone(),
            child,
            stdin,
        )
        .map_err(|e| format!("Failed to register task subagent: {}", e))?;

    update_member_status(&app, &project_id, &project_agent_id, "running");

    let app_monitor = app.clone();
    let registry_monitor = registry.clone();
    let run_id_monitor = run_id.clone();
    let project_agent_id_monitor = project_agent_id.clone();
    let project_id_monitor = project_id.clone();
    let db_monitor = db.clone();

    tokio::spawn(async move {
        let out_res = stdout_task.await;
        let err_res = stderr_task.await;
        info!(
            "[PIPELINE] subagent I/O tasks joined: run_id={} stdout_task_ok={} stderr_task_ok={}",
            run_id_monitor,
            out_res.is_ok(),
            err_res.is_ok()
        );
        if let Err(ref e) = out_res {
            warn!(
                "[PIPELINE] subagent stdout task join error run_id={}: {:?}",
                run_id_monitor, e
            );
        }
        if let Err(ref e) = err_res {
            warn!(
                "[PIPELINE] subagent stderr task join error run_id={}: {:?}",
                run_id_monitor, e
            );
        }

        let exit_code = registry_monitor.try_get_exit_code(&run_id_monitor);
        let proc_info = registry_monitor.get_process_info(&run_id_monitor);
        info!(
            "[PIPELINE] subagent_exited: run_id={}, exit_code={:?}, agent={}, proc_info_present={}",
            run_id_monitor,
            exit_code,
            project_agent_id_monitor,
            proc_info.is_some()
        );

        let task_opt = db_monitor.lock().ok().and_then(|c| {
            c.query_row(
                "SELECT id, project_id, crash_count, qa_crash_count, status
                 FROM tasks
                 WHERE session_id = ?1 AND status IN ('in_progress', 'testing')",
                rusqlite::params![&run_id_monitor],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i32>(2)?,
                        row.get::<_, i32>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .ok()
        });

        if let Some((task_id, task_project_id, crash_count, qa_crash_count, task_status)) = task_opt
        {
            info!(
                "[PIPELINE] subagent_exit_handling: task_id={}, status={}, crash_count={}, exit_code={:?}",
                task_id, task_status, crash_count, exit_code
            );
            match exit_code {
                Some(0) => {
                    if task_status == "in_progress" {
                        if let Ok(conn) = db_monitor.lock() {
                            let _ = conn.execute(
                                "UPDATE tasks SET status='testing',
                                 assignee_agent_id=NULL, assignee_project_agent_id=NULL,
                                 assignee_agent_name=NULL, assignee_agent_icon=NULL, session_id=NULL
                                 WHERE id=?1",
                                rusqlite::params![&task_id],
                            );
                        }
                        let _ = app_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": "in_progress"}),
                        );
                    } else {
                        if let Ok(conn) = db_monitor.lock() {
                            let _ = conn.execute(
                                "UPDATE tasks SET assignee_agent_id=NULL,
                                 assignee_project_agent_id=NULL,
                                 assignee_agent_name=NULL, assignee_agent_icon=NULL, session_id=NULL
                                 WHERE id=?1",
                                rusqlite::params![&task_id],
                            );
                        }
                        let _ = app_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": "testing"}),
                        );
                    }
                    crate::commands::task_scheduler::try_auto_assign_tasks(
                        task_project_id.clone(),
                        db_monitor.clone(),
                        registry_monitor.clone(),
                        app_monitor.clone(),
                    )
                    .await;
                }
                _ => {
                    let (count_field, current_count) = if task_status == "in_progress" {
                        ("crash_count", crash_count)
                    } else {
                        ("qa_crash_count", qa_crash_count)
                    };

                    if current_count < 3 {
                        if let Ok(conn) = db_monitor.lock() {
                            let _ = conn.execute(
                                &format!(
                                    "UPDATE tasks SET {} = {} + 1 WHERE id=?1",
                                    count_field, count_field
                                ),
                                rusqlite::params![&task_id],
                            );
                        }
                        let new_status = if task_status == "testing" {
                            "testing"
                        } else {
                            "open"
                        };
                        if let Ok(conn) = db_monitor.lock() {
                            let sql = format!(
                                "UPDATE tasks SET status='{}',
                                 assignee_agent_id=NULL, assignee_project_agent_id=NULL,
                                 assignee_agent_name=NULL, assignee_agent_icon=NULL, session_id=NULL
                                 WHERE id=?1",
                                new_status
                            );
                            let _ = conn.execute(&sql, rusqlite::params![&task_id]);
                        }
                        let _ = app_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": &task_status}),
                        );
                    } else {
                        if let Ok(conn) = db_monitor.lock() {
                            let _ = conn.execute(
                                "UPDATE tasks SET status='interrupted',
                                 assignee_agent_id=NULL, assignee_project_agent_id=NULL, session_id=NULL
                                 WHERE id=?1",
                                rusqlite::params![&task_id],
                            );
                        }
                        let _ = app_monitor.emit(
                            &format!("task-changed:{}", task_project_id),
                            serde_json::json!({"project_id": &task_project_id, "old_status": &task_status}),
                        );
                    }
                }
            }
        }

        let _ = registry_monitor.unregister_process(run_id_monitor.clone());
        update_member_status(
            &app_monitor,
            &project_id_monitor,
            &project_agent_id_monitor,
            "stopped",
        );
        let _ = app_monitor.emit(&format!("teammate-stopped:{}", run_id_monitor), ());
        let _ = app_monitor.emit("teammate-stopped", &run_id_monitor);
    });

    Ok(run_id)
}

/// Start a teammate agent process
#[tauri::command]
pub async fn start_teammate_agent(
    app: AppHandle,
    project_agent_id: String,
    agent_id: String,
    project_path: String,
    project_id: String,
    model: Option<String>,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
) -> Result<String, String> {
    info!(
        "Starting teammate agent: {} (project_agent_id: {}) in project: {}",
        agent_id, project_agent_id, project_path
    );

    start_teammate_agent_core(
        app,
        project_agent_id,
        agent_id,
        project_path,
        project_id,
        model,
        db.0.clone(),
        registry.0.clone(),
    )
}

/// Send a message to a running teammate agent
#[tauri::command]
pub async fn send_to_teammate(
    session_id: String,
    message: String,
    registry: State<'_, ProcessRegistryState>,
) -> Result<(), String> {
    info!("Sending message to teammate agent: {}", session_id);

    // Build stream-json wrapper around the raw message text before sending.
    let json_message = crate::process::registry::build_user_message(&message);
    registry
        .0
        .send_to_process_async(&session_id, &json_message)
        .await
}

/// Submit a `tool_result` for a pending tool (e.g. `AskUserQuestion`) to a running teammate or task subagent stdin.
/// `result_content` is usually JSON: `{"questions":[...],"answers":{ "<question text>": "<label or joined labels>" }}`.
#[tauri::command]
pub async fn submit_teammate_tool_result(
    project_id: String,
    session_id: String,
    tool_use_id: String,
    result_content: String,
    is_error: bool,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
) -> Result<Option<Message>, String> {
    info!(
        "submit_teammate_tool_result: project_id={} session_id={} tool_use_id={} is_error={}",
        project_id, session_id, tool_use_id, is_error
    );
    let stdin_run_id = resolve_teammate_stdin_run_id(&registry.0, &session_id)?;
    let storage_session_id =
        extract_project_agent_id_from_session_id(&stdin_run_id).to_string();
    let json_message = crate::process::registry::build_tool_result_message(
        &tool_use_id,
        &result_content,
        is_error,
    );
    registry
        .0
        .send_to_process_async(&stdin_run_id, &json_message)
        .await?;

    if !is_error {
        crate::commands::message_middleware::clear_pending_ask_user_tool_use(
            &stdin_run_id,
            &tool_use_id,
        );
        crate::commands::message_middleware::clear_output_suppression_for_ask_user_denial(
            &stdin_run_id,
        );
    }

    let receipt_message = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        record_answered_tool_use(
            &conn,
            &project_id,
            &storage_session_id,
            &tool_use_id,
            &result_content,
            is_error,
        )?;
        if is_error {
            None
        } else {
            save_ask_user_question_receipt_message(
                &conn,
                &project_id,
                &stdin_run_id,
                &tool_use_id,
                &result_content,
            )?
        }
    };

    Ok(receipt_message)
}

#[tauri::command]
pub async fn get_answered_tool_uses(
    project_id: String,
    db: State<'_, AgentDb>,
) -> Result<Vec<AnsweredToolUseRecord>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    list_answered_tool_uses(&conn, &project_id)
}

/// Stop a running teammate agent
#[tauri::command]
pub async fn stop_teammate_agent(
    session_id: String,
    project_id: String,
    project_agent_id: String,
    app: AppHandle,
    registry: State<'_, ProcessRegistryState>,
) -> Result<bool, String> {
    info!("Stopping teammate agent: {}", session_id);

    let result = registry.0.kill_process(session_id.clone()).await?;

    if result {
        info!("Successfully stopped teammate agent: {}", session_id);
        // Update member status to stopped and emit event (keyed by project_agent_id)
        update_member_status(&app, &project_id, &project_agent_id, "stopped");
    } else {
        warn!("Failed to stop teammate agent: {}", session_id);
    }

    Ok(result)
}

/// Get the status of a teammate agent
#[tauri::command]
pub async fn get_teammate_status(
    session_id: String,
    registry: State<'_, ProcessRegistryState>,
) -> Result<Option<String>, String> {
    if registry.0.exists(&session_id)? {
        Ok(Some("running".to_string()))
    } else {
        Ok(None)
    }
}

/// Status of a project member's process
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberProcessStatus {
    pub project_agent_id: String,
    pub status: String, // "pending", "running", "completed", "stopped", "error"
}

/// Get the status of all project members' processes
#[tauri::command]
pub async fn get_project_member_statuses(
    project_id: String,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
) -> Result<Vec<MemberProcessStatus>, String> {
    // Get all project members (project_agent_id)
    let member_statuses = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT pa.id
                 FROM project_agents pa
                 WHERE pa.project_id = ?1",
            )
            .map_err(|e| e.to_string())?;

        let members = stmt
            .query_map([&project_id], |row| Ok(row.get::<_, String>(0)?))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        members
    };

    // Get statuses from memory
    let mem_statuses = MEMBER_STATUS.lock().unwrap();
    let project_mem_statuses = mem_statuses.get(&project_id);

    // Check each member's process status
    let mut result: Vec<MemberProcessStatus> = Vec::new();
    for project_agent_id in member_statuses {
        // First check memory status
        if let Some(project_statuses) = project_mem_statuses {
            if let Some(mem_status) = project_statuses.get(&project_agent_id) {
                if mem_status.status == "running" {
                    // Verify process is still actually running
                    if registry.0.exists(&project_agent_id).unwrap_or(false) {
                        result.push(MemberProcessStatus {
                            project_agent_id: project_agent_id.clone(),
                            status: "running".to_string(),
                        });
                        continue;
                    } else {
                        // Process died unexpectedly - mark as error
                        result.push(MemberProcessStatus {
                            project_agent_id: project_agent_id.clone(),
                            status: "error".to_string(),
                        });
                        continue;
                    }
                } else {
                    // Return the stored status (completed, stopped, error)
                    result.push(MemberProcessStatus {
                        project_agent_id: project_agent_id.clone(),
                        status: mem_status.status.clone(),
                    });
                    continue;
                }
            }
        }

        // Default: not started yet
        result.push(MemberProcessStatus {
            project_agent_id,
            status: "pending".to_string(),
        });
    }

    Ok(result)
}

#[derive(Debug, Clone)]
pub(crate) struct CreatedTeammateAgent {
    pub agent: Agent,
    pub project_agent_id: String,
}

pub(crate) fn create_teammate_agent_core(
    db: Arc<Mutex<rusqlite::Connection>>,
    project_id: &str,
    role_type: &str,
    name: Option<String>,
    gender: Option<String>,
    custom_prompt: Option<String>,
    custom_nickname: Option<String>,
    custom_model: Option<String>,
    custom_color: Option<String>,
    custom_tools_json: Option<String>,
    custom_settings_json: Option<String>,
    custom_hooks_json: Option<String>,
    custom_enable_file_read: Option<bool>,
    custom_enable_file_write: Option<bool>,
    custom_enable_network: Option<bool>,
) -> Result<CreatedTeammateAgent, String> {
    use crate::commands::agents::is_agent_name_unique_in_project;

    if !SPECIALIST_TEAMMATE_ROLE_TYPES.contains(&role_type) {
        return Err(format!(
            "无效的 role_type: {}。支持的类型: {}",
            role_type,
            SPECIALIST_TEAMMATE_ROLE_TYPES.join(", ")
        ));
    }

    let system_prompt = if let Some(prompt) = custom_prompt.filter(|v| !v.trim().is_empty()) {
        prompt
    } else {
        specialist_role_prompt(role_type)
            .ok_or_else(|| format!("未知的 role_type: {}", role_type))?
            .to_string()
    };

    let (en_name, zh_name, name_gender) = if let Some(n) = &name {
        let en = n.clone();
        let zh = get_all_english_names()
            .into_iter()
            .find(|x| x.en.to_lowercase() == en.to_lowercase())
            .map(|x| x.zh.clone())
            .unwrap_or_else(|| en.clone());
        let g = gender.clone().unwrap_or_else(|| {
            get_all_english_names()
                .into_iter()
                .find(|x| x.en.to_lowercase() == en.to_lowercase())
                .map(|x| x.gender.clone())
                .unwrap_or_else(|| "男".to_string())
        });
        (en, zh, g)
    } else {
        let generated = random_english_name(gender.as_deref());
        (generated.en, generated.zh, generated.gender)
    };

    let zh_name = custom_nickname
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(zh_name);
    let color = custom_color
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(get_random_color);
    let agent_id = uuid::Uuid::new_v4().to_string();
    let project_agent_id = uuid::Uuid::new_v4().to_string();
    let role_type_value = format!("teammate:{}", role_type);
    let icon = "bot".to_string();
    let model = custom_model
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "sonnet".to_string());
    let tools_json = custom_tools_json.filter(|v| !v.trim().is_empty());
    let settings_json = custom_settings_json.filter(|v| !v.trim().is_empty());
    let hooks_json = custom_hooks_json.filter(|v| !v.trim().is_empty());
    let enable_file_read = custom_enable_file_read.unwrap_or(true);
    let enable_file_write = custom_enable_file_write.unwrap_or(true);
    let enable_network = custom_enable_network.unwrap_or(false);

    let parsed_tools: Option<Vec<String>> = if let Some(json) = &tools_json {
        Some(
            serde_json::from_str::<Vec<String>>(json)
                .map_err(|e| format!("无效的 tools JSON：{}", e))?,
        )
    } else {
        None
    };
    if let Some(json) = &settings_json {
        serde_json::from_str::<AgentSettings>(json)
            .map_err(|e| format!("无效的 settings JSON：{}", e))?;
    }
    if let Some(json) = &hooks_json {
        serde_json::from_str::<AgentHooks>(json)
            .map_err(|e| format!("无效的 hooks JSON：{}", e))?;
    }
    if let Some(tools) = &parsed_tools {
        let needs_read = tools.iter().any(|t| t == "Read");
        let needs_write = tools
            .iter()
            .any(|t| matches!(t.as_str(), "Write" | "Edit" | "Create" | "Delete"));
        let needs_network = tools
            .iter()
            .any(|t| matches!(t.as_str(), "Bash" | "WebFetch" | "WebSearch"));
        if needs_read && !enable_file_read {
            return Err("tools 包含读取类能力，但 enable_file_read=false。".to_string());
        }
        if needs_write && !enable_file_write {
            return Err("tools 包含写入类能力，但 enable_file_write=false。".to_string());
        }
        if needs_network && !enable_network {
            return Err("tools 包含网络/命令类能力，但 enable_network=false。".to_string());
        }
    }

    let agent = {
        let conn = db.lock().map_err(|e| e.to_string())?;

        if !is_agent_name_unique_in_project(&conn, project_id, &en_name, None)? {
            return Err(format!(
                "项目内已存在名为「{}」的成员，请使用其他名字或先修改已有成员名称。",
                en_name
            ));
        }

        conn.execute(
            "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, datetime('now'), datetime('now'))",
            params![
                agent_id,
                en_name,
                icon,
                color,
                zh_name,
                name_gender,
                "general-purpose",
                system_prompt,
                model,
                tools_json,
                enable_file_read,
                enable_file_write,
                enable_network,
                hooks_json,
                settings_json,
                role_type_value,
            ],
        )
        .map_err(|e| format!("Failed to insert agent: {}", e))?;

        conn.execute(
            "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
            params![&project_agent_id, project_id, &agent_id],
        )
        .map_err(|e| format!("Failed to add agent to project: {}", e))?;

        conn.query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![&agent_id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get::<_, String>(9).unwrap_or_else(|_| "sonnet".to_string()),
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: Some(project_agent_id.clone()),
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| format!("Failed to fetch created agent: {}", e))?
    };

    Ok(CreatedTeammateAgent {
        agent,
        project_agent_id,
    })
}

/// Create a teammate agent for a project (纯后端实现，无需 skill)
/// 1. 读取 role-prompts/{role_type}.md 模板
/// 2. 生成随机名称和颜色
/// 3. 创建 agent 并添加到项目
#[tauri::command]
pub async fn create_teammate_agent(
    db: State<'_, AgentDb>,
    project_id: String,
    project_name: String,
    role_type: String,
    name: Option<String>,
    gender: Option<String>,
) -> Result<Agent, String> {
    let created = create_teammate_agent_core(
        db.0.clone(),
        &project_id,
        &role_type,
        name,
        gender,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )?;
    info!(
        "create_teammate_agent: created {} ({}) for project {}",
        created.agent.name, role_type, project_name
    );
    Ok(created.agent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn task_subagent_run_id_format() {
        let project_agent_id = "pa-uuid";
        let task_id = "task-uuid";
        let run_id = format!(
            "{}{}:{}",
            TASK_SUBAGENT_RUN_ID_PREFIX, project_agent_id, task_id
        );
        assert_eq!(run_id, "task:pa-uuid:task-uuid");
        assert!(run_id.starts_with(TASK_SUBAGENT_RUN_ID_PREFIX));
    }

    fn create_test_db_for_teammate_creation() -> Arc<Mutex<Connection>> {
        let conn = Connection::open_in_memory().expect("in-memory db");
        conn.execute_batch(
            "CREATE TABLE agents (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                icon TEXT NOT NULL,
                color TEXT,
                nickname TEXT,
                gender TEXT,
                agent_type TEXT NOT NULL,
                system_prompt TEXT NOT NULL,
                default_task TEXT,
                model TEXT NOT NULL,
                tools TEXT,
                enable_file_read BOOLEAN NOT NULL,
                enable_file_write BOOLEAN NOT NULL,
                enable_network BOOLEAN NOT NULL,
                hooks TEXT,
                settings TEXT,
                role_type TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE project_agents (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                agent_id TEXT NOT NULL,
                project_prompt TEXT,
                git_repo TEXT,
                git_branch TEXT,
                work_dir TEXT,
                session_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE answered_tool_uses (
                project_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                tool_use_id TEXT NOT NULL,
                result_content TEXT NOT NULL,
                is_error INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (project_id, session_id, tool_use_id)
            );
            CREATE TABLE messages (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                sender_id TEXT NOT NULL,
                sender_name TEXT NOT NULL,
                target_id TEXT NOT NULL,
                target_name TEXT,
                content TEXT NOT NULL,
                json_content TEXT,
                message_type TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );",
        )
        .expect("create schema");
        Arc::new(Mutex::new(conn))
    }

    #[test]
    fn create_teammate_agent_core_creates_project_member() {
        let db = create_test_db_for_teammate_creation();

        let created = create_teammate_agent_core(
            db.clone(),
            "proj-1",
            "frontend",
            Some("Emma".to_string()),
            Some("女".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("create teammate");

        assert_eq!(created.agent.name, "Emma");
        assert_eq!(
            created.agent.role_type.as_deref(),
            Some("teammate:frontend")
        );
        assert!(!created.project_agent_id.is_empty());

        let conn = db.lock().expect("db lock");
        let project_agent_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM project_agents", [], |row| row.get(0))
            .expect("count project_agents");
        assert_eq!(project_agent_count, 1);
    }

    #[test]
    fn create_teammate_agent_core_rejects_duplicate_name_in_project() {
        let db = create_test_db_for_teammate_creation();

        create_teammate_agent_core(
            db.clone(),
            "proj-1",
            "frontend",
            Some("Emma".to_string()),
            Some("女".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("first teammate");

        let err = create_teammate_agent_core(
            db,
            "proj-1",
            "backend",
            Some("Emma".to_string()),
            Some("女".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect_err("duplicate name should fail");

        assert!(err.contains("项目内已存在名为"));
    }

    #[test]
    fn create_teammate_agent_core_uses_custom_prompt_when_provided() {
        let db = create_test_db_for_teammate_creation();
        let custom_prompt = "你是桌面端专家，负责 macOS 原生能力与窗口管理。".to_string();

        let created = create_teammate_agent_core(
            db,
            "proj-1",
            "desktop",
            Some("Ava".to_string()),
            Some("女".to_string()),
            Some(custom_prompt.clone()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("create teammate with custom prompt");

        assert_eq!(created.agent.system_prompt, custom_prompt);
        assert_eq!(
            created.agent.role_type.as_deref(),
            Some("teammate:desktop")
        );
    }

    #[test]
    fn create_teammate_agent_core_applies_optional_member_fields() {
        let db = create_test_db_for_teammate_creation();

        let created = create_teammate_agent_core(
            db,
            "proj-1",
            "desktop",
            Some("Ivy".to_string()),
            Some("女".to_string()),
            Some("桌面端自定义 prompt".to_string()),
            Some("艾薇".to_string()),
            Some("opus".to_string()),
            Some("#123456".to_string()),
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("create teammate with optional fields");

        assert_eq!(created.agent.name, "Ivy");
        assert_eq!(created.agent.nickname.as_deref(), Some("艾薇"));
        assert_eq!(created.agent.gender.as_deref(), Some("女"));
        assert_eq!(created.agent.model, "opus");
        assert_eq!(created.agent.color.as_deref(), Some("#123456"));
    }

    #[test]
    fn create_teammate_agent_core_applies_runtime_config_fields() {
        let db = create_test_db_for_teammate_creation();

        let created = create_teammate_agent_core(
            db,
            "proj-1",
            "backend",
            Some("Noah".to_string()),
            Some("男".to_string()),
            Some("后端自定义 prompt".to_string()),
            None,
            Some("sonnet".to_string()),
            None,
            Some(r#"["Read","Glob","WebFetch"]"#.to_string()),
            Some(r#"{"max_turns":8,"background":true,"memory":"project"}"#.to_string()),
            Some(r#"{"pre_tool_use":[{"matcher":"Write","hooks":[{"type":"command","command":"echo pre"}]}]}"#.to_string()),
            Some(true),
            Some(false),
            Some(true),
        )
        .expect("create teammate with runtime config");

        assert_eq!(
            created.agent.tools.as_deref(),
            Some(r#"["Read","Glob","WebFetch"]"#)
        );
        assert_eq!(
            created.agent.settings.as_deref(),
            Some(r#"{"max_turns":8,"background":true,"memory":"project"}"#)
        );
        assert_eq!(
            created.agent.hooks.as_deref(),
            Some(r#"{"pre_tool_use":[{"matcher":"Write","hooks":[{"type":"command","command":"echo pre"}]}]}"#)
        );
        assert!(created.agent.enable_file_read);
        assert!(!created.agent.enable_file_write);
        assert!(created.agent.enable_network);
    }

    #[test]
    fn create_teammate_agent_core_rejects_conflicting_tool_permissions() {
        let db = create_test_db_for_teammate_creation();

        let err = create_teammate_agent_core(
            db,
            "proj-1",
            "backend",
            Some("Liam".to_string()),
            Some("男".to_string()),
            Some("后端 prompt".to_string()),
            None,
            None,
            None,
            Some(r#"["WebFetch"]"#.to_string()),
            None,
            None,
            Some(true),
            Some(true),
            Some(false),
        )
        .expect_err("conflicting permissions should fail");

        assert!(err.contains("enable_network=false"));
    }

    #[test]
    fn record_answered_tool_use_persists_and_can_be_listed() {
        let db = create_test_db_for_teammate_creation();
        let conn = db.lock().expect("db lock");

        record_answered_tool_use(
            &conn,
            "proj-1",
            "pa-1",
            "tool-use-1",
            r#"{"answers":{"Q":"A"}}"#,
            false,
        )
        .expect("record answered tool use");

        let records = list_answered_tool_uses(&conn, "proj-1").expect("list answered tool uses");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].session_id, "pa-1");
        assert_eq!(records[0].tool_use_id, "tool-use-1");
    }

    #[test]
    fn record_answered_tool_use_is_idempotent_per_session_and_tool() {
        let db = create_test_db_for_teammate_creation();
        let conn = db.lock().expect("db lock");

        record_answered_tool_use(
            &conn,
            "proj-1",
            "pa-1",
            "tool-use-1",
            r#"{"answers":{"Q":"A"}}"#,
            false,
        )
        .expect("first record");
        record_answered_tool_use(
            &conn,
            "proj-1",
            "pa-1",
            "tool-use-1",
            r#"{"answers":{"Q":"B"}}"#,
            false,
        )
        .expect("second record");

        let records = list_answered_tool_uses(&conn, "proj-1").expect("list answered tool uses");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].session_id, "pa-1");
        assert_eq!(records[0].tool_use_id, "tool-use-1");
    }

    #[test]
    fn build_ask_user_question_receipt_text_formats_answers() {
        let receipt = build_ask_user_question_receipt_text(
            r#"{
              "questions": [
                {"question":"你希望程序支持捕获哪些类型的窗口？","header":"实现范围"},
                {"question":"CRT 效果需要多逼真？","header":"CRT 效果"}
              ],
              "answers": {
                "你希望程序支持捕获哪些类型的窗口？": "完整版",
                "CRT 效果需要多逼真？": "完整效果"
              }
            }"#,
        );

        assert_eq!(
            receipt,
            "已选择：\n- 实现范围：完整版\n- CRT 效果：完整效果"
        );
    }

    #[test]
    fn save_ask_user_question_receipt_message_persists_user_receipt_for_task_session() {
        let db = create_test_db_for_teammate_creation();
        {
            let conn = db.lock().expect("db lock");
            conn.execute(
                "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at)
                 VALUES (?1, ?2, '', NULL, NULL, NULL, 'teammate', 'prompt', NULL, 'sonnet', NULL, 1, 1, 1, NULL, NULL, 'teammate:backend', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                params!["agent-1", "Harper"],
            ).expect("insert agent");
            conn.execute(
                "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                params!["pa-1", "proj-1", "agent-1"],
            ).expect("insert project agent");
        }

        let conn = db.lock().expect("db lock");
        let saved = save_ask_user_question_receipt_message(
            &conn,
            "proj-1",
            "task:pa-1:task-9",
            "tool-use-1",
            r#"{"questions":[{"question":"Q1","header":"实现范围"}],"answers":{"Q1":"完整版"}}"#,
        )
        .expect("save receipt")
        .expect("receipt message");

        assert_eq!(saved.sender_id, "user");
        assert_eq!(saved.target_id, "agent-1");
        assert_eq!(saved.target_name.as_deref(), Some("Harper"));
        assert_eq!(saved.message_type, "user_receipt");
        assert_eq!(saved.content, "已选择：\n- 实现范围：完整版");

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM messages WHERE message_type = 'user_receipt'", [], |row| row.get(0))
            .expect("count messages");
        assert_eq!(count, 1);
    }
}
