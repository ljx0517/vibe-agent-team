use log::info;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::commands::agents::AgentDb;
use crate::commands::task_parser::{Task, TaskCreatedPayload};
use crate::process::ProcessRegistryState;

const TASK_SELECT_COLS: &str =
    "id, project_id, title, description, status, task_type, role_type,
     assignee_agent_id, assignee_project_agent_id, assignee_agent_name,
     assignee_agent_icon, session_id, last_checkpoint_id, parent_task_id,
     source_message_id, crash_count, qa_crash_count, qa_fail_count, qa_notes,
     touches_files,
     assigned_at, started_execution_at, completed_at, wave, sort_order,
     created_at, updated_at";

fn task_from_row(row: &rusqlite::Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        status: row.get(4)?,
        task_type: row.get(5)?,
        role_type: row.get(6)?,
        assignee_agent_id: row.get(7)?,
        assignee_project_agent_id: row.get(8)?,
        assignee_agent_name: row.get(9)?,
        assignee_agent_icon: row.get(10)?,
        session_id: row.get(11)?,
        last_checkpoint_id: row.get(12)?,
        parent_task_id: row.get(13)?,
        source_message_id: row.get(14)?,
        crash_count: row.get(15)?,
        qa_crash_count: row.get(16)?,
        qa_fail_count: row.get(17)?,
        qa_notes: row.get(18)?,
        touches_files: row.get(19)?,
        assigned_at: row.get(20)?,
        started_execution_at: row.get(21)?,
        completed_at: row.get(22)?,
        wave: row.get(23)?,
        sort_order: row.get(24)?,
        created_at: row.get(25)?,
        updated_at: row.get(26)?,
    })
}

// ---------------------------------------------------------------------------
// Payload types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TaskChangedPayload {
    pub project_id: String,
    pub task: Task,
    pub old_status: String,
}

// ---------------------------------------------------------------------------
// Helper: read a full Task row by id
// ---------------------------------------------------------------------------

fn read_task(conn: &rusqlite::Connection, task_id: &str) -> Result<Task, String> {
    conn.query_row(
        &format!("SELECT {} FROM tasks WHERE id = ?1", TASK_SELECT_COLS),
        params![task_id],
        task_from_row,
    )
    .map_err(|e| format!("Task not found: {}", e))
}

fn emit_task_changed(app: &AppHandle, task: &Task, old_status: &str) {
    let payload = TaskChangedPayload {
        project_id: task.project_id.clone(),
        task: task.clone(),
        old_status: old_status.to_string(),
    };
    let _ = app.emit(&format!("task-changed:{}", task.project_id), &payload);
}

// ---------------------------------------------------------------------------
// CRUD Commands
// ---------------------------------------------------------------------------

/// List tasks for a project. Completed tasks are limited to 10 unless include_completed_all=true.
#[tauri::command]
pub async fn list_tasks(
    project_id: String,
    include_completed_all: Option<bool>,
    db: State<'_, AgentDb>,
) -> Result<Vec<Task>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let all_statuses = ["draft", "open", "in_progress", "testing", "interrupted"];
    let mut tasks: Vec<Task> = Vec::new();

    // Query non-completed tasks
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM tasks WHERE project_id = ?1 AND status != 'completed' ORDER BY created_at DESC",
            TASK_SELECT_COLS
        ))
        .map_err(|e| e.to_string())?;

    let non_completed = stmt
        .query_map(params![&project_id], task_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    tasks.extend(non_completed);

    // Query completed tasks (limited unless include_completed_all)
    let limit_clause = if include_completed_all == Some(true) {
        "".to_string()
    } else {
        " LIMIT 10".to_string()
    };

    let completed_sql = format!(
        "SELECT {} FROM tasks WHERE project_id = ?1 AND status = 'completed' ORDER BY created_at DESC{}",
        TASK_SELECT_COLS, limit_clause
    );

    let mut stmt2 = conn.prepare(&completed_sql).map_err(|e| e.to_string())?;
    let completed = stmt2
        .query_map(params![&project_id], task_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    tasks.extend(completed);
    let _ = all_statuses; // suppress unused warning
    Ok(tasks)
}

/// Create a new task (default status: draft).
#[tauri::command]
pub async fn create_task(
    project_id: String,
    title: String,
    description: Option<String>,
    role_type: Option<String>,
    task_type: Option<String>,
    parent_task_id: Option<String>,
    wave: Option<i32>,
    db: State<'_, AgentDb>,
    app: AppHandle,
) -> Result<Task, String> {
    info!("[PIPELINE] create_task: title={}, role={:?}, wave={:?}, project={}",
        title, role_type, wave, project_id);
    let id = Uuid::new_v4().to_string();
    let task_type_val = task_type.unwrap_or_else(|| "task".to_string());

    let task = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO tasks (id, project_id, title, description, status, task_type, role_type, parent_task_id, wave)
             VALUES (?1, ?2, ?3, ?4, 'draft', ?5, ?6, ?7, ?8)",
            params![&id, &project_id, &title, &description, &task_type_val, &role_type, &parent_task_id, &wave],
        )
        .map_err(|e| e.to_string())?;
        read_task(&conn, &id)?
    };

    let _ = app.emit(
        &format!("task-created:{}", project_id),
        &TaskCreatedPayload {
            project_id: project_id.clone(),
            task: task.clone(),
        },
    );

    Ok(task)
}

