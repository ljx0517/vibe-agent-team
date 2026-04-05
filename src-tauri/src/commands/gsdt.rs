//! GSDT (Get Shit Done Team) integration: read plans from .planning/phases, minimal assignment state.
//! Task list and completion come from GSDT files; runtime assignment in gsd_assignments table.

use log::{error, info};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{AppHandle, Emitter};

use crate::commands::teammate::start_task_subagent;
use crate::process::registry::build_user_message;

/// Plan info read from .planning/phases (no DB assignment yet).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdtPlanInfo {
    pub plan_id: String,
    pub phase_dir: String,
    pub phase_number: String,
    pub wave: i32,
    pub objective: String,
    pub files_modified: Vec<String>,
    pub has_summary: bool,
}

/// Plan frontmatter as parsed from PLAN.md (minimal set).
#[derive(Debug, Deserialize)]
struct PlanFrontmatter {
    phase: Option<String>,
    plan: Option<String>,
    wave: Option<i32>,
    #[serde(alias = "files_modified")]
    files_modified: Option<serde_yaml::Value>,
}

/// One plan with its assignment status (for API response).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdtPlanWithAssignment {
    #[serde(flatten)]
    pub plan: GsdtPlanInfo,
    pub status: String,
    pub assignee_project_agent_id: Option<String>,
    pub assignee_agent_name: Option<String>,
    pub session_id: Option<String>,
}

fn extract_objective(body: &str) -> String {
    const OPEN: &str = "<objective>";
    const CLOSE: &str = "</objective>";
    let body_lower = body.to_lowercase();
    let open_lower = OPEN.to_lowercase();
    let close_lower = CLOSE.to_lowercase();
    if let Some(start) = body_lower.find(&open_lower) {
        let content_start = start + OPEN.len();
        if let Some(end) = body_lower[content_start..].find(&close_lower) {
            let content = body[content_start..content_start + end].trim();
            return content.lines().next().unwrap_or(content).trim().to_string();
        }
    }
    String::new()
}

fn parse_files_modified(value: Option<&serde_yaml::Value>) -> Vec<String> {
    let value = match value {
        Some(v) => v,
        None => return vec![],
    };
    if let Some(arr) = value.as_sequence() {
        return arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
    }
    if let Some(s) = value.as_str() {
        return vec![s.to_string()];
    }
    vec![]
}

/// Scan .planning/phases for a project and return all plans (with or without SUMMARY).
pub fn read_plans_from_project(project_path: &str) -> Vec<GsdtPlanInfo> {
    let phases_dir = Path::new(project_path).join(".planning").join("phases");
    if !phases_dir.is_dir() {
        return vec![];
    }

    let mut plans = Vec::new();
    let mut phase_dirs: Vec<_> = std::fs::read_dir(&phases_dir)
        .map_err(|e| {
            error!("gsd: read_dir phases: {}", e);
        })
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().into_string().unwrap_or_default())
        .collect();
    phase_dirs.sort();

    for phase_dir in phase_dirs {
        let phase_path = phases_dir.join(&phase_dir);
        let phase_number = phase_dir
            .split('-')
            .next()
            .unwrap_or("")
            .trim_start_matches('0')
            .to_string();
        if phase_number.is_empty() {
            continue;
        }

        let phase_files: Vec<_> = std::fs::read_dir(&phase_path)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().into_string().unwrap_or_default())
            .collect();

        let summary_files: std::collections::HashSet<String> = phase_files
            .iter()
            .filter(|f| f.ends_with("-SUMMARY.md") || f.as_str() == "SUMMARY.md")
            .map(|f| {
                f.replace("-SUMMARY.md", "")
                    .replace("SUMMARY.md", "")
            })
            .collect();

        for f in &phase_files {
            if !f.ends_with("-PLAN.md") && f.as_str() != "PLAN.md" {
                continue;
            }
            let plan_id = f
                .replace("-PLAN.md", "")
                .replace("PLAN.md", "");
            if plan_id.is_empty() {
                continue;
            }

            let plan_path = phase_path.join(f);
            let content = match std::fs::read_to_string(&plan_path) {
                Ok(c) => c,
                Err(e) => {
                    error!("gsd: read plan {}: {}", plan_path.display(), e);
                    continue;
                }
            };

            let (frontmatter, body) = if content.starts_with("---") {
                match content[4..].find("---") {
                    Some(i) => (
                        content[4..4 + i].trim().to_string(),
                        content[4 + i + 3..].trim_start().to_string(),
                    ),
                    None => (String::new(), content),
                }
            } else {
                (String::new(), content)
            };

            let fm: PlanFrontmatter = serde_yaml::from_str(&frontmatter).unwrap_or(PlanFrontmatter {
                phase: None,
                plan: None,
                wave: None,
                files_modified: None,
            });

            let wave = fm.wave.unwrap_or(1);
            let files_modified = if let Some(ref v) = fm.files_modified {
                parse_files_modified(Some(v))
            } else {
                vec![]
            };
            let objective = extract_objective(&body);
            let has_summary = summary_files.contains(&plan_id);

            plans.push(GsdtPlanInfo {
                plan_id: plan_id.clone(),
                phase_dir: phase_dir.clone(),
                phase_number: phase_number.clone(),
                wave,
                objective: if objective.is_empty() {
                    format!("Plan {}", plan_id)
                } else {
                    objective
                },
                files_modified,
                has_summary,
            });
        }
    }

    plans
}

