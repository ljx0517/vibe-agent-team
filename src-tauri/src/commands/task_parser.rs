use log::info;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// 完整 Task 结构体，供 emit payload 使用
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub task_type: String,
    pub role_type: Option<String>,
    pub assignee_agent_id: Option<String>,
    pub assignee_project_agent_id: Option<String>,
    pub assignee_agent_name: Option<String>,
    pub assignee_agent_icon: Option<String>,
    pub session_id: Option<String>,
    pub last_checkpoint_id: Option<String>,
    pub parent_task_id: Option<String>,
    pub source_message_id: Option<String>,
    pub crash_count: i32,
    pub qa_crash_count: i32,
    pub qa_fail_count: i32,
    pub qa_notes: Option<String>,
    pub touches_files: Option<String>,
    pub assigned_at: Option<String>,
    pub started_execution_at: Option<String>,
    pub completed_at: Option<String>,
    pub wave: Option<i32>,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

/// task-created 事件 Payload
#[derive(Debug, Serialize, Clone)]
pub struct TaskCreatedPayload {
    pub project_id: String,
    pub task: Task,
}

/// 解析后的中间结构
struct ParsedTask {
    title: String,
    description: Option<String>,
    role_type: String,
    wave: Option<i32>,
}

/// 将 @mention 映射到 role_type 字符串
fn mention_to_role_type(mention: &str) -> String {
    match mention {
        "BackendDev" => "backend".to_string(),
        "FrontendDev" => "frontend".to_string(),
        "DesktopDev" => "desktop".to_string(),
        "QAAgent" => "qa".to_string(),
        "MobileDev" => "mobile".to_string(),
        "UIUXDev" => "uiux".to_string(),
        "TeamLead" => "teamlead".to_string(),
        other => other.to_lowercase(),
    }
}

/// 解析 TeamLead 【技术拆分】格式消息，批量创建 tasks 并 emit 事件。
/// 返回成功创建的任务数量；若消息不包含【技术拆分】则直接返回 Ok(0)。
pub(crate) fn parse_and_create_tasks_internal(
    project_id: &str,
    message_id: &str,
    message_content: &str,
    db: &std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
    app: &AppHandle,
) -> Result<usize, String> {
    if !message_content.contains("【技术拆分】") {
        return Ok(0);
    }

    info!("[PIPELINE] parse_tasks: detected 【技术拆分】 in message_id={}, project={}", message_id, project_id);

    let parsed_tasks = parse_tasks_from_content(message_content);

    if parsed_tasks.is_empty() {
        info!("[PIPELINE] parse_tasks: no valid task lines found, message_id={}", message_id);
        return Ok(0);
    }

    info!("[PIPELINE] parse_tasks: parsed {} tasks from message_id={}", parsed_tasks.len(), message_id);
    for (i, t) in parsed_tasks.iter().enumerate() {
        info!("[PIPELINE]   task[{}]: title={}, role={}, wave={:?}", i, t.title, t.role_type, t.wave);
    }

    // 准备所有要插入的任务数据（含生成的 id）
    let tasks_to_insert: Vec<(String, &ParsedTask)> = parsed_tasks
        .iter()
        .map(|t| (Uuid::new_v4().to_string(), t))
        .collect();

    // 在事务中批量 INSERT
    {
        let mut conn = db.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        for (idx, (id, task)) in tasks_to_insert.iter().enumerate() {
            let sort_order = idx as i32;
            tx.execute(
                "INSERT INTO tasks (
                    id, project_id, title, description, status, task_type,
                    role_type, source_message_id, sort_order, wave
                ) VALUES (?1, ?2, ?3, ?4, 'draft', 'task', ?5, ?6, ?7, ?8)",
                params![
                    id,
                    project_id,
                    task.title,
                    task.description,
                    task.role_type,
                    message_id,
                    sort_order,
                    task.wave
                ],
            )
            .map_err(|e| e.to_string())?;
        }

        tx.commit().map_err(|e| e.to_string())?;
    }

    // commit 成功后批量 emit
    let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
    for (idx, (id, task)) in tasks_to_insert.iter().enumerate() {
        let full_task = Task {
            id: id.clone(),
            project_id: project_id.to_string(),
            title: task.title.clone(),
            description: task.description.clone(),
            status: "draft".to_string(),
            task_type: "task".to_string(),
            role_type: Some(task.role_type.clone()),
            assignee_agent_id: None,
            assignee_project_agent_id: None,
            assignee_agent_name: None,
            assignee_agent_icon: None,
            session_id: None,
            last_checkpoint_id: None,
            parent_task_id: None,
            source_message_id: Some(message_id.to_string()),
            crash_count: 0,
            qa_crash_count: 0,
            qa_fail_count: 0,
            qa_notes: None,
            touches_files: None,
            assigned_at: None,
            started_execution_at: None,
            completed_at: None,
            wave: task.wave,
            sort_order: idx as i32,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let payload = TaskCreatedPayload {
            project_id: project_id.to_string(),
            task: full_task,
        };
        let _ = app.emit(&format!("task-created:{}", project_id), &payload);
    }

    info!("[PIPELINE] parse_tasks: created {} draft tasks for project={}", tasks_to_insert.len(), project_id);
    Ok(tasks_to_insert.len())
}