/// Update a task's content fields. Only allowed for draft/open/interrupted status.
#[tauri::command]
pub async fn update_task(
    task_id: String,
    title: Option<String>,
    description: Option<String>,
    role_type: Option<String>,
    db: State<'_, AgentDb>,
) -> Result<Task, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let current = read_task(&conn, &task_id)?;
    if !["draft", "open", "interrupted"].contains(&current.status.as_str()) {
        return Err("任务执行中，不允许修改描述，请先中断任务".to_string());
    }

    if let Some(t) = &title {
        conn.execute("UPDATE tasks SET title = ?1 WHERE id = ?2", params![t, &task_id])
            .map_err(|e| e.to_string())?;
    }
    if description.is_some() {
        conn.execute(
            "UPDATE tasks SET description = ?1 WHERE id = ?2",
            params![&description, &task_id],
        )
        .map_err(|e| e.to_string())?;
    }
    if role_type.is_some() {
        conn.execute(
            "UPDATE tasks SET role_type = ?1 WHERE id = ?2",
            params![&role_type, &task_id],
        )
        .map_err(|e| e.to_string())?;
    }

    read_task(&conn, &task_id)
}

/// Delete a task. Only allowed for draft or interrupted status.
#[tauri::command]
pub async fn delete_task(task_id: String, db: State<'_, AgentDb>) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let current = read_task(&conn, &task_id)?;
    if !["draft", "interrupted"].contains(&current.status.as_str()) {
        return Err("只能删除草稿或已中断的任务".to_string());
    }
    conn.execute("DELETE FROM tasks WHERE id = ?1", params![&task_id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Business Commands
// ---------------------------------------------------------------------------

/// Confirm a task: draft → open, or interrupted → open (resets crash counts).
#[tauri::command]
pub async fn confirm_task(
    task_id: String,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
    app: AppHandle,
) -> Result<Task, String> {
    info!("[PIPELINE] confirm_task: task_id={}", task_id);
    let (task, old_status) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let current = read_task(&conn, &task_id)?;
        let old = current.status.clone();
        info!("[PIPELINE] confirm_task: title={}, old_status={}, wave={:?}, project={}",
            current.title, old, current.wave, current.project_id);

        match old.as_str() {
            "draft" => {
                conn.execute(
                    "UPDATE tasks SET status = 'open' WHERE id = ?1",
                    params![&task_id],
                )
                .map_err(|e| e.to_string())?;
            }
            "interrupted" => {
                conn.execute(
                    "UPDATE tasks SET status = 'open', crash_count = 0, qa_crash_count = 0 WHERE id = ?1",
                    params![&task_id],
                )
                .map_err(|e| e.to_string())?;
            }
            _ => {
                return Err(format!("任务状态 '{}' 不允许执行确认操作", old));
            }
        }

        let updated = read_task(&conn, &task_id)?;
        (updated, old)
    };

    emit_task_changed(&app, &task, &old_status);

    // Trigger auto-assignment in background
    let project_id = task.project_id.clone();
    let db_arc = db.0.clone();
    let registry_arc = registry.0.clone();
    let app_clone = app.clone();
    tokio::spawn(async move {
        crate::commands::task_scheduler::try_auto_assign_tasks(
            project_id,
            db_arc,
            registry_arc,
            app_clone,
        )
        .await;
    });

    Ok(task)
}

/// Interrupt a running task. Sends SIGINT and optionally rolls back checkpoint.
#[tauri::command]
pub async fn interrupt_task(
    task_id: String,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
    app: AppHandle,
    checkpoint_state: State<'_, crate::checkpoint::state::CheckpointState>,
) -> Result<Task, String> {
    // Read task info and mark interrupted (pre-marking prevents monitoring block from re-processing)
    let (old_status, assignee_id, last_checkpoint_id, project_id, session_id) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let t = read_task(&conn, &task_id)?;

        if !["in_progress", "testing"].contains(&t.status.as_str()) {
            return Err(format!("任务状态 '{}' 不支持中断操作", t.status));
        }

        let old = t.status.clone();
        let assignee = t.assignee_project_agent_id.clone();
        let ckpt = t.last_checkpoint_id.clone();
        let pid = t.project_id.clone();
        let sid = t.session_id.clone();

        conn.execute(
            "UPDATE tasks SET status = 'interrupted' WHERE id = ?1",
            params![&task_id],
        )
        .map_err(|e| e.to_string())?;

        (old, assignee, ckpt, pid, sid)
    };

    // Send SIGINT to the process: subagent uses session_id (run_id "task:pa:task_id"), main uses assignee_project_agent_id
    let kill_target = session_id
        .as_ref()
        .filter(|s| s.starts_with(crate::commands::teammate::TASK_SUBAGENT_RUN_ID_PREFIX))
        .or(assignee_id.as_ref());
    if let Some(ref id) = kill_target {
        let _ = registry.0.send_interrupt(id).await;
    }

    // Roll back checkpoint only for in_progress (not testing)
    if old_status == "in_progress" {
        if let (Some(ckpt_id), Some(sess_id)) = (&last_checkpoint_id, &session_id) {
            // Get project_path for the checkpoint call
            let project_path = {
                let conn = db.0.lock().map_err(|e| e.to_string())?;
                conn.query_row(
                    "SELECT working_dir FROM projects WHERE id = ?1",
                    params![&project_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .map_err(|e| e.to_string())?
                .unwrap_or_default()
            };

            if !project_path.is_empty() {
                let _ = crate::commands::claude::restore_checkpoint_internal(
                    &checkpoint_state,
                    ckpt_id.clone(),
                    sess_id.clone(),
                    project_id.clone(),
                    project_path,
                )
                .await;
            }
        }
    }

    let task = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        read_task(&conn, &task_id)?
    };

    emit_task_changed(&app, &task, &old_status);
    Ok(task)
}

/// Manually move a task to a different status.
#[tauri::command]
pub async fn move_task(
    task_id: String,
    new_status: String,
    db: State<'_, AgentDb>,
    app: AppHandle,
) -> Result<Task, String> {
    let (task, old_status) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let old = read_task(&conn, &task_id)?.status.clone();
        conn.execute(
            "UPDATE tasks SET status = ?1 WHERE id = ?2",
            params![&new_status, &task_id],
        )
        .map_err(|e| e.to_string())?;
        let updated = read_task(&conn, &task_id)?;
        (updated, old)
    };

    emit_task_changed(&app, &task, &old_status);
    Ok(task)
}

/// Mark QA testing as passed or failed.
#[tauri::command]
pub async fn complete_testing(
    task_id: String,
    passed: bool,
    bug_description: Option<String>,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
    app: AppHandle,
) -> Result<Task, String> {
    let project_id = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let t = read_task(&conn, &task_id)?;
        if t.status != "testing" {
            return Err(format!("任务状态 '{}' 不支持标记测试结果", t.status));
        }
        t.project_id.clone()
    };

    if passed {
        let (task, old) = {
            let conn = db.0.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE tasks SET status = 'completed', completed_at = CURRENT_TIMESTAMP WHERE id = ?1",
                params![&task_id],
            )
            .map_err(|e| e.to_string())?;
            let t = read_task(&conn, &task_id)?;
            (t, "testing".to_string())
        };
        emit_task_changed(&app, &task, &old);
        Ok(task)
    } else {
        let (task, old) = {
            let conn = db.0.lock().map_err(|e| e.to_string())?;
            conn.execute(
                "UPDATE tasks SET status = 'open',
                 qa_fail_count = qa_fail_count + 1,
                 qa_notes = ?1,
                 assignee_agent_id = NULL,
                 assignee_project_agent_id = NULL,
                 assignee_agent_name = NULL,
                 assignee_agent_icon = NULL
                 WHERE id = ?2",
                params![&bug_description, &task_id],
            )
            .map_err(|e| e.to_string())?;
            let t = read_task(&conn, &task_id)?;
            (t, "testing".to_string())
        };

        emit_task_changed(&app, &task, &old);

        // Trigger re-assignment in background
        let db_arc = db.0.clone();
        let registry_arc = registry.0.clone();
        let app_clone = app.clone();
        tokio::spawn(async move {
            crate::commands::task_scheduler::try_auto_assign_tasks(
                project_id,
                db_arc,
                registry_arc,
                app_clone,
            )
            .await;
        });

        Ok(task)
    }
}