/// List GSDT plans for a project, merged with gsd_assignments status.
#[tauri::command]
pub async fn list_gsdt_plans(
    project_id: String,
    db: tauri::State<'_, crate::commands::agents::AgentDb>,
) -> Result<Vec<GsdtPlanWithAssignment>, String> {
    let project_path = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        )
        .map_err(|e| e.to_string())?
    };

    let plans = read_plans_from_project(&project_path);

    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let mut result = Vec::with_capacity(plans.len());
    for plan in plans {
        let (status, assignee_pa, assignee_name, session_id) = match conn.query_row(
            "SELECT status, assignee_project_agent_id, assignee_agent_name, session_id
             FROM gsd_assignments WHERE project_id = ?1 AND plan_id = ?2",
            params![&project_id, &plan.plan_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        ).optional().map_err(|e| e.to_string())? {
            Some(t) => t,
            None => (
                if plan.has_summary {
                    "completed".to_string()
                } else {
                    "open".to_string()
                },
                None,
                None,
                None,
            ),
        };

        let status = if plan.has_summary {
            "completed".to_string()
        } else {
            status
        };

        result.push(GsdtPlanWithAssignment {
            plan,
            status,
            assignee_project_agent_id: assignee_pa,
            assignee_agent_name: assignee_name,
            session_id,
        });
    }

    Ok(result)
}

/// Enqueue phase for execution: insert open assignments for wave-1 plans that have no SUMMARY.
#[tauri::command]
pub async fn gsdt_execute_phase(
    project_id: String,
    phase_number: String,
    db: tauri::State<'_, crate::commands::agents::AgentDb>,
) -> Result<GsdtExecutePhaseResult, String> {
    let project_path = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        )
        .map_err(|e| e.to_string())?
    };

    let all_plans = read_plans_from_project(&project_path);
    let pad = |n: i32| format!("{:02}", n);
    let phase_num: i32 = phase_number.trim().parse().unwrap_or(1);
    let phase_prefix = format!("{}-", pad(phase_num));
    let phase_plans: Vec<_> = all_plans
        .into_iter()
        .filter(|p| p.phase_dir.starts_with(&phase_prefix) || p.phase_number == phase_number.trim().trim_start_matches('0'))
        .filter(|p| !p.has_summary)
        .collect();

    if phase_plans.is_empty() {
        return Ok(GsdtExecutePhaseResult {
            phase_number: phase_number.clone(),
            enqueued: 0,
            message: "No incomplete plans in this phase".to_string(),
        });
    }

    let wave1: Vec<_> = phase_plans
        .iter()
        .filter(|p| p.wave == 1)
        .cloned()
        .collect();

    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let mut enqueued = 0;
    for plan in &wave1 {
        let exists: i32 = conn
            .query_row(
                "SELECT 1 FROM gsd_assignments WHERE project_id = ?1 AND plan_id = ?2",
                params![&project_id, &plan.plan_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);

        if exists == 0 {
            conn.execute(
                "INSERT INTO gsd_assignments (project_id, plan_id, phase_dir, wave, status)
                 VALUES (?1, ?2, ?3, ?4, 'open')",
                params![&project_id, &plan.plan_id, &plan.phase_dir, plan.wave],
            )
            .map_err(|e| e.to_string())?;
            enqueued += 1;
        }
    }

    let phase_number_clone = phase_number.clone();
    info!(
        "gsdt_execute_phase: project={} phase={} enqueued={}",
        project_id, phase_number_clone, enqueued
    );

    Ok(GsdtExecutePhaseResult {
        phase_number,
        enqueued,
        message: format!(
            "Enqueued {} plan(s) for phase {} wave 1. Scheduler will assign to teammates.",
            enqueued, phase_number_clone
        ),
    })
}

