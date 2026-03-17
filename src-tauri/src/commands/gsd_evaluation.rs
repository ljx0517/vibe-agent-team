//! GSD Evaluation: Team evaluation workflow for GSD planning options.
//! Integrates with PM and TeamLead roles for collective decision making.

use crate::commands::agents::AgentDb;
use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

/// GSD evaluation record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdEvaluation {
    pub id: String,
    pub project_id: String,
    pub phase_number: Option<String>,
    pub gsd_options: String,
    pub evaluation_round: i32,
    pub status: String,
    pub decision: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// GSD evaluation review from a team member
/// review_type: 'discussion' (discuss-phase team input) or 'evaluation' (plan-phase option evaluation)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdEvaluationReview {
    pub id: String,
    pub evaluation_id: String,
    pub agent_role: String,
    pub review_type: String,  // 'discussion' or 'evaluation'
    pub option_index: i32,
    pub option_title: Option<String>,
    pub pros: Option<String>,
    pub cons: Option<String>,
    pub recommendation: Option<i32>,
    pub feasibility: Option<String>,
    pub risks: Option<String>,
    pub created_at: String,
}

/// GSD option parsed from JSON
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GsdOption {
    pub index: i32,
    pub title: String,
    pub description: String,
    pub pros: Option<Vec<String>>,
    pub cons: Option<Vec<String>>,
    pub estimated_effort: Option<String>,
}

