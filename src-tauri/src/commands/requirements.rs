use crate::commands::agents::AgentDb;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

/// Requirement state enum
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum RequirementState {
    Init,
    Collecting,
    Reviewing,
    Finalized,
}

impl RequirementState {
    pub fn as_str(&self) -> &str {
        match self {
            RequirementState::Init => "init",
            RequirementState::Collecting => "collecting",
            RequirementState::Reviewing => "reviewing",
            RequirementState::Finalized => "finalized",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "collecting" => RequirementState::Collecting,
            "reviewing" => RequirementState::Reviewing,
            "finalized" => RequirementState::Finalized,
            _ => RequirementState::Init,
        }
    }
}

/// Requirement state record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequirementStateRecord {
    pub id: String,
    pub project_id: String,
    pub state: String,
    pub requirements_doc_path: Option<String>,
    pub gsd_triggered: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Requirement review record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequirementReview {
    pub id: String,
    pub project_id: String,
    pub round: i32,
    pub agent_role: String,
    pub content: String,
    pub created_at: String,
}

/// Create a new requirement state for a project
#[tauri::command]
pub async fn create_requirement_state(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<RequirementStateRecord, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO requirement_states (id, project_id, state, created_at, updated_at)
         VALUES (?1, ?2, 'init', ?3, ?4)",
        params![id, project_id, now, now],
    )
    .map_err(|e| e.to_string())?;

    Ok(RequirementStateRecord {
        id,
        project_id,
        state: "init".to_string(),
        requirements_doc_path: None,
        gsd_triggered: false,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Get requirement state for a project
#[tauri::command]
pub async fn get_requirement_state(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Option<RequirementStateRecord>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let result = conn.query_row(
        "SELECT id, project_id, state, requirements_doc_path, gsd_triggered, created_at, updated_at
         FROM requirement_states WHERE project_id = ?1",
        params![project_id],
        |row| {
            Ok(RequirementStateRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
                requirements_doc_path: row.get(3)?,
                gsd_triggered: row.get::<_, i32>(4)? != 0,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    );

    match result {
        Ok(record) => Ok(Some(record)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Update requirement state
#[tauri::command]
pub async fn update_requirement_state(
    db: State<'_, AgentDb>,
    project_id: String,
    state: String,
    requirements_doc_path: Option<String>,
) -> Result<RequirementStateRecord, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let now = chrono::Utc::now().to_rfc3339();

    // Check if record exists
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM requirement_states WHERE project_id = ?1",
            params![project_id],
            |_| Ok(true),
        )
        .unwrap_or(false);

    if !exists {
        // Create new record if not exists
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO requirement_states (id, project_id, state, requirements_doc_path, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, project_id, state, requirements_doc_path, now, now],
        )
        .map_err(|e| e.to_string())?;

        return Ok(RequirementStateRecord {
            id,
            project_id,
            state,
            requirements_doc_path,
            gsd_triggered: false,
            created_at: now.clone(),
            updated_at: now,
        });
    }

    // Update existing record
    conn.execute(
        "UPDATE requirement_states
         SET state = ?1, requirements_doc_path = ?2, updated_at = ?3
         WHERE project_id = ?4",
        params![state, requirements_doc_path, now, project_id],
    )
    .map_err(|e| e.to_string())?;

    // Fetch and return updated record
    conn.query_row(
        "SELECT id, project_id, state, requirements_doc_path, gsd_triggered, created_at, updated_at
         FROM requirement_states WHERE project_id = ?1",
        params![project_id],
        |row| {
            Ok(RequirementStateRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
                requirements_doc_path: row.get(3)?,
                gsd_triggered: row.get::<_, i32>(4)? != 0,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// Mark requirement as GSD triggered
#[tauri::command]
pub async fn trigger_gsd_for_requirement(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<RequirementStateRecord, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "UPDATE requirement_states SET gsd_triggered = 1, updated_at = ?1 WHERE project_id = ?2",
        params![now, project_id],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, state, requirements_doc_path, gsd_triggered, created_at, updated_at
         FROM requirement_states WHERE project_id = ?1",
        params![project_id],
        |row| {
            Ok(RequirementStateRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
                requirements_doc_path: row.get(3)?,
                gsd_triggered: row.get::<_, i32>(4)? != 0,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// Add a requirement review
#[tauri::command]
pub async fn add_requirement_review(
    db: State<'_, AgentDb>,
    project_id: String,
    round: i32,
    agent_role: String,
    content: String,
) -> Result<RequirementReview, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO requirement_reviews (id, project_id, round, agent_role, content, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, project_id, round, agent_role, content, now],
    )
    .map_err(|e| e.to_string())?;

    Ok(RequirementReview {
        id,
        project_id,
        round,
        agent_role,
        content,
        created_at: now,
    })
}

/// Get requirement reviews for a project
#[tauri::command]
pub async fn get_requirement_reviews(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<RequirementReview>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, round, agent_role, content, created_at
             FROM requirement_reviews WHERE project_id = ?1 ORDER BY round, created_at",
        )
        .map_err(|e| e.to_string())?;

    let reviews = stmt
        .query_map(params![project_id], |row| {
            Ok(RequirementReview {
                id: row.get(0)?,
                project_id: row.get(1)?,
                round: row.get(2)?,
                agent_role: row.get(3)?,
                content: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(reviews)
}


/// Start requirement review by transitioning to reviewing state
#[tauri::command]
pub async fn start_requirement_review(
    db: State<'_, AgentDb>,
    project_id: String,
    requirements_doc_path: String,
) -> Result<RequirementStateRecord, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let now = chrono::Utc::now().to_rfc3339();

    // Check if record exists
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM requirement_states WHERE project_id = ?1",
            params![project_id],
            |_| Ok(true),
        )
        .unwrap_or(false);

    if !exists {
        // Create new record with reviewing state
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO requirement_states (id, project_id, state, requirements_doc_path, created_at, updated_at)
             VALUES (?1, ?2, 'reviewing', ?3, ?4, ?5)",
            params![id, project_id, requirements_doc_path, now, now],
        )
        .map_err(|e| e.to_string())?;

        return Ok(RequirementStateRecord {
            id,
            project_id,
            state: "reviewing".to_string(),
            requirements_doc_path: Some(requirements_doc_path),
            gsd_triggered: false,
            created_at: now.clone(),
            updated_at: now,
        });
    }

    // Update existing record to reviewing state
    conn.execute(
        "UPDATE requirement_states
         SET state = 'reviewing', requirements_doc_path = ?1, updated_at = ?2
         WHERE project_id = ?3",
        params![requirements_doc_path, now, project_id],
    )
    .map_err(|e| e.to_string())?;

    // Fetch and return updated record
    conn.query_row(
        "SELECT id, project_id, state, requirements_doc_path, gsd_triggered, created_at, updated_at
         FROM requirement_states WHERE project_id = ?1",
        params![project_id],
        |row| {
            Ok(RequirementStateRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
                requirements_doc_path: row.get(3)?,
                gsd_triggered: row.get::<_, i32>(4)? != 0,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// Get the current review round number for a project
#[tauri::command]
pub async fn get_current_review_round(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<i32, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let max_round: i32 = conn
        .query_row(
            "SELECT COALESCE(MAX(round), 0) FROM requirement_reviews WHERE project_id = ?1",
            params![project_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    Ok(max_round)
}

/// Generate review broadcast content for @all
/// Returns the content to send to all team members for requirement review
#[tauri::command]
pub fn generate_review_broadcast_content(
    project_id: String,
    requirements_doc_path: String,
    round: i32,
) -> String {
    format!(
        r#"## 需求评审请求 (第 {} 轮)

项目 ID: {}

请评估当前需求文档：
{}

**请从以下角度给出评审意见：**
1. **完整性** - 需求是否覆盖了核心功能？
2. **可行性** - 技术上是否可实现？
3. **优先级** - 哪些是 MVP 必需的？
4. **风险** - 存在哪些潜在问题？

请直接回复您的评审意见。"#,
        round, project_id, requirements_doc_path
    )
}

/// Finalize requirements after review is complete
#[tauri::command]
pub async fn finalize_requirements(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<RequirementStateRecord, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let now = chrono::Utc::now().to_rfc3339();

    conn.execute(
        "UPDATE requirement_states
         SET state = 'finalized', updated_at = ?1
         WHERE project_id = ?2",
        params![now, project_id],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, state, requirements_doc_path, gsd_triggered, created_at, updated_at
         FROM requirement_states WHERE project_id = ?1",
        params![project_id],
        |row| {
            Ok(RequirementStateRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                state: row.get(2)?,
                requirements_doc_path: row.get(3)?,
                gsd_triggered: row.get::<_, i32>(4)? != 0,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// GSD trigger result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdTriggerResult {
    pub triggered: bool,
    pub message: String,
    pub project_id: String,
    pub project_path: Option<String>,
}

/// Trigger GSD planning after requirements are finalized
/// This should be called after finalize_requirements to start GSD workflow
#[tauri::command]
pub async fn trigger_gsd_after_finalized(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<GsdTriggerResult, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Get project info
    let project_path: Option<String> = conn
        .query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .ok();

    // Check if requirements are finalized
    let state: Option<String> = conn
        .query_row(
            "SELECT state FROM requirement_states WHERE project_id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .ok();

    let is_finalized = state.map(|s| s == "finalized").unwrap_or(false);

    if !is_finalized {
        return Ok(GsdTriggerResult {
            triggered: false,
            message: "Requirements are not finalized yet".to_string(),
            project_id,
            project_path,
        });
    }

    // Check if GSD already triggered
    let gsd_triggered: bool = conn
        .query_row(
            "SELECT gsd_triggered FROM requirement_states WHERE project_id = ?1",
            params![&project_id],
            |row| row.get::<_, i32>(0),
        )
        .map(|v| v != 0)
        .unwrap_or(false);

    if gsd_triggered {
        return Ok(GsdTriggerResult {
            triggered: false,
            message: "GSDT already triggered for this project".to_string(),
            project_id,
            project_path,
        });
    }

    // Mark as GSD triggered
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute(
        "UPDATE requirement_states SET gsd_triggered = 1, updated_at = ?1 WHERE project_id = ?2",
        params![now, project_id],
    )
    .map_err(|e| e.to_string())?;

    Ok(GsdTriggerResult {
        triggered: true,
        message: format!(
            "GSDT triggered for project {}. Use /gsdt:new-milestone or /gsdt:plan-phase to start planning.",
            project_id
        ),
        project_id,
        project_path,
    })
}

/// Check if project has finalized requirements and is ready for GSD
#[tauri::command]
pub async fn check_gsd_ready(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<bool, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let result: Option<(String, bool)> = conn
        .query_row(
            "SELECT state, gsd_triggered FROM requirement_states WHERE project_id = ?1",
            params![&project_id],
            |row| Ok((row.get(0)?, row.get::<_, i32>(1)? != 0)),
        )
        .ok();

    match result {
        Some((state, gsd_triggered)) => {
            Ok(state == "finalized" && !gsd_triggered)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_requirement_state_enum() {
        assert_eq!(RequirementState::Init.as_str(), "init");
        assert_eq!(RequirementState::Collecting.as_str(), "collecting");
        assert_eq!(RequirementState::Reviewing.as_str(), "reviewing");
        assert_eq!(RequirementState::Finalized.as_str(), "finalized");

        assert_eq!(RequirementState::from_str("init"), RequirementState::Init);
        assert_eq!(RequirementState::from_str("collecting"), RequirementState::Collecting);
        assert_eq!(RequirementState::from_str("reviewing"), RequirementState::Reviewing);
        assert_eq!(RequirementState::from_str("finalized"), RequirementState::Finalized);
        assert_eq!(RequirementState::from_str("unknown"), RequirementState::Init);
    }

    #[test]
    fn test_generate_review_broadcast_content() {
        let content = generate_review_broadcast_content(
            "proj-123".to_string(),
            "/path/to/requirements.md".to_string(),
            1,
        );

        assert!(content.contains("需求评审请求"));
        assert!(content.contains("第 1 轮"));
        assert!(content.contains("proj-123"));
        assert!(content.contains("完整性"));
        assert!(content.contains("可行性"));
        assert!(content.contains("优先级"));
        assert!(content.contains("风险"));
    }
}