/// 从消息内容中解析子任务列表
fn parse_tasks_from_content(content: &str) -> Vec<ParsedTask> {
    let mut tasks = Vec::new();

    for line in content.lines() {
        let line = line.trim();

        // 匹配格式：`N. [@Role] 任务描述 — 依赖：xxx` 或 `N. [@Role] 任务描述`
        // 支持 — (em dash U+2014)、- 以及全角破折号变体
        if let Some(task) = parse_task_line(line) {
            tasks.push(task);
        }
    }

    tasks
}

/// 解析单行任务格式
fn parse_task_line(line: &str) -> Option<ParsedTask> {
    // 先匹配 `^\d+\.\s*` 前缀
    let after_num = {
        let mut chars = line.chars().peekable();
        // 跳过数字
        let has_digit = chars.peek().map(|c| c.is_ascii_digit()).unwrap_or(false);
        if !has_digit {
            return None;
        }
        while chars.peek().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            chars.next();
        }
        // 跳过 `.`
        if chars.next() != Some('.') {
            return None;
        }
        // 跳过空白
        while chars.peek().map(|c| c.is_whitespace()).unwrap_or(false) {
            chars.next();
        }
        chars.collect::<String>()
    };

    // 匹配 `[@Role]`
    if !after_num.starts_with("[@") {
        return None;
    }
    let rest = &after_num[2..]; // 去掉 `[@`
    let close = rest.find(']')?;
    let mention = &rest[..close];
    let after_bracket = rest[close + 1..].trim_start();

    let role_type = mention_to_role_type(mention);

    // 分割任务描述和依赖信息
    // 支持 ` — ` (em dash)、` - ` (hyphen) 两种分隔符，后跟 `依赖`
    let (title, dep_info) = split_title_and_dependency(after_bracket);

    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }

    let (wave, description) = extract_wave_and_description(dep_info);

    Some(ParsedTask {
        title,
        description,
        role_type,
        wave,
    })
}

/// 将 `任务描述 — 依赖：xxx` 拆分为 (title, Some(dep_text)) 或 (title, None)
fn split_title_and_dependency(text: &str) -> (&str, Option<&str>) {
    // 依次尝试不同的分隔符形式：` — 依赖`、` - 依赖`、`— 依赖`、`- 依赖`
    // U+2014 em dash (—), U+2013 en dash (–)
    for sep in &[" — 依赖", " – 依赖", " - 依赖", "— 依赖", "– 依赖", "- 依赖"] {
        if let Some(pos) = text.find(sep) {
            let dep_start = pos + sep.len();
            let dep = text[dep_start..].trim_start_matches(['：', ':'].as_ref()).trim();
            return (&text[..pos], if dep.is_empty() { None } else { Some(dep) });
        }
    }
    (text, None)
}

