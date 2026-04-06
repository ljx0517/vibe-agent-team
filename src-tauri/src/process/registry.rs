use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::process::{Child, ChildStdin};
use uuid::Uuid;

/// Represents a multimodal content block for Claude messages
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum ContentBlock {
    /// Plain text content
    Text(TextContent),
    /// Image content
    Image(ImageContent),
}

/// Text content block
#[derive(Debug, Clone, Serialize)]
pub struct TextContent {
    #[serde(rename = "type")]
    pub block_type: String,
    pub text: String,
}

/// Image content block
#[derive(Debug, Clone, Serialize)]
pub struct ImageContent {
    #[serde(rename = "type")]
    pub block_type: String,
    pub source: ImageSource,
}

/// Image source (base64 encoded)
#[derive(Debug, Clone, Serialize)]
pub struct ImageSource {
    #[serde(rename = "type")]
    pub source_type: String,
    pub media_type: String,
    pub data: String,
}

/// Parsed user input with text and images separated
pub struct ParsedInput {
    pub text_parts: Vec<String>,
    pub images: Vec<String>, // base64 data URLs or file paths
}

/// Parse user input to extract text and image references
/// Supported formats:
/// - @"data:image/png;base64,..." - base64 encoded images
/// - @"/path/to/image.png" - file paths
pub fn parse_multimodal_input(input: &str) -> ParsedInput {
    let mut text_parts = Vec::new();
    let mut images = Vec::new();

    // Regex to match @"..." patterns (quoted strings)
    let quoted_regex = Regex::new(r#"@"([^"]+)""#).unwrap();

    let mut last_end = 0;

    for mat in quoted_regex.find_iter(input) {
        // Add text before the match
        if mat.start() > last_end {
            let text_before = &input[last_end..mat.start()].trim();
            if !text_before.is_empty() {
                text_parts.push(text_before.to_string());
            }
        }

        // Extract the content inside @"..."
        let matched = mat.as_str();
        if matched.len() >= 4 {
            let content = &matched[2..matched.len() - 1]; // Remove @" and "

            // Check if it's an image (data URL or file with image extension)
            if content.starts_with("data:image/") {
                // Already a data URL, use as-is
                images.push(content.to_string());
            } else {
                // Check if it's a file path with image extension
                let lower = content.to_lowercase();
                if lower.ends_with(".png")
                    || lower.ends_with(".jpg")
                    || lower.ends_with(".jpeg")
                    || lower.ends_with(".gif")
                    || lower.ends_with(".svg")
                    || lower.ends_with(".webp")
                    || lower.ends_with(".ico")
                    || lower.ends_with(".bmp")
                {
                    // For file paths, we'll need to read and encode
                    // For now, store the path and handle it later
                    images.push(content.to_string());
                } else {
                    // Not an image, treat as regular text
                    text_parts.push(content.to_string());
                }
            }
        }

        last_end = mat.end();
    }

    // Add remaining text after last match
    if last_end < input.len() {
        let text_after = input[last_end..].trim();
        if !text_after.is_empty() {
            text_parts.push(text_after.to_string());
        }
    }

    // If no @"..." patterns found, treat entire input as text
    if text_parts.is_empty() && images.is_empty() {
        text_parts.push(input.to_string());
    }

    ParsedInput { text_parts, images }
}

/// Wrap plain text (and optional embedded images via `@"..."` syntax) into the
/// stream-json format expected by `--input-format stream-json`.
///
/// Use this helper in callers that have a raw user prompt string.
/// Callers that need to send complex content (tool results, multi-turn arrays …)
/// should build the `serde_json::Value` themselves and call `.to_string()` before
/// passing to [`ProcessRegistry::send_to_process_async`].
pub fn build_user_message(text: &str) -> String {
    let parsed = parse_multimodal_input(text);
    build_claude_message(&parsed).to_string()
}

/// Build a stream-json `user` message carrying the AskUserQuestion `tool_result` plus a
/// same-turn fallback text block (for teammate stdin).
///
/// **Parity with Agent SDK:** In `@anthropic-ai/claude-agent-sdk`, `AskUserQuestion` is satisfied inside
/// [`canUseTool`](https://platform.claude.com/docs/en/agent-sdk/user-input) by returning
/// `PermissionResultAllow` with `updated_input: { questions, answers }`. This app runs the **Claude Code
/// CLI** as a subprocess (no in-process `canUseTool`), so we deliver the same payload as the string body
/// of `tool_result` after the user answers in the project chat UI. For the CLI `permission_denials`
/// path, we also append a plain-text explanation in the SAME user turn so the model sees one
/// continuation rather than two separate user messages.
///
/// `content` is typically JSON: `{"questions":[...],"answers":{ "<question text>": "<label(s)>" }}`, or an error string.
pub fn build_tool_result_message(tool_use_id: &str, content: &str, is_error: bool) -> String {
    let mut blocks = vec![serde_json::json!({
        "type": "tool_result",
        "tool_use_id": tool_use_id,
        "content": content,
        "is_error": is_error
    })];
    if !is_error {
        blocks.push(serde_json::json!({
            "type": "text",
            "text": build_ask_user_question_followup_user_text(tool_use_id, content)
        }));
    }
    serde_json::json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": blocks
        }
    })
    .to_string()
}

