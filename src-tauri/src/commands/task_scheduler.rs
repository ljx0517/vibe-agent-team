use log::{error, info};
use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::commands::teammate::{start_teammate_agent_core, MEMBER_STATUS};
use crate::process::registry::build_user_message;

// ---------------------------------------------------------------------------
// Internal row types (only used within this module)
// ---------------------------------------------------------------------------

struct TaskRow {
    id: String,
    title: String,
    description: Option<String>,
    role_type: Option<String>,
    qa_fail_count: i32,
    qa_notes: Option<String>,
}

struct AgentRow {
    project_agent_id: String,
    agent_id: String,
    agent_name: String,
    agent_icon: Option<String>,
}

// ---------------------------------------------------------------------------
// Event payload
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
struct TaskChangedPayload {
    project_id: String,
    task: serde_json::Value,
    old_status: String,
}

// ---------------------------------------------------------------------------
// Message builders
// ---------------------------------------------------------------------------

fn build_task_message(task: &TaskRow) -> String {
    if task.qa_fail_count == 0 {
        format!(
            "{}\n\n{}",
            task.title,
            task.description.as_deref().unwrap_or("")
        )
    } else {
        format!(
            "{}\n\n{}\n\n---\n[QA 反馈 第{}次]：\n{}\n请根据以上 QA 反馈修复问题并重新提交。",
            task.title,
            task.description.as_deref().unwrap_or(""),
            task.qa_fail_count,
            task.qa_notes.as_deref().unwrap_or("")
        )
    }
}