#[derive(Debug, Serialize)]
pub struct GsdtExecutePhaseResult {
    pub phase_number: String,
    pub enqueued: i32,
    pub message: String,
}

/// Build the task message sent to a teammate when they are assigned a GSDT plan.
pub fn build_gsdt_plan_task_message(plan: &GsdtPlanInfo, project_path: &str) -> String {
    let plan_path = format!(
        ".planning/phases/{}/{}-PLAN.md",
        plan.phase_dir, plan.plan_id
    );
    let gsd_workflow = if Path::new(project_path)
        .join(".claude")
        .join("get-shit-done")
        .exists()
    {
        ".claude/get-shit-done/workflows/execute-plan.md"
    } else {
        "get-shit-done/workflows/execute-plan.md"
    };

    format!(
        r#"【GSDT 计划执行任务】

请按 GSDT 流程执行以下计划（不要当普通需求做）。

**计划文件（必须先 Read）：** {}
**目标：** {}

**执行要求：**
1. 使用 Read 工具读取上述 PLAN 文件及 .planning/STATE.md、.planning/config.json（若存在）。
2. 按照项目内 {} 的流程执行该计划中的每个 <task>。
3. 每完成一个 task 做一次原子 git commit。
4. 全部 task 完成后，在该阶段目录下创建 {}-SUMMARY.md，并更新 .planning/STATE.md 与 ROADMAP.md（可用 gsd-tools 或按 workflow 说明操作）。

**成功标准：** 所有 task 完成、有 commit、有 SUMMARY 文件。"#,
        plan_path, plan.objective, gsd_workflow, plan.plan_id
    )
}

/// True if any other in_progress GSDT plan in this project touches the same files.
fn has_file_conflict_gsdt(
    db: &std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    project_id: &str,
    current_plan_id: &str,
    current_files: &[String],
) -> bool {
    if current_files.is_empty() {
        return false;
    }
    let current_set: std::collections::HashSet<_> = current_files.iter().map(String::as_str).collect();
    let conn = match db.lock() {
        Ok(c) => c,
        Err(_) => return false,
    };
    let mut stmt = match conn.prepare(
        "SELECT touches_files FROM gsd_assignments
         WHERE project_id = ?1 AND status = 'in_progress' AND plan_id != ?2 AND touches_files IS NOT NULL",
    ) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let rows = match stmt.query_map(params![project_id, current_plan_id], |row| row.get::<_, String>(0)) {
        Ok(r) => r,
        Err(_) => return false,
    };
    for row in rows.flatten() {
        if let Ok(other) = serde_json::from_str::<Vec<String>>(&row) {
            if other.iter().any(|f| current_set.contains(f.as_str())) {
                return true;
            }
        }
    }
    false
}