/// Plain text user turn after `AskUserQuestion` answers — used when CLI `permission_denials` already
/// advanced the turn so `tool_result` alone is not enough for the model to treat answers as received.
pub fn build_ask_user_question_followup_user_text(tool_use_id: &str, result_content: &str) -> String {
    let mut out = String::from(
        "【用户选择题】用户已在项目聊天界面提交选项，请将这些选择视为对 AskUserQuestion 的回答并继续推进，不要再说「等待用户选择」或假定用户未作答。\n",
    );
    out.push_str(&format!("（tool_use_id: {}）\n", tool_use_id));
    match serde_json::from_str::<serde_json::Value>(result_content) {
        Ok(v) => {
            if let Some(answers) = v.get("answers").and_then(|a| a.as_object()) {
                for (q, a) in answers {
                    let av = a.as_str().unwrap_or("");
                    out.push_str(&format!("- {}：{}\n", q, av));
                }
            } else {
                out.push_str(&format!("{}\n", result_content));
            }
        }
        Err(_) => {
            out.push_str(&format!("{}\n", result_content));
        }
    }
    out.push_str("\n结构化 JSON（供核对）：\n");
    out.push_str(result_content);
    out
}

/// Build the message JSON for Claude CLI from parsed input
pub fn build_claude_message(parsed: &ParsedInput) -> serde_json::Value {
    let mut content: Vec<ContentBlock> = Vec::new();

    // Add text parts
    for text in &parsed.text_parts {
        if !text.trim().is_empty() {
            content.push(ContentBlock::Text(TextContent {
                block_type: "text".to_string(),
                text: text.trim().to_string(),
            }));
        }
    }

    // Add image parts
    for image in &parsed.images {
        if image.starts_with("data:") {
            // Already a data URL, extract media type and data
            if let Some(media_type) = extract_media_type(image) {
                let data = extract_base64_data(image);
                content.push(ContentBlock::Image(ImageContent {
                    block_type: "image".to_string(),
                    source: ImageSource {
                        source_type: "base64".to_string(),
                        media_type,
                        data,
                    },
                }));
            }
        } else {
            // File path - read and encode the image
            if let Ok(data) = std::fs::read(image) {
                let media_type = detect_media_type(image);
                let base64_data = base64_encode(&data);
                content.push(ContentBlock::Image(ImageContent {
                    block_type: "image".to_string(),
                    source: ImageSource {
                        source_type: "base64".to_string(),
                        media_type,
                        data: base64_data,
                    },
                }));
            }
        }
    }

    // If only text, use simple string format
    if content.len() == 1 {
        if let ContentBlock::Text(t) = &content[0] {
            return serde_json::json!({
                "type": "user",
                "message": {
                    "role": "user",
                    "content": t.text.clone()
                }
            });
        }
    }

    serde_json::json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": content
        }
    })
}

/// Extract media type from data URL
fn extract_media_type(data_url: &str) -> Option<String> {
    data_url
        .strip_prefix("data:")
        .and_then(|s| s.split(';').next())
        .map(|s| s.to_string())
}

/// Extract base64 data from data URL
fn extract_base64_data(data_url: &str) -> String {
    data_url
        .split(',')
        .nth(1)
        .unwrap_or("")
        .to_string()
}