fn build_qa_message(task: &TaskRow) -> String {
    format!(
        "请对以下任务的实现进行测试验证，输出测试结果和发现的问题（如有）：\n\n任务：{}\n{}",
        task.title,
        task.description.as_deref().unwrap_or("")
    )
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Return true if the agent is currently marked as "running" in MEMBER_STATUS.
fn is_agent_running(project_id: &str, project_agent_id: &str) -> bool {
    let statuses = MEMBER_STATUS.lock().unwrap();
    if let Some(project_map) = statuses.get(project_id) {
        if let Some(status) = project_map.get(project_agent_id) {
            return status.status == "running";
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Core auto-assign function
// ---------------------------------------------------------------------------

/// Try to auto-assign open/testing tasks to idle agents.
///
/// All `db.lock()` calls are wrapped in their own `{ ... }` blocks so the
/// `MutexGuard` is dropped before any `.await` point, satisfying the Rust
/// `Send` bound required across await points.
pub(crate) async fn try_auto_assign_tasks(
    project_id: String,
    db: std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    registry: std::sync::Arc<crate::process::ProcessRegistry>,
    app: AppHandle,
) {
    info!("try_auto_assign_tasks: project_id={}", project_id);

    // -----------------------------------------------------------------------
    // Fetch project working_dir (project_path)
    // -----------------------------------------------------------------------
    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("task_scheduler: db lock error getting project path: {}", e);
                return;
            }
        };
        match conn.query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        ) {
            Ok(p) => p,
            Err(e) => {
                error!("task_scheduler: project not found ({}): {}", project_id, e);
                return;
            }
        }
    };

    // -----------------------------------------------------------------------
    // Phase 1: open tasks → matching-role dev agents
    // -----------------------------------------------------------------------

    let open_tasks: Vec<TaskRow> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("task_scheduler: db lock error (phase1 tasks): {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT id, title, description, role_type, qa_fail_count, qa_notes
             FROM tasks
             WHERE project_id = ?1 AND status = 'open'
             ORDER BY sort_order ASC, created_at DESC",
        ) {
            Ok(s) => s,
            Err(e) => {
                error!("task_scheduler: prepare error (open tasks): {}", e);
                return;
            }
        };
        match stmt.query_map(params![&project_id], |row| {
            Ok(TaskRow {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                role_type: row.get(3)?,
                qa_fail_count: row.get(4)?,
                qa_notes: row.get(5)?,
            })
        }) {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => {
                error!("task_scheduler: query error (open tasks): {}", e);
                return;
            }
        }
    };

    for task in &open_tasks {
        let role_type = match task.role_type.as_deref() {
            Some(r) if !r.is_empty() => r.to_string(),
            _ => {
                info!("task_scheduler: task {} has no role_type, skipping", task.id);
                continue;
            }
        };

        // Query candidate agents with matching role_type
        let candidates: Vec<AgentRow> = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error (phase1 candidates): {}", e);
                    continue;
                }
            };
            let mut stmt = match conn.prepare(
                "SELECT pa.id, pa.agent_id, a.name, a.icon
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1 AND a.role_type = ?2",
            ) {
                Ok(s) => s,
                Err(e) => {
                    error!("task_scheduler: prepare error (phase1 candidates): {}", e);
                    continue;
                }
            };
            match stmt.query_map(params![&project_id, &role_type], |row| {
                Ok(AgentRow {
                    project_agent_id: row.get(0)?,
                    agent_id: row.get(1)?,
                    agent_name: row.get(2)?,
                    agent_icon: row.get(3)?,
                })
            }) {
                Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
                Err(e) => {
                    error!("task_scheduler: query error (phase1 candidates): {}", e);
                    continue;
                }
            }
        };

        // Pick first idle agent (lock dropped after find)
        let idle_agent = candidates
            .into_iter()
            .find(|a| !is_agent_running(&project_id, &a.project_agent_id));

        let agent = match idle_agent {
            Some(a) => a,
            None => {
                info!(
                    "task_scheduler: no idle agent with role_type={} for task {}",
                    role_type, task.id
                );
                continue;
            }
        };

        info!(
            "task_scheduler: assigning task {} to agent {}",
            task.id, agent.project_agent_id
        );

        // Start agent (synchronous, no await)
        if let Err(e) = start_teammate_agent_core(
            app.clone(),
            agent.project_agent_id.clone(),
            agent.agent_id.clone(),
            project_path.clone(),
            project_id.clone(),
            None,
            db.clone(),
            registry.clone(),
        ) {
            error!(
                "task_scheduler: failed to start agent {}: {}",
                agent.project_agent_id, e
            );
            continue;
        }

        // Send task message — no lock held across this await
        let msg = build_task_message(task);
        let json_msg = build_user_message(&msg);
        if let Err(e) = registry
            .send_to_process_async(&agent.project_agent_id, &json_msg)
            .await
        {
            error!("task_scheduler: failed to send task message: {}", e);
        }

        // Update task row in DB
        {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error (phase1 update): {}", e);
                    continue;
                }
            };
            if let Err(e) = conn.execute(
                "UPDATE tasks SET
                    status = 'in_progress',
                    assignee_agent_id = ?1,
                    assignee_project_agent_id = ?2,
                    assignee_agent_name = ?3,
                    assignee_agent_icon = ?4,
                    session_id = ?5,
                    assigned_at = CURRENT_TIMESTAMP,
                    started_execution_at = COALESCE(started_execution_at, CURRENT_TIMESTAMP)
                 WHERE id = ?6",
                params![
                    &agent.agent_id,
                    &agent.project_agent_id,
                    &agent.agent_name,
                    &agent.agent_icon,
                    &agent.project_agent_id, // session_id = project_agent_id
                    &task.id,
                ],
            ) {
                error!("task_scheduler: failed to update task (phase1): {}", e);
                continue;
            }
        }

        // Emit task-changed event
        let payload = TaskChangedPayload {
            project_id: project_id.clone(),
            task: serde_json::json!({
                "id": task.id,
                "status": "in_progress",
                "assignee_agent_id": agent.agent_id,
                "assignee_project_agent_id": agent.project_agent_id,
                "assignee_agent_name": agent.agent_name,
                "assignee_agent_icon": agent.agent_icon,
                "session_id": agent.project_agent_id,
            }),
            old_status: "open".to_string(),
        };
        let _ = app.emit(&format!("task-changed:{}", project_id), &payload);
    }

    // -----------------------------------------------------------------------
    // Phase 2: testing tasks (no assignee yet) → QA agents
    // -----------------------------------------------------------------------

    let testing_tasks: Vec<TaskRow> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("task_scheduler: db lock error (phase2 tasks): {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT id, title, description, role_type, qa_fail_count, qa_notes
             FROM tasks
             WHERE project_id = ?1
               AND status = 'testing'
               AND assignee_project_agent_id IS NULL
             ORDER BY sort_order ASC, created_at DESC",
        ) {
            Ok(s) => s,
            Err(e) => {
                error!("task_scheduler: prepare error (testing tasks): {}", e);
                return;
            }
        };
        match stmt.query_map(params![&project_id], |row| {
            Ok(TaskRow {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                role_type: row.get(3)?,
                qa_fail_count: row.get(4)?,
                qa_notes: row.get(5)?,
            })
        }) {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => {
                error!("task_scheduler: query error (testing tasks): {}", e);
                return;
            }
        }
    };

    for task in &testing_tasks {
        // Query all QA agents in the project
        let qa_candidates: Vec<AgentRow> = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error (phase2 QA candidates): {}", e);
                    continue;
                }
            };
            let mut stmt = match conn.prepare(
                "SELECT pa.id, pa.agent_id, a.name, a.icon
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.project_id = ?1 AND a.role_type = 'qa'",
            ) {
                Ok(s) => s,
                Err(e) => {
                    error!("task_scheduler: prepare error (phase2 QA candidates): {}", e);
                    continue;
                }
            };
            match stmt.query_map(params![&project_id], |row| {
                Ok(AgentRow {
                    project_agent_id: row.get(0)?,
                    agent_id: row.get(1)?,
                    agent_name: row.get(2)?,
                    agent_icon: row.get(3)?,
                })
            }) {
                Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
                Err(e) => {
                    error!("task_scheduler: query error (phase2 QA candidates): {}", e);
                    continue;
                }
            }
        };

        // Pick first idle QA agent
        let idle_qa = qa_candidates
            .into_iter()
            .find(|a| !is_agent_running(&project_id, &a.project_agent_id));

        let qa_agent = match idle_qa {
            Some(a) => a,
            None => {
                info!(
                    "task_scheduler: no idle QA agent for testing task {}",
                    task.id
                );
                continue;
            }
        };

        info!(
            "task_scheduler: assigning testing task {} to QA agent {}",
            task.id, qa_agent.project_agent_id
        );

        // Start QA agent (synchronous)
        if let Err(e) = start_teammate_agent_core(
            app.clone(),
            qa_agent.project_agent_id.clone(),
            qa_agent.agent_id.clone(),
            project_path.clone(),
            project_id.clone(),
            None,
            db.clone(),
            registry.clone(),
        ) {
            error!(
                "task_scheduler: failed to start QA agent {}: {}",
                qa_agent.project_agent_id, e
            );
            continue;
        }

        // Send QA test message — no lock held across this await
        let msg = build_qa_message(task);
        let json_msg = build_user_message(&msg);
        if let Err(e) = registry
            .send_to_process_async(&qa_agent.project_agent_id, &json_msg)
            .await
        {
            error!("task_scheduler: failed to send QA message: {}", e);
        }

        // Update task row
        {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error (phase2 update): {}", e);
                    continue;
                }
            };
            if let Err(e) = conn.execute(
                "UPDATE tasks SET
                    assignee_agent_id = ?1,
                    assignee_project_agent_id = ?2,
                    assignee_agent_name = ?3,
                    assignee_agent_icon = ?4,
                    session_id = ?5,
                    assigned_at = CURRENT_TIMESTAMP
                 WHERE id = ?6",
                params![
                    &qa_agent.agent_id,
                    &qa_agent.project_agent_id,
                    &qa_agent.agent_name,
                    &qa_agent.agent_icon,
                    &qa_agent.project_agent_id,
                    &task.id,
                ],
            ) {
                error!("task_scheduler: failed to update task (phase2): {}", e);
                continue;
            }
        }

        // Emit task-changed event
        let payload = TaskChangedPayload {
            project_id: project_id.clone(),
            task: serde_json::json!({
                "id": task.id,
                "status": "testing",
                "assignee_agent_id": qa_agent.agent_id,
                "assignee_project_agent_id": qa_agent.project_agent_id,
                "assignee_agent_name": qa_agent.agent_name,
                "assignee_agent_icon": qa_agent.agent_icon,
                "session_id": qa_agent.project_agent_id,
            }),
            old_status: "testing".to_string(),
        };
        let _ = app.emit(&format!("task-changed:{}", project_id), &payload);
    }

    info!("try_auto_assign_tasks: done for project_id={}", project_id);
}
