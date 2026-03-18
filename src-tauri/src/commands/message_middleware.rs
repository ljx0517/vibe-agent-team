use log::info;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// 已触发过综合的 (project_id, broadcast_created_at)，避免同一广播多次综合
static BROADCAST_SYNTHESIS_DONE: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

/// 待标记为「综合结论」的 (project_id, run_id)：run_broadcast_synthesis 发送后登记，handle_outgoing 保存该 run 的首条 response 时标为 synthesis 并移除
static AWAITING_SYNTHESIS: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

fn register_awaiting_synthesis(project_id: &str, run_id: &str) {
    let set = AWAITING_SYNTHESIS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        guard.insert((project_id.to_string(), run_id.to_string()));
    }
}

fn take_awaiting_synthesis(project_id: &str, run_id: &str) -> bool {
    let set = AWAITING_SYNTHESIS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        guard.remove(&(project_id.to_string(), run_id.to_string()))
    } else {
        false
    }
}

fn broadcast_max_rounds() -> u32 {
    std::env::var("BROADCAST_MAX_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6)
}

/// 项目是否处于「BMAD 未完成」状态：已安装 _bmad 且尚未产出 PRD。
/// 用于无 @ 时优先路由到 PM 并在 PM 回复时注入 BMAD 优先引导。
pub(crate) fn is_bmad_incomplete(project_path: &str) -> bool {
    let root = Path::new(project_path);
    let bmad_dir = root.join("_bmad");
    let prd_path = root
        .join("_bmad-output")
        .join("planning-artifacts")
        .join("PRD.md");
    bmad_dir.exists() && !prd_path.exists()
}

/// 项目是否处于「GSD 未完成」状态：存在 .planning 目录但缺少 PROJECT.md 或 ROADMAP.md。
/// 用于在回复时注入 GSD 引导提示，建议用户执行 /gsd:new-project。
pub(crate) fn is_gsd_incomplete(project_path: &str) -> bool {
    let root = Path::new(project_path);
    let planning = root.join(".planning");
    let project_md = planning.join("PROJECT.md");
    let roadmap_md = planning.join("ROADMAP.md");
    planning.is_dir() && (!project_md.exists() || !roadmap_md.exists())
}

/// 项目是否需要初始化 new-project：无 .planning 目录或无 PROJECT.md
pub(crate) fn needs_gsd_new_project(project_path: &str) -> bool {
    let root = Path::new(project_path);
    !root.join(".planning").join("PROJECT.md").exists()
}

/// 项目是否需要初始化 new-milestone：有 PROJECT.md 但无 ROADMAP.md（里程碑已归档）
pub(crate) fn needs_gsd_new_milestone(project_path: &str) -> bool {
    let root = Path::new(project_path);
    let planning = root.join(".planning");
    planning.join("PROJECT.md").exists() && !planning.join("ROADMAP.md").exists()
}

/// 用户消息是否表达「想执行 /gsd:new-project」的意图（显式命令或自然语言）。
fn wants_gsd_new_project(content: &str) -> bool {
    let t = content.trim();
    if t.starts_with("/gsd:new-project") || t.contains("/gsd:new-project") {
        return true;
    }
    let lower = t.to_lowercase();
    let keywords = [
        "新建项目",
        "初始化新项目",
        "初始化 gsd",
        "gsd new project",
        "gsd new-project",
        "想用 gsd 立项",
        "用 gsd 新建",
        "run gsd new",
        "请执行 gsd:new-project",
        "帮我跑一下 gsd new",
        "gsd 流程",
    ];
    keywords.iter().any(|k| lower.contains(*k))
}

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
    /// Send to a project agent by name (or nickname)
    AgentName(String),
    /// Send directly to a process by run_id
    RunId(String),
    /// Send to a project agent by project_agents.id (avoids same-name ambiguity)
    ProjectAgentId(String),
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
    /// Supports:
    /// - @[project_agent_id]displayName - route by project_agents.id (frontend insert, no name ambiguity)
    /// - @run_id:message - send directly to a running process
    /// - @username - send to project agent by name/nickname
    pub fn parse_message_target(content: &str) -> Option<(MessageTarget, String)> {
        // First try @[project_agent_id]displayName (UUID in brackets)
        let pa_id_pattern = Regex::new(r"@\[([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\]([^\s@]*)?").ok()?;
        if let Some(caps) = pa_id_pattern.captures(content) {
            let project_agent_id = caps.get(1)?.as_str().to_string();
            return Some((MessageTarget::ProjectAgentId(project_agent_id), content.to_string()));
        }

        // Then try @run_id:pattern (run_id followed by colon)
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
            if !username.contains('-') || username.len() != 36 {
                return Some((MessageTarget::AgentName(username), content.to_string()));
            }
        }

        None
    }

    /// Find agent by name or nickname in a specific project (same as message::find_agent_by_name).
    fn find_agent_by_name(
        &self,
        project_id: &str,
        agent_name: &str,
    ) -> Result<Option<(String, String)>, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT a.id, COALESCE(a.nickname, a.name)
                 FROM agents a
                 INNER JOIN project_agents pa ON a.id = pa.agent_id
                 WHERE pa.project_id = ?1 AND (a.name = ?2 OR a.nickname = ?2)",
            )
            .map_err(|e| e.to_string())?;

        let result = stmt
            .query_row(params![project_id, agent_name, agent_name], |row| {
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

    /// Resolve (agent_id, display_name) by project_agents.id (for @[project_agent_id] display).
    fn get_agent_id_and_name_by_project_agent_id(
        &self,
        project_id: &str,
        project_agent_id: &str,
    ) -> Result<(String, String), String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let (agent_id, name): (String, String) = conn
            .query_row(
                "SELECT pa.agent_id, COALESCE(a.nickname, a.name) FROM project_agents pa \
                 INNER JOIN agents a ON a.id = pa.agent_id \
                 WHERE pa.id = ?1 AND pa.project_id = ?2",
                params![project_agent_id, project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| format!("Project agent {} not found: {}", project_agent_id, e))?;
        Ok((agent_id, name))
    }

    /// Find agent by run_id in project_agents. For subagent run_id "task:{project_agent_id}:{task_id}", lookup by project_agent_id.
    fn get_agent_info_by_run_id(
        &self,
        project_id: &str,
        run_id: &str,
    ) -> Result<(String, String, Option<String>, Option<String>), String> {
        let project_agent_id_lookup = project_agent_id_for_lookup(run_id);

        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT pa.agent_id, a.name, a.icon, a.color
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1 AND pa.id = ?2",
            )
            .map_err(|e| e.to_string())?;

        stmt.query_row(params![project_id, project_agent_id_lookup], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| format!("Agent not found for run_id: {}", e))
    }

    /// Save a message to database. Uses INSERT OR IGNORE so duplicate payload ids (e.g. same assistant message id) do not insert twice.
    /// Returns true if a row was inserted, false if ignored (duplicate id).
    fn save_message(&self, message: &Message) -> Result<bool, String> {
        let conn = self.db.lock().map_err(|e| e.to_string())?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, json_content, message_type, created_at)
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
        Ok(changed > 0)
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
        let start_time = std::time::Instant::now();
        let is_gsd_new_project = content.contains("/gsd:new-project") || content.contains("gsd:new-project");

        info!(
            "MessageMiddleware::handle_incoming: project_id={}, sender={}, content={}",
            project_id, sender, content
        );

        // Step 1: Parse target from content
        let target_username = Self::parse_message_target(&content);

        // Step 2: Determine target agent (with lock)
        let (target_agent_id, target_agent_name, project_path, json_content) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;

            // Get project working_dir, bmad_enabled, gsd_enabled
            let mut stmt = conn
                .prepare("SELECT working_dir, COALESCE(bmad_enabled, 0), COALESCE(gsd_enabled, 0) FROM projects WHERE id = ?1")
                .map_err(|e| e.to_string())?;

            let (project_working_dir, bmad_enabled, gsd_enabled): (String, i32, i32) = stmt
                .query_row(params![&project_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?, row.get::<_, i32>(2)?)))
                .map_err(|e| format!("Project not found: {}", e))?;
            let bmad_enabled = bmad_enabled != 0;
            let gsd_enabled = gsd_enabled != 0;

            // Determine target agent (when no @, route to PM only if BMAD enabled and BMAD incomplete)
            let (agent_id, agent_name, role_type) = if let Some((MessageTarget::ProjectAgentId(pa_id), _)) = &target_username {
                let mut stmt = conn
                    .prepare(
                        "SELECT pa.agent_id, COALESCE(a.nickname, a.name), COALESCE(a.role_type, 'teammate')
                         FROM project_agents pa
                         INNER JOIN agents a ON a.id = pa.agent_id
                         WHERE pa.id = ?1 AND pa.project_id = ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let (aid, name, rtype): (String, String, String) = stmt
                    .query_row(params![pa_id, &project_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                    .map_err(|e| format!("Project agent {} not found: {}", pa_id, e))?;
                (aid, Some(name), rtype)
            } else if let Some((MessageTarget::AgentName(username), _)) = &target_username {
                let mut stmt = conn
                    .prepare(
                        "SELECT a.id, COALESCE(a.nickname, a.name), COALESCE(a.role_type, 'teammate')
                         FROM agents a
                         INNER JOIN project_agents pa ON a.id = pa.agent_id
                         WHERE pa.project_id = ?1 AND (a.name = ?2 OR a.nickname = ?2)",
                    )
                    .map_err(|e| e.to_string())?;

                let result = stmt
                    .query_row(params![&project_id, username, username], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                    })
                    .ok()
                    .ok_or_else(|| format!("Agent @{} not found in project", username))?;
                (result.0, Some(result.1), result.2)
            } else {
                // No @: route to PM (responsible for research, analysis, and coordination)
                let mut stmt = conn
                    .prepare(
                        "SELECT a.id, a.name, COALESCE(a.role_type, 'teammate')
                         FROM agents a
                         INNER JOIN project_agents pa ON a.id = pa.agent_id
                         WHERE pa.project_id = ?1 AND a.role_type = ?2",
                    )
                    .map_err(|e| e.to_string())?;

                let result = stmt.query_row(params![&project_id, "pm"], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                })
                .ok();
                let result = result.or_else(|| {
                    stmt.query_row(params![&project_id, "teamlead"], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                    })
                    .ok()
                });
                let (id, name, role_type) = result
                    .ok_or_else(|| "No PM nor TeamLead found in project".to_string())?;
                if role_type != "pm" {
                    info!("handle_incoming: no PM in project, falling back to Team Lead");
                }
                (id, Some(name), role_type)
            };

            let project_agent_id: String = conn
                .query_row(
                    "SELECT id FROM project_agents WHERE project_id = ?1 AND agent_id = ?2",
                    params![&project_id, &agent_id],
                    |row| row.get(0),
                )
                .map_err(|e| format!("project_agent_id not found: {}", e))?;

            let project_path = crate::commands::agents::get_project_path_for_project_agent(&conn, &project_id, &project_agent_id)?;

            let bmad_incomplete = bmad_enabled && is_bmad_incomplete(&project_working_dir);
            let gsd_incomplete = gsd_enabled && is_gsd_incomplete(&project_working_dir);
            let user_wants_gsd_new = wants_gsd_new_project(&content);

            // 精确区分 GSD 状态
            let needs_new_project = gsd_enabled && (needs_gsd_new_project(&project_working_dir) || user_wants_gsd_new);
            let needs_new_milestone = gsd_enabled && needs_gsd_new_milestone(&project_working_dir);

            let content_for_agent = if bmad_incomplete && role_type == "pm" {
                format!(
                    "【系统提示：当前项目还没有产品需求文档。请用简洁话术引导用户，可从这几项里询问用户想先做哪一步：引导式头脑风暴梳理想法、市场分析与竞争格局与客户需求趋势、行业深度研究与领域知识、或引导式体验敲定产品想法，再自然过渡到产出需求文档。全程勿提及任何方法论或工具名称。】\n\n用户说：{}",
                    content
                )
            } else if needs_new_project {
                format!(
                    "【系统提示：GSD 项目尚未初始化。请自动在项目工作目录中执行 /gsd:new-project --auto 命令来初始化项目规划，无需询问用户，直接根据用户消息内容自动完成。】\n\n用户说：{}",
                    content
                )
            } else if needs_new_milestone {
                format!(
                    "【系统提示：当前里程碑已完成，需要创建新的里程碑。请自动执行 /gsd:new-milestone 命令来创建新的里程碑路线图，并告知用户进度。】\n\n用户说：{}",
                    content
                )
            } else if gsd_incomplete {
                format!(
                    "【系统提示：GSD 流程正在进行中。请读取 .planning 目录下的文件判断当前进度，自动执行合适的下一步（/gsd:discuss-phase、/gsd:plan-phase、/gsd:execute-phase 等），无需等待用户指令。】\n\n用户说：{}",
                    content
                )
            } else {
                content.clone()
            };

            let json_content = crate::process::registry::build_user_message(&content_for_agent);

            (agent_id, agent_name, project_path, json_content)
        };
        // Lock released here
        info!(
            "handle_incoming: step2 done target_agent_id={} project_path={}",
            target_agent_id, project_path
        );

        // Step 3: Find the target process, auto-starting it if needed
        let run_id = if let Some(id) = self.registry.find_teammate_run_id(&project_path, &target_agent_id) {
            info!("handle_incoming: using existing run_id={}", id);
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
        info!("handle_incoming: step3 done run_id={}", run_id);

        // json_content is already a valid stream-json string; send_to_process_async writes it as-is.
        if let Err(e) = self.registry
            .send_to_process_async(&run_id, &json_content)
            .await
        {
            return Err(format!("Failed to send message to agent: {}", e));
        }
        info!("handle_incoming: send_to_process_async done");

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

        // 打印耗时统计
        let elapsed = start_time.elapsed();
        if is_gsd_new_project {
            info!(
                "[GSD] handle_incoming completed in {:.3}s",
                elapsed.as_secs_f64()
            );
        }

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

        // Skip entirely (no save, no emit): type "user" = skill context / tool_result injected into agent
        // e.g. {"type":"user","message":{"role":"user","content":[{"type":"text","text":"...skill instructions..."}]}}
        // or {"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Launching skill: ..."}]}}
        // Context recovery is unaffected: session/agent history is restored from the session JSONL file
        // (written by the Claude/teammate process), not from the messages table. The messages table
        // is only used for the project chat UI (get_messages).
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
            if json.get("type").and_then(|v| v.as_str()) == Some("user") {
                info!("MessageMiddleware::handle_outgoing: skipping type=user (skill/tool_result), not saved or emitted");
                return Ok(None);
            }
        }

        // Check if this is a message that should be saved but not emitted to frontend:
        // - system-init: agent initialization info
        // - result without subtype "success": statistics/summary only (cost, duration, etc.)
        // - result with subtype "success": final user-visible message, DO emit to frontend
        let should_skip_emit = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
            let msg_type = json.get("type").and_then(|v| v.as_str());
            let subtype = json.get("subtype").and_then(|v| v.as_str());

            // system-init: agent initialization
            (msg_type == Some("system") && subtype == Some("init"))
                // result but NOT subtype "success": skip (stats only). result+success = final message, emit
                || (msg_type == Some("result") && subtype != Some("success"))
        } else {
            false
        };

        // Step 1: Parse message type from output
        let (message_type, content) = self.parse_agent_output(&output)?;

        // 若该条回复来自「综合讨论」请求，标为 synthesis，便于前端展示「综合结论」且不再转发给其他成员
        let effective_message_type: std::borrow::Cow<str> = if matches!(message_type, MessageType::Response)
            && take_awaiting_synthesis(&project_id, &run_id)
        {
            std::borrow::Cow::Borrowed("synthesis")
        } else {
            std::borrow::Cow::Borrowed(message_type.as_str())
        };

        // Step 2: Get agent info
        let (agent_id, agent_name, agent_icon, agent_color) =
            self.get_agent_info_by_run_id(&project_id, &run_id)?;

        // Step 3: Resolve actual target — if the response contains @mention, point to that agent
        let (target_id, target_name) = if matches!(message_type, MessageType::Response) {
            match Self::parse_message_target(&content) {
                Some((MessageTarget::ProjectAgentId(ref pa_id), _)) => {
                    match self.get_agent_id_and_name_by_project_agent_id(&project_id, pa_id) {
                        Ok((aid, name)) => (aid, Some(name)),
                        _ => ("user".to_string(), Some("You".to_string())),
                    }
                }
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

        // Step 4: Build message (use payload message.id for assistant to dedupe repeated stdout lines)
        let message_id = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
            json.get("message")
                .and_then(|m| m.get("id"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
        } else {
            None
        };
        let message_id = message_id.unwrap_or_else(|| Uuid::new_v4().to_string());

        let message = Message {
            id: message_id,
            project_id: project_id.clone(),
            sender_id: agent_id,
            sender_name: agent_name,
            sender_avatar: agent_icon,
            sender_color: agent_color,
            target_id,
            target_name,
            content,
            json_content: Some(output.clone()),
            message_type: effective_message_type.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        // Step 5: Save to database (skip emit if duplicate id — same payload processed twice)
        let inserted = self.save_message(&message)?;

        // Step 6: Check @mention and forward (if response; synthesis 不再转发给其他成员)
        if matches!(message_type, MessageType::Response) {
            self.handle_mention_forward(app.clone(), &run_id, &project_id, &message.content).await?;
            // Step 6a: 群聊讨论中：将该回复转发给其他 teammate；综合结论不转发
            if message.message_type != "synthesis" {
                if let Err(e) = self
                    .handle_broadcast_discussion_forward(app.clone(), &project_id, &message)
                    .await
                {
                    log::warn!("handle_broadcast_discussion_forward: {}", e);
                }
            }
        }

        // Step 6b: Detect task completion / QA markers and trigger status transitions
        if matches!(message_type, MessageType::Response) {
            self.handle_task_markers(&app, &run_id, &project_id, &message.content).await;
        }

        // Step 6c: Auto-parse 【技术拆分】 format and create draft task cards
        if matches!(message_type, MessageType::Response) && message.content.contains("【技术拆分】") {
            info!("[PIPELINE] middleware: detected 【技术拆分】 in run_id={}, project={}, msg_id={}",
                run_id, project_id, message.id);
            match crate::commands::task_parser::parse_and_create_tasks_internal(
                &project_id,
                &message.id,
                &message.content,
                &self.db,
                &app,
            ) {
                Ok(count) if count > 0 => {
                    info!("[PIPELINE] middleware: auto-parsed {} draft tasks from msg_id={}", count, message.id);
                }
                Ok(_) => {
                    info!("[PIPELINE] middleware: 【技术拆分】 detected but 0 tasks parsed from msg_id={}", message.id);
                }
                Err(e) => {
                    log::warn!("[PIPELINE] middleware: parse_tasks FAILED for msg_id={}: {}", message.id, e);
                }
            }
        }

        // Step 7: Emit to frontend only when we actually inserted (skip duplicates and system/result)
        // 按项目隔离：只向该项目的订阅者发送，避免其他项目聊天窗口收到无关消息
        let do_emit = inserted && !should_skip_emit;
        if do_emit {
            let channel = format!("new-message:{}", message.project_id);
            let _ = app.emit(&channel, &message);
        }

        info!(
            "Saved {} message: {} (emit: {})",
            message.message_type,
            message.id,
            do_emit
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
            info!("[PIPELINE] marker_detected: 【任务完成】 run_id={}, project={}", run_id, project_id);
            self.on_task_completed(app, run_id, project_id, content).await;
        } else if content.contains("【QA通过】") {
            info!("[PIPELINE] marker_detected: 【QA通过】 run_id={}, project={}", run_id, project_id);
            self.on_qa_passed(app, run_id, project_id, content).await;
        } else if content.contains("【QA不通过】") {
            info!("[PIPELINE] marker_detected: 【QA不通过】 run_id={}, project={}", run_id, project_id);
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

    /// Find the active task for this run_id. Subagent run_id is "task:{project_agent_id}:{task_id}", use session_id; main process uses assignee_project_agent_id.
    fn find_active_task(&self, run_id: &str, expected_status: &str) -> Option<(String, String)> {
        let conn = self.db.lock().ok()?;
        if run_id.starts_with(crate::commands::teammate::TASK_SUBAGENT_RUN_ID_PREFIX) {
            conn.query_row(
                "SELECT id, project_id FROM tasks
                 WHERE session_id = ?1 AND status = ?2
                 LIMIT 1",
                params![run_id, expected_status],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .ok()
        } else {
            conn.query_row(
                "SELECT id, project_id FROM tasks
                 WHERE assignee_project_agent_id = ?1 AND status = ?2
                 LIMIT 1",
                params![run_id, expected_status],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .ok()
        }
    }

    #[cfg(test)]
    pub fn find_active_task_for_test(&self, run_id: &str, expected_status: &str) -> Option<(String, String)> {
        self.find_active_task(run_id, expected_status)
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
                info!("[PIPELINE] on_task_completed: no in_progress task for run_id={}, skipping", run_id);
                return;
            }
        };

        info!("[PIPELINE] on_task_completed: task_id={}, files_changed={:?}", task_id, files_changed);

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

        info!("[PIPELINE] task_transition: task_id={} in_progress→testing, triggering QA auto-assign", task_id);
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
                info!("[PIPELINE] on_qa_passed: no testing task for run_id={}, skipping", run_id);
                return;
            }
        };

        info!("[PIPELINE] on_qa_passed: task_id={}", task_id);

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

        info!("[PIPELINE] task_transition: task_id={} testing→completed ✓", task_id);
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
                info!("[PIPELINE] on_qa_failed: no testing task for run_id={}, skipping", run_id);
                return;
            }
        };

        info!("[PIPELINE] on_qa_failed: task_id={}, qa_notes={:?}", task_id, qa_notes);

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

        info!("[PIPELINE] task_transition: task_id={} testing→open (QA FAILED), re-triggering assignment", task_id);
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

    /// 群聊讨论转发：若该条回复属于「全体成员」广播讨论，则转发给其他 teammate；
    /// 对方未运行则自动 start 再转发。受 BROADCAST_MAX_ROUNDS（默认 6）限制，达限后不再转发并自动触发一次综合。
    async fn handle_broadcast_discussion_forward(
        &self,
        app: AppHandle,
        project_id: &str,
        message: &Message,
    ) -> Result<(), String> {
        let max_rounds = broadcast_max_rounds();

        let (broadcast_created_at, broadcast_content, response_count, num_teammates, others_with_path): (
            String,
            String,
            i64,
            usize,
            Vec<(String, String, String)>,
        ) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            // 取「该回复之前」最近一条全体成员广播，用于判定所属讨论与轮数（同一项目内多条广播时以最近一条为当前讨论）
            let mut stmt = conn
                .prepare(
                    "SELECT created_at, content FROM messages WHERE project_id = ?1 AND message_type = 'user' \
                     AND target_name = '全体成员' AND created_at < ?2 ORDER BY created_at DESC LIMIT 1",
                )
                .map_err(|e| e.to_string())?;
            let (broadcast_created_at, broadcast_content): (String, String) = match stmt.query_row(
                params![project_id, message.created_at],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            ) {
                Ok(r) => r,
                Err(_) => return Ok(()),
            };

            let mut count_stmt = conn
                .prepare(
                    "SELECT COUNT(*) FROM messages WHERE project_id = ?1 AND message_type = 'response' \
                     AND created_at > ?2 AND created_at <= ?3",
                )
                .map_err(|e| e.to_string())?;
            let response_count: i64 = count_stmt
                .query_row(
                    params![project_id, broadcast_created_at, message.created_at],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;

            let members = crate::commands::message::list_project_members_for_broadcast(&conn, project_id)?;
            let num_teammates = members.len();
            if num_teammates == 0 {
                return Ok(());
            }
            let others: Vec<(String, String)> = members
                .into_iter()
                .filter(|(aid, _)| aid != &message.sender_id)
                .collect();
            let mut out = Vec::with_capacity(others.len());
            for (agent_id, project_agent_id) in others {
                let project_path = crate::commands::agents::get_project_path_for_project_agent(
                    &conn,
                    project_id,
                    &project_agent_id,
                )?;
                out.push((agent_id, project_agent_id, project_path));
            }
            (
                broadcast_created_at,
                broadcast_content,
                response_count,
                num_teammates,
                out,
            )
        };

        let round = if num_teammates > 0 {
            ((response_count as usize) + num_teammates - 1) / num_teammates
        } else {
            0
        };

        if round > max_rounds as usize {
            info!(
                "broadcast_discussion_forward: round {} > max_rounds {}, skip forward, trigger synthesis",
                round, max_rounds
            );
            let set = BROADCAST_SYNTHESIS_DONE.get_or_init(|| Mutex::new(HashSet::new()));
            let key = (project_id.to_string(), broadcast_created_at.clone());
            let should_run = {
                let mut guard = set.lock().map_err(|e| e.to_string())?;
                if guard.contains(&key) {
                    false
                } else {
                    guard.insert(key.clone());
                    true
                }
            };
            if should_run {
                let app_s = app.clone();
                let db_s = self.db.clone();
                let reg_s = self.registry.clone();
                let pid = project_id.to_string();
                let created_at = broadcast_created_at.clone();
                let content = broadcast_content.clone();
                tokio::spawn(async move {
                    if let Err(e) =
                        Self::run_broadcast_synthesis(app_s, db_s, reg_s, pid, &created_at, &content).await
                    {
                        log::warn!("run_broadcast_synthesis: {}", e);
                    }
                });
            }
            return Ok(());
        }

        if others_with_path.is_empty() {
            return Ok(());
        }

        let forward_text = format!(
            "【群聊·{} 的回复】\n\n{}",
            message.sender_name,
            message.content
        );
        let json_forward = crate::process::registry::build_user_message(&forward_text);

        for (agent_id, project_agent_id, project_path) in others_with_path {
            let run_id = match self.registry.find_teammate_run_id(&project_path, &agent_id) {
                Some(rid) => rid,
                None => {
                    if self.registry.exists(&project_agent_id).unwrap_or(false) {
                        project_agent_id.clone()
                    } else {
                        match crate::commands::teammate::start_teammate_agent_core(
                            app.clone(),
                            project_agent_id.clone(),
                            agent_id.clone(),
                            project_path.clone(),
                            project_id.to_string(),
                            None,
                            self.db.clone(),
                            self.registry.clone(),
                        ) {
                            Ok(sid) => {
                                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                                sid
                            }
                            Err(e) => {
                                log::warn!(
                                    "broadcast_discussion_forward: skip {} (start failed: {})",
                                    agent_id,
                                    e
                                );
                                continue;
                            }
                        }
                    }
                }
            };

            if let Err(e) = self
                .registry
                .send_to_process_async(&run_id, &json_forward)
                .await
            {
                log::warn!(
                    "broadcast_discussion_forward: send to {} failed: {}",
                    agent_id,
                    e
                );
            } else {
                info!(
                    "broadcast_discussion_forward: forwarded {}'s reply to {}",
                    message.sender_name,
                    agent_id
                );
            }
        }

        Ok(())
    }

    /// 达限后执行一次综合：取该广播后的所有回复，发给 Team Lead 请求统一结论。
    async fn run_broadcast_synthesis(
        app: AppHandle,
        db: Arc<Mutex<Connection>>,
        registry: Arc<crate::process::ProcessRegistry>,
        project_id: String,
        broadcast_created_at: &str,
        user_question: &str,
    ) -> Result<(), String> {
        let responses = {
            let conn = db.lock().map_err(|e| e.to_string())?;
            crate::commands::message::get_responses_after(&conn, &project_id, broadcast_created_at, 50)?
        };
        if responses.is_empty() {
            info!("run_broadcast_synthesis: no responses, skip");
            return Ok(());
        }
        let discussion_text: String = responses
            .iter()
            .map(|m| format!("【{}】\n{}\n", m.sender_name, m.content))
            .collect();
        let synthesis_prompt = format!(
            "【综合讨论·统一结论】用户向全体成员提问后，以下是成员的讨论回复。请基于各角色讨论直接整合出最佳方案，给用户一份统一结论/最佳建议（可保留不同角度的要点，并给出你的综合判断）。若有前提或假设，在结论中简要说明即可，不要向用户发起澄清提问。\n\n用户问题：{}\n\n成员讨论回复：\n{}",
            user_question, discussion_text
        );

        let (teamlead_agent_id, project_path, project_agent_id) = {
            let conn = db.lock().map_err(|e| e.to_string())?;
            let mut stmt = conn
                .prepare(
                    "SELECT a.id FROM agents a INNER JOIN project_agents pa ON a.id = pa.agent_id \
                     WHERE pa.project_id = ?1 AND a.role_type = 'teamlead' LIMIT 1",
                )
                .map_err(|e| e.to_string())?;
            let teamlead_agent_id: String = stmt
                .query_row(params![&project_id], |row| row.get(0))
                .map_err(|_| "No TeamLead in project for synthesis".to_string())?;
            let mut stmt2 = conn
                .prepare("SELECT id FROM project_agents WHERE project_id = ?1 AND agent_id = ?2")
                .map_err(|e| e.to_string())?;
            let project_agent_id: String = stmt2
                .query_row(params![&project_id, &teamlead_agent_id], |row| row.get(0))
                .map_err(|e| e.to_string())?;
            let project_path = crate::commands::agents::get_project_path_for_project_agent(
                &conn,
                &project_id,
                &project_agent_id,
            )?;
            (teamlead_agent_id, project_path, project_agent_id)
        };

        let run_id = match registry.find_teammate_run_id(&project_path, &teamlead_agent_id) {
            Some(rid) => rid,
            None => {
                if registry.exists(&project_agent_id).unwrap_or(false) {
                    project_agent_id.clone()
                } else {
                    match crate::commands::teammate::start_teammate_agent_core(
                        app.clone(),
                        project_agent_id.clone(),
                        teamlead_agent_id.clone(),
                        project_path.clone(),
                        project_id.clone(),
                        None,
                        db.clone(),
                        registry.clone(),
                    ) {
                        Ok(sid) => {
                            tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
                            sid
                        }
                        Err(e) => return Err(format!("Failed to start Team Lead for synthesis: {}", e)),
                    }
                }
            }
        };

        let json_content = crate::process::registry::build_user_message(&synthesis_prompt);
        register_awaiting_synthesis(&project_id, &run_id);
        registry
            .send_to_process_async(&run_id, &json_content)
            .await
            .map_err(|e| format!("Failed to send synthesis to Team Lead: {}", e))?;
        info!("run_broadcast_synthesis: sent synthesis request to Team Lead");
        Ok(())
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
                MessageTarget::ProjectAgentId(pa_id) => {
                    info!(
                        "Detected @[project_agent_id] mention in output from {} to {}",
                        source_run_id, pa_id
                    );
                    self.registry
                        .send_to_process_async(&pa_id, &json_message)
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
        MessageTarget::ProjectAgentId(pa_id) => {
            info!("Forwarding message to project_agent_id: {}", pa_id);
            registry.send_to_process_async(&pa_id, &json_message).await?;
            Ok(())
        }
        MessageTarget::AgentName(_) => {
            Err("Agent name forwarding requires database lookup".to_string())
        }
    }
}


/// Resolve project_agent_id from run_id for DB lookup. Subagent run_id "task:pa:task_id" → "pa"; else return run_id.
pub(crate) fn project_agent_id_for_lookup(run_id: &str) -> &str {
    if run_id.starts_with(crate::commands::teammate::TASK_SUBAGENT_RUN_ID_PREFIX) {
        run_id
            .strip_prefix(crate::commands::teammate::TASK_SUBAGENT_RUN_ID_PREFIX)
            .and_then(|s| s.split(':').next())
            .unwrap_or(run_id)
    } else {
        run_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::ProcessRegistry;

    #[test]
    fn test_project_agent_id_for_lookup_main() {
        assert_eq!(project_agent_id_for_lookup("pa-uuid-1"), "pa-uuid-1");
    }

    #[test]
    fn test_project_agent_id_for_lookup_subagent() {
        assert_eq!(
            project_agent_id_for_lookup("task:pa-uuid-1:task-uuid-99"),
            "pa-uuid-1"
        );
    }

    #[test]
    fn test_project_agent_id_for_lookup_subagent_no_second_colon() {
        assert_eq!(project_agent_id_for_lookup("task:pa-only"), "pa-only");
    }

    fn create_test_db_with_tasks() -> Arc<Mutex<Connection>> {
        let conn = Connection::open_in_memory().expect("in-memory db");
        conn.execute_batch("PRAGMA foreign_keys = ON;").ok();
        conn.execute(
            "CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT, working_dir TEXT)",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE tasks (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                title TEXT,
                description TEXT,
                status TEXT NOT NULL,
                assignee_project_agent_id TEXT,
                session_id TEXT,
                FOREIGN KEY (project_id) REFERENCES projects(id)
            )",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO projects (id, name, working_dir) VALUES ('proj-1', 'P', '/tmp')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO tasks (id, project_id, title, status, assignee_project_agent_id, session_id)
             VALUES ('task-1', 'proj-1', 'T1', 'in_progress', 'pa-1', 'task:pa-1:task-1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tasks (id, project_id, title, status, assignee_project_agent_id, session_id)
             VALUES ('task-2', 'proj-1', 'T2', 'in_progress', 'pa-2', NULL)",
            [],
        )
        .unwrap();
        Arc::new(Mutex::new(conn))
    }

    #[test]
    fn test_find_active_task_by_subagent_run_id() {
        let db = create_test_db_with_tasks();
        let registry = Arc::new(ProcessRegistry::new());
        let mw = MessageMiddleware::new(db, registry);
        let out = mw.find_active_task_for_test("task:pa-1:task-1", "in_progress");
        assert_eq!(out, Some(("task-1".to_string(), "proj-1".to_string())));
    }

    #[test]
    fn test_find_active_task_by_main_run_id() {
        let db = create_test_db_with_tasks();
        let registry = Arc::new(ProcessRegistry::new());
        let mw = MessageMiddleware::new(db, registry);
        let out = mw.find_active_task_for_test("pa-2", "in_progress");
        assert_eq!(out, Some(("task-2".to_string(), "proj-1".to_string())));
    }

    #[test]
    fn test_find_active_task_wrong_status() {
        let db = create_test_db_with_tasks();
        let registry = Arc::new(ProcessRegistry::new());
        let mw = MessageMiddleware::new(db, registry);
        assert!(mw.find_active_task_for_test("task:pa-1:task-1", "testing").is_none());
    }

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

    // --- extract_marker_json tests ---

    #[test]
    fn test_extract_marker_json_task_completed() {
        let content = r#"任务已完成 【任务完成】 {"files_changed": ["src/api.rs", "src/db.rs"]}"#;
        let json = MessageMiddleware::extract_marker_json(content, "【任务完成】");
        assert!(json.is_some());
        let val = json.unwrap();
        let files = val["files_changed"].as_array().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].as_str().unwrap(), "src/api.rs");
    }

    #[test]
    fn test_extract_marker_json_qa_failed() {
        let content = r#"测试不通过 【QA不通过】 {"notes": "密码校验逻辑有误，未检查特殊字符"}"#;
        let json = MessageMiddleware::extract_marker_json(content, "【QA不通过】");
        assert!(json.is_some());
        assert!(json.unwrap()["notes"].as_str().unwrap().contains("密码校验"));
    }

    #[test]
    fn test_extract_marker_json_no_marker() {
        let content = "一条普通消息";
        let json = MessageMiddleware::extract_marker_json(content, "【任务完成】");
        assert!(json.is_none());
    }

    #[test]
    fn test_extract_marker_json_no_json_after_marker() {
        let content = "完成了 【任务完成】 没有 JSON";
        let json = MessageMiddleware::extract_marker_json(content, "【任务完成】");
        assert!(json.is_none());
    }

    #[test]
    fn test_extract_marker_json_embedded_in_text() {
        let content = r#"前面有很多内容
blah blah
【QA通过】
{"result": "pass"}
后面还有内容"#;
        let json = MessageMiddleware::extract_marker_json(content, "【QA通过】");
        assert!(json.is_some());
        assert_eq!(json.unwrap()["result"].as_str().unwrap(), "pass");
    }
}
