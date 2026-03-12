use log::info;
use regex::Regex;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::commands::agents::AgentDb;
use crate::commands::message_middleware::MessageMiddleware;
use crate::process::ProcessRegistryState;

/// Message structure for the database
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Message {
    pub id: String,
    pub project_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub sender_avatar: Option<String>, // icon
    pub sender_color: Option<String>,   // background color
    pub target_id: String,
    pub target_name: Option<String>,
    pub content: String,
    pub json_content: Option<String>,   // raw json from Claude
    pub message_type: String, // "user", "thinking", "response"
    pub created_at: String,
}

/// Parse @username from content and return the username if found
fn parse_target_username(content: &str) -> Option<String> {
    // Match @username pattern (alphanumeric and underscore)
    let re = Regex::new(r"@(\w+)").ok()?;
    re.captures(content).map(|caps| caps.get(1).unwrap().as_str().to_string())
}

/// Find agent by name in a specific project
fn find_agent_by_name(
    conn: &rusqlite::Connection,
    project_id: &str,
    agent_name: &str,
) -> Result<Option<(String, String)>, String> {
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

/// Find the TeamLead agent in a specific project
fn find_teamlead(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<Option<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1 AND a.role_type = 'teamlead'",
        )
        .map_err(|e| e.to_string())?;

    let result = stmt
        .query_row(params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok();

    Ok(result)
}

/// Find the PM agent in a specific project
fn find_pm(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<Option<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1 AND a.role_type = 'pm'",
        )
        .map_err(|e| e.to_string())?;

    let result = stmt
        .query_row(params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok();

    Ok(result)
}

/// Get project path from project_id
fn get_project_path(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<String, String> {
    get_project_path_and_bmad(conn, project_id).map(|(path, _)| path)
}

/// Get project path and bmad_enabled from project_id (BMAD routing only when enabled)
fn get_project_path_and_bmad(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<(String, bool), String> {
    get_project_path_bmad_gsd(conn, project_id).map(|(path, bmad, _gsd)| (path, bmad))
}

/// Get project path, bmad_enabled, gsd_enabled for routing (PM when BMAD or GSD incomplete).
fn get_project_path_bmad_gsd(
    conn: &rusqlite::Connection,
    project_id: &str,
) -> Result<(String, bool, bool), String> {
    let mut stmt = conn
        .prepare("SELECT working_dir, COALESCE(bmad_enabled, 0), COALESCE(gsd_enabled, 0) FROM projects WHERE id = ?1")
        .map_err(|e| e.to_string())?;

    let (path, bmad_enabled, gsd_enabled): (String, i32, i32) = stmt
        .query_row(params![project_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?, row.get::<_, i32>(2)?)))
        .map_err(|e| format!("Project not found: {}", e))?;

    Ok((path, bmad_enabled != 0, gsd_enabled != 0))
}

/// Start a teammate agent if not already running
async fn start_teammate_agent_only(
    app: AppHandle,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
    project_id: String,
    agent_id: String,
) -> Result<String, String> {
    // Get project_agent_id, then project path for this agent (work_dir if set else project working_dir), model
    let (project_path, model, project_agent_id, agent_id_clone, project_id_clone) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;

        let mut stmt2 = conn
            .prepare("SELECT id FROM project_agents WHERE project_id = ?1 AND agent_id = ?2")
            .map_err(|e| e.to_string())?;

        let project_agent_id: String = stmt2
            .query_row(params![project_id, agent_id], |row| row.get::<_, String>(0))
            .map_err(|e| format!("Project agent not found: {}", e))?;

        let project_path = crate::commands::agents::get_project_path_for_project_agent(&conn, &project_id, &project_agent_id)?;

        let mut stmt = conn
            .prepare("SELECT name, model FROM agents WHERE id = ?1")
            .map_err(|e| e.to_string())?;

        let model: String = stmt
            .query_row(params![agent_id], |row| row.get::<_, String>(1))
            .map_err(|e| format!("Agent not found: {}", e))?;

        (project_path, model, project_agent_id, agent_id.clone(), project_id.clone())
    };

    // Try to start the teammate agent
    let result = crate::commands::teammate::start_teammate_agent(
        app.clone(),
        project_agent_id.clone(),
        agent_id_clone.clone(),
        project_path.clone(),
        project_id_clone.clone(),
        Some(model.clone()),
        db.clone(),
        registry.clone(),
    )
    .await;

    match result {
        Ok(new_session_id) => Ok(new_session_id),
        Err(e) if e.contains("already in use") => {
            // This should not happen if app cleanup works correctly
            // Return error with instructions
            Err(format!(
                "Session {} is still in use. Please restart the app to clean up.",
                project_agent_id
            ))
        }
        Err(e) => Err(e),
    }
}

/// Send a message to a project (dispatch to target agent or TeamLead)
#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    project_id: String,
    content: String,
    sender: String,
    sender_name: String,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
) -> Result<Message, String> {
    info!(
        "send_message: project_id={}, sender={}, content={}",
        project_id, sender, content
    );

    // First, determine target agent and try to start it if not running
    let (target_agent_id, project_path) = {
        info!("send_message: acquiring db lock for target resolution");
        let conn = db.0.lock().map_err(|e| e.to_string())?;

        let target_username = parse_target_username(&content);
        let (path, bmad_enabled, gsd_enabled) = get_project_path_bmad_gsd(&conn, &project_id)?;
        info!("send_message: project_path={}, bmad_enabled={}, gsd_enabled={}", path, bmad_enabled, gsd_enabled);

        let agent_id = if let Some(username) = target_username {
            let result = find_agent_by_name(&conn, &project_id, &username)
                .map_err(|e| format!("Failed to find agent: {}", e))?
                .ok_or_else(|| format!("Agent @{} not found in project", username))?;
            result.0
        } else {
            // No @: when BMAD incomplete or GSD incomplete route to PM, else Team Lead
            let bmad_incomplete = bmad_enabled && crate::commands::message_middleware::is_bmad_incomplete(&path);
            let gsd_incomplete = gsd_enabled && crate::commands::message_middleware::is_gsd_incomplete(&path);
            let use_pm = bmad_incomplete || gsd_incomplete;
            info!("send_message: no @, bmad_incomplete={}, gsd_incomplete={}, use_pm={}", bmad_incomplete, gsd_incomplete, use_pm);
            if use_pm {
                match find_pm(&conn, &project_id).map_err(|e| format!("Failed to find PM: {}", e))? {
                    Some((id, _)) => id,
                    None => {
                        info!("send_message: no PM in project, falling back to Team Lead");
                        let result = find_teamlead(&conn, &project_id)
                            .map_err(|e| format!("Failed to find teamlead: {}", e))?
                            .ok_or_else(|| "No TeamLead found in project".to_string())?;
                        result.0
                    }
                }
            } else {
                let result = find_teamlead(&conn, &project_id)
                    .map_err(|e| format!("Failed to find teamlead: {}", e))?
                    .ok_or_else(|| "No TeamLead found in project".to_string())?;
                result.0
            }
        };

        info!("send_message: target_agent_id={}", agent_id);
        (agent_id, path)
    };

    // Try to send to running agent, or start new one
    info!("send_message: checking registry for run_id");
    let run_id = match registry
        .0
        .find_teammate_run_id(&project_path, &target_agent_id)
    {
        Some(rid) => {
            info!("send_message: found existing run_id={}", rid);
            rid
        }
        None => {
            info!("send_message: no run_id, checking project_agent_id and maybe starting agent");
            // Not in registry (may be first run after app restart)
            // Check if there's a running Claude process for this session
            // Get project_agent_id from database
            let project_agent_id = {
                let conn = db.0.lock().map_err(|e| e.to_string())?;
                let mut stmt = conn
                    .prepare("SELECT id FROM project_agents WHERE project_id = ?1 AND agent_id = ?2")
                    .map_err(|e| e.to_string())?;
                stmt.query_row(params![project_id, target_agent_id], |row| row.get::<_, String>(0))
                    .map_err(|e| format!("Project agent not found: {}", e))?
            };

            if registry.0.exists(&project_agent_id).unwrap_or(false) {
                info!("send_message: process exists for project_agent_id={}, using it", project_agent_id);
                project_agent_id
            } else {
                info!("send_message: starting teammate agent (project_agent_id={})", project_agent_id);
                let new_run_id = start_teammate_agent_only(
                    app.clone(),
                    db.clone(),
                    registry.clone(),
                    project_id.clone(),
                    target_agent_id.clone(),
                )
                .await?;
                info!("send_message: teammate agent started, run_id={}", new_run_id);

                tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

                new_run_id
            }
        }
    };

    info!("send_message: calling handle_incoming");
    let middleware = MessageMiddleware::new(db.0.clone(), registry.0.clone());
    middleware
        .handle_incoming(
            app,
            project_id,
            content,
            sender,
            sender_name,
        )
        .await
}

