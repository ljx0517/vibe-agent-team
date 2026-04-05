use log::{error, info};
use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::commands::teammate::start_task_subagent;
use crate::process::registry::build_user_message;

// ---------------------------------------------------------------------------
// Internal row types (only used within this module)
// ---------------------------------------------------------------------------

struct TaskRow {
    id: String,
    title: String,
    description: Option<String>,
    role_type: Option<String>,
    assignee_project_agent_id: Option<String>,
    qa_fail_count: i32,
    qa_notes: Option<String>,
    wave: Option<i32>,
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

/// Check if a task's files overlap with any currently in_progress task.
fn has_file_conflict(
    db: &std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    project_id: &str,
    task_id: &str,
) -> bool {
    let conn = match db.lock() {
        Ok(c) => c,
        Err(_) => return false,
    };

    // Get this task's touches_files
    let task_files: Option<String> = conn
        .query_row(
            "SELECT touches_files FROM tasks WHERE id = ?1",
            params![task_id],
            |row| row.get(0),
        )
        .unwrap_or(None);

    // No declared files → no conflict to detect
    let task_files_str = match task_files {
        Some(ref s) if !s.is_empty() => s.as_str(),
        _ => return false,
    };

    let task_set: std::collections::HashSet<String> =
        serde_json::from_str::<Vec<String>>(task_files_str)
            .unwrap_or_default()
            .into_iter()
            .collect();

    if task_set.is_empty() {
        return false;
    }

    // Get all in_progress tasks' touches_files in the same project
    let mut stmt = match conn.prepare(
        "SELECT touches_files FROM tasks
         WHERE project_id = ?1 AND status = 'in_progress' AND id != ?2 AND touches_files IS NOT NULL",
    ) {
        Ok(s) => s,
        Err(_) => return false,
    };

    let active_files: Vec<String> = match stmt.query_map(params![project_id, task_id], |row| row.get::<_, String>(0)) {
        Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
        Err(_) => return false,
    };

    for af in &active_files {
        if let Ok(files) = serde_json::from_str::<Vec<String>>(af) {
            for f in &files {
                if task_set.contains(f) {
                    info!("task_scheduler: file conflict detected on '{}' for task {}", f, task_id);
                    return true;
                }
            }
        }
    }

    false
}

/// Return true if this teammate has any running process (main or task subagent).
fn is_teammate_busy(
    registry: &std::sync::Arc<crate::process::ProcessRegistry>,
    project_agent_id: &str,
) -> bool {
    registry.has_teammate_busy(project_agent_id).unwrap_or(false)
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
    info!("[PIPELINE] ====== try_auto_assign_tasks START ====== project_id={}", project_id);

    // Project working_dir (for GSD plan reading; per-agent path resolved when assigning)
    let project_working_dir = {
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
    // Phase 1: open tasks → matching-role dev agents (wave-aware)
    // -----------------------------------------------------------------------

    // Wave scheduling: only assign tasks from the lowest incomplete wave.
    // Tasks without a wave (NULL) are always eligible.
    let current_wave: Option<i32> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("task_scheduler: db lock error (wave check): {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT MIN(wave) FROM tasks
             WHERE project_id = ?1 AND status IN ('open', 'in_progress') AND wave IS NOT NULL",
            params![&project_id],
            |row| row.get::<_, Option<i32>>(0),
        ).unwrap_or(None)
    };

    match current_wave {
        Some(w) => info!("[PIPELINE] wave_schedule: current_wave={}, project={}", w, project_id),
        None => info!("[PIPELINE] wave_schedule: no wave tasks found, all tasks eligible, project={}", project_id),
    }

    let open_tasks: Vec<TaskRow> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("task_scheduler: db lock error (phase1 tasks): {}", e);
                return;
            }
        };
        // Only select tasks that are either wave-less (NULL) or belong to the current wave
        let sql = match current_wave {
            Some(w) => format!(
                "SELECT id, title, description, role_type, assignee_project_agent_id, qa_fail_count, qa_notes, wave
                 FROM tasks
                 WHERE project_id = ?1 AND status = 'open' AND (wave IS NULL OR wave = {})
                 ORDER BY wave ASC NULLS FIRST, sort_order ASC, created_at DESC", w),
            None => "SELECT id, title, description, role_type, assignee_project_agent_id, qa_fail_count, qa_notes, wave
                 FROM tasks
                 WHERE project_id = ?1 AND status = 'open'
                 ORDER BY wave ASC NULLS FIRST, sort_order ASC, created_at DESC".to_string(),
        };
        let mut stmt = match conn.prepare(&sql) {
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
                assignee_project_agent_id: row.get(4)?,
                qa_fail_count: row.get(5)?,
                qa_notes: row.get(6)?,
                wave: row.get(7)?,
            })
        }) {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => {
                error!("task_scheduler: query error (open tasks): {}", e);
                return;
            }
        }
    };

    info!("[PIPELINE] open_tasks: count={}, project={}", open_tasks.len(), project_id);
    for task in &open_tasks {
        info!("[PIPELINE] evaluating task: id={}, title={}, wave={:?}, role={:?}",
            task.id, task.title, task.wave, task.role_type);
        // --- Hybrid dispatch: 3 modes ---
        // Mode 1: Pre-assigned agent (assignee_project_agent_id is set)
        // Mode 2: Match by role_type
        // Mode 3: No role_type → any idle non-teamlead/pm agent

        let agent: AgentRow;

        if let Some(ref assigned_pa_id) = task.assignee_project_agent_id {
            // Mode 1: designated agent — just look it up
            let found = {
                let conn = match db.lock() {
                    Ok(c) => c,
                    Err(e) => { error!("task_scheduler: db lock (mode1): {}", e); continue; }
                };
                conn.query_row(
                    "SELECT pa.id, pa.agent_id, a.name, a.icon
                     FROM project_agents pa
                     INNER JOIN agents a ON pa.agent_id = a.id
                     WHERE pa.id = ?1",
                    params![assigned_pa_id],
                    |row| Ok(AgentRow {
                        project_agent_id: row.get(0)?,
                        agent_id: row.get(1)?,
                        agent_name: row.get(2)?,
                        agent_icon: row.get(3)?,
                    }),
                ).ok()
            };
            match found {
                Some(a) if !is_teammate_busy(&registry, &a.project_agent_id) => { agent = a; }
                Some(_) => {
                    info!("task_scheduler: designated agent {} busy for task {}", assigned_pa_id, task.id);
                    continue;
                }
                None => {
                    info!("task_scheduler: designated agent {} not found for task {}", assigned_pa_id, task.id);
                    continue;
                }
            }
        } else {
            // Mode 2 or 3: find candidates
            let query = if let Some(ref r) = task.role_type {
                if !r.is_empty() {
                    // Mode 2: match by role_type
                    format!(
                        "SELECT pa.id, pa.agent_id, a.name, a.icon
                         FROM project_agents pa
                         INNER JOIN agents a ON pa.agent_id = a.id
                         WHERE pa.project_id = '{}' AND a.role_type = '{}'",
                        project_id, r
                    )
                } else {
                    // Mode 3: any non-teamlead/pm agent
                    format!(
                        "SELECT pa.id, pa.agent_id, a.name, a.icon
                         FROM project_agents pa
                         INNER JOIN agents a ON pa.agent_id = a.id
                         WHERE pa.project_id = '{}' AND a.role_type NOT IN ('teamlead', 'pm')",
                        project_id
                    )
                }
            } else {
                // Mode 3
                format!(
                    "SELECT pa.id, pa.agent_id, a.name, a.icon
                     FROM project_agents pa
                     INNER JOIN agents a ON pa.agent_id = a.id
                     WHERE pa.project_id = '{}' AND a.role_type NOT IN ('teamlead', 'pm')",
                    project_id
                )
            };

            let candidates: Vec<AgentRow> = {
                let conn = match db.lock() {
                    Ok(c) => c,
                    Err(e) => { error!("task_scheduler: db lock (mode2/3): {}", e); continue; }
                };
                let mut stmt = match conn.prepare(&query) {
                    Ok(s) => s,
                    Err(e) => { error!("task_scheduler: prepare (mode2/3): {}", e); continue; }
                };
                match stmt.query_map([], |row| {
                    Ok(AgentRow {
                        project_agent_id: row.get(0)?,
                        agent_id: row.get(1)?,
                        agent_name: row.get(2)?,
                        agent_icon: row.get(3)?,
                    })
                }) {
                    Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
                    Err(e) => { error!("task_scheduler: query (mode2/3): {}", e); continue; }
                }
            };

            let idle_agent = candidates
                .into_iter()
                .find(|a| !is_teammate_busy(&registry, &a.project_agent_id));

            match idle_agent {
                Some(a) => { agent = a; }
                None => {
                    info!("task_scheduler: no idle agent for task {}", task.id);
                    continue;
                }
            }
        }

        // File conflict check: skip if another in_progress task touches the same files
        if has_file_conflict(&db, &project_id, &task.id) {
            info!("task_scheduler: skipping task {} due to file conflict", task.id);
            continue;
        }

        let project_path = match {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error getting project path for agent: {}", e);
                    continue;
                }
            };
            crate::commands::agents::get_project_path_for_project_agent(&conn, &project_id, &agent.project_agent_id)
        } {
            Ok(p) => p,
            Err(e) => {
                error!("task_scheduler: project path for agent {}: {}", agent.project_agent_id, e);
                continue;
            }
        };

        info!(
            "[PIPELINE] assign: task_id={}, task_title={}, wave={:?} → agent={} ({}), cwd={}",
            task.id, task.title, task.wave, agent.agent_name, agent.project_agent_id, project_path
        );

        let run_id = match start_task_subagent(
            app.clone(),
            agent.project_agent_id.clone(),
            agent.agent_id.clone(),
            project_path.clone(),
            project_id.clone(),
            task.id.clone(),
            None,
            db.clone(),
            registry.clone(),
        ) {
            Ok(id) => id,
            Err(e) => {
                error!(
                    "task_scheduler: failed to start task subagent for {}: {}",
                    agent.project_agent_id, e
                );
                continue;
            }
        };

        info!("[PIPELINE] subagent_started: run_id={}, task_id={}", run_id, task.id);

        let msg = build_task_message(task);
        let json_msg = build_user_message(&msg);
        if let Err(e) = registry.send_to_process_async(&run_id, &json_msg).await {
            error!("[PIPELINE] send_failed: run_id={}, task_id={}, error={}", run_id, task.id, e);
        } else {
            info!("[PIPELINE] task_dispatched: run_id={}, task_id={}, msg_len={}", run_id, task.id, msg.len());
        }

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
                    &run_id,
                    &task.id,
                ],
            ) {
                error!("task_scheduler: failed to update task (phase1): {}", e);
                continue;
            }
        }

        let payload = TaskChangedPayload {
            project_id: project_id.clone(),
            task: serde_json::json!({
                "id": task.id,
                "status": "in_progress",
                "assignee_agent_id": agent.agent_id,
                "assignee_project_agent_id": agent.project_agent_id,
                "assignee_agent_name": agent.agent_name,
                "assignee_agent_icon": agent.agent_icon,
                "session_id": run_id,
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
            "SELECT id, title, description, role_type, assignee_project_agent_id, qa_fail_count, qa_notes, wave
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
                assignee_project_agent_id: row.get(4)?,
                qa_fail_count: row.get(5)?,
                qa_notes: row.get(6)?,
                wave: row.get(7)?,
            })
        }) {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => {
                error!("task_scheduler: query error (testing tasks): {}", e);
                return;
            }
        }
    };

    info!("[PIPELINE] testing_tasks: count={}, project={}", testing_tasks.len(), project_id);
    for task in &testing_tasks {
        info!("[PIPELINE] qa_evaluate: task_id={}, task_title={}, wave={:?}", task.id, task.title, task.wave);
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
            .find(|a| !is_teammate_busy(&registry, &a.project_agent_id));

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

        let project_path = match {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    error!("task_scheduler: db lock error getting project path for QA agent: {}", e);
                    continue;
                }
            };
            crate::commands::agents::get_project_path_for_project_agent(&conn, &project_id, &qa_agent.project_agent_id)
        } {
            Ok(p) => p,
            Err(e) => {
                error!("task_scheduler: project path for QA agent {}: {}", qa_agent.project_agent_id, e);
                continue;
            }
        };

        info!(
            "task_scheduler: assigning testing task {} to QA agent {} (subagent)",
            task.id, qa_agent.project_agent_id
        );

        let run_id = match start_task_subagent(
            app.clone(),
            qa_agent.project_agent_id.clone(),
            qa_agent.agent_id.clone(),
            project_path.clone(),
            project_id.clone(),
            task.id.clone(),
            None,
            db.clone(),
            registry.clone(),
        ) {
            Ok(id) => id,
            Err(e) => {
                error!(
                    "task_scheduler: failed to start QA subagent for {}: {}",
                    qa_agent.project_agent_id, e
                );
                continue;
            }
        };

        let msg = build_qa_message(task);
        let json_msg = build_user_message(&msg);
        if let Err(e) = registry.send_to_process_async(&run_id, &json_msg).await {
            error!("task_scheduler: failed to send QA message to subagent: {}", e);
        }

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
                    &run_id,
                    &task.id,
                ],
            ) {
                error!("task_scheduler: failed to update task (phase2): {}", e);
                continue;
            }
        }

        let payload = TaskChangedPayload {
            project_id: project_id.clone(),
            task: serde_json::json!({
                "id": task.id,
                "status": "testing",
                "assignee_agent_id": qa_agent.agent_id,
                "assignee_project_agent_id": qa_agent.project_agent_id,
                "assignee_agent_name": qa_agent.agent_name,
                "assignee_agent_icon": qa_agent.agent_icon,
                "session_id": run_id,
            }),
            old_status: "testing".to_string(),
        };
        let _ = app.emit(&format!("task-changed:{}", project_id), &payload);
    }

    // -----------------------------------------------------------------------
    // GSDT: try to assign one open gsd_assignments plan to an idle teammate
    // -----------------------------------------------------------------------
    let registry_state = crate::process::ProcessRegistryState(registry.clone());
    if crate::commands::gsdt::try_assign_one_gsdt_plan(
        &project_id,
        &project_working_dir,
        &db,
        &registry_state,
        &app,
    )
    .await
    {
        info!("try_auto_assign_tasks: assigned one GSDT plan for project_id={}", project_id);
    }

    info!("[PIPELINE] ====== try_auto_assign_tasks END ====== project_id={}", project_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_task(title: &str, desc: Option<&str>, qa_fail_count: i32, qa_notes: Option<&str>, wave: Option<i32>) -> TaskRow {
        TaskRow {
            id: "task-1".to_string(),
            title: title.to_string(),
            description: desc.map(|s| s.to_string()),
            role_type: Some("backend".to_string()),
            assignee_project_agent_id: None,
            qa_fail_count,
            qa_notes: qa_notes.map(|s| s.to_string()),
            wave,
        }
    }

    #[test]
    fn test_build_task_message_first_attempt() {
        let task = make_task("实现用户注册 API", Some("POST /api/register"), 0, None, Some(1));
        let msg = build_task_message(&task);
        assert!(msg.contains("实现用户注册 API"));
        assert!(msg.contains("POST /api/register"));
        assert!(!msg.contains("QA 反馈"));
    }

    #[test]
    fn test_build_task_message_after_qa_fail() {
        let task = make_task("实现登录", Some("POST /api/login"), 2, Some("密码校验逻辑有误"), Some(1));
        let msg = build_task_message(&task);
        assert!(msg.contains("实现登录"));
        assert!(msg.contains("QA 反馈 第2次"));
        assert!(msg.contains("密码校验逻辑有误"));
        assert!(msg.contains("请根据以上 QA 反馈修复问题"));
    }

    #[test]
    fn test_build_task_message_no_description() {
        let task = make_task("简单任务", None, 0, None, None);
        let msg = build_task_message(&task);
        assert!(msg.contains("简单任务"));
    }

    #[test]
    fn test_build_qa_message() {
        let task = make_task("实现用户注册", Some("包含邮箱验证"), 0, None, Some(1));
        let msg = build_qa_message(&task);
        assert!(msg.contains("请对以下任务的实现进行测试验证"));
        assert!(msg.contains("实现用户注册"));
        assert!(msg.contains("包含邮箱验证"));
    }

    #[test]
    fn test_has_file_conflict_detected() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT, working_dir TEXT);
            CREATE TABLE tasks (
                id TEXT PRIMARY KEY, project_id TEXT, title TEXT, status TEXT,
                touches_files TEXT, wave INTEGER
            );
            INSERT INTO projects VALUES ('p1', 'Test', '/tmp');
            INSERT INTO tasks VALUES ('t1', 'p1', 'Task A', 'open',
                '[\"src/api.rs\", \"src/db.rs\"]', 1);
            INSERT INTO tasks VALUES ('t2', 'p1', 'Task B', 'in_progress',
                '[\"src/api.rs\", \"src/auth.rs\"]', 1);
        ").unwrap();

        let db = std::sync::Arc::new(std::sync::Mutex::new(conn));
        assert!(has_file_conflict(&db, "p1", "t1"), "should detect conflict on src/api.rs");
    }

    #[test]
    fn test_has_file_conflict_no_overlap() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT, working_dir TEXT);
            CREATE TABLE tasks (
                id TEXT PRIMARY KEY, project_id TEXT, title TEXT, status TEXT,
                touches_files TEXT, wave INTEGER
            );
            INSERT INTO projects VALUES ('p1', 'Test', '/tmp');
            INSERT INTO tasks VALUES ('t1', 'p1', 'Task A', 'open',
                '[\"src/api.rs\"]', 1);
            INSERT INTO tasks VALUES ('t2', 'p1', 'Task B', 'in_progress',
                '[\"src/auth.rs\"]', 1);
        ").unwrap();

        let db = std::sync::Arc::new(std::sync::Mutex::new(conn));
        assert!(!has_file_conflict(&db, "p1", "t1"), "no overlap → no conflict");
    }

    #[test]
    fn test_has_file_conflict_no_touches_files() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE projects (id TEXT PRIMARY KEY, name TEXT, working_dir TEXT);
            CREATE TABLE tasks (
                id TEXT PRIMARY KEY, project_id TEXT, title TEXT, status TEXT,
                touches_files TEXT, wave INTEGER
            );
            INSERT INTO projects VALUES ('p1', 'Test', '/tmp');
            INSERT INTO tasks VALUES ('t1', 'p1', 'Task A', 'open', NULL, 1);
        ").unwrap();

        let db = std::sync::Arc::new(std::sync::Mutex::new(conn));
        assert!(!has_file_conflict(&db, "p1", "t1"), "NULL touches_files → no conflict");
    }
}