/// Batch confirm: move all draft tasks in a project to open, then trigger auto-assignment.
#[tauri::command]
pub async fn batch_confirm_tasks(
    project_id: String,
    db: State<'_, AgentDb>,
    registry: State<'_, ProcessRegistryState>,
    app: AppHandle,
) -> Result<Vec<Task>, String> {
    info!("[PIPELINE] batch_confirm_tasks: project_id={}", project_id);
    let confirmed: Vec<Task> = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE tasks SET status = 'open' WHERE project_id = ?1 AND status = 'draft'",
            params![&project_id],
        )
        .map_err(|e| e.to_string())?;

        let mut stmt = conn
            .prepare(&format!(
                "SELECT {} FROM tasks WHERE project_id = ?1 AND status = 'open' ORDER BY sort_order ASC",
                TASK_SELECT_COLS
            ))
            .map_err(|e| e.to_string())?;

        stmt.query_map(params![&project_id], task_from_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };

    info!("[PIPELINE] batch_confirm_tasks: confirmed {} tasks (draft→open), project={}",
        confirmed.len(), project_id);
    for task in &confirmed {
        info!("[PIPELINE]   confirmed: id={}, title={}, wave={:?}, role={:?}",
            task.id, task.title, task.wave, task.role_type);
        emit_task_changed(&app, task, "draft");
    }

    let db_arc = db.0.clone();
    let registry_arc = registry.0.clone();
    let app_clone = app.clone();
    let pid = project_id.clone();
    info!("[PIPELINE] batch_confirm_tasks: triggering auto_assign for project={}", project_id);
    tokio::spawn(async move {
        crate::commands::task_scheduler::try_auto_assign_tasks(
            pid, db_arc, registry_arc, app_clone,
        )
        .await;
    });

    Ok(confirmed)
}