/// Detect media type from file extension
fn detect_media_type(path: &str) -> String {
    let lower = path.to_lowercase();
    if lower.ends_with(".png") {
        "image/png".to_string()
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg".to_string()
    } else if lower.ends_with(".gif") {
        "image/gif".to_string()
    } else if lower.ends_with(".webp") {
        "image/webp".to_string()
    } else if lower.ends_with(".svg") {
        "image/svg+xml".to_string()
    } else if lower.ends_with(".ico") {
        "image/x-icon".to_string()
    } else if lower.ends_with(".bmp") {
        "image/bmp".to_string()
    } else {
        "image/png".to_string() // Default
    }
}

/// Simple base64 encoding
fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();

    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;

        result.push(ALPHABET[b0 >> 2] as char);
        result.push(ALPHABET[((b0 & 0x03) << 4) | (b1 >> 4)] as char);

        if chunk.len() > 1 {
            result.push(ALPHABET[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            result.push('=');
        }

        if chunk.len() > 2 {
            result.push(ALPHABET[b2 & 0x3f] as char);
        } else {
            result.push('=');
        }
    }

    result
}

/// Type of process being tracked
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ProcessType {
    AgentRun {
        agent_id: String,
        agent_name: String,
    },
    ClaudeSession {
        session_id: String,
    },
    TeammateAgent {
        agent_id: String,
        agent_name: String,
    },
}

/// Information about a running agent process
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub run_id: String,
    pub process_type: ProcessType,
    pub pid: u32,
    pub started_at: DateTime<Utc>,
    pub project_path: String,
    pub task: String,
    pub model: String,
}

/// Information needed to restart a crashed TeammateAgent process
pub struct RestartInfo {
    pub agent_id: String,
    pub project_path: String,
    pub model: String,
}

/// Information about a running process with handle
#[allow(dead_code)]
pub struct ProcessHandle {
    pub info: ProcessInfo,
    pub child: Arc<Mutex<Option<Child>>>,
    pub stdin: Arc<Mutex<Option<ChildStdin>>>,  // 新增：独立的 stdin 句柄
    pub live_output: Arc<Mutex<String>>,
}

/// Registry for tracking active agent processes
pub struct ProcessRegistry {
    processes: Arc<Mutex<HashMap<String, ProcessHandle>>>, // run_id -> ProcessHandle
}

impl ProcessRegistry {
    pub fn new() -> Self {
        Self {
            processes: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Check if a process exists
    pub fn exists(&self, run_id: &str) -> Result<bool, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes.contains_key(run_id))
    }