/// Start a new GSD evaluation
#[tauri::command]
pub async fn start_gsd_evaluation(
    db: State<'_, AgentDb>,
    project_id: String,
    gsd_options: String,
    phase_number: Option<String>,
) -> Result<GsdEvaluation, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    // Get current evaluation round
    let round: i32 = conn
        .query_row(
            "SELECT COALESCE(MAX(evaluation_round), 0) FROM gsd_evaluations WHERE project_id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .unwrap_or(0)
        + 1;

    conn.execute(
        "INSERT INTO gsd_evaluations (id, project_id, phase_number, gsd_options, evaluation_round, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7)",
        params![id, project_id, phase_number, gsd_options, round, now, now],
    )
    .map_err(|e| e.to_string())?;

    Ok(GsdEvaluation {
        id,
        project_id,
        phase_number,
        gsd_options,
        evaluation_round: round,
        status: "pending".to_string(),
        decision: None,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Get evaluation by ID
#[tauri::command]
pub async fn get_gsd_evaluation(
    db: State<'_, AgentDb>,
    evaluation_id: String,
) -> Result<Option<GsdEvaluation>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let result = conn.query_row(
        "SELECT id, project_id, phase_number, gsd_options, evaluation_round, status, decision, created_at, updated_at
         FROM gsd_evaluations WHERE id = ?1",
        params![evaluation_id],
        |row| {
            Ok(GsdEvaluation {
                id: row.get(0)?,
                project_id: row.get(1)?,
                phase_number: row.get(2)?,
                gsd_options: row.get(3)?,
                evaluation_round: row.get(4)?,
                status: row.get(5)?,
                decision: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    );

    match result {
        Ok(eval) => Ok(Some(eval)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Get latest evaluation for a project
#[tauri::command]
pub async fn get_latest_gsd_evaluation(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Option<GsdEvaluation>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let result = conn.query_row(
        "SELECT id, project_id, phase_number, gsd_options, evaluation_round, status, decision, created_at, updated_at
         FROM gsd_evaluations WHERE project_id = ?1 ORDER BY evaluation_round DESC LIMIT 1",
        params![project_id],
        |row| {
            Ok(GsdEvaluation {
                id: row.get(0)?,
                project_id: row.get(1)?,
                phase_number: row.get(2)?,
                gsd_options: row.get(3)?,
                evaluation_round: row.get(4)?,
                status: row.get(5)?,
                decision: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    );

    match result {
        Ok(eval) => Ok(Some(eval)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Add a review to a GSD evaluation
/// review_type: 'discussion' for discuss-phase team input, 'evaluation' for plan-phase option evaluation
#[tauri::command]
pub async fn add_gsd_evaluation_review(
    db: State<'_, AgentDb>,
    evaluation_id: String,
    agent_role: String,
    review_type: Option<String>,  // 'discussion' or 'evaluation', defaults to 'discussion'
    option_index: i32,
    option_title: Option<String>,
    pros: Option<String>,
    cons: Option<String>,
    recommendation: Option<i32>,
    feasibility: Option<String>,
    risks: Option<String>,
) -> Result<GsdEvaluationReview, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let review_type = review_type.unwrap_or_else(|| "discussion".to_string());

    conn.execute(
        "INSERT INTO gsd_evaluation_reviews (id, evaluation_id, agent_role, review_type, option_index, option_title, pros, cons, recommendation, feasibility, risks, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![id, evaluation_id, agent_role, review_type, option_index, option_title, pros, cons, recommendation, feasibility, risks, now],
    )
    .map_err(|e| e.to_string())?;

    // Update evaluation status to evaluating
    conn.execute(
        "UPDATE gsd_evaluations SET status = 'evaluating', updated_at = ?1 WHERE id = ?2",
        params![now, evaluation_id],
    )
    .map_err(|e| e.to_string())?;

    Ok(GsdEvaluationReview {
        id,
        evaluation_id,
        agent_role,
        review_type,
        option_index,
        option_title,
        pros,
        cons,
        recommendation,
        feasibility,
        risks,
        created_at: now,
    })
}

/// Get all reviews for an evaluation
#[tauri::command]
pub async fn get_gsd_evaluation_reviews(
    db: State<'_, AgentDb>,
    evaluation_id: String,
) -> Result<Vec<GsdEvaluationReview>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT id, evaluation_id, agent_role, review_type, option_index, option_title, pros, cons, recommendation, feasibility, risks, created_at
             FROM gsd_evaluation_reviews WHERE evaluation_id = ?1 ORDER BY review_type, option_index, created_at",
        )
        .map_err(|e| e.to_string())?;

    let reviews = stmt
        .query_map(params![evaluation_id], |row| {
            Ok(GsdEvaluationReview {
                id: row.get(0)?,
                evaluation_id: row.get(1)?,
                agent_role: row.get(2)?,
                review_type: row.get(3)?,
                option_index: row.get(4)?,
                option_title: row.get(5)?,
                pros: row.get(6)?,
                cons: row.get(7)?,
                recommendation: row.get(8)?,
                feasibility: row.get(9)?,
                risks: row.get(10)?,
                created_at: row.get(11)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(reviews)
}

/// Finalize a GSD evaluation with a decision
#[tauri::command]
pub async fn finalize_gsd_evaluation(
    db: State<'_, AgentDb>,
    evaluation_id: String,
    decision: String,
) -> Result<GsdEvaluation, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let now = Utc::now().to_rfc3339();

    conn.execute(
        "UPDATE gsd_evaluations SET status = 'completed', decision = ?1, updated_at = ?2 WHERE id = ?3",
        params![decision, now, evaluation_id],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, project_id, phase_number, gsd_options, evaluation_round, status, decision, created_at, updated_at
         FROM gsd_evaluations WHERE id = ?1",
        params![evaluation_id],
        |row| {
            Ok(GsdEvaluation {
                id: row.get(0)?,
                project_id: row.get(1)?,
                phase_number: row.get(2)?,
                gsd_options: row.get(3)?,
                evaluation_round: row.get(4)?,
                status: row.get(5)?,
                decision: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .map_err(|e| e.to_string())
}

/// Generate broadcast content for GSD evaluation request
#[tauri::command]
pub fn generate_gsd_evaluation_broadcast(
    project_id: String,
    project_name: String,
    phase_number: String,
    phase_objective: String,
    options_json: String,
) -> String {
    // Try to parse options for better display
    let options_display = match serde_json::from_str::<Vec<GsdOption>>(&options_json) {
        Ok(opts) => opts
            .iter()
            .map(|opt| {
                format!(
                    "**选项 {}: {}**\n{}\n",
                    opt.index, opt.title, opt.description
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Err(_) => options_json.clone(),
    };

    format!(
        r#"## GSD 选项评估请求

**项目**: {}
**阶段**: 阶段 {} - {}

### 请评估以下选项

{}

---

**请从以下角度给出评审意见：**
1. **技术可行性** - 技术上是否可实现？有哪些技术难点？
2. **开发成本** - 需要多少开发资源？周期多长？
3. **风险点** - 存在哪些潜在问题？
4. **推荐程度** - 1-5 分，您推荐哪个选项？

请直接回复您的评估意见，包括：
- 您评估的选项编号
- 该选项的优缺点
- 技术可行性和风险
- 推荐程度（1-5分）"#,
        project_name, phase_number, phase_objective, options_display
    )
}

/// Generate TeamLead focused evaluation request
#[tauri::command]
pub fn generate_teamlead_evaluation_request(
    project_id: String,
    project_name: String,
    phase_number: String,
    phase_objective: String,
    options_json: String,
) -> String {
    let options_display = match serde_json::from_str::<Vec<GsdOption>>(&options_json) {
        Ok(opts) => opts
            .iter()
            .map(|opt| {
                format!(
                    "**选项 {}: {}**\n{}\n",
                    opt.index, opt.title, opt.description
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Err(_) => options_json.clone(),
    };

    format!(
        r#"## 技术方案评估请求

**项目**: {}
**阶段**: 阶段 {} - {}

请从技术角度评估以下方案选项：

{}

---

请按以下格式输出技术评估：

```
## 技术评估报告

### 选项 X: [标题]
- **技术可行性**: [高/中/低] — [说明]
- **预估工时**: [X 人日/X 周]
- **依赖项**: [列表]
- **技术风险**: [列表]
- **推荐程度**: ★★★★☆

### 综合建议
[推荐哪个选项及理由]
```
"#, project_name, phase_number, phase_objective, options_display
    )
}

/// Check if project has pending GSD evaluation
#[tauri::command]
pub async fn has_pending_gsd_evaluation(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<bool, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let count: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM gsd_evaluations WHERE project_id = ?1 AND status IN ('pending', 'evaluating')",
            params![project_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    Ok(count > 0)
}

/// Get evaluation summary for a project
#[tauri::command]
pub async fn get_gsd_evaluation_summary(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<GsdEvaluation>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT id, project_id, phase_number, gsd_options, evaluation_round, status, decision, created_at, updated_at
             FROM gsd_evaluations WHERE project_id = ?1 ORDER BY evaluation_round DESC",
        )
        .map_err(|e| e.to_string())?;

    let evaluations = stmt
        .query_map(params![project_id], |row| {
            Ok(GsdEvaluation {
                id: row.get(0)?,
                project_id: row.get(1)?,
                phase_number: row.get(2)?,
                gsd_options: row.get(3)?,
                evaluation_round: row.get(4)?,
                status: row.get(5)?,
                decision: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(evaluations)
}

/// Start a team discussion for discuss-phase (simplified workflow)
/// This creates an evaluation record specifically for discuss-phase team input
#[tauri::command]
pub async fn start_gsd_discussion(
    db: State<'_, AgentDb>,
    project_id: String,
    phase_number: String,
    phase_objective: String,
) -> Result<GsdEvaluation, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();

    // Get current evaluation round
    let round: i32 = conn
        .query_row(
            "SELECT COALESCE(MAX(evaluation_round), 0) FROM gsd_evaluations WHERE project_id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .unwrap_or(0)
        + 1;

    // Create a special "discussion" evaluation for discuss-phase
    let gsd_options = serde_json::json!({
        "type": "discussion",
        "phase_number": phase_number,
        "phase_objective": phase_objective
    }).to_string();

    conn.execute(
        "INSERT INTO gsd_evaluations (id, project_id, phase_number, gsd_options, evaluation_round, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'discussing', ?6, ?7)",
        params![id, project_id, phase_number, gsd_options, round, now, now],
    )
    .map_err(|e| e.to_string())?;

    Ok(GsdEvaluation {
        id,
        project_id,
        phase_number: Some(phase_number),
        gsd_options,
        evaluation_round: round,
        status: "discussing".to_string(),
        decision: None,
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Generate broadcast content for discuss-phase team discussion
#[tauri::command]
pub fn generate_gsd_discussion_broadcast(
    project_id: String,
    project_name: String,
    phase_number: String,
    phase_objective: String,
    context_summary: String,
) -> String {
    format!(
        r#"## 阶段技术讨论请求

**项目**: {}
**阶段**: 阶段 {} - {}

### 阶段目标
{}

### 用户已确认的决策
{}

---

请从技术角度提供反馈：

1. **技术可行性** - 用户的需求在技术上是否都可实现？
2. **技术风险** - 存在哪些潜在问题？
3. **依赖项** - 需要哪些前置条件？
4. **技术建议** - 对用户决策有什么建议？

请直接回复您的技术反馈意见。
"#,
        project_name, phase_number, phase_objective, phase_objective, context_summary
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_evaluation_broadcast() {
        let options = serde_json::to_string(&vec![
            GsdOption {
                index: 1,
                title: "方案A: 前后端分离".to_string(),
                description: "使用 React + Node.js 分离部署".to_string(),
                pros: Some(vec!["独立部署".to_string(), "团队分工清晰".to_string()]),
                cons: Some(vec!["需要更多资源".to_string()]),
                estimated_effort: Some("4周".to_string()),
            },
            GsdOption {
                index: 2,
                title: "方案B: 单体应用".to_string(),
                description: "使用 Next.js 全栈框架".to_string(),
                pros: Some(vec!["部署简单".to_string(), "开发效率高".to_string()]),
                cons: Some(vec!["扩展性受限".to_string()]),
                estimated_effort: Some("3周".to_string()),
            },
        ])
        .unwrap();

        let broadcast = generate_gsd_evaluation_broadcast(
            "proj-123".to_string(),
            "我的项目".to_string(),
            "1".to_string(),
            "实现用户认证".to_string(),
            options,
        );

        assert!(broadcast.contains("GSD 选项评估请求"));
        assert!(broadcast.contains("方案A"));
        assert!(broadcast.contains("方案B"));
        assert!(broadcast.contains("技术可行性"));
    }

    #[test]
    fn test_generate_teamlead_request() {
        let request = generate_teamlead_evaluation_request(
            "proj-123".to_string(),
            "测试项目".to_string(),
            "1".to_string(),
            "实现基础架构".to_string(),
            r#"[{"index":1,"title":"A","description":"desc"}]"#.to_string(),
        );

        assert!(request.contains("技术方案评估请求"));
        assert!(request.contains("技术评估报告"));
    }
}