/// 分页加载消息的返回结构（游标分页，用 oldest_created_at 做下一页游标）
#[derive(Debug, Serialize, Deserialize)]
pub struct MessagesPage {
    pub messages: Vec<Message>,
    /// 是否还有更早的消息
    pub has_more: bool,
    /// 本页中最早消息的 created_at（作为下一页请求的游标）
    pub oldest_created_at: Option<String>,
}

/// Get messages for a project, with optional cursor-based pagination.
///
/// Parameters:
/// - `limit`             : max messages to return (default 50)
/// - `before_created_at` : only return messages older than this timestamp (cursor for next page)
///
/// Returns the last N messages in chronological (ASC) order.
/// Use `oldest_created_at` from the response as `before_created_at` for the next page.
#[tauri::command]
pub async fn get_messages(
    project_id: String,
    limit: Option<u32>,
    before_created_at: Option<String>,
    db: State<'_, AgentDb>,
) -> Result<MessagesPage, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let lim = limit.unwrap_or(50) as usize;
    // 多取 1 条用于判断 has_more
    let fetch_limit = (lim + 1) as i64;

    let common_cols = "m.id, m.project_id, m.sender_id, m.sender_name, m.target_id, m.target_name,
                       m.content, m.message_type, m.created_at,
                       COALESCE(a.icon, NULL) as sender_icon,
                       COALESCE(a.color, NULL) as sender_color,
                       m.json_content";

    // 用 DESC + LIMIT 从末尾取，再在 Rust 端反转为 ASC
    let rows: Vec<Message> = if let Some(ref cursor) = before_created_at {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {common_cols}
                 FROM messages m
                 LEFT JOIN agents a ON m.sender_id = a.id
                 WHERE m.project_id = ?1
                   AND m.message_type NOT IN ('init', 'result')
                   AND m.created_at < ?2
                 ORDER BY m.created_at DESC
                 LIMIT ?3"
            ))
            .map_err(|e| e.to_string())?;

        stmt.query_map(params![project_id, cursor, fetch_limit], |row| {
            Ok(Message {
                id: row.get(0)?,
                project_id: row.get(1)?,
                sender_id: row.get(2)?,
                sender_name: row.get(3)?,
                target_id: row.get(4)?,
                target_name: row.get(5)?,
                content: row.get(6)?,
                json_content: row.get(11)?,
                message_type: row.get(7)?,
                created_at: row.get(8)?,
                sender_avatar: row.get(9)?,
                sender_color: row.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
    } else {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {common_cols}
                 FROM messages m
                 LEFT JOIN agents a ON m.sender_id = a.id
                 WHERE m.project_id = ?1
                   AND m.message_type NOT IN ('init', 'result')
                 ORDER BY m.created_at DESC
                 LIMIT ?2"
            ))
            .map_err(|e| e.to_string())?;

        stmt.query_map(params![project_id, fetch_limit], |row| {
            Ok(Message {
                id: row.get(0)?,
                project_id: row.get(1)?,
                sender_id: row.get(2)?,
                sender_name: row.get(3)?,
                target_id: row.get(4)?,
                target_name: row.get(5)?,
                content: row.get(6)?,
                json_content: row.get(11)?,
                message_type: row.get(7)?,
                created_at: row.get(8)?,
                sender_avatar: row.get(9)?,
                sender_color: row.get(10)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?
    };

    // 多取的那 1 条用于判断 has_more，实际只返回 lim 条
    let has_more = rows.len() > lim;
    let mut messages: Vec<Message> = rows.into_iter().take(lim).collect();

    // 反转为时间正序（ASC），方便前端直接渲染
    messages.reverse();

    let oldest_created_at = messages.first().map(|m| m.created_at.clone());

    Ok(MessagesPage {
        messages,
        has_more,
        oldest_created_at,
    })
}

/// Save a message response from an agent
#[tauri::command]
pub async fn save_message_response(
    project_id: String,
    run_id: String,
    content: String,
    message_type: String,
    db: State<'_, AgentDb>,
) -> Result<Message, String> {
    // Find agent by run_id in project_agents
    let (agent_id, agent_name, agent_icon, agent_color) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare(
                "SELECT pa.agent_id, a.name, a.icon, a.color
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1 AND pa.id = ?2",
            )
            .map_err(|e| e.to_string())?;

        stmt
            .query_row(params![project_id, run_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|e| format!("Agent not found for run_id: {}", e))?
    };

    let message = Message {
        id: Uuid::new_v4().to_string(),
        project_id: project_id.clone(),
        sender_id: agent_id,
        sender_name: agent_name,
        sender_avatar: agent_icon,
        sender_color: agent_color,
        target_id: "user".to_string(),
        target_name: Some("You".to_string()),
        content,
        json_content: None,
        message_type,
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, message_type, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                message.id,
                message.project_id,
                message.sender_id,
                message.sender_name,
                message.target_id,
                message.target_name,
                message.content,
                message.message_type,
                message.created_at,
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(message)
}

/// Internal function to save message response (used by teammate agent)
pub fn save_message_response_internal(
    db: &std::sync::Mutex<rusqlite::Connection>,
    project_id: &str,
    run_id: &str,
    content: &str,
    json_content: &str,
    message_type: &str,
) -> Result<Message, String> {
    // Find agent by run_id in project_agents
    let (agent_id, agent_name, agent_icon, agent_color) = {
        let conn = db.lock().map_err(|e| e.to_string())?;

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
        .map_err(|e| format!("Agent not found for run_id: {}", e))?
    };

    let message = Message {
        id: Uuid::new_v4().to_string(),
        project_id: project_id.to_string(),
        sender_id: agent_id,
        sender_name: agent_name,
        sender_avatar: agent_icon,
        sender_color: agent_color,
        target_id: "user".to_string(),
        target_name: Some("You".to_string()),
        content: content.to_string(),
        json_content: Some(json_content.to_string()),
        message_type: message_type.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };

    {
        let conn = db.lock().map_err(|e| e.to_string())?;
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
    }

    Ok(message)
}