/// Try to assign one open GSDT plan to an idle teammate; returns true if assigned.
pub async fn try_assign_one_gsdt_plan(
    project_id: &str,
    project_path: &str,
    db: &std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    registry: &crate::process::ProcessRegistryState,
    app: &AppHandle,
) -> bool {
    let (plan, phase_dir, _wave) = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                error!("gsdt scheduler: db lock: {}", e);
                return false;
            }
        };
        match conn.query_row(
            "SELECT plan_id, phase_dir, wave FROM gsd_assignments
             WHERE project_id = ?1 AND status = 'open' ORDER BY wave, plan_id LIMIT 1",
            params![project_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i32>(2)?)),
        ).optional() {
            Ok(Some(t)) => t,
            Ok(None) => return false,
            Err(_) => return false,
        }
    };

    let plans = read_plans_from_project(project_path);
    let plan_info = match plans.into_iter().find(|p| p.plan_id == plan && p.phase_dir == phase_dir) {
        Some(p) => p,
        None => return false,
    };
    if plan_info.has_summary {
        if let Ok(conn) = db.lock() {
            let _ = conn.execute(
                "UPDATE gsd_assignments SET status = 'completed', updated_at = datetime('now')
                 WHERE project_id = ?1 AND plan_id = ?2",
                params![project_id, &plan],
            );
        }
        return false;
    }

    let role_type = infer_role_from_plan(&plan_info);
    let candidates: Vec<(String, String, String, Option<String>)> = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(_) => return false,
        };
        let query = if role_type.is_empty() {
            "SELECT pa.id, pa.agent_id, a.name, a.icon FROM project_agents pa
             INNER JOIN agents a ON pa.agent_id = a.id
             WHERE pa.project_id = ?1 AND pa.role_type NOT IN ('teamlead', 'pm')
             ORDER BY pa.sort_order"
        } else {
            "SELECT pa.id, pa.agent_id, a.name, a.icon FROM project_agents pa
             INNER JOIN agents a ON pa.agent_id = a.id
             WHERE pa.project_id = ?1 AND pa.role_type = ?2
             ORDER BY pa.sort_order"
        };
        let mut stmt = match conn.prepare(query) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let params = if role_type.is_empty() {
            params![project_id]
        } else {
            params![project_id, &role_type]
        };
        match stmt.query_map(params, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        }) {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => return false,
        }
    };

    for (project_agent_id, agent_id, agent_name, agent_icon) in candidates {
        if registry.0.has_teammate_busy(&project_agent_id).unwrap_or(true) {
            continue;
        }
        if has_file_conflict_gsdt(db, project_id, &plan_info.plan_id, &plan_info.files_modified) {
            continue;
        }

        let agent_project_path = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(_) => continue,
            };
            match crate::commands::agents::get_project_path_for_project_agent(&conn, project_id, &project_agent_id) {
                Ok(p) => p,
                Err(_) => continue,
            }
        };

        let run_id = match start_task_subagent(
            app.clone(),
            project_agent_id.clone(),
            agent_id.clone(),
            agent_project_path.clone(),
            project_id.to_string(),
            format!("gsd:{}", plan_info.plan_id),
            None,
            db.clone(),
            registry.0.clone(),
        ) {
            Ok(id) => id,
            Err(e) => {
                error!("gsdt scheduler: start_task_subagent: {}", e);
                continue;
            }
        };

        let msg = build_gsdt_plan_task_message(&plan_info, &agent_project_path);
        let json_msg = build_user_message(&msg);
        if registry.0.send_to_process_async(&run_id, &json_msg).await.is_err() {
            continue;
        }

        let conn = match db.lock() {
            Ok(c) => c,
            Err(_) => return false,
        };
        let touches_json = serde_json::to_string(&plan_info.files_modified).unwrap_or_default();
        if conn.execute(
            "UPDATE gsd_assignments SET status = 'in_progress',
             assignee_project_agent_id = ?1, assignee_agent_id = ?2,
             assignee_agent_name = ?3, assignee_agent_icon = ?4, session_id = ?5,
             touches_files = ?6, updated_at = datetime('now')
             WHERE project_id = ?7 AND plan_id = ?8",
            params![
                &project_agent_id,
                &agent_id,
                &agent_name,
                &agent_icon,
                &run_id,
                &touches_json,
                project_id,
                &plan_info.plan_id,
            ],
        ).is_err() {
            return false;
        }

        let payload = serde_json::json!({
            "plan_id": plan_info.plan_id,
            "assignee_agent_name": agent_name,
            "session_id": run_id,
            "status": "in_progress"
        });
        let _ = app.emit(
            &format!("gsdt-assignment:{}", project_id),
            payload,
        );
        return true;
    }

    false
}

