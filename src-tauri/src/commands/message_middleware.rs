use log::info;
use regex::Regex;
use rusqlite::{params, Connection};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::commands::message::Message;
use crate::process::ProcessRegistry;

/// Message types
#[derive(Debug, Clone)]
pub enum MessageType {
    /// User message from frontend
    User,
    /// Claude thinking output
    Thinking,
    /// Claude final response
    Response,
    /// Result summary after completion
    Result,
    /// Agent init message
    Init,
    /// Error output
    Error,
}

impl MessageType {
    pub fn as_str(&self) -> &str {
        match self {
            MessageType::User => "user",
            MessageType::Thinking => "thinking",
            MessageType::Response => "response",
            MessageType::Result => "result",
            MessageType::Init => "init",
            MessageType::Error => "error",
        }
    }
}

/// Message target types
#[derive(Debug, Clone)]
pub enum MessageTarget {
    /// Send to a project agent by name
    AgentName(String),
    /// Send directly to a process by run_id
    RunId(String),
}

/// Message middleware for unified message handling
pub struct MessageMiddleware {
    /// Database connection (Arc<Mutex<Connection>>)
    db: Arc<Mutex<Connection>>,
    /// Process registry
    registry: Arc<ProcessRegistry>,
}

impl MessageMiddleware {
    /// Create a new MessageMiddleware
    pub fn new(db: Arc<Mutex<Connection>>, registry: Arc<ProcessRegistry>) -> Self {
        Self { db, registry }
    }

    /// Parse message content and extract the target
    /// Supports two formats:
    /// - @username - send to project agent
    /// - @run_id:message - send directly to a running process
    pub fn parse_message_target(content: &str) -> Option<(MessageTarget, String)> {
        // First try to match @run_id:pattern (run_id followed by colon)
        // run_id is a UUID format
        let run_id_pattern = Regex::new(r"@([0-9a-f-]{36}):(.*)").ok()?;

        if let Some(caps) = run_id_pattern.captures(content) {
            let run_id = caps.get(1)?.as_str().to_string();
            let message = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
            return Some((MessageTarget::RunId(run_id), message));
        }

        // Then try @username pattern (alphanumeric and underscore)
        let username_pattern = Regex::new(r"@(\w+)").ok()?;

        if let Some(caps) = username_pattern.captures(content) {
            let username = caps.get(1)?.as_str().to_string();
            // Make sure it's not a run_id pattern that we already checked
            // If the username looks like a UUID, skip it
            if !username.contains('-') || username.len() != 36 {
                return Some((MessageTarget::AgentName(username), content.to_string()));
            }
        }

        None
    }