/// Manually assign a task to a specific project agent.
#[tauri::command]
pub async fn assign_task(
    task_id: String,
    project_agent_id: String,
    db: State<'_, AgentDb>,
    app: AppHandle,
) -> Result<Task, String> {
    let (task, old_status) = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let current = read_task(&conn, &task_id)?;
        if !["draft", "open", "interrupted"].contains(&current.status.as_str()) {
            return Err(format!("任务状态 '{}' 不允许手动指派", current.status));
        }
        let old = current.status.clone();

        let (agent_id, agent_name, agent_icon): (String, String, Option<String>) = conn
            .query_row(
                "SELECT a.id, a.name, a.icon
                 FROM project_agents pa
                 INNER JOIN agents a ON pa.agent_id = a.id
                 WHERE pa.id = ?1",
                params![&project_agent_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| format!("Project agent not found: {}", e))?;

        conn.execute(
            "UPDATE tasks SET
                status = 'open',
                assignee_agent_id = ?1,
                assignee_project_agent_id = ?2,
                assignee_agent_name = ?3,
                assignee_agent_icon = ?4,
                assigned_at = CURRENT_TIMESTAMP
             WHERE id = ?5",
            params![&agent_id, &project_agent_id, &agent_name, &agent_icon, &task_id],
        )
        .map_err(|e| e.to_string())?;

        let updated = read_task(&conn, &task_id)?;
        (updated, old)
    };

    emit_task_changed(&app, &task, &old_status);
    Ok(task)
}

/// Frontend-facing trigger for message parsing (delegates to task_parser).
#[tauri::command]
pub async fn trigger_parse_tasks(
    project_id: String,
    message_id: String,
    message_content: String,
    db: State<'_, AgentDb>,
    app: AppHandle,
) -> Result<usize, String> {
    crate::commands::task_parser::parse_and_create_tasks_internal(
        &project_id,
        &message_id,
        &message_content,
        &db.0,
        &app,
    )
}