fn infer_role_from_plan(plan: &GsdtPlanInfo) -> String {
    let paths = plan.files_modified.join(" ");
    let obj = plan.objective.to_lowercase();
    if paths.contains("src/components") || paths.contains(".tsx") || paths.contains(".vue")
        || obj.contains("frontend") || obj.contains("ui") || obj.contains("组件")
    {
        return "frontend".to_string();
    }
    if paths.contains("src/api") || paths.contains("route.ts") || paths.contains(".rs")
        || obj.contains("backend") || obj.contains("api") || obj.contains("接口")
    {
        return "backend".to_string();
    }
    String::new()
}

use rusqlite::OptionalExtension;

/// 未完成的 GSD 会话信息（用于 App 启动时恢复）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnfinishedGsdtSession {
    pub project_id: String,
    pub project_name: String,
    pub project_path: String,
    pub plan_id: String,
    pub phase_dir: String,
    pub status: String,  // in_progress, testing
    pub session_id: Option<String>,  // Claude session_id 用于恢复
    pub assignee_agent_name: Option<String>,
    pub objective: String,
}

/// 检测所有未完成的 GSDT 会话
#[tauri::command]
pub fn get_unfinished_gsdt_sessions(
    db: tauri::State<'_, crate::commands::agents::AgentDb>,
) -> Result<Vec<UnfinishedGsdtSession>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // 查询 in_progress 或 testing 状态的 GSD 任务
    let mut stmt = conn.prepare(
        "SELECT ga.project_id, ga.plan_id, ga.phase_dir, ga.status, ga.session_id, ga.assignee_agent_name, p.name, p.working_dir
         FROM gsd_assignments ga
         JOIN projects p ON ga.project_id = p.id
         WHERE ga.status IN ('in_progress', 'testing')
         ORDER BY ga.updated_at DESC"
    ).map_err(|e| e.to_string())?;

    let sessions: Vec<UnfinishedGsdtSession> = stmt.query_map([], |row| {
        let project_id: String = row.get(0)?;
        let plan_id: String = row.get(1)?;
        let phase_dir: String = row.get(2)?;
        let status: String = row.get(3)?;
        let session_id: Option<String> = row.get(4)?;
        let assignee_agent_name: Option<String> = row.get(5)?;
        let project_name: String = row.get(6)?;
        let project_path: String = row.get(7)?;

        // 读取 PLAN 文件获取 objective
        let plan_path = Path::new(&project_path)
            .join(".planning")
            .join("phases")
            .join(&phase_dir)
            .join(format!("{}-PLAN.md", plan_id));

        let objective = if plan_path.exists() {
            std::fs::read_to_string(&plan_path)
                .ok()
                .and_then(|content| Some(extract_objective(&content)))
                .unwrap_or_else(|| "未命名计划".to_string())
        } else {
            "未命名计划".to_string()
        };

        Ok(UnfinishedGsdtSession {
            project_id,
            project_name,
            project_path,
            plan_id,
            phase_dir,
            status,
            session_id,
            assignee_agent_name,
            objective,
        })
    }).map_err(|e| e.to_string())?
    .filter_map(|r| r.ok())
    .collect();

    Ok(sessions)
}

/// 清除 GSDT 任务状态（用于恢复时重置）
#[tauri::command]
pub fn clear_gsdt_session(
    project_id: String,
    plan_id: String,
    db: tauri::State<'_, crate::commands::agents::AgentDb>,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE gsd_assignments SET status = 'open', session_id = NULL, assignee_project_agent_id = NULL, assignee_agent_id = NULL, assignee_agent_name = NULL, assignee_agent_icon = NULL WHERE project_id = ?1 AND plan_id = ?2",
        params![&project_id, &plan_id],
    ).map_err(|e| e.to_string())?;
    Ok(())
}