    /// Find agent by name in a specific project
    fn find_agent_by_name(
        &self,
        project_id: &str,
        agent_name: &str,
    ) -> Result<Option<(String, String)>, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT a.id, a.name
                 FROM agents a
                 INNER JOIN project_agents pa ON a.id = pa.agent_id
                 WHERE pa.project_id = ?1 AND a.name = ?2",
            )
            .map_err(|e| e.to_string())?;

        let result = stmt
            .query_row(params![project_id, agent_name], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .ok();

        Ok(result)
    }

    /// Get project path from project_id
    fn get_project_path(&self, project_id: &str) -> Result<String, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT working_dir FROM projects WHERE id = ?1")
            .map_err(|e| e.to_string())?;

        let result = stmt
            .query_row(params![project_id], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Project not found: {}", e))?;

        Ok(result)
    }

    /// Find agent by run_id in project_agents
    fn get_agent_info_by_run_id(
        &self,
        project_id: &str,
        run_id: &str,
    ) -> Result<(String, String, Option<String>, Option<String>), String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT pa.agent_id, a.name, a.icon, a.color
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1 AND pa.id = ?2",
            )
            .map_err(|e| e.to_string())?;

        stmt.query_row(params![project_id, run_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| format!("Agent not found for run_id: {}", e))
    }

    /// Save a message to database
    fn save_message(&self, message: &Message) -> Result<(), String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, json_content, message_type, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                message.id,
                message.project_id,
                message.sender_id,
                message.sender_name,
                message.target_id,
                message.target_name,
                message.content,
                message.json_content,
                message.message_type,
                message.created_at,
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Handle incoming message from frontend
    /// 1. Parse target (run_id / agent)
    /// 2. Build JSON using build_claude_message
    /// 3. Send to target process
    /// 4. Save to database
    ///
    /// Note: If the target agent is not running, it will be auto-started before the message is sent.
    pub async fn handle_incoming(
        &self,
        app: AppHandle,
        project_id: String,
        content: String,
        sender: String,
        sender_name: String,
    ) -> Result<Message, String> {
        info!(
            "MessageMiddleware::handle_incoming: project_id={}, sender={}, content={}",
            project_id, sender, content
        );

        // Step 1: Parse target from content
        let target_username = Self::parse_message_target(&content);

        // Step 2: Determine target agent (with lock)
        let (target_agent_id, target_agent_name, project_path, json_content) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;

            // Determine target agent
            let (agent_id, agent_name) = if let Some((MessageTarget::AgentName(username), _)) = &target_username {
                // Find agent by username in this project
                let mut stmt = conn
                    .prepare(
                        "SELECT a.id, a.name
                         FROM agents a
                         INNER JOIN project_agents pa ON a.id = pa.agent_id
                         WHERE pa.project_id = ?1 AND a.name = ?2",
                    )
                    .map_err(|e| e.to_string())?;

                let result = stmt
                    .query_row(params![&project_id, username], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .ok()
                    .ok_or_else(|| format!("Agent @{} not found in project", username))?;
                (result.0, Some(result.1))
            } else {
                // No @ mention, find TeamLead
                let mut stmt = conn
                    .prepare(
                        "SELECT a.id, a.name
                         FROM agents a
                         INNER JOIN project_agents pa ON a.id = pa.agent_id
                         WHERE pa.project_id = ?1 AND a.role_type = 'teamlead'",
                    )
                    .map_err(|e| e.to_string())?;

                let result = stmt
                    .query_row(params![&project_id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .ok()
                    .ok_or_else(|| "No TeamLead found in project".to_string())?;
                (result.0, Some(result.1))
            };

            // Get project path
            let mut stmt = conn
                .prepare("SELECT working_dir FROM projects WHERE id = ?1")
                .map_err(|e| e.to_string())?;

            let project_path: String = stmt
                .query_row(params![&project_id], |row| row.get::<_, String>(0))
                .map_err(|e| format!("Project not found: {}", e))?;

            // Build stream-json message for both sending to process and database storage.
            // build_user_message supports plain text and embedded images (@"..." syntax).
            // For tool results or complex multi-part content, callers should build the
            // serde_json content array themselves before calling this method.
            let json_content = crate::process::registry::build_user_message(&content);

            (agent_id, agent_name, project_path, json_content)
        };
        // Lock released here

        // Step 3: Find the target process, auto-starting it if needed
        let run_id = if let Some(id) = self.registry.find_teammate_run_id(&project_path, &target_agent_id) {
            id
        } else {
            info!(
                "Target agent {} is not running; auto-starting before handle_incoming",
                target_agent_id
            );

            // Look up project_agent_id (sync, guard dropped before any await)
            let project_agent_id = {
                let conn = self.db.lock().map_err(|e| e.to_string())?;
                let mut stmt = conn
                    .prepare(
                        "SELECT pa.id FROM project_agents pa \
                         WHERE pa.project_id = ?1 AND pa.agent_id = ?2 \
                         LIMIT 1",
                    )
                    .map_err(|e| e.to_string())?;
                stmt.query_row(
                    rusqlite::params![&project_id, &target_agent_id],
                    |row| row.get::<_, String>(0),
                )
                .map_err(|e| format!("project_agent_id not found: {}", e))?
            };

            let session_id = crate::commands::teammate::start_teammate_agent_core(
                app.clone(),
                project_agent_id,
                target_agent_id.clone(),
                project_path.clone(),
                project_id.clone(),
                None,
                self.db.clone(),
                self.registry.clone(),
            )
            .map_err(|e| format!("Failed to auto-start agent: {}", e))?;

            // Small delay to let Claude initialize its stdin reader
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;

            session_id
        };

        // json_content is already a valid stream-json string; send_to_process_async writes it as-is.
        if let Err(e) = self.registry
            .send_to_process_async(&run_id, &json_content)
            .await
        {
            return Err(format!("Failed to send message to agent: {}", e));
        }

        // Step 4: Save to database (acquire lock again)
        let message = Message {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.clone(),
            sender_id: sender.clone(),
            sender_name: sender_name.clone(),
            sender_avatar: None,
            sender_color: None,
            target_id: target_agent_id.clone(),
            target_name: target_agent_name.clone(),
            content: content.clone(),
            json_content: Some(json_content),
            message_type: MessageType::User.as_str().to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        self.save_message(&message)?;

        info!("Message sent successfully: {}", message.id);

        Ok(message)
    }

    /// Handle outgoing message from agent process
    /// 1. Parse message type (thinking/response/error)
    /// 2. Build structured JSON
    /// 3. Save to database
    /// 4. Detect @mention and forward
    /// 5. Push to frontend (skip system-init messages)
    pub async fn handle_outgoing(
        &self,
        app: AppHandle,
        run_id: String,
        project_id: String,
        output: String,
    ) -> Result<Option<Message>, String> {
        info!("MessageMiddleware::handle_outgoing: run_id={}", run_id);

        // Check if this is a message that should be saved but not emitted to frontend:
        // - system-init: agent initialization info
        // - result: statistics/summary after completion
        let should_skip_emit = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
            let msg_type = json.get("type").and_then(|v| v.as_str());
            let subtype = json.get("subtype").and_then(|v| v.as_str());

            // system-init: agent initialization
            (msg_type == Some("system") && subtype == Some("init"))
                // result: statistics after completion (has cost, duration, usage info)
                || msg_type == Some("result")
        } else {
            false
        };

        // Step 1: Parse message type from output
        let (message_type, content) = self.parse_agent_output(&output)?;

        // Step 2: Get agent info
        let (agent_id, agent_name, agent_icon, agent_color) =
            self.get_agent_info_by_run_id(&project_id, &run_id)?;

        // Step 3: Resolve actual target — if the response contains @mention, point to that agent
        let (target_id, target_name) = if matches!(message_type, MessageType::Response) {
            match Self::parse_message_target(&content) {
                Some((MessageTarget::AgentName(mention_name), _)) => {
                    match self.find_agent_by_name(&project_id, &mention_name) {
                        Ok(Some((mentioned_agent_id, mentioned_agent_name))) => {
                            (mentioned_agent_id, Some(mentioned_agent_name))
                        }
                        _ => ("user".to_string(), Some("You".to_string())),
                    }
                }
                Some((MessageTarget::RunId(ref rid), _)) => {
                    match self.get_agent_info_by_run_id(&project_id, rid) {
                        Ok((_, name, _, _)) => (rid.clone(), Some(name)),
                        _ => ("user".to_string(), Some("You".to_string())),
                    }
                }
                None => ("user".to_string(), Some("You".to_string())),
            }
        } else {
            ("user".to_string(), Some("You".to_string()))
        };

        // Step 4: Build message
        let message = Message {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.clone(),
            sender_id: agent_id,
            sender_name: agent_name,
            sender_avatar: agent_icon,
            sender_color: agent_color,
            target_id,
            target_name,
            content,
            json_content: Some(output.clone()),
            message_type: message_type.as_str().to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        // Step 5: Save to database
        self.save_message(&message)?;

        // Step 6: Check @mention and forward (if response)
        if matches!(message_type, MessageType::Response) {
            self.handle_mention_forward(app.clone(), &run_id, &project_id, &message.content).await?;
        }

        // Step 6b: Detect task completion / QA markers and trigger status transitions
        if matches!(message_type, MessageType::Response) {
            self.handle_task_markers(&app, &run_id, &project_id, &message.content).await;
        }

        // Step 6c: Auto-parse 【技术拆分】 format and create draft task cards
        if matches!(message_type, MessageType::Response) && message.content.contains("【技术拆分】") {
            match crate::commands::task_parser::parse_and_create_tasks_internal(
                &project_id,
                &message.id,
                &message.content,
                &self.db,
                &app,
            ) {
                Ok(count) if count > 0 => {
                    info!("Auto-parsed {} tasks from 【技术拆分】 message {}", count, message.id);
                }
                Ok(_) => {}
                Err(e) => {
                    log::warn!("Failed to auto-parse tasks from message {}: {}", message.id, e);
                }
            }
        }

        // Step 7: Emit to frontend (skip system-init and result messages - they are saved but not displayed)
        if !should_skip_emit {
            let _ = app.emit("new-message", &message);
        }

        info!(
            "Saved {} message: {} (emit: {})",
            message_type.as_str(),
            message.id,
            !should_skip_emit
        );

        Ok(Some(message))
    }

    /// Parse agent output to determine message type and content
    fn parse_agent_output(&self, output: &str) -> Result<(MessageType, String), String> {
        // Try to parse as JSON
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(output) {
            let msg_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("response");

            // Handle result type separately - it's a summary after completion
            if msg_type == "result" {
                let result_content = json.get("result").and_then(|v| v.as_str()).map(|s| s.to_string());
                return Ok((
                    MessageType::Result,
                    result_content.unwrap_or_else(|| output.to_string()),
                ));
            }

            // Handle system-init type - agent initialization info
            if msg_type == "system" && json.get("subtype").and_then(|v| v.as_str()) == Some("init") {
                return Ok((MessageType::Init, output.to_string()));
            }

            // Check for thinking content in two formats:
            // 1. {"type":"thinking", "thinking":"..."}
            // 2. {"type":"assistant", "message":{"content":[{"type":"thinking", "thinking":"..."}]}}
            let thinking_content = if msg_type == "thinking" {
                json.get("thinking").and_then(|v| v.as_str()).map(|s| s.to_string())
            } else if msg_type == "assistant" {
                if let Some(msg) = json.get("message") {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                        for item in content {
                            if item.get("type").and_then(|v| v.as_str()) == Some("thinking") {
                                if let Some(thinking) = item.get("thinking").and_then(|t| t.as_str()) {
                                    if !thinking.is_empty() {
                                        return Ok((MessageType::Thinking, thinking.to_string()));
                                    }
                                }
                            }
                        }
                    }
                }
                None
            } else {
                None
            };

            // Get response text content (only for assistant type)
            let response_content: Option<String> = if msg_type == "assistant" {
                if let Some(msg) = json.get("message") {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                        let mut result = None;
                        for item in content {
                            // Skip thinking blocks, get text blocks
                            if item.get("type").and_then(|v| v.as_str()) != Some("thinking") {
                                if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                                    if !text.is_empty() {
                                        result = Some(text.to_string());
                                        break;
                                    }
                                }
                            }
                        }
                        result
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            // Return thinking if available, otherwise response
            if let Some(text) = thinking_content {
                if !text.trim().is_empty() {
                    return Ok((MessageType::Thinking, text));
                }
            }

            if let Some(text) = response_content {
                if !text.trim().is_empty() {
                    return Ok((MessageType::Response, text));
                }
            }
        }

        // Fallback: treat as response
        Ok((MessageType::Response, output.to_string()))
    }

    /// Detect 【任务完成】/【QA通过】/【QA不通过】 markers in agent output and trigger
    /// the corresponding task status transitions.
    async fn handle_task_markers(
        &self,
        app: &AppHandle,
        run_id: &str,
        project_id: &str,
        content: &str,
    ) {
        if content.contains("【任务完成】") {
            self.on_task_completed(app, run_id, project_id, content).await;
        } else if content.contains("【QA通过】") {
            self.on_qa_passed(app, run_id, project_id, content).await;
        } else if content.contains("【QA不通过】") {
            self.on_qa_failed(app, run_id, project_id, content).await;
        }
    }

    /// Parse the JSON payload embedded after a marker like 【任务完成】.
    fn extract_marker_json<'a>(content: &'a str, marker: &str) -> Option<serde_json::Value> {
        let start = content.find(marker)?;
        let after = &content[start + marker.len()..];
        let trimmed = after.trim_start();
        serde_json::from_str::<serde_json::Value>(trimmed).ok().or_else(|| {
            // Try extracting JSON between first { and matching }
            let open = trimmed.find('{')?;
            let slice = &trimmed[open..];
            let mut depth = 0i32;
            for (i, ch) in slice.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return serde_json::from_str(&slice[..=i]).ok();
                        }
                    }
                    _ => {}
                }
            }
            None
        })
    }

    /// Find the in_progress task assigned to this agent (by project_agent_id = run_id).
    fn find_active_task(&self, run_id: &str, expected_status: &str) -> Option<(String, String)> {
        let conn = self.db.lock().ok()?;
        conn.query_row(
            "SELECT id, project_id FROM tasks
             WHERE assignee_project_agent_id = ?1 AND status = ?2
             LIMIT 1",
            params![run_id, expected_status],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .ok()
    }

    /// Agent output 【任务完成】 → in_progress → testing, clear assignee, store files_changed.
    async fn on_task_completed(&self, app: &AppHandle, run_id: &str, project_id: &str, content: &str) {
        let json = Self::extract_marker_json(content, "【任务完成】");
        let files_changed = json.as_ref()
            .and_then(|j| j.get("files_changed"))
            .and_then(|v| serde_json::to_string(v).ok());

        let task_info = self.find_active_task(run_id, "in_progress");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!("handle_task_markers: no in_progress task for run_id={}, skipping", run_id);
                return;
            }
        };

        {
            if let Ok(conn) = self.db.lock() {
                let _ = conn.execute(
                    "UPDATE tasks SET status = 'testing',
                     assignee_agent_id = NULL, assignee_project_agent_id = NULL,
                     assignee_agent_name = NULL, assignee_agent_icon = NULL,
                     touches_files = ?1
                     WHERE id = ?2",
                    params![&files_changed, &task_id],
                );
            }
        }

        info!("task_marker: task {} → testing (via 【任务完成】)", task_id);
        let _ = app.emit(
            &format!("task-changed:{}", task_project_id),
            serde_json::json!({"project_id": &task_project_id, "task_id": &task_id, "old_status": "in_progress", "new_status": "testing"}),
        );

        // Trigger QA auto-assignment
        let db_arc = self.db.clone();
        let registry_arc = self.registry.clone();
        let app_clone = app.clone();
        let pid = task_project_id.clone();
        tokio::spawn(async move {
            crate::commands::task_scheduler::try_auto_assign_tasks(pid, db_arc, registry_arc, app_clone).await;
        });
    }

    /// QA Agent output 【QA通过】 → testing → completed.
    async fn on_qa_passed(&self, app: &AppHandle, run_id: &str, _project_id: &str, _content: &str) {
        let task_info = self.find_active_task(run_id, "testing");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!("handle_task_markers: no testing task for run_id={} (QA通过), skipping", run_id);
                return;
            }
        };

        {
            if let Ok(conn) = self.db.lock() {
                let _ = conn.execute(
                    "UPDATE tasks SET status = 'completed', completed_at = CURRENT_TIMESTAMP,
                     assignee_agent_id = NULL, assignee_project_agent_id = NULL,
                     assignee_agent_name = NULL, assignee_agent_icon = NULL
                     WHERE id = ?1",
                    params![&task_id],
                );
            }
        }

        info!("task_marker: task {} → completed (via 【QA通过】)", task_id);
        let _ = app.emit(
            &format!("task-changed:{}", task_project_id),
            serde_json::json!({"project_id": &task_project_id, "task_id": &task_id, "old_status": "testing", "new_status": "completed"}),
        );
    }

    /// QA Agent output 【QA不通过】 → testing → open, qa_fail_count++, store qa_notes.
    async fn on_qa_failed(&self, app: &AppHandle, run_id: &str, _project_id: &str, content: &str) {
        let json = Self::extract_marker_json(content, "【QA不通过】");
        let qa_notes = json.as_ref()
            .and_then(|j| j.get("notes"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let task_info = self.find_active_task(run_id, "testing");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!("handle_task_markers: no testing task for run_id={} (QA不通过), skipping", run_id);
                return;
            }
        };

        {
            if let Ok(conn) = self.db.lock() {
                let _ = conn.execute(
                    "UPDATE tasks SET status = 'open',
                     qa_fail_count = qa_fail_count + 1,
                     qa_notes = ?1,
                     assignee_agent_id = NULL, assignee_project_agent_id = NULL,
                     assignee_agent_name = NULL, assignee_agent_icon = NULL
                     WHERE id = ?2",
                    params![&qa_notes, &task_id],
                );
            }
        }

        info!("task_marker: task {} → open (via 【QA不通过】, qa_notes={:?})", task_id, qa_notes);
        let _ = app.emit(
            &format!("task-changed:{}", task_project_id),
            serde_json::json!({"project_id": &task_project_id, "task_id": &task_id, "old_status": "testing", "new_status": "open"}),
        );

        // Trigger re-assignment
        let db_arc = self.db.clone();
        let registry_arc = self.registry.clone();
        let app_clone = app.clone();
        let pid = task_project_id.clone();
        tokio::spawn(async move {
            crate::commands::task_scheduler::try_auto_assign_tasks(pid, db_arc, registry_arc, app_clone).await;
        });
    }

    /// Handle @mention forwarding for agent responses.
    /// If the target agent is not running, it will be auto-started before the message is forwarded.
    async fn handle_mention_forward(
        &self,
        app: tauri::AppHandle,
        source_run_id: &str,
        project_id: &str,
        content: &str,
    ) -> Result<(), String> {
        if let Some((target, message)) = Self::parse_message_target(content) {
            let json_message = crate::process::registry::build_user_message(&message);
            match target {
                MessageTarget::RunId(target_run_id) => {
                    info!(
                        "Detected @run_id mention in output from {} to {}",
                        source_run_id, target_run_id
                    );
                    self.registry
                        .send_to_process_async(&target_run_id, &json_message)
                        .await?;
                }
                MessageTarget::AgentName(agent_name) => {
                    info!(
                        "Detected @agent mention in output from {} to @{}",
                        source_run_id, agent_name
                    );

                    if let Some((target_agent_id, _)) = self.find_agent_by_name(project_id, &agent_name)? {
                        let project_path = self.get_project_path(project_id)?;

                        if let Some(target_run_id) = self.registry.find_teammate_run_id(&project_path, &target_agent_id) {
                            info!(
                                "Forwarding @mention from {} to agent {} (run_id: {})",
                                source_run_id, agent_name, target_run_id
                            );
                            self.registry
                                .send_to_process_async(&target_run_id, &json_message)
                                .await?;
                        } else {
                            // Agent is not running — auto-start it, then forward the message.
                            info!(
                                "Agent @{} is not running; auto-starting before forwarding message",
                                agent_name
                            );

                            // Look up project_agent_id (sync, guard dropped before any await)
                            let project_agent_id = {
                                let conn = self.db.lock().map_err(|e| e.to_string())?;
                                let mut stmt = conn
                                    .prepare(
                                        "SELECT pa.id FROM project_agents pa \
                                         WHERE pa.project_id = ?1 AND pa.agent_id = ?2 \
                                         LIMIT 1",
                                    )
                                    .map_err(|e| e.to_string())?;
                                stmt.query_row(
                                    rusqlite::params![project_id, &target_agent_id],
                                    |row| row.get::<_, String>(0),
                                )
                                .map_err(|e| format!("project_agent_id not found for @{}: {}", agent_name, e))?
                            };

                            // Start the agent (sync function, no await needed)
                            match crate::commands::teammate::start_teammate_agent_core(
                                app.clone(),
                                project_agent_id,
                                target_agent_id.clone(),
                                project_path.clone(),
                                project_id.to_string(),
                                None,
                                self.db.clone(),
                                self.registry.clone(),
                            ) {
                                Ok(session_id) => {
                                    info!(
                                        "Auto-started agent @{} (session: {}); forwarding @mention message",
                                        agent_name, session_id
                                    );
                                    // Small delay to let Claude initialize stdin reader
                                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                                    if let Err(e) = self.registry
                                        .send_to_process_async(&session_id, &json_message)
                                        .await
                                    {
                                        log::warn!(
                                            "Auto-started @{} but failed to send message: {}",
                                            agent_name, e
                                        );
                                    }
                                }
                                Err(e) => {
                                    log::warn!(
                                        "Failed to auto-start agent @{}: {}",
                                        agent_name, e
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

/// Forward message to target by directly getting stdin handle.
/// `content` should be raw text; this function builds the stream-json wrapper.
pub async fn forward_to_target(
    target: MessageTarget,
    content: &str,
    registry: Arc<ProcessRegistry>,
) -> Result<(), String> {
    let json_message = crate::process::registry::build_user_message(content);
    match target {
        MessageTarget::RunId(run_id) => {
            info!("Forwarding message directly to run_id: {}", run_id);
            registry.send_to_process_async(&run_id, &json_message).await?;
            Ok(())
        }
        MessageTarget::AgentName(_) => {
            Err("Agent name forwarding requires database lookup".to_string())
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_run_id_target() {
        let content = "@550e8400-e29b-41d4-a716-446655440000:Hello, this is a message";
        let result = MessageMiddleware::parse_message_target(content);
        assert!(result.is_some());

        let (target, message) = result.unwrap();
        match target {
            MessageTarget::RunId(run_id) => {
                assert_eq!(run_id, "550e8400-e29b-41d4-a716-446655440000");
                assert_eq!(message, "Hello, this is a message");
            }
            _ => panic!("Expected RunId target"),
        }
    }

    #[test]
    fn test_parse_username_target() {
        let content = "@developer Please help me";
        let result = MessageMiddleware::parse_message_target(content);
        assert!(result.is_some());

        let (target, message) = result.unwrap();
        match target {
            MessageTarget::AgentName(name) => {
                assert_eq!(name, "developer");
                assert_eq!(message, "@developer Please help me");
            }
            _ => panic!("Expected AgentName target"),
        }
    }

    #[test]
    fn test_no_mention() {
        let content = "Just a regular message";
        let result = MessageMiddleware::parse_message_target(content);
        assert!(result.is_none());
    }
}
