use log::{error, info, warn};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::process::Stdio;
use tauri::{AppHandle, Emitter, State};
use tokio::io::AsyncBufReadExt;
use tokio::process::Command;

use crate::claude_binary::find_claude_binary;
use crate::commands::agents::AgentDb;
use crate::process::ProcessRegistryState;

/// Member status stored in memory
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberStatus {
    pub project_agent_id: String,
    pub status: String, // "pending", "running", "completed", "stopped", "error"
}

/// Update member status in memory and emit event
fn update_member_status(
    app: &AppHandle,
    project_id: &str,
    project_agent_id: &str,
    status: &str,
) {
    let mut statuses = MEMBER_STATUS.lock().unwrap();
    let project_statuses = statuses.entry(project_id.to_string()).or_insert_with(HashMap::new);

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
    static ref MEMBER_STATUS: Arc<Mutex<HashMap<String, HashMap<String, MemberStatus>>>> =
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
    output.lines().rev().find(|l| !l.trim().is_empty()).map(|s| s.to_string())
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
            let msg_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("response");

            // Extract content based on message type
            let content = if msg_type == "thinking" {
                // For thinking, get the thinking content
                json.get("thinking").and_then(|v| v.as_str()).map(|s| s.to_string())
            } else {
                // For result/response, get the result or message text
                json.get("result").and_then(|v| v.as_str()).map(|s| s.to_string())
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
                    let message_type = if msg_type == "thinking" { "thinking" } else { "response" };
                    messages.push((message_type.to_string(), text));
                }
            }
        }
    }

    messages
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
    pub session_id: String,  // same as project_agent_id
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
        "Starting teammate agent (core): {} (project_agent_id: {}) in project: {}",
        agent_id, project_agent_id, project_path
    );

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
                })
            },
        )
        .map_err(|e| format!("Failed to get agent {}: {}", agent_id, e))?
    };

    // Determine model to use
    let execution_model = model.unwrap_or_else(|| agent.model.clone());

    // Parse settings and hooks
    let settings = parse_agent_settings(&agent.settings);
    let hooks = parse_agent_hooks(&agent.hooks);

    // Use project_agent_id as session_id
    let session_id = project_agent_id.clone();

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
        "prompt": agent.system_prompt,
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
        || hooks.post_tool_use.as_ref().map_or(false, |v| !v.is_empty())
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
    if !session_id.is_empty() {
        args.push("--resume".to_string());
        args.push(session_id.clone());
    }
    args.push("--output-format".to_string());
    args.push("stream-json".to_string());
    args.push("--input-format".to_string());
    args.push("stream-json".to_string());
    args.push("--verbose".to_string());

    if !agent.system_prompt.is_empty() {
        args.push("--system-prompt".to_string());
        args.push(agent.system_prompt.clone());
    }
    if !execution_model.is_empty() {
        args.push("--model".to_string());
        args.push(execution_model.clone());
    }
    if permission_mode == "bypassPermissions" {
        args.push("--dangerously-skip-permissions".to_string());
    }

    let claude_path = find_claude_bin(&app).map_err(|e| {
        error!("Failed to find claude binary: {}", e);
        e
    })?;

    info!("Claude args (core): {:?}", args);

    let mut cmd = create_command_with_env(&claude_path);
    if std::env::var("API_TIMEOUT_MS").is_err() {
        cmd.env("API_TIMEOUT_MS", "600000");
    }
    if std::env::var("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").is_err() {
        cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    if std::env::var("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS").is_err() {
        cmd.env("CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS", "1");
    }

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

        while let Ok(Some(line)) = lines.next_line().await {
            info!("Teammate stdout (core): {}", line);

            let _ = registry_clone.append_live_output(session_id_clone.clone(), &line);
            let _ = app_handle.emit(
                &format!("teammate-output:{}", session_id_clone),
                &line,
            );

            let db_clone = db_for_output.clone();
            let registry_mw = registry_clone.clone();
            let session_id_mw = session_id_clone.clone();
            let project_id_mw = project_id_for_middleware.clone();
            let app_clone = app_handle.clone();

            tokio::spawn(async move {
                let middleware = crate::commands::message_middleware::MessageMiddleware::new(
                    db_clone,
                    registry_mw,
                );
                if let Err(e) = middleware.handle_outgoing(app_clone, session_id_mw, project_id_mw, line).await {
                    log::debug!("Message middleware error (core, non-fatal): {}", e);
                }
            });
        }
        info!("Teammate stdout reader finished (core)");
    });

    let app_handle_stderr = app.clone();
    let session_id_stderr = session_id.clone();
    let stderr_task = tokio::spawn(async move {
        let stderr_reader = tokio::io::BufReader::new(stderr);
        let mut lines = stderr_reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            error!("Teammate stderr (core): {}", line);
            let _ = app_handle_stderr.emit(&format!("teammate-error:{}", session_id_stderr), &line);
            let _ = app_handle_stderr.emit("teammate-error", &line);
        }
        info!("Teammate stderr reader finished (core)");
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

    info!("Registered teammate agent with session_id: {} (core)", session_id);

    update_member_status(&app, &project_id, &project_agent_id, "running");

    let app_handle_monitor = app.clone();
    let registry_monitor = registry.clone();
    let session_id_monitor = session_id.clone();
    let project_id_for_event = project_id.clone();
    let project_agent_id_for_monitor = project_agent_id.clone();
    tokio::spawn(async move {
        let _ = stdout_task.await;
        let _ = stderr_task.await;

        info!("Teammate agent {} finished (core)", session_id_monitor);

        let _ = registry_monitor.unregister_process(session_id_monitor.clone());
        update_member_status(&app_handle_monitor, &project_id_for_event, &project_agent_id_for_monitor, "stopped");

        let _ = app_handle_monitor.emit(&format!("teammate-stopped:{}", session_id_monitor), ());
        let _ = app_handle_monitor.emit("teammate-stopped", &session_id_monitor);
    });

    Ok(session_id)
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
                 WHERE pa.project_id = ?1"
            )
            .map_err(|e| e.to_string())?;

        let members = stmt
            .query_map([&project_id], |row| {
                Ok(row.get::<_, String>(0)?)
            })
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