    /// True if this teammate has any running process: main (run_id == project_agent_id) or any subagent (run_id starts with "task:{project_agent_id}:")
    pub fn has_teammate_busy(&self, project_agent_id: &str) -> Result<bool, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        let prefix = format!("task:{}:", project_agent_id);
        Ok(processes.contains_key(project_agent_id)
            || processes.keys().any(|k| k.starts_with(&prefix)))
    }

    /// Registered task subagent run_ids for this teammate (`task:{project_agent_id}:{task_id}`).
    pub fn find_task_subagent_run_ids_for_project_agent(
        &self,
        project_agent_id: &str,
    ) -> Result<Vec<String>, String> {
        let prefix = format!("task:{}:", project_agent_id);
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect())
    }

    /// Register a new running agent process
    pub fn register_process(
        &self,
        run_id: String,
        agent_id: String,
        agent_name: String,
        pid: u32,
        project_path: String,
        task: String,
        model: String,
        child: Child,
    ) -> Result<(), String> {
        let process_info = ProcessInfo {
            run_id: run_id.clone(),
            process_type: ProcessType::AgentRun {
                agent_id,
                agent_name,
            },
            pid,
            started_at: Utc::now(),
            project_path,
            task,
            model,
        };

        self.register_process_internal(run_id, process_info, child)
    }

    /// Register a new running agent process using sidecar (similar to register_process but for sidecar children)
    #[allow(dead_code)]
    pub fn register_sidecar_process(
        &self,
        run_id: String,
        agent_id: String,
        agent_name: String,
        pid: u32,
        project_path: String,
        task: String,
        model: String,
    ) -> Result<(), String> {
        let process_info = ProcessInfo {
            run_id: run_id.clone(),
            process_type: ProcessType::AgentRun {
                agent_id,
                agent_name,
            },
            pid,
            started_at: Utc::now(),
            project_path,
            task,
            model,
        };

        // For sidecar processes, we register without the child handle since it's managed differently
        let mut processes = self.processes.lock().map_err(|e| e.to_string())?;

        let process_handle = ProcessHandle {
            info: process_info,
            child: Arc::new(Mutex::new(None)), // No tokio::process::Child handle for sidecar
            stdin: Arc::new(Mutex::new(None)),
            live_output: Arc::new(Mutex::new(String::new())),
        };

        processes.insert(run_id, process_handle);
        Ok(())
    }

    /// Register a new Claude session with child process and stdin
    pub fn register_claude_session(
        &self,
        session_id: String,
        pid: u32,
        project_path: String,
        task: String,
        model: String,
        child: Child,
        stdin: ChildStdin,
    ) -> Result<String, String> {
        let run_id = Uuid::new_v4().to_string();

        let process_info = ProcessInfo {
            run_id: run_id.clone(),
            process_type: ProcessType::ClaudeSession { session_id },
            pid,
            started_at: Utc::now(),
            project_path,
            task,
            model,
        };

        let mut processes = self.processes.lock().map_err(|e| e.to_string())?;

        let process_handle = ProcessHandle {
            info: process_info,
            child: Arc::new(Mutex::new(Some(child))),
            stdin: Arc::new(Mutex::new(Some(stdin))),
            live_output: Arc::new(Mutex::new(String::new())),
        };

        processes.insert(run_id.clone(), process_handle);
        Ok(run_id)
    }

    /// Register a new teammate agent with child process and stdin
    pub fn register_teammate_agent(
        &self,
        run_id: String,
        agent_id: String,
        agent_name: String,
        pid: u32,
        project_path: String,
        task: String,
        model: String,
        child: Child,
        stdin: ChildStdin,
    ) -> Result<String, String> {
        let process_info = ProcessInfo {
            run_id: run_id.clone(),
            process_type: ProcessType::TeammateAgent {
                agent_id,
                agent_name,
            },
            pid,
            started_at: Utc::now(),
            project_path,
            task,
            model,
        };

        let mut processes = self.processes.lock().map_err(|e| e.to_string())?;

        let process_handle = ProcessHandle {
            info: process_info,
            child: Arc::new(Mutex::new(Some(child))),
            stdin: Arc::new(Mutex::new(Some(stdin))),
            live_output: Arc::new(Mutex::new(String::new())),
        };

        processes.insert(run_id.clone(), process_handle);
        Ok(run_id)
    }

    /// Get all running teammate agents
    pub fn get_running_teammate_agents(&self) -> Result<Vec<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .filter_map(|handle| match &handle.info.process_type {
                ProcessType::TeammateAgent { .. } => Some(handle.info.clone()),
                _ => None,
            })
            .collect())
    }

    /// Find a running teammate agent by project path and agent ID
    pub fn find_teammate_run_id(
        &self,
        project_path: &str,
        agent_id: &str,
    ) -> Option<String> {
        let processes = self.processes.lock().ok()?;
        for handle in processes.values() {
            if let ProcessType::TeammateAgent {
                agent_id: id, ..
            } = &handle.info.process_type
            {
                if id == agent_id && handle.info.project_path == project_path {
                    return Some(handle.info.run_id.clone());
                }
            }
        }
        None
    }

    /// Internal method to register any process
    fn register_process_internal(
        &self,
        run_id: String,
        process_info: ProcessInfo,
        child: Child,
    ) -> Result<(), String> {
        let mut processes = self.processes.lock().map_err(|e| e.to_string())?;

        let process_handle = ProcessHandle {
            info: process_info,
            child: Arc::new(Mutex::new(Some(child))),
            stdin: Arc::new(Mutex::new(None)),
            live_output: Arc::new(Mutex::new(String::new())),
        };

        processes.insert(run_id, process_handle);
        Ok(())
    }

    /// Get all running Claude sessions
    pub fn get_running_claude_sessions(&self) -> Result<Vec<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .filter_map(|handle| match &handle.info.process_type {
                ProcessType::ClaudeSession { .. } => Some(handle.info.clone()),
                _ => None,
            })
            .collect())
    }

    /// Get a specific Claude session by session ID
    pub fn get_claude_session_by_id(
        &self,
        session_id: &str,
    ) -> Result<Option<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .find(|handle| match &handle.info.process_type {
                ProcessType::ClaudeSession { session_id: sid } => sid == session_id,
                _ => false,
            })
            .map(|handle| handle.info.clone()))
    }

    /// Unregister a process (called when it completes)
    #[allow(dead_code)]
    pub fn unregister_process(&self, run_id: String) -> Result<(), String> {
        let mut processes = self.processes.lock().map_err(|e| e.to_string())?;
        processes.remove(&run_id);
        Ok(())
    }

    /// Get all running processes
    #[allow(dead_code)]
    pub fn get_running_processes(&self) -> Result<Vec<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .map(|handle| handle.info.clone())
            .collect())
    }

    /// Get all running agent processes
    pub fn get_running_agent_processes(&self) -> Result<Vec<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .filter_map(|handle| match &handle.info.process_type {
                ProcessType::AgentRun { .. } => Some(handle.info.clone()),
                _ => None,
            })
            .collect())
    }

    /// Get all running processes (including TeammateAgent)
    pub fn get_all_running_processes(&self) -> Result<Vec<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes
            .values()
            .map(|handle| handle.info.clone())
            .collect())
    }

    /// Get a specific running process
    #[allow(dead_code)]
    pub fn get_process(&self, run_id: String) -> Result<Option<ProcessInfo>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        Ok(processes.get(&run_id).map(|handle| handle.info.clone()))
    }

    /// Kill a running process with proper cleanup
    pub async fn kill_process(&self, run_id: String) -> Result<bool, String> {
        use log::{error, info, warn};

        // First check if the process exists and get its PID
        let (pid, child_arc) = {
            let processes = self.processes.lock().map_err(|e| e.to_string())?;
            if let Some(handle) = processes.get(&run_id) {
                (handle.info.pid, handle.child.clone())
            } else {
                warn!("Process {} not found in registry", run_id);
                return Ok(false); // Process not found
            }
        };

        info!(
            "Attempting graceful shutdown of process {} (PID: {})",
            run_id, pid
        );

        // Send kill signal to the process
        let kill_sent = {
            let mut child_guard = child_arc.lock().map_err(|e| e.to_string())?;
            if let Some(child) = child_guard.as_mut() {
                match child.start_kill() {
                    Ok(_) => {
                        info!("Successfully sent kill signal to process {}", run_id);
                        true
                    }
                    Err(e) => {
                        error!("Failed to send kill signal to process {}: {}", run_id, e);
                        // Don't return error here, try fallback method
                        false
                    }
                }
            } else {
                warn!(
                    "No child handle available for process {} (PID: {}), attempting system kill",
                    run_id, pid
                );
                false // Process handle not available, try fallback
            }
        };

        // If direct kill didn't work, try system command as fallback
        if !kill_sent {
            let run_id_for_kill = run_id.clone();
            info!(
                "Attempting fallback kill for process {} (PID: {})",
                run_id, pid
            );
            match self.kill_process_by_pid(run_id_for_kill, pid) {
                Ok(true) => return Ok(true),
                Ok(false) => warn!(
                    "Fallback kill also failed for process {} (PID: {})",
                    run_id, pid
                ),
                Err(e) => error!("Error during fallback kill: {}", e),
            }
            // Continue with the rest of the cleanup even if fallback failed
        }

        // Wait for the process to exit (with timeout)
        let wait_result = tokio::time::timeout(tokio::time::Duration::from_secs(5), async {
            loop {
                // Check if process has exited
                let status = {
                    let mut child_guard = child_arc.lock().map_err(|e| e.to_string())?;
                    if let Some(child) = child_guard.as_mut() {
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                info!("Process {} exited with status: {:?}", run_id, status);
                                *child_guard = None; // Clear the child handle
                                Some(Ok::<(), String>(()))
                            }
                            Ok(None) => {
                                // Still running
                                None
                            }
                            Err(e) => {
                                error!("Error checking process status: {}", e);
                                Some(Err(e.to_string()))
                            }
                        }
                    } else {
                        // Process already gone
                        Some(Ok(()))
                    }
                };

                match status {
                    Some(result) => return result,
                    None => {
                        // Still running, wait a bit
                        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
                    }
                }
            }
        })
        .await;

        match wait_result {
            Ok(Ok(_)) => {
                info!("Process {} exited gracefully", run_id);
            }
            Ok(Err(e)) => {
                error!("Error waiting for process {}: {}", run_id, e);
            }
            Err(_) => {
                warn!("Process {} didn't exit within 5 seconds after kill", run_id);
                // Force clear the handle
                if let Ok(mut child_guard) = child_arc.lock() {
                    *child_guard = None;
                }
                // One more attempt with system kill
                let _ = self.kill_process_by_pid(run_id.clone(), pid);
            }
        }

        // Remove from registry after killing
        self.unregister_process(run_id)?;

        Ok(true)
    }

    /// Kill a process by PID using system commands (fallback method)
    pub fn kill_process_by_pid(&self, run_id: String, pid: u32) -> Result<bool, String> {
        use log::{error, info, warn};

        info!("Attempting to kill process {} by PID {}", run_id, pid);

        let kill_result = if cfg!(target_os = "windows") {
            std::process::Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output()
        } else {
            // First try SIGTERM
            let term_result = std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .output();

            match &term_result {
                Ok(output) if output.status.success() => {
                    info!("Sent SIGTERM to PID {}", pid);
                    // Give it 2 seconds to exit gracefully
                    std::thread::sleep(std::time::Duration::from_secs(2));

                    // Check if still running
                    let check_result = std::process::Command::new("kill")
                        .args(["-0", &pid.to_string()])
                        .output();

                    if let Ok(output) = check_result {
                        if output.status.success() {
                            // Still running, send SIGKILL
                            warn!(
                                "Process {} still running after SIGTERM, sending SIGKILL",
                                pid
                            );
                            std::process::Command::new("kill")
                                .args(["-KILL", &pid.to_string()])
                                .output()
                        } else {
                            term_result
                        }
                    } else {
                        term_result
                    }
                }
                _ => {
                    // SIGTERM failed, try SIGKILL directly
                    warn!("SIGTERM failed for PID {}, trying SIGKILL", pid);
                    std::process::Command::new("kill")
                        .args(["-KILL", &pid.to_string()])
                        .output()
                }
            }
        };

        match kill_result {
            Ok(output) => {
                if output.status.success() {
                    info!("Successfully killed process with PID {}", pid);
                    // Remove from registry
                    self.unregister_process(run_id)?;
                    Ok(true)
                } else {
                    let error_msg = String::from_utf8_lossy(&output.stderr);
                    warn!("Failed to kill PID {}: {}", pid, error_msg);
                    Ok(false)
                }
            }
            Err(e) => {
                error!("Failed to execute kill command for PID {}: {}", pid, e);
                Err(format!("Failed to execute kill command: {}", e))
            }
        }
    }

    /// Check if a process is still running by trying to get its status
    #[allow(dead_code)]
    pub async fn is_process_running(&self, run_id: String) -> Result<bool, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;

        if let Some(handle) = processes.get(&run_id) {
            let child_arc = handle.child.clone();
            drop(processes); // Release the lock before async operation

            let mut child_guard = child_arc.lock().map_err(|e| e.to_string())?;
            if let Some(ref mut child) = child_guard.as_mut() {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        // Process has exited
                        *child_guard = None;
                        Ok(false)
                    }
                    Ok(None) => {
                        // Process is still running
                        Ok(true)
                    }
                    Err(_) => {
                        // Error checking status, assume not running
                        *child_guard = None;
                        Ok(false)
                    }
                }
            } else {
                Ok(false) // No child handle
            }
        } else {
            Ok(false) // Process not found in registry
        }
    }

    /// Append to live output for a process
    pub fn append_live_output(&self, run_id: String, output: &str) -> Result<(), String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = processes.get(&run_id) {
            let mut live_output = handle.live_output.lock().map_err(|e| e.to_string())?;
            live_output.push_str(output);
            live_output.push('\n');
        }
        Ok(())
    }

    /// Get live output for a process
    pub fn get_live_output(&self, run_id: String) -> Result<String, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = processes.get(&run_id) {
            let live_output = handle.live_output.lock().map_err(|e| e.to_string())?;
            Ok(live_output.clone())
        } else {
            Ok(String::new())
        }
    }

    /// Take the child handle out of the registry entry (for waiting on exit status).
    /// The process must have already exited before calling this; wait() will return immediately.
    pub fn take_process_child(
        &self,
        run_id: &str,
    ) -> Result<Option<tokio::process::Child>, String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = processes.get(run_id) {
            let mut child_guard = handle.child.lock().map_err(|e| e.to_string())?;
            Ok(child_guard.take())
        } else {
            Ok(None)
        }
    }

    /// Send a pre-formatted stream-json message to a process via stdin.
    ///
    /// `content` MUST already be a valid stream-json string, e.g.:
    /// ```json
    /// {"type":"user","message":{"role":"user","content":"hello"}}
    /// ```
    /// For simple plain-text messages use the [`build_user_message`] helper to build the JSON first.
    /// Callers that need to attach tool results or image blocks should build the full content array
    /// themselves before calling this method.
    pub async fn send_to_process_async(&self, run_id: &str, content: &str) -> Result<(), String> {
        // Take stdin handle out temporarily, write the message, then restore it.
        let (stdin, run_id_owned) = {
            let processes = self.processes.lock().map_err(|e| e.to_string())?;
            let handle = processes.get(run_id).ok_or("Process not found")?;
            let mut stdin_guard = handle.stdin.lock().map_err(|e| e.to_string())?;

            if stdin_guard.is_none() {
                return Err("stdin not available".to_string());
            }

            (stdin_guard.take(), run_id.to_string())
        };

        if let Some(mut stdin) = stdin {
            use tokio::io::AsyncWriteExt;

            // Write the stream-json message directly — no additional wrapping.
            log::info!("send_to_process_async [{}]: {}", run_id, content);

            stdin.write_all(content.as_bytes()).await.map_err(|e| e.to_string())?;
            stdin.write_all(b"\n").await.map_err(|e| e.to_string())?;
            stdin.flush().await.map_err(|e| e.to_string())?;

            // Restore stdin so subsequent messages can be received.
            let processes = self.processes.lock().map_err(|e| e.to_string())?;
            if let Some(handle) = processes.get(&run_id_owned) {
                let mut stdin_guard = handle.stdin.lock().map_err(|e| e.to_string())?;
                *stdin_guard = Some(stdin);
            }

            return Ok(());
        }
        Err("stdin not available".to_string())
    }

    /// Cleanup finished processes
    #[allow(dead_code)]
    pub async fn cleanup_finished_processes(&self) -> Result<Vec<String>, String> {
        let mut finished_runs = Vec::new();
        let processes_lock = self.processes.clone();

        // First, identify finished processes
        {
            let processes = processes_lock.lock().map_err(|e| e.to_string())?;
            let run_ids: Vec<String> = processes.keys().cloned().collect();
            drop(processes);

            for run_id in run_ids {
                if !self.is_process_running(run_id.clone()).await? {
                    finished_runs.push(run_id);
                }
            }
        }

        // Then remove them from the registry
        {
            let mut processes = processes_lock.lock().map_err(|e| e.to_string())?;
            for run_id in &finished_runs {
                processes.remove(run_id);
            }
        }

        Ok(finished_runs)
    }

    /// 向进程发送 SIGINT 两次（模拟两次 ESC），用于中断 Claude 执行
    pub async fn send_interrupt(&self, run_id: &str) -> Result<bool, String> {
        let pid = {
            let processes = self.processes.lock().map_err(|e| e.to_string())?;
            if let Some(handle) = processes.get(run_id) {
                handle.info.pid
            } else {
                return Ok(false);
            }
        };

        std::process::Command::new("kill")
            .arg("-2")
            .arg(pid.to_string())
            .output()
            .map_err(|e| format!("Failed to send first SIGINT to PID {}: {}", pid, e))?;

        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

        std::process::Command::new("kill")
            .arg("-2")
            .arg(pid.to_string())
            .output()
            .map_err(|e| format!("Failed to send second SIGINT to PID {}: {}", pid, e))?;

        Ok(true)
    }

    /// 在进程退出后、unregister 之前，尝试获取退出码
    /// SIGINT/SIGKILL 信号终止时返回 None；正常退出返回 Some(0)
    pub fn try_get_exit_code(&self, run_id: &str) -> Option<i32> {
        let processes = self.processes.lock().ok()?;
        let handle = processes.get(run_id)?;
        let mut child_guard = handle.child.lock().ok()?;
        if let Some(child) = child_guard.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => status.code(),
                _ => None,
            }
        } else {
            None
        }
    }

    /// 供崩溃重启时读取进程元数据，仅对 TeammateAgent 类型有意义
    pub fn get_process_info(&self, run_id: &str) -> Option<RestartInfo> {
        let processes = self.processes.lock().ok()?;
        let handle = processes.get(run_id)?;
        match &handle.info.process_type {
            ProcessType::TeammateAgent { agent_id, .. } => Some(RestartInfo {
                agent_id: agent_id.clone(),
                project_path: handle.info.project_path.clone(),
                model: handle.info.model.clone(),
            }),
            _ => None,
        }
    }
}