/// Extract wave number from dependency text (e.g. "wave:2, 任务 1 完成") and build description.
fn extract_wave_and_description(dep_info: Option<&str>) -> (Option<i32>, Option<String>) {
    let dep = match dep_info {
        Some(d) if !d.trim().is_empty() => d.trim(),
        _ => return (None, None),
    };

    // Look for wave:N or Wave:N pattern
    let mut wave: Option<i32> = None;
    let mut remaining_dep = dep.to_string();

    for prefix in &["wave:", "Wave:", "WAVE:"] {
        if let Some(pos) = dep.find(prefix) {
            let after = &dep[pos + prefix.len()..];
            let num_str: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(w) = num_str.parse::<i32>() {
                wave = Some(w);
                // Remove the wave:N part from dep text
                let wave_end = pos + prefix.len() + num_str.len();
                remaining_dep = format!("{}{}", &dep[..pos], &dep[wave_end..]);
                remaining_dep = remaining_dep.trim_matches([',', '，', ' ', '、'].as_ref()).trim().to_string();
                break;
            }
        }
    }

    let description = if remaining_dep.is_empty() {
        None
    } else {
        Some(format!("\n\n依赖：{}", remaining_dep))
    };

    (wave, description)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mention_to_role_type() {
        assert_eq!(mention_to_role_type("BackendDev"), "backend");
        assert_eq!(mention_to_role_type("FrontendDev"), "frontend");
        assert_eq!(mention_to_role_type("DesktopDev"), "desktop");
        assert_eq!(mention_to_role_type("QAAgent"), "qa");
        assert_eq!(mention_to_role_type("MobileDev"), "mobile");
        assert_eq!(mention_to_role_type("UIUXDev"), "uiux");
        assert_eq!(mention_to_role_type("TeamLead"), "teamlead");
        assert_eq!(mention_to_role_type("CustomRole"), "customrole");
    }

    #[test]
    fn test_parse_task_line_with_dependency() {
        let line = "1. [@BackendDev] 数据库设计 — 依赖：无";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "数据库设计");
        assert_eq!(task.role_type, "backend");
        assert!(task.description.as_deref().unwrap().contains("无"));
    }

    #[test]
    fn test_parse_task_line_without_dependency() {
        let line = "2. [@FrontendDev] 登录页实现";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "登录页实现");
        assert_eq!(task.role_type, "frontend");
        assert!(task.description.is_none());
    }

    #[test]
    fn test_parse_task_line_multi_dep() {
        let line = "3. [@QAAgent] 集成测试 — 依赖：任务 1、2 完成";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "集成测试");
        assert_eq!(task.role_type, "qa");
        assert!(task.description.as_deref().unwrap().contains("任务 1、2 完成"));
    }

    #[test]
    fn test_parse_task_line_desktop_role() {
        let line = "4. [@DesktopDev] 实现 macOS 窗口与菜单栏交互 — 依赖：任务 1 完成";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "实现 macOS 窗口与菜单栏交互");
        assert_eq!(task.role_type, "desktop");
        assert!(task.description.as_deref().unwrap().contains("任务 1 完成"));
    }

    #[test]
    fn test_parse_full_message() {
        let msg = r#"【技术拆分】
需求：用户登录功能

子任务：
1. [@BackendDev] 数据库设计 — 依赖：无
2. [@FrontendDev] 登录页实现 — 依赖：任务 1 完成
3. [@QAAgent] 集成测试 — 依赖：任务 1、2 完成
"#;
        let tasks = parse_tasks_from_content(msg);
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].title, "数据库设计");
        assert_eq!(tasks[1].role_type, "frontend");
        assert_eq!(tasks[2].role_type, "qa");
    }

    #[test]
    fn test_no_marker_returns_empty() {
        let msg = "这是一条普通消息，没有技术拆分标记。";
        let tasks = parse_tasks_from_content(msg);
        assert!(tasks.is_empty());
    }

    // --- extract_wave_and_description tests ---

    #[test]
    fn test_extract_wave_lowercase() {
        let (wave, desc) = extract_wave_and_description(Some("wave:2, 任务 1 完成"));
        assert_eq!(wave, Some(2));
        assert!(desc.unwrap().contains("任务 1 完成"));
    }

    #[test]
    fn test_extract_wave_uppercase() {
        let (wave, desc) = extract_wave_and_description(Some("WAVE:3"));
        assert_eq!(wave, Some(3));
        assert!(desc.is_none(), "only wave marker, no remaining dep");
    }

    #[test]
    fn test_extract_wave_mixed_case() {
        let (wave, _) = extract_wave_and_description(Some("Wave:1, 无"));
        assert_eq!(wave, Some(1));
    }

    #[test]
    fn test_extract_wave_none_input() {
        let (wave, desc) = extract_wave_and_description(None);
        assert!(wave.is_none());
        assert!(desc.is_none());
    }

    #[test]
    fn test_extract_wave_empty_input() {
        let (wave, desc) = extract_wave_and_description(Some("   "));
        assert!(wave.is_none());
        assert!(desc.is_none());
    }

    #[test]
    fn test_extract_wave_no_wave_marker() {
        let (wave, desc) = extract_wave_and_description(Some("任务 1、2 完成"));
        assert!(wave.is_none());
        assert!(desc.unwrap().contains("任务 1、2 完成"));
    }

    // --- split_title_and_dependency tests ---

    #[test]
    fn test_split_em_dash() {
        let (title, dep) = split_title_and_dependency("实现登录 API — 依赖：任务 1");
        assert_eq!(title, "实现登录 API");
        assert_eq!(dep.unwrap(), "任务 1");
    }

    #[test]
    fn test_split_hyphen() {
        let (title, dep) = split_title_and_dependency("实现登录 API - 依赖：任务 1");
        assert_eq!(title, "实现登录 API");
        assert_eq!(dep.unwrap(), "任务 1");
    }

    #[test]
    fn test_split_no_dependency() {
        let (title, dep) = split_title_and_dependency("实现登录 API");
        assert_eq!(title, "实现登录 API");
        assert!(dep.is_none());
    }

    #[test]
    fn test_split_colon_variant() {
        let (title, dep) = split_title_and_dependency("实现注册 — 依赖：wave:1, 无");
        assert_eq!(title, "实现注册");
        assert_eq!(dep.unwrap(), "wave:1, 无");
    }

    // --- Full parse with wave ---

    #[test]
    fn test_parse_task_with_wave() {
        let line = "1. [@BackendDev] 实现认证 API — 依赖：wave:1, 无";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "实现认证 API");
        assert_eq!(task.role_type, "backend");
        assert_eq!(task.wave, Some(1));
    }

    #[test]
    fn test_parse_task_wave2_with_dep() {
        let line = "2. [@FrontendDev] 登录页面 — 依赖：wave:2, 任务 1 完成";
        let task = parse_task_line(line).unwrap();
        assert_eq!(task.title, "登录页面");
        assert_eq!(task.role_type, "frontend");
        assert_eq!(task.wave, Some(2));
        assert!(task.description.as_ref().unwrap().contains("任务 1 完成"));
    }

    #[test]
    fn test_parse_full_message_with_waves() {
        let msg = r#"【技术拆分】
需求：用户认证功能

子任务：
1. [@BackendDev] 实现用户认证 API（注册、登录、获取当前用户） — 依赖：wave:1, 无
2. [@FrontendDev] 实现登录注册页面与认证状态管理 — 依赖：wave:2, 任务 1 完成
3. [@QAAgent] 用户认证功能集成测试 — 依赖：wave:3, 任务 1、2 完成
"#;
        let tasks = parse_tasks_from_content(msg);
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].wave, Some(1));
        assert_eq!(tasks[1].wave, Some(2));
        assert_eq!(tasks[2].wave, Some(3));
        assert_eq!(tasks[0].role_type, "backend");
        assert_eq!(tasks[1].role_type, "frontend");
        assert_eq!(tasks[2].role_type, "qa");
    }
}