impl Default for ProcessRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// has_teammate_busy: empty registry → false
    #[test]
    fn has_teammate_busy_empty() {
        let registry = ProcessRegistry::new();
        assert!(!registry.has_teammate_busy("pa-1").unwrap());
    }

    /// has_teammate_busy: main process (run_id = project_agent_id) registered → true
    #[test]
    fn has_teammate_busy_main_process() {
        let registry = ProcessRegistry::new();
        registry
            .register_sidecar_process(
                "pa-1".to_string(),
                "agent-1".to_string(),
                "Alice".to_string(),
                1000,
                "/tmp".to_string(),
                "".to_string(),
                "sonnet".to_string(),
            )
            .unwrap();
        assert!(registry.has_teammate_busy("pa-1").unwrap());
        assert!(!registry.has_teammate_busy("pa-2").unwrap());
    }

    /// has_teammate_busy: subagent (run_id = task:pa:task_id) registered → true for that project_agent_id
    #[test]
    fn has_teammate_busy_subagent() {
        let registry = ProcessRegistry::new();
        registry
            .register_sidecar_process(
                "task:pa-1:task-99".to_string(),
                "agent-1".to_string(),
                "Alice".to_string(),
                1001,
                "/tmp".to_string(),
                "".to_string(),
                "sonnet".to_string(),
            )
            .unwrap();
        assert!(registry.has_teammate_busy("pa-1").unwrap());
        assert!(!registry.has_teammate_busy("pa-2").unwrap());
    }

    /// has_teammate_busy: main + subagent for same pa → true; other pa false
    #[test]
    fn has_teammate_busy_main_and_subagent() {
        let registry = ProcessRegistry::new();
        registry
            .register_sidecar_process(
                "pa-1".to_string(),
                "agent-1".to_string(),
                "Alice".to_string(),
                1000,
                "/tmp".to_string(),
                "".to_string(),
                "sonnet".to_string(),
            )
            .unwrap();
        registry
            .register_sidecar_process(
                "task:pa-1:task-1".to_string(),
                "agent-1".to_string(),
                "Alice".to_string(),
                1001,
                "/tmp".to_string(),
                "".to_string(),
                "sonnet".to_string(),
            )
            .unwrap();
        assert!(registry.has_teammate_busy("pa-1").unwrap());
        assert!(!registry.has_teammate_busy("pa-2").unwrap());
    }

    #[test]
    fn build_tool_result_message_stream_json_shape() {
        let body = r#"{"questions":[],"answers":{}}"#;
        let s = build_tool_result_message("tool-use-id-7", body, false);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["type"], "user");
        assert_eq!(v["message"]["role"], "user");
        assert_eq!(v["message"]["content"][0]["type"], "tool_result");
        assert_eq!(v["message"]["content"][0]["tool_use_id"], "tool-use-id-7");
        assert_eq!(v["message"]["content"][0]["content"], body);
        assert_eq!(v["message"]["content"][0]["is_error"], false);
        assert_eq!(v["message"]["content"][1]["type"], "text");
        let followup = v["message"]["content"][1]["text"]
            .as_str()
            .expect("followup text");
        assert!(followup.contains("tool-use-id-7"));
        assert!(followup.contains("结构化 JSON"));
        assert!(followup.contains(body));
    }

    #[test]
    fn build_ask_user_question_followup_includes_tool_id_and_listed_answers() {
        let json = r#"{"questions":[{"question":"Q1"}],"answers":{"Q1":"A1"}}"#;
        let out = build_ask_user_question_followup_user_text("tid-42", json);
        assert!(out.contains("tid-42"));
        assert!(out.contains("Q1"));
        assert!(out.contains("A1"));
        assert!(out.contains("结构化 JSON"));
        assert!(out.contains(json));
    }

    #[test]
    fn build_ask_user_question_followup_non_json_appends_raw() {
        let raw = "not-json";
        let out = build_ask_user_question_followup_user_text("t1", raw);
        assert!(out.contains(raw));
    }
}

/// Global process registry state
pub struct ProcessRegistryState(pub Arc<ProcessRegistry>);

impl Default for ProcessRegistryState {
    fn default() -> Self {
        Self(Arc::new(ProcessRegistry::new()))
    }
}
