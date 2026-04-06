use log::info;
use regex::Regex;
use rusqlite::{Connection, params};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// 已触发过综合的 (project_id, broadcast_created_at)，避免同一广播多次综合
static BROADCAST_SYNTHESIS_DONE: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

/// 已触发过交叉辩论的项目集合，防止 synthesis → challenge → synthesis → challenge 无限循环
static CROSS_CHALLENGE_TRIGGERED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// Message-level round tracker for resident-process preset projects.
/// Keyed by project_id. Tracks which agents have replied this round;
/// when all non-lead agents reply, triggers synthesis via stdin to the lead.
static PRESET_ROUND_TRACKER: OnceLock<Mutex<HashMap<String, PresetRoundTracker>>> = OnceLock::new();

struct PresetRoundTracker {
    expected_count: usize,
    received: Mutex<HashSet<String>>,
    db: Arc<Mutex<Connection>>,
    registry: Arc<crate::process::ProcessRegistry>,
    project_id: String,
    user_content: String,
    working_dir: String,
    lead_agent_id: String,
    lead_project_agent_id: String,
    lead_system_prompt: String,
    lead_role_type: String,
}

unsafe impl Send for PresetRoundTracker {}
unsafe impl Sync for PresetRoundTracker {}

/// 待标记为「综合结论」的 (project_id, run_id)：run_broadcast_synthesis 发送后登记，handle_outgoing 保存该 run 的首条 response 时标为 synthesis 并移除
static AWAITING_SYNTHESIS: OnceLock<Mutex<HashSet<(String, String)>>> = OnceLock::new();

/// 某个 run 已经向用户发出但尚未作答的 AskUserQuestion tool_use_id 集合。
static PENDING_ASK_USER_TOOL_USES: OnceLock<Mutex<HashMap<String, HashSet<String>>>> =
    OnceLock::new();

/// Claude CLI 在 AskUserQuestion 被 permission-deny 后，常会继续输出一段“工具失败后的自由文本”。
/// 记录需要在本轮结束前对这些后续输出做 suppress 的 run_id，避免项目聊天出现误导性内容。
static SUPPRESSED_ASK_USER_RUNS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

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

/// 项目是否处于「GSDT 未完成」状态：存在 .planning 目录但缺少 PROJECT.md 或 ROADMAP.md。
/// 用于在回复时注入 GSDT 引导提示，建议用户执行 /gsdt:new-project。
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

/// 用户消息是否表达「想执行 /gsdt:new-project」的意图（显式命令或自然语言）。
fn wants_gsd_new_project(content: &str) -> bool {
    let t = content.trim();
    if t.starts_with("/gsdt:new-project") || t.contains("/gsdt:new-project") {
        return true;
    }
    let lower = t.to_lowercase();
    let keywords = [
        "新建项目",
        "初始化新项目",
        "初始化 gsdt",
        "gsdt new project",
        "gsdt new-project",
        "想用 gsdt 立项",
        "用 gsdt 新建",
        "run gsdt new",
        "请执行 gsdt:new-project",
        "帮我跑一下 gsdt new",
        "gsdt 流程",
    ];
    keywords.iter().any(|k| lower.contains(*k))
}

/// 工作区是否已有「计划」产物：仓库根 `PLAN.md`，或 GSDT 风格的 `.planning/phases/*/PLAN.md` / `*-PLAN.md`。
fn workspace_has_executable_plan(working_dir: &str) -> bool {
    let root = Path::new(working_dir);
    if root.join("PLAN.md").is_file() {
        return true;
    }
    let phases = root.join(".planning").join("phases");
    if !phases.is_dir() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(&phases) else {
        return false;
    };
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&p) else {
            continue;
        };
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if name == "PLAN.md" || name.ends_with("-PLAN.md") {
                return true;
            }
        }
    }
    false
}

/// 项目内是否存在开发向成员（含通用 `teammate`；不含 pm / teamlead / review_lead）。
fn project_has_dev_teammate(conn: &Connection, project_id: &str) -> Result<bool, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT COUNT(*) FROM project_agents pa
         INNER JOIN agents a ON a.id = pa.agent_id
         WHERE pa.project_id = ?1
           AND COALESCE(a.role_type, 'teammate') IN (
             'frontend','backend','mobile','desktop','uiux','qa','devops','data','teammate'
           )",
    )?;
    let n: i64 = stmt.query_row(params![project_id], |r| r.get(0))?;
    Ok(n > 0)
}

use crate::commands::message::Message;
use crate::process::ProcessRegistry;

/// Check if a project is a preset project (e.g. review-analysis-group) by querying preset_id.
fn get_project_preset_id(conn: &Connection, project_id: &str) -> Option<String> {
    conn.query_row(
        "SELECT preset_id FROM projects WHERE id = ?1",
        params![project_id],
        |row| row.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

/// Read agent memory (incremental prompt) from workspace file.
fn read_agent_memory(working_dir: &str, project_id: &str, role_type: &str) -> String {
    let path = std::path::Path::new(working_dir)
        .join(".vibe-team-workspace")
        .join("agent-memory")
        .join(project_id)
        .join(format!("{}.md", role_type));
    std::fs::read_to_string(&path).unwrap_or_default()
}

/// Write agent memory (incremental prompt) to workspace file.
fn write_agent_memory(
    working_dir: &str,
    project_id: &str,
    role_type: &str,
    content: &str,
) -> Result<(), String> {
    let dir = std::path::Path::new(working_dir)
        .join(".vibe-team-workspace")
        .join("agent-memory")
        .join(project_id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create agent-memory dir: {}", e))?;
    let path = dir.join(format!("{}.md", role_type));
    std::fs::write(&path, content).map_err(|e| format!("Failed to write agent memory: {}", e))
}

/// Save a review document to `{working_dir}/.vibe-team-workspace/review-docs/{project_id}/{filename}`.
fn save_review_document(
    working_dir: &str,
    project_id: &str,
    filename: &str,
    content: &str,
) -> Result<String, String> {
    let dir = std::path::Path::new(working_dir)
        .join(".vibe-team-workspace")
        .join("review-docs")
        .join(project_id);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create review-docs dir: {}", e))?;
    let path = dir.join(filename);
    std::fs::write(&path, content).map_err(|e| format!("Failed to write review doc: {}", e))?;
    info!(
        "save_review_document: wrote {} ({} chars)",
        path.display(),
        content.len()
    );
    Ok(path.to_string_lossy().to_string())
}

/// Detect consensus level from synthesis content.
/// Looks for `<!-- CONSENSUS_LEVEL: HIGH/MEDIUM/LOW -->` marker output by the review lead.
/// Falls back to heuristic analysis of "分歧" and "Gap" sections if marker is absent.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ConsensusLevel {
    High,
    Medium,
    Low,
}

fn detect_consensus_level(synthesis_content: &str) -> ConsensusLevel {
    // Primary: parse explicit marker from review lead
    let marker_re =
        regex::Regex::new(r"(?i)<!--\s*CONSENSUS_LEVEL:\s*(HIGH|MEDIUM|LOW)\s*-->").ok();
    if let Some(re) = &marker_re {
        if let Some(caps) = re.captures(synthesis_content) {
            let level = caps
                .get(1)
                .map(|m| m.as_str().to_uppercase())
                .unwrap_or_default();
            return match level.as_str() {
                "HIGH" => ConsensusLevel::High,
                "MEDIUM" => ConsensusLevel::Medium,
                _ => ConsensusLevel::Low,
            };
        }
    }

    // Fallback heuristic: count substantive disagreement/gap items
    let lines: Vec<&str> = synthesis_content.lines().collect();
    let mut in_divergence = false;
    let mut in_gap = false;
    let mut divergence_items = 0u32;
    let mut gap_items = 0u32;

    for line in &lines {
        let trimmed = line.trim();
        if trimmed.starts_with("## 分歧") {
            in_divergence = true;
            in_gap = false;
            continue;
        }
        if trimmed.starts_with("## Gap") || trimmed.starts_with("## gap") {
            in_gap = true;
            in_divergence = false;
            continue;
        }
        if trimmed.starts_with("## ") {
            in_divergence = false;
            in_gap = false;
            continue;
        }
        if in_divergence
            && trimmed.starts_with("- ")
            && !trimmed.contains("无")
            && !trimmed.contains("暂无")
            && !trimmed.contains("不影响")
        {
            divergence_items += 1;
        }
        if in_gap
            && trimmed.starts_with("- ")
            && !trimmed.contains("无")
            && !trimmed.contains("暂无")
            && !trimmed.contains("不影响")
            && !trimmed.starts_with("- ⚠️")
        {
            gap_items += 1;
        }
    }

    info!(
        "detect_consensus_level(heuristic): divergence_items={}, gap_items={}",
        divergence_items, gap_items
    );

    if divergence_items == 0 && gap_items == 0 {
        ConsensusLevel::High
    } else if divergence_items <= 1 && gap_items <= 1 {
        ConsensusLevel::Medium
    } else {
        ConsensusLevel::Low
    }
}

/// Get the current review round number for a project.
fn get_review_round(db: &Arc<Mutex<Connection>>, project_id: &str) -> i64 {
    let conn = match db.lock() {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM messages WHERE project_id = ?1 AND message_type = 'system_notification' AND content LIKE '%评审开始%'",
        params![project_id],
        |row| row.get(0),
    ).unwrap_or(0);
    count.max(1)
}

/// Build discussion history context from previous rounds for multi-round preset reviews.
/// Returns empty string for round 1 (no prior history).
/// For round 2+, collects all user/response/synthesis messages and formats as structured context.
fn build_discussion_history(db: &Arc<Mutex<Connection>>, project_id: &str) -> String {
    let conn = match db.lock() {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    let mut stmt = match conn.prepare(
        "SELECT sender_name, content, message_type FROM messages
         WHERE project_id = ?1 AND message_type IN ('user', 'response', 'synthesis')
         ORDER BY created_at ASC",
    ) {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    let rows: Vec<(String, String, String)> = stmt
        .query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .ok()
        .map(|iter| iter.filter_map(|r| r.ok()).collect())
        .unwrap_or_default();

    if rows.is_empty() {
        return String::new();
    }

    rows.iter()
        .map(|(name, content, mtype)| {
            let tag = match mtype.as_str() {
                "user" => "用户",
                "synthesis" => "组长综合结论",
                _ => name.as_str(),
            };
            format!("【{}】\n{}", tag, content)
        })
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

/// Collect all non-lead agent responses for a project and format as analysis document.
fn collect_role_analyses(db: &Arc<Mutex<Connection>>, project_id: &str) -> String {
    let conn = match db.lock() {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    let mut stmt = match conn.prepare(
        "SELECT sender_name, content FROM messages
         WHERE project_id = ?1 AND message_type = 'response' AND sender_id != 'user' AND sender_id != 'system'
         ORDER BY created_at ASC"
    ) {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    let rows: Vec<(String, String)> = stmt
        .query_map(params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok()
        .map(|iter| iter.filter_map(|r| r.ok()).collect())
        .unwrap_or_default();

    rows.iter()
        .map(|(name, content)| format!("# {}\n\n{}", name, content))
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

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

fn is_success_result_output(output: &str) -> bool {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(output) else {
        return false;
    };
    json.get("type").and_then(|v| v.as_str()) == Some("result")
        && json.get("subtype").and_then(|v| v.as_str()) == Some("success")
}

fn is_visible_system_subtype(subtype: Option<&str>) -> bool {
    matches!(
        subtype,
        Some("task_started") | Some("task_progress") | Some("task_notification")
    )
}

fn derive_storage_message_id(output: &str) -> Option<String> {
    let json = serde_json::from_str::<serde_json::Value>(output).ok()?;
    if json.get("type").and_then(|v| v.as_str()) != Some("assistant") {
        return None;
    }
    let payload_id = json
        .get("message")
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    output.hash(&mut hasher);
    Some(format!("{}:{:016x}", payload_id, hasher.finish()))
}

fn extract_ask_user_tool_use_ids(output: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(output) else {
        return Vec::new();
    };
    if json.get("type").and_then(|v| v.as_str()) != Some("assistant") {
        return Vec::new();
    }
    json.get("message")
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_array())
        .map(|content| {
            content
                .iter()
                .filter_map(|item| {
                    let is_ask_user = item.get("type").and_then(|v| v.as_str()) == Some("tool_use")
                        && item.get("name").and_then(|v| v.as_str()) == Some("AskUserQuestion");
                    if !is_ask_user {
                        return None;
                    }
                    item.get("id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(ToString::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_error_tool_result_tool_use_id(output: &str) -> Option<String> {
    let json = serde_json::from_str::<serde_json::Value>(output).ok()?;
    if json.get("type").and_then(|v| v.as_str()) != Some("user") {
        return None;
    }
    json.get("message")
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_array())
        .and_then(|content| {
            content.iter().find_map(|item| {
                let is_error_tool_result =
                    item.get("type").and_then(|v| v.as_str()) == Some("tool_result")
                        && item.get("is_error").and_then(|v| v.as_bool()) == Some(true);
                if !is_error_tool_result {
                    return None;
                }
                item.get("tool_use_id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(ToString::to_string)
            })
        })
}

fn should_suppress_output_while_waiting_for_ask_user(output: &str) -> bool {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(output) else {
        return false;
    };
    matches!(
        json.get("type").and_then(|v| v.as_str()),
        Some("assistant") | Some("thinking") | Some("result")
    )
}

fn remember_pending_ask_user_tool_uses(run_id: &str, output: &str) {
    let ids = extract_ask_user_tool_use_ids(output);
    if ids.is_empty() {
        return;
    }
    let map = PENDING_ASK_USER_TOOL_USES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        let entry = guard.entry(run_id.to_string()).or_default();
        for id in ids {
            entry.insert(id);
        }
    }
}

fn has_pending_ask_user_tool_use(run_id: &str, tool_use_id: &str) -> bool {
    let map = PENDING_ASK_USER_TOOL_USES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map.lock() {
        guard
            .get(run_id)
            .map(|ids| ids.contains(tool_use_id))
            .unwrap_or(false)
    } else {
        false
    }
}

pub(crate) fn clear_pending_ask_user_tool_use(run_id: &str, tool_use_id: &str) {
    let map = PENDING_ASK_USER_TOOL_USES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        if let Some(ids) = guard.get_mut(run_id) {
            ids.remove(tool_use_id);
            if ids.is_empty() {
                guard.remove(run_id);
            }
        }
    }
}

fn register_output_suppression_for_ask_user_denial(run_id: &str) {
    let set = SUPPRESSED_ASK_USER_RUNS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        guard.insert(run_id.to_string());
    }
}

fn is_output_suppressed_for_ask_user_denial(run_id: &str) -> bool {
    let set = SUPPRESSED_ASK_USER_RUNS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(guard) = set.lock() {
        guard.contains(run_id)
    } else {
        false
    }
}

pub(crate) fn clear_output_suppression_for_ask_user_denial(run_id: &str) {
    let set = SUPPRESSED_ASK_USER_RUNS.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        guard.remove(run_id);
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct CreateAgentDirective {
    role_type: String,
    name: Option<String>,
    nickname: Option<String>,
    gender: Option<String>,
    role_name: Option<String>,
    model: Option<String>,
    color: Option<String>,
    tools_json: Option<String>,
    settings_json: Option<String>,
    hooks_json: Option<String>,
    enable_file_read: Option<bool>,
    enable_file_write: Option<bool>,
    enable_network: Option<bool>,
    prompt: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlannedTeammatesEnvelope {
    kind: Option<String>,
    teammates: Vec<PlannedTeammateSpec>,
}

#[derive(Debug, Deserialize)]
struct PlannedTeammateSpec {
    role_type: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    nickname: Option<String>,
    #[serde(default)]
    gender: Option<String>,
    #[serde(default)]
    role_name: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    tools: Option<Vec<String>>,
    #[serde(default)]
    settings: Option<serde_json::Value>,
    #[serde(default)]
    hooks: Option<serde_json::Value>,
    #[serde(default)]
    enable_file_read: Option<bool>,
    #[serde(default)]
    enable_file_write: Option<bool>,
    #[serde(default)]
    enable_network: Option<bool>,
    prompt: String,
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
            return Some((
                MessageTarget::ProjectAgentId(project_agent_id),
                content.to_string(),
            ));
        }

        // Then try @run_id:pattern (run_id followed by colon)
        let run_id_pattern = Regex::new(r"@([0-9a-f-]{36}):(.*)").ok()?;
        if let Some(caps) = run_id_pattern.captures(content) {
            let run_id = caps.get(1)?.as_str().to_string();
            let message = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
            return Some((MessageTarget::RunId(run_id), message));
        }

        // Then try @username pattern (alphanumeric, underscore, hyphen)
        let username_pattern = Regex::new(r"@([A-Za-z0-9_-]+)").ok()?;
        if let Some(caps) = username_pattern.captures(content) {
            let username = caps.get(1)?.as_str().to_string();
            if !username.contains('-') || username.len() != 36 {
                return Some((MessageTarget::AgentName(username), content.to_string()));
            }
        }

        None
    }

    fn extract_create_agent_directives(content: &str) -> Vec<CreateAgentDirective> {
        let create_agent_re =
            match Regex::new(r"\[CREATE_AGENT:type=([A-Za-z0-9_]+)(?:,name=([A-Za-z0-9_-]+))?\]") {
                Ok(re) => re,
                Err(_) => return Vec::new(),
            };

        create_agent_re
            .captures_iter(content)
            .filter_map(|captures| {
                let role_type = captures.get(1)?.as_str().to_string();
                let name = captures.get(2).map(|m| m.as_str().to_string());
                Some(CreateAgentDirective {
                    role_type,
                    name,
                    nickname: None,
                    gender: None,
                    role_name: None,
                    model: None,
                    color: None,
                    tools_json: None,
                    settings_json: None,
                    hooks_json: None,
                    enable_file_read: None,
                    enable_file_write: None,
                    enable_network: None,
                    prompt: None,
                })
            })
            .collect()
    }

    fn extract_balanced_json_object_from(content: &str, start: usize) -> Option<&str> {
        let bytes = content.as_bytes();
        if bytes.get(start) != Some(&b'{') {
            return None;
        }

        let mut depth = 0usize;
        let mut in_string = false;
        let mut escape = false;

        for (idx, ch) in content[start..].char_indices() {
            let abs = start + idx;
            match ch {
                '"' if !escape => in_string = !in_string,
                '\\' if in_string => {
                    escape = !escape;
                    continue;
                }
                '{' if !in_string => depth += 1,
                '}' if !in_string => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(&content[start..=abs]);
                    }
                }
                _ => {}
            }
            escape = false;
        }

        None
    }

    fn extract_first_json_code_block(content: &str) -> Option<String> {
        let mut offset = 0usize;
        while let Some(rel) = content[offset..].find("```json") {
            let fence_start = offset + rel;
            let after_fence = &content[fence_start + "```json".len()..];
            let Some(json_rel) = after_fence.find('{') else {
                offset = fence_start + "```json".len();
                continue;
            };
            let json_start = fence_start + "```json".len() + json_rel;
            if let Some(slice) = Self::extract_balanced_json_object_from(content, json_start) {
                return Some(slice.to_string());
            }
            offset = fence_start + "```json".len();
        }
        None
    }

    fn extract_planned_teammate_directives(content: &str) -> Vec<CreateAgentDirective> {
        let Some(json_str) = Self::extract_first_json_code_block(content) else {
            return Vec::new();
        };

        let Ok(payload) = serde_json::from_str::<PlannedTeammatesEnvelope>(&json_str) else {
            return Vec::new();
        };

        if payload.kind.as_deref() != Some("plan-dev-team") {
            return Vec::new();
        }

        payload
            .teammates
            .into_iter()
            .filter_map(|item| {
                let role_type = item.role_type.trim();
                let prompt = item.prompt.trim();
                if role_type.is_empty() || prompt.is_empty() {
                    return None;
                }

                Some(CreateAgentDirective {
                    role_type: role_type.to_string(),
                    name: item
                        .name
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    nickname: item
                        .nickname
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    gender: item
                        .gender
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    role_name: item
                        .role_name
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    model: item
                        .model
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    color: item
                        .color
                        .map(|v| v.trim().to_string())
                        .filter(|v| !v.is_empty()),
                    tools_json: item
                        .tools
                        .and_then(|v| serde_json::to_string(&v).ok()),
                    settings_json: item
                        .settings
                        .filter(|v| !v.is_null())
                        .and_then(|v| serde_json::to_string(&v).ok()),
                    hooks_json: item
                        .hooks
                        .filter(|v| !v.is_null())
                        .and_then(|v| serde_json::to_string(&v).ok()),
                    enable_file_read: item.enable_file_read,
                    enable_file_write: item.enable_file_write,
                    enable_network: item.enable_network,
                    prompt: Some(prompt.to_string()),
                })
            })
            .collect()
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
        let is_gsd_new_project =
            content.contains("/gsdt:new-project") || content.contains("gsdt:new-project");

        info!(
            "MessageMiddleware::handle_incoming: project_id={}, sender={}, content={}",
            project_id, sender, content
        );

        // ── Preset (review-analysis) project: broadcast to all members via -p mode ──
        let has_at = content.contains('@');
        let preset_id = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            get_project_preset_id(&conn, &project_id)
        };
        if preset_id.is_some() && !has_at {
            return self
                .handle_preset_broadcast(app, project_id, content, sender, sender_name)
                .await;
        }

        // Step 1: Parse target from content
        let target_username = Self::parse_message_target(&content);

        // Step 2: Determine target agent (with lock)
        let (target_agent_id, target_agent_name, project_path, json_content) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;

            // Get project working_dir, gsdt_enabled
            let mut stmt = conn
                .prepare(
                    "SELECT working_dir, COALESCE(gsdt_enabled, 0) FROM projects WHERE id = ?1",
                )
                .map_err(|e| e.to_string())?;

            let (project_working_dir, gsdt_enabled_raw): (String, i32) = stmt
                .query_row(params![&project_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?))
                })
                .map_err(|e| format!("Project not found: {}", e))?;
            let gsdt_enabled = gsdt_enabled_raw != 0;

            // Determine target agent
            let (agent_id, agent_name, role_type) = if let Some((
                MessageTarget::ProjectAgentId(pa_id),
                _,
            )) = &target_username
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT pa.agent_id, COALESCE(a.nickname, a.name), COALESCE(a.role_type, 'teammate')
                         FROM project_agents pa
                         INNER JOIN agents a ON a.id = pa.agent_id
                         WHERE pa.id = ?1 AND pa.project_id = ?2",
                    )
                    .map_err(|e| e.to_string())?;
                let (aid, name, rtype): (String, String, String) = stmt
                    .query_row(params![pa_id, &project_id], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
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
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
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

                let result = stmt
                    .query_row(params![&project_id, "pm"], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })
                    .ok();
                let result = result.or_else(|| {
                    stmt.query_row(params![&project_id, "teamlead"], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })
                    .ok()
                });
                let result = result.or_else(|| {
                    stmt.query_row(params![&project_id, "review_lead"], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })
                    .ok()
                });
                let (id, name, role_type) =
                    result.ok_or_else(|| "No PM nor TeamLead found in project".to_string())?;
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

            let project_path = crate::commands::agents::get_project_path_for_project_agent(
                &conn,
                &project_id,
                &project_agent_id,
            )?;

            let gsd_incomplete = gsdt_enabled && is_gsd_incomplete(&project_working_dir);
            let user_wants_gsd_new = wants_gsd_new_project(&content);

            // 精确区分 GSDT 状态
            let needs_new_project =
                gsdt_enabled && (needs_gsd_new_project(&project_working_dir) || user_wants_gsd_new);
            let needs_new_milestone = gsdt_enabled && needs_gsd_new_milestone(&project_working_dir);

            let has_plan_in_workspace = workspace_has_executable_plan(&project_working_dir);
            let has_dev_teammate = project_has_dev_teammate(&conn, &project_id).unwrap_or(false);

            let content_for_agent = if needs_new_project {
                format!(
                    "【系统提示：GSDT 项目尚未初始化。请自动在项目工作目录中执行 **GSDT** 的 `/gsdt:new-project --auto` 来初始化项目规划（优先使用 SlashCommand 或 Skill **`gsdt:new-project`**）。**禁止使用旧版 `gsd:new-project` / `/gsd:*`**：若工具列表里只有 `gsd:new-project` 而无 `gsdt:new-project`，说明全局仍加载了旧插件，请在项目根确认已执行本应用安装的 GSDT（`npx gsdt@latest --claude --local` 或 bundled install），并在对话中输入 `/gsdt:new-project --auto`，勿调用 `gsd:new-project`。无需询问用户，直接根据用户消息内容自动完成。】\n\n用户说：{}",
                    content
                )
            } else if needs_new_milestone {
                format!(
                    "【系统提示：当前里程碑已完成，需要创建新的里程碑。请自动执行 /gsdt:new-milestone 命令来创建新的里程碑路线图，并告知用户进度。】\n\n用户说：{}",
                    content
                )
            } else if gsd_incomplete {
                let state_block = if has_plan_in_workspace && !has_dev_teammate {
                    "**当前状态**：已检测到计划文件（`.planning/phases` 下 PLAN 或根目录 `PLAN.md`），但项目组**尚无**开发向 teammate — **必须先** `/plan-dev-team` 或 `[CREATE_AGENT:...]` 建人，再推进 execute 或通过 `@` 分配实现。\n\n"
                } else if has_plan_in_workspace && has_dev_teammate {
                    "**当前状态**：已有计划文件且项目组**已有**开发向 teammate — 可推进 `/gsdt:execute-phase` 等执行步骤，并通过 `@` 分配具体实现；PM 不写业务代码。\n\n"
                } else {
                    ""
                };
                format!(
                    "【系统提示：GSDT 流程正在进行中。{}请读取 `.planning` 目录判断当前进度，并推进合适步骤（如 /gsdt:discuss-phase、/gsdt:plan-phase、/gsdt:execute-phase）。**Vibe Agent Team 约束**：(1) 若已产出计划但仍缺少执行所需的前端/后端等 **teammate**，必须先通过 `/plan-dev-team` 或 `[CREATE_AGENT:...]` 完成人员规划并由宿主创建成员，再进入执行向步骤；(2) **PM 不在仓库中亲自写业务代码或修 Bug**，实现工作通过 `@` 专业开发 teammate 分配；(3) 「自动推进下一步」指推进 **GSDT 阶段与组队**，不是让 PM 替代开发角色编码。】\n\n用户说：{}",
                    state_block,
                    content
                )
            } else if !gsdt_enabled && role_type == "pm" {
                if has_plan_in_workspace && !has_dev_teammate {
                    format!(
                        "【系统提示（本项目未启用 GSDT）：**已检测到计划文件**，但项目组**尚无**开发向 teammate（前端/后端等专业角色）。请先执行 `/plan-dev-team` 或输出 `[CREATE_AGENT:...]` 完成人员规划，待宿主创建成员后再 `@` 分配任务；PM 不在仓库中亲自实现功能。】\n\n用户说：{}",
                        content
                    )
                } else if has_plan_in_workspace && has_dev_teammate {
                    format!(
                        "【系统提示（本项目未启用 GSDT）：**已有计划文件且项目组已有开发向 teammate**。请通过 `@角色名` 分配实现任务并推进开发；PM 协调需求与验收，不亲自写业务代码。】\n\n用户说：{}",
                        content
                    )
                } else {
                    content.clone()
                }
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
        let run_id = if let Some(id) = self
            .registry
            .find_teammate_run_id(&project_path, &target_agent_id)
        {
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
                stmt.query_row(rusqlite::params![&project_id, &target_agent_id], |row| {
                    row.get::<_, String>(0)
                })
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
        if let Err(e) = self
            .registry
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
                "[GSDT] handle_incoming completed in {:.3}s",
                elapsed.as_secs_f64()
            );
        }

        Ok(message)
    }

    /// Handle preset (review-analysis) project broadcast with resident-process mode.
    /// NOTE: Oneshot mode is deprecated for this entry path and retained only as legacy fallback.
    async fn handle_preset_broadcast(
        &self,
        app: AppHandle,
        project_id: String,
        content: String,
        sender: String,
        sender_name: String,
    ) -> Result<Message, String> {
        info!("handle_preset_broadcast: project_id={}", project_id);

        let (working_dir, members) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            let wd: String = conn
                .query_row(
                    "SELECT working_dir FROM projects WHERE id = ?1",
                    params![&project_id],
                    |row| row.get(0),
                )
                .unwrap_or_default();

            let mut stmt = conn.prepare(
                "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.system_prompt, a.name
                 FROM agents a
                 INNER JOIN project_agents pa ON a.id = pa.agent_id
                 WHERE pa.project_id = ?1
                 ORDER BY CASE a.role_type WHEN 'review_lead' THEN 0 WHEN 'teamlead' THEN 0 ELSE 1 END"
            ).map_err(|e| e.to_string())?;

            let members: Vec<(String, String, String, String, String)> = stmt
                .query_map(params![&project_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3).unwrap_or_default(),
                        row.get::<_, String>(4)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();

            (wd, members)
        };

        // Save user message with target_name = "全体成员"
        let message = Message {
            id: Uuid::new_v4().to_string(),
            project_id: project_id.clone(),
            sender_id: sender.clone(),
            sender_name: sender_name.clone(),
            sender_avatar: None,
            sender_color: None,
            target_id: String::new(),
            target_name: Some("全体成员".to_string()),
            content: content.clone(),
            json_content: None,
            message_type: MessageType::User.as_str().to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        self.save_message(&message)?;
        info!(
            "handle_preset_broadcast: saved user message, broadcasting to {} members",
            members.len()
        );

        // Separate lead from non-lead members
        let mut lead: Option<(String, String, String, String, String)> = None;
        let mut non_lead: Vec<(String, String, String, String, String)> = Vec::new();
        for m in members {
            if m.2 == "review_lead" || m.2 == "teamlead" {
                lead = Some(m);
            } else {
                non_lead.push(m);
            }
        }

        let non_lead_count = non_lead.len();

        // Register message-level completion tracker for synthesis trigger
        if let Some((lead_aid, lead_paid, lead_rt, lead_sp, _lead_name)) = lead.clone() {
            let tracker = PresetRoundTracker {
                expected_count: non_lead_count,
                received: Mutex::new(HashSet::new()),
                db: self.db.clone(),
                registry: self.registry.clone(),
                project_id: project_id.clone(),
                user_content: content.clone(),
                working_dir: working_dir.clone(),
                lead_agent_id: lead_aid,
                lead_project_agent_id: lead_paid,
                lead_system_prompt: lead_sp,
                lead_role_type: lead_rt,
            };
            let pending = PRESET_ROUND_TRACKER.get_or_init(|| Mutex::new(HashMap::new()));
            if let Ok(mut guard) = pending.lock() {
                guard.insert(project_id.clone(), tracker);
            }
            info!(
                "handle_preset_broadcast: registered round tracker, expected_count={}",
                non_lead_count
            );
        }

        let round_number = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE project_id = ?1 AND message_type = 'system_notification' AND content LIKE '%评审开始%'",
                params![&project_id],
                |row| row.get(0),
            ).unwrap_or(0);
            count + 1
        };

        emit_system_notification(
            &app,
            &self.db,
            &project_id,
            &format!(
                "📋 第 {} 轮评审开始 — 正在分发给 {} 位专家分析...",
                round_number, non_lead_count
            ),
        );

        // Build the user message for stdin delivery — resident processes have full context,
        // so we only send the new user content (no history replay needed).
        let prompt = format!(
            "【用户提出的想法/问题（第 {} 轮）】\n\n{}",
            round_number, content
        );
        let json_msg = crate::process::registry::build_user_message(&prompt);

        // Ensure each non-lead member has a resident process, then send via stdin
        for (agent_id, project_agent_id, _role_type, _system_prompt, _name) in non_lead {
            let project_path = {
                let conn = self.db.lock().map_err(|e| e.to_string())?;
                crate::commands::agents::get_project_path_for_project_agent(
                    &conn,
                    &project_id,
                    &project_agent_id,
                )?
            };

            let run_id = ensure_preset_agent_running(
                app.clone(),
                self.db.clone(),
                self.registry.clone(),
                project_agent_id,
                agent_id.clone(),
                project_path,
                project_id.clone(),
            )
            .await;

            match run_id {
                Ok(rid) => {
                    if let Err(e) = self.registry.send_to_process_async(&rid, &json_msg).await {
                        log::warn!(
                            "handle_preset_broadcast: send to agent {} failed: {}",
                            agent_id,
                            e
                        );
                    }
                }
                Err(e) => {
                    log::warn!("handle_preset_broadcast: skip agent {} ({})", agent_id, e);
                }
            }
        }

        // Ensure lead resident process and send
        if let Some((lead_aid, lead_paid, _lead_rt, _lead_sp, _lead_name)) = lead {
            let project_path = {
                let conn = self.db.lock().map_err(|e| e.to_string())?;
                crate::commands::agents::get_project_path_for_project_agent(
                    &conn,
                    &project_id,
                    &lead_paid,
                )?
            };

            match ensure_preset_agent_running(
                app.clone(),
                self.db.clone(),
                self.registry.clone(),
                lead_paid,
                lead_aid.clone(),
                project_path,
                project_id.clone(),
            )
            .await
            {
                Ok(rid) => {
                    if let Err(e) = self.registry.send_to_process_async(&rid, &json_msg).await {
                        log::warn!(
                            "handle_preset_broadcast: send to lead {} failed: {}",
                            lead_aid,
                            e
                        );
                    }
                }
                Err(e) => {
                    log::warn!("handle_preset_broadcast: skip lead agent ({})", e);
                }
            }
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

        remember_pending_ask_user_tool_uses(&run_id, &output);
        if let Some(tool_use_id) = extract_error_tool_result_tool_use_id(&output) {
            if has_pending_ask_user_tool_use(&run_id, &tool_use_id) {
                register_output_suppression_for_ask_user_denial(&run_id);
                info!(
                    "MessageMiddleware::handle_outgoing: AskUserQuestion denial detected, suppressing remainder of current turn for run_id={} tool_use_id={}",
                    run_id, tool_use_id
                );
            }
        }

        // Skip entirely (no save, no emit): type "user" = skill context / tool_result injected into agent
        // e.g. {"type":"user","message":{"role":"user","content":[{"type":"text","text":"...skill instructions..."}]}}
        // or {"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Launching skill: ..."}]}}
        // Context recovery is unaffected: session/agent history is restored from the session JSONL file
        // (written by the Claude/teammate process), not from the messages table. The messages table
        // is only used for the project chat UI (get_messages).
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
            if json.get("type").and_then(|v| v.as_str()) == Some("user") {
                info!(
                    "MessageMiddleware::handle_outgoing: skipping type=user (skill/tool_result), not saved or emitted"
                );
                return Ok(None);
            }
        }

        if is_output_suppressed_for_ask_user_denial(&run_id)
            && should_suppress_output_while_waiting_for_ask_user(&output)
        {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output) {
                if json.get("type").and_then(|v| v.as_str()) == Some("result") {
                    clear_output_suppression_for_ask_user_denial(&run_id);
                }
            }
            info!(
                "MessageMiddleware::handle_outgoing: suppressing post-AskUserQuestion-denial output for run_id={}",
                run_id
            );
            return Ok(None);
        }

        // Check if this is a message that should be saved but not emitted to frontend:
        // - system-init: agent initialization info
        // - result without subtype "success": statistics/summary only (cost, duration, etc.)
        // - result with subtype "success": final user-visible message, DO emit to frontend
        let should_skip_emit = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&output)
        {
            let msg_type = json.get("type").and_then(|v| v.as_str());
            let subtype = json.get("subtype").and_then(|v| v.as_str());

            // Non-visible system lines (init / hooks / retries / unknown) should never hit chat UI.
            (msg_type == Some("system") && !is_visible_system_subtype(subtype))
                // result but NOT subtype "success": skip (stats only). result+success = final message, emit
                || (msg_type == Some("result") && subtype != Some("success"))
        } else {
            false
        };

        // Step 1: Parse message type from output
        let (message_type, content) = self.parse_agent_output(&output)?;

        // `result + success` 是对用户可见的最终回复，应按普通 response 进入项目聊天历史；
        // 否则关闭/重开时会被 `get_messages` 当成统计型 result 过滤掉。
        let effective_message_type: std::borrow::Cow<str> =
            if matches!(message_type, MessageType::Result) && is_success_result_output(&output) {
                std::borrow::Cow::Borrowed("response")
            } else if matches!(message_type, MessageType::Response)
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

        // Step 4: Build message.
        // Assistant stream-json may reuse the same Claude `message.id` across thinking/text/tool_use
        // lines in one turn. Derive a stable per-line storage id from the raw output so distinct
        // blocks can coexist, while exact duplicate lines still dedupe via INSERT OR IGNORE.
        let message_id = derive_storage_message_id(&output).or_else(|| {
            serde_json::from_str::<serde_json::Value>(&output)
                .ok()
                .and_then(|json| {
                    json.get("message")
                        .and_then(|m| m.get("id"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                })
        });
        let message_id = message_id.unwrap_or_else(|| Uuid::new_v4().to_string());

        // So ProjectChatView can submit AskUserQuestion `tool_result` to the correct process when
        // both main teammate (`run_id == project_agent_id`) and task subagents (`task:pa:task_id`) exist.
        let json_content_for_ui = if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&output)
        {
            if let Some(obj) = v.as_object_mut() {
                obj.insert(
                    "_vibe_teammate_run_id".to_string(),
                    serde_json::Value::String(run_id.clone()),
                );
            }
            serde_json::to_string(&v).unwrap_or_else(|_| output.clone())
        } else {
            output.clone()
        };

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
            json_content: Some(json_content_for_ui),
            message_type: effective_message_type.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        // Step 5: Save to database (skip emit if duplicate id — same payload processed twice)
        let inserted = self.save_message(&message)?;

        // Step 6: Check @mention and forward (if response; synthesis 不再转发给其他成员)
        if matches!(message_type, MessageType::Response) {
            self.handle_mention_forward(app.clone(), &run_id, &project_id, &message.content)
                .await?;
            // Step 6a: 群聊讨论中：将该回复转发给其他 teammate；综合结论不转发
            if message.message_type != "synthesis" {
                if let Err(e) = self
                    .handle_broadcast_discussion_forward(app.clone(), &project_id, &message)
                    .await
                {
                    log::warn!("handle_broadcast_discussion_forward: {}", e);
                }
            }
            // Step 6a-2: Message-level synthesis trigger for resident-process preset projects.
            // When a non-lead agent replies, track it; when all have replied, send synthesis request to lead.
            if message.message_type != "synthesis" {
                let tracker = PRESET_ROUND_TRACKER.get_or_init(|| Mutex::new(HashMap::new()));
                let should_synthesize = {
                    if let Ok(guard) = tracker.lock() {
                        if let Some(rt) = guard.get(&project_id) {
                            let is_lead = {
                                let conn_r = self.db.lock().ok();
                                conn_r
                                    .and_then(|c| {
                                        c.query_row(
                                        "SELECT COALESCE(role_type, '') FROM agents WHERE id = ?1",
                                        params![&message.sender_id],
                                        |row| row.get::<_, String>(0),
                                    ).ok()
                                    })
                                    .map(|rt| rt == "review_lead" || rt == "teamlead")
                                    .unwrap_or(false)
                            };
                            if !is_lead {
                                if let Ok(mut received) = rt.received.lock() {
                                    received.insert(message.sender_id.clone());
                                    info!(
                                        "preset round tracker: received {}/{} for project={}",
                                        received.len(),
                                        rt.expected_count,
                                        project_id
                                    );
                                    received.len() >= rt.expected_count
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };

                if should_synthesize {
                    info!(
                        "preset round tracker: all non-lead agents replied, triggering synthesis for project={}",
                        project_id
                    );
                    let state = {
                        let mut guard = tracker.lock().unwrap();
                        guard.remove(&project_id)
                    };
                    if let Some(s) = state {
                        let round = get_review_round(&s.db, &s.project_id);
                        let analyses = collect_role_analyses(&s.db, &s.project_id);
                        if !analyses.is_empty() {
                            let filename = format!("round-{}-analysis.md", round);
                            if let Err(e) = save_review_document(
                                &s.working_dir,
                                &s.project_id,
                                &filename,
                                &analyses,
                            ) {
                                log::warn!("save_review_document({}): {}", filename, e);
                            }
                        }
                        emit_system_notification(
                            &app,
                            &s.db,
                            &s.project_id,
                            "✅ 各角色分析完毕，组长正在综合总结...",
                        );

                        trigger_preset_synthesis_resident(
                            app.clone(),
                            s.db,
                            s.registry,
                            s.project_id,
                            s.user_content,
                            s.lead_agent_id,
                            s.lead_project_agent_id,
                        );
                    }
                }
            }

            // Step 6a-3: synthesis 保存后，触发 cross-challenge 判断（评审组项目）
            // NOTE: context distillation removed — resident processes maintain their own context.
            if message.message_type == "synthesis" {
                let is_preset = {
                    let conn = self.db.lock().ok();
                    conn.and_then(|c| get_project_preset_id(&c, &project_id))
                        .is_some()
                };
                if is_preset {
                    let app_cc = app.clone();
                    let db_cc = self.db.clone();
                    let reg_cc = self.registry.clone();
                    let pid_cc = project_id.clone();
                    let synthesis_content = message.content.clone();
                    tokio::spawn(async move {
                        trigger_cross_challenge_resident(
                            app_cc,
                            db_cc,
                            reg_cc,
                            pid_cc,
                            synthesis_content,
                        );
                    });
                }
            }

            // Step 6a-4: Detect cross-challenge directives from lead and dispatch debate.
            // The lead's response after receiving a challenge request will contain debate topics.
            if message.message_type != "synthesis" {
                let is_lead_debate_response = {
                    let conn_r = self.db.lock().ok();
                    let is_lead = conn_r
                        .as_ref()
                        .and_then(|c| {
                            c.query_row(
                                "SELECT COALESCE(role_type, '') FROM agents WHERE id = ?1",
                                params![&message.sender_id],
                                |row| row.get::<_, String>(0),
                            )
                            .ok()
                        })
                        .map(|rt| rt == "review_lead" || rt == "teamlead")
                        .unwrap_or(false);

                    let is_preset = conn_r
                        .and_then(|c| get_project_preset_id(&c, &project_id))
                        .is_some();
                    is_lead && is_preset && message.content.contains("辩论议题")
                };

                if is_lead_debate_response {
                    info!(
                        "handle_outgoing: detected debate directives from lead, dispatching cross debate"
                    );
                    let round = get_review_round(&self.db, &project_id);
                    let working_dir = {
                        let conn = self.db.lock().ok();
                        conn.and_then(|c| {
                            c.query_row(
                                "SELECT working_dir FROM projects WHERE id = ?1",
                                params![&project_id],
                                |row| row.get::<_, String>(0),
                            )
                            .ok()
                        })
                        .unwrap_or_default()
                    };
                    let _ = save_review_document(
                        &working_dir,
                        &project_id,
                        &format!("round-{}-debate-directives.md", round),
                        &message.content,
                    );

                    dispatch_cross_debate_resident(
                        app.clone(),
                        self.db.clone(),
                        self.registry.clone(),
                        project_id.clone(),
                        message.content.clone(),
                    );
                }
            }
        }

        // Step 6b: Detect task completion / QA markers and trigger status transitions
        if matches!(message_type, MessageType::Response) {
            self.handle_task_markers(&app, &run_id, &project_id, &message.content)
                .await;
        }

        // Step 6c: Auto-parse 【技术拆分】 format and create draft task cards
        if matches!(message_type, MessageType::Response) && message.content.contains("【技术拆分】")
        {
            info!(
                "[PIPELINE] middleware: detected 【技术拆分】 in run_id={}, project={}, msg_id={}",
                run_id, project_id, message.id
            );
            match crate::commands::task_parser::parse_and_create_tasks_internal(
                &project_id,
                &message.id,
                &message.content,
                &self.db,
                &app,
            ) {
                Ok(count) if count > 0 => {
                    info!(
                        "[PIPELINE] middleware: auto-parsed {} draft tasks from msg_id={}",
                        count, message.id
                    );
                }
                Ok(_) => {
                    info!(
                        "[PIPELINE] middleware: 【技术拆分】 detected but 0 tasks parsed from msg_id={}",
                        message.id
                    );
                }
                Err(e) => {
                    log::warn!(
                        "[PIPELINE] middleware: parse_tasks FAILED for msg_id={}: {}",
                        message.id,
                        e
                    );
                }
            }
        }

        // Step 6d: Detect teammate blueprints or [CREATE_AGENT:type=xxx] directives and create/start teammate agents once.
        if inserted && matches!(message_type, MessageType::Response) {
            let handled_planned = self
                .handle_planned_teammates(&app, &run_id, &project_id, &message.content)
                .await;
            if !handled_planned {
                self.handle_create_agent_directives(&app, &run_id, &project_id, &message.content)
                    .await;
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
            message.message_type, message.id, do_emit
        );

        Ok(Some(message))
    }

    /// Parse agent output to determine message type and content
    fn parse_agent_output(&self, output: &str) -> Result<(MessageType, String), String> {
        // Try to parse as JSON
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(output) {
            let msg_type = json
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("response");

            // Handle result type separately - it's a summary after completion
            if msg_type == "result" {
                let result_content = json
                    .get("result")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                return Ok((
                    MessageType::Result,
                    result_content.unwrap_or_else(|| output.to_string()),
                ));
            }

            if msg_type == "system" {
                let subtype = json.get("subtype").and_then(|v| v.as_str());
                if is_visible_system_subtype(subtype) {
                    return Ok((MessageType::Response, output.to_string()));
                }
                return Ok((MessageType::Init, output.to_string()));
            }

            // Check for thinking content in two formats:
            // 1. {"type":"thinking", "thinking":"..."}
            // 2. {"type":"assistant", "message":{"content":[{"type":"thinking", "thinking":"..."}]}}
            let thinking_content = if msg_type == "thinking" {
                json.get("thinking")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else if msg_type == "assistant" {
                if let Some(msg) = json.get("message") {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_array()) {
                        for item in content {
                            if item.get("type").and_then(|v| v.as_str()) == Some("thinking") {
                                if let Some(thinking) =
                                    item.get("thinking").and_then(|t| t.as_str())
                                {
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
            info!(
                "[PIPELINE] marker_detected: 【任务完成】 run_id={}, project={}",
                run_id, project_id
            );
            self.on_task_completed(app, run_id, project_id, content)
                .await;
        } else if content.contains("【QA通过】") {
            info!(
                "[PIPELINE] marker_detected: 【QA通过】 run_id={}, project={}",
                run_id, project_id
            );
            self.on_qa_passed(app, run_id, project_id, content).await;
        } else if content.contains("【QA不通过】") {
            info!(
                "[PIPELINE] marker_detected: 【QA不通过】 run_id={}, project={}",
                run_id, project_id
            );
            self.on_qa_failed(app, run_id, project_id, content).await;
        }
    }

    async fn handle_create_agent_specs(
        &self,
        app: &AppHandle,
        run_id: &str,
        project_id: &str,
        directives: Vec<CreateAgentDirective>,
        source_label: &str,
    ) {
        if directives.is_empty() {
            return;
        }

        let project_path: String = {
            let conn = match self.db.lock() {
                Ok(c) => c,
                Err(e) => {
                    log::error!("[CREATE_AGENT] failed to lock db: {}", e);
                    return;
                }
            };
            match conn.query_row(
                "SELECT working_dir FROM projects WHERE id = ?1",
                params![project_id],
                |row| row.get::<_, String>(0),
            ) {
                Ok(v) => v,
                Err(e) => {
                    log::error!("[CREATE_AGENT] failed to get project path: {}", e);
                    return;
                }
            }
        };

        let mut system_lines = Vec::new();
        let mut feedback_lines = Vec::new();

        for directive in directives {
            let role_label = directive
                .role_name
                .as_deref()
                .unwrap_or(&directive.role_type)
                .to_string();
            info!(
                "[{}] directive detected: type={}, role_name={:?}, name={:?}, has_prompt={}, project={}",
                source_label,
                directive.role_type,
                directive.role_name,
                directive.name,
                directive.prompt.as_ref().map(|v| !v.trim().is_empty()).unwrap_or(false),
                project_id
            );

            match crate::commands::teammate::create_teammate_agent_core(
                self.db.clone(),
                project_id,
                &directive.role_type,
                directive.name.clone(),
                directive.gender.clone(),
                directive.prompt.clone(),
                directive.nickname.clone(),
                directive.model.clone(),
                directive.color.clone(),
                directive.tools_json.clone(),
                directive.settings_json.clone(),
                directive.hooks_json.clone(),
                directive.enable_file_read,
                directive.enable_file_write,
                directive.enable_network,
            ) {
                Ok(created) => {
                    let Some(agent_id) = created.agent.id.clone() else {
                        log::error!(
                            "[{}] created teammate without agent_id: role_type={}, project={}",
                            source_label,
                            directive.role_type,
                            project_id
                        );
                        system_lines.push(format!(
                            "- `{}` 创建失败：系统未返回 agent_id。",
                            role_label
                        ));
                        feedback_lines.push(format!(
                            "- `{}` 创建失败：系统未返回 agent_id。",
                            role_label
                        ));
                        continue;
                    };

                    match crate::commands::teammate::start_teammate_agent_core(
                        app.clone(),
                        created.project_agent_id.clone(),
                        agent_id.clone(),
                        project_path.clone(),
                        project_id.to_string(),
                        None,
                        self.db.clone(),
                        self.registry.clone(),
                    ) {
                        Ok(session_id) => {
                            info!(
                                "[{}] created and started agent={} role_type={} project_agent_id={} session_id={}",
                                source_label,
                                created.agent.name,
                                directive.role_type,
                                created.project_agent_id,
                                session_id
                            );
                            system_lines.push(format!(
                                "- 已创建并启动 `@{}`（角色：`{}`）。",
                                created.agent.name, role_label
                            ));
                            feedback_lines.push(format!(
                                "- `@{}`（角色：`{}`）已创建并启动。之后请直接 `@{}` 分配任务。",
                                created.agent.name, role_label, created.agent.name
                            ));
                            let teammate_added_payload = serde_json::json!({
                                "project_id": project_id,
                                "agent_id": agent_id,
                                "project_agent_id": created.project_agent_id,
                                "session_id": session_id,
                                "name": created.agent.name,
                                "role_type": directive.role_type,
                                "nickname": created.agent.nickname,
                                "started": true,
                            });
                            info!(
                                "[{}] emitting teammate-added: project={} project_agent_id={} agent={} role_type={} started=true",
                                source_label,
                                project_id,
                                created.project_agent_id,
                                created.agent.name,
                                directive.role_type,
                            );
                            match app.emit("teammate-added", teammate_added_payload) {
                                Ok(()) => info!(
                                    "[{}] emitted teammate-added successfully: project={} project_agent_id={}",
                                    source_label,
                                    project_id,
                                    created.project_agent_id,
                                ),
                                Err(err) => log::error!(
                                    "[{}] failed to emit teammate-added: project={} project_agent_id={} error={}",
                                    source_label,
                                    project_id,
                                    created.project_agent_id,
                                    err
                                ),
                            }
                        }
                        Err(e) => {
                            log::error!(
                                "[{}] created agent but failed to start: name={} role_type={} project={} error={}",
                                source_label,
                                created.agent.name,
                                directive.role_type,
                                project_id,
                                e
                            );
                            system_lines.push(format!(
                                "- 已创建 `@{}`（角色：`{}`），但启动失败：{}",
                                created.agent.name, role_label, e
                            ));
                            feedback_lines.push(format!(
                                "- `@{}`（角色：`{}`）已创建，但启动失败：{}",
                                created.agent.name, role_label, e
                            ));
                            let teammate_added_payload = serde_json::json!({
                                "project_id": project_id,
                                "agent_id": agent_id,
                                "project_agent_id": created.project_agent_id,
                                "name": created.agent.name,
                                "role_type": directive.role_type,
                                "nickname": created.agent.nickname,
                                "started": false,
                                "error": e,
                            });
                            info!(
                                "[{}] emitting teammate-added: project={} project_agent_id={} agent={} role_type={} started=false",
                                source_label,
                                project_id,
                                created.project_agent_id,
                                created.agent.name,
                                directive.role_type,
                            );
                            match app.emit("teammate-added", teammate_added_payload) {
                                Ok(()) => info!(
                                    "[{}] emitted teammate-added successfully: project={} project_agent_id={}",
                                    source_label,
                                    project_id,
                                    created.project_agent_id,
                                ),
                                Err(err) => log::error!(
                                    "[{}] failed to emit teammate-added: project={} project_agent_id={} error={}",
                                    source_label,
                                    project_id,
                                    created.project_agent_id,
                                    err
                                ),
                            }
                        }
                    }
                }
                Err(e) => {
                    log::error!(
                        "[{}] failed to create agent: role_type={} name={:?} project={} error={}",
                        source_label,
                        directive.role_type,
                        directive.name,
                        project_id,
                        e
                    );
                    system_lines.push(format!("- `{}` 创建失败：{}", role_label, e));
                    feedback_lines.push(format!("- `{}` 创建失败：{}", role_label, e));
                }
            }
        }

        if !system_lines.is_empty() {
            let system_content = format!(
                "已处理本轮 teammate 创建请求：\n{}",
                system_lines.join("\n")
            );
            emit_system_notification(app, &self.db, project_id, &system_content);
        }

        if !feedback_lines.is_empty() {
            let feedback = format!(
                "【系统】你请求创建的 teammate 已处理完成：\n{}\n\n请继续通过 `@名字` 给对应成员分配任务；不要使用 Claude 内建 `Agent/Subagent` 代替项目 teammate 流程。",
                feedback_lines.join("\n")
            );
            let json_feedback = crate::process::registry::build_user_message(&feedback);
            if let Err(e) = self
                .registry
                .send_to_process_async(run_id, &json_feedback)
                .await
            {
                log::warn!(
                    "[CREATE_AGENT] failed to send feedback to source run {}: {}",
                    run_id,
                    e
                );
            }
        }
    }

    /// Detect teammate blueprints returned by `/plan-dev-team`, auto-create resident
    /// teammate processes, and return whether the response was handled.
    async fn handle_planned_teammates(
        &self,
        app: &AppHandle,
        run_id: &str,
        project_id: &str,
        content: &str,
    ) -> bool {
        let directives = Self::extract_planned_teammate_directives(content);
        if directives.is_empty() {
            return false;
        }
        self.handle_create_agent_specs(app, run_id, project_id, directives, "PLAN_DEV_TEAM")
            .await;
        true
    }

    /// Detect one or more `[CREATE_AGENT:type=xxx]` directives, create teammate rows,
    /// start resident Claude processes, and notify the requesting agent so it can continue
    /// assigning work via `@mention`.
    async fn handle_create_agent_directives(
        &self,
        app: &AppHandle,
        run_id: &str,
        project_id: &str,
        content: &str,
    ) {
        let directives = Self::extract_create_agent_directives(content);
        self.handle_create_agent_specs(app, run_id, project_id, directives, "CREATE_AGENT")
            .await;
    }

    /// Parse the JSON payload embedded after a marker like 【任务完成】.
    fn extract_marker_json<'a>(content: &'a str, marker: &str) -> Option<serde_json::Value> {
        let start = content.find(marker)?;
        let after = &content[start + marker.len()..];
        let trimmed = after.trim_start();
        serde_json::from_str::<serde_json::Value>(trimmed)
            .ok()
            .or_else(|| {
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
    pub fn find_active_task_for_test(
        &self,
        run_id: &str,
        expected_status: &str,
    ) -> Option<(String, String)> {
        self.find_active_task(run_id, expected_status)
    }

    /// Agent output 【任务完成】 → in_progress → testing, clear assignee, store files_changed.
    async fn on_task_completed(
        &self,
        app: &AppHandle,
        run_id: &str,
        project_id: &str,
        content: &str,
    ) {
        let json = Self::extract_marker_json(content, "【任务完成】");
        let files_changed = json
            .as_ref()
            .and_then(|j| j.get("files_changed"))
            .and_then(|v| serde_json::to_string(v).ok());

        let task_info = self.find_active_task(run_id, "in_progress");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!(
                    "[PIPELINE] on_task_completed: no in_progress task for run_id={}, skipping",
                    run_id
                );
                return;
            }
        };

        info!(
            "[PIPELINE] on_task_completed: task_id={}, files_changed={:?}",
            task_id, files_changed
        );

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

        info!(
            "[PIPELINE] task_transition: task_id={} in_progress→testing, triggering QA auto-assign",
            task_id
        );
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
            crate::commands::task_scheduler::try_auto_assign_tasks(
                pid,
                db_arc,
                registry_arc,
                app_clone,
            )
            .await;
        });
    }

    /// QA Agent output 【QA通过】 → testing → completed.
    async fn on_qa_passed(&self, app: &AppHandle, run_id: &str, _project_id: &str, _content: &str) {
        let task_info = self.find_active_task(run_id, "testing");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!(
                    "[PIPELINE] on_qa_passed: no testing task for run_id={}, skipping",
                    run_id
                );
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

        info!(
            "[PIPELINE] task_transition: task_id={} testing→completed ✓",
            task_id
        );
        let _ = app.emit(
            &format!("task-changed:{}", task_project_id),
            serde_json::json!({"project_id": &task_project_id, "task_id": &task_id, "old_status": "testing", "new_status": "completed"}),
        );
    }

    /// QA Agent output 【QA不通过】 → testing → open, qa_fail_count++, store qa_notes.
    async fn on_qa_failed(&self, app: &AppHandle, run_id: &str, _project_id: &str, content: &str) {
        let json = Self::extract_marker_json(content, "【QA不通过】");
        let qa_notes = json
            .as_ref()
            .and_then(|j| j.get("notes"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let task_info = self.find_active_task(run_id, "testing");
        let (task_id, task_project_id) = match task_info {
            Some(t) => t,
            None => {
                info!(
                    "[PIPELINE] on_qa_failed: no testing task for run_id={}, skipping",
                    run_id
                );
                return;
            }
        };

        info!(
            "[PIPELINE] on_qa_failed: task_id={}, qa_notes={:?}",
            task_id, qa_notes
        );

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

        info!(
            "[PIPELINE] task_transition: task_id={} testing→open (QA FAILED), re-triggering assignment",
            task_id
        );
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
            crate::commands::task_scheduler::try_auto_assign_tasks(
                pid,
                db_arc,
                registry_arc,
                app_clone,
            )
            .await;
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

        let (
            broadcast_created_at,
            broadcast_content,
            response_count,
            num_teammates,
            others_with_path,
        ): (String, String, i64, usize, Vec<(String, String, String)>) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            // 取「该回复之前」最近一条全体成员广播，用于判定所属讨论与轮数（同一项目内多条广播时以最近一条为当前讨论）
            let mut stmt = conn
                .prepare(
                    "SELECT created_at, content FROM messages WHERE project_id = ?1 AND message_type = 'user' \
                     AND target_name = '全体成员' AND created_at < ?2 ORDER BY created_at DESC LIMIT 1",
                )
                .map_err(|e| e.to_string())?;
            let (broadcast_created_at, broadcast_content): (String, String) = match stmt
                .query_row(params![project_id, message.created_at], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                }) {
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

            let members =
                crate::commands::message::list_project_members_for_broadcast(&conn, project_id)?;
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
                    if let Err(e) = Self::run_broadcast_synthesis(
                        app_s,
                        db_s,
                        reg_s,
                        pid,
                        &created_at,
                        &content,
                    )
                    .await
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
            message.sender_name, message.content
        );

        // Check if this is a preset (review-analysis) project
        let (preset_id, working_dir) = {
            let conn = self.db.lock().map_err(|e| e.to_string())?;
            let preset = get_project_preset_id(&conn, project_id);
            let wd: String = conn
                .query_row(
                    "SELECT working_dir FROM projects WHERE id = ?1",
                    params![project_id],
                    |row| row.get(0),
                )
                .unwrap_or_default();
            (preset, wd)
        };
        let is_preset = preset_id.is_some();

        if is_preset {
            // Preset project: forward via stdin to resident processes
            let json_forward = crate::process::registry::build_user_message(&forward_text);
            for (agent_id, project_agent_id, project_path) in others_with_path {
                let run_id = ensure_preset_agent_running(
                    app.clone(),
                    self.db.clone(),
                    self.registry.clone(),
                    project_agent_id,
                    agent_id.clone(),
                    project_path,
                    project_id.to_string(),
                )
                .await;

                match run_id {
                    Ok(rid) => {
                        if let Err(e) = self
                            .registry
                            .send_to_process_async(&rid, &json_forward)
                            .await
                        {
                            log::warn!(
                                "broadcast_discussion_forward: send to preset agent {} failed: {}",
                                agent_id,
                                e
                            );
                        } else {
                            info!(
                                "broadcast_discussion_forward: forwarded to resident agent {} (preset)",
                                agent_id
                            );
                        }
                    }
                    Err(e) => {
                        log::warn!(
                            "broadcast_discussion_forward: preset agent {} start failed: {}",
                            agent_id,
                            e
                        );
                    }
                }
            }
        } else {
            // Normal project: use existing interactive stream-json mode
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
                                    tokio::time::sleep(tokio::time::Duration::from_millis(500))
                                        .await;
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
                        message.sender_name, agent_id
                    );
                }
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
            crate::commands::message::get_responses_after(
                &conn,
                &project_id,
                broadcast_created_at,
                50,
            )?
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
                        Err(e) => {
                            return Err(format!("Failed to start Team Lead for synthesis: {}", e));
                        }
                    }
                }
            }
        };

        // DEPRECATED (legacy fallback): preset projects still route synthesis via `-p` oneshot in this helper.
        // Current default architecture uses resident process stdin flow.
        let preset_id = {
            let conn = db.lock().map_err(|e| e.to_string())?;
            get_project_preset_id(&conn, &project_id)
        };

        if preset_id.is_some() {
            let (system_prompt, working_dir) = {
                let conn = db.lock().map_err(|e| e.to_string())?;
                let sp: String = conn
                    .query_row(
                        "SELECT system_prompt FROM agents WHERE id = ?1",
                        params![&teamlead_agent_id],
                        |row| row.get(0),
                    )
                    .unwrap_or_default();
                let wd: String = conn
                    .query_row(
                        "SELECT working_dir FROM projects WHERE id = ?1",
                        params![&project_id],
                        |row| row.get(0),
                    )
                    .unwrap_or_default();
                (sp, wd)
            };
            let role_type = "review_lead";
            let memory = read_agent_memory(&working_dir, &project_id, role_type);
            let final_prompt = if memory.is_empty() {
                system_prompt
            } else {
                format!("{}\n\n---\n\n## 讨论记忆\n\n{}", system_prompt, memory)
            };
            spawn_preset_agent_oneshot(
                app,
                db,
                registry,
                project_id,
                teamlead_agent_id,
                project_agent_id,
                project_path,
                final_prompt,
                synthesis_prompt,
                Some("__synthesis__".to_string()),
            )?;
        } else {
            let json_content = crate::process::registry::build_user_message(&synthesis_prompt);
            register_awaiting_synthesis(&project_id, &run_id);
            registry
                .send_to_process_async(&run_id, &json_content)
                .await
                .map_err(|e| format!("Failed to send synthesis to Team Lead: {}", e))?;
        }
        info!("run_broadcast_synthesis: sent synthesis request to Team Lead");
        Ok(())
    }

    // NOTE:
    // - `spawn_preset_agent_oneshot` and `run_context_distillation` are legacy/deprecated paths.
    // - Resident-process flow is the current default.
    // - Kept below as free functions for compatibility fallback.
    //   Also defined outside impl to avoid recursive type issues.
}

// ── Free functions for preset (review-analysis) project support ──

/// Emit a system notification message (e.g., "第 1 轮评审开始") to the project chat.
/// Saves to DB and emits to frontend. sender_id = "system".
fn emit_system_notification(
    app: &AppHandle,
    db: &Arc<Mutex<Connection>>,
    project_id: &str,
    content: &str,
) {
    let msg = Message {
        id: Uuid::new_v4().to_string(),
        project_id: project_id.to_string(),
        sender_id: "system".to_string(),
        sender_name: "系统".to_string(),
        target_id: String::new(),
        target_name: None,
        content: content.to_string(),
        message_type: "system_notification".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        sender_avatar: None,
        sender_color: None,
        json_content: None,
    };
    if let Ok(conn) = db.lock() {
        let _ = conn.execute(
            "INSERT INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, message_type, created_at, json_content) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![msg.id, msg.project_id, msg.sender_id, msg.sender_name, msg.target_id, msg.target_name, msg.content, msg.message_type, msg.created_at, msg.json_content],
        );
    }
    let channel = format!("new-message:{}", project_id);
    let _ = app.emit(&channel, &msg);
}

/// Trigger synthesis by sending a synthesis request to the lead's resident process via stdin.
fn trigger_preset_synthesis_resident(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    user_content: String,
    lead_agent_id: String,
    lead_project_agent_id: String,
) {
    info!("trigger_preset_synthesis_resident: project={}", project_id);

    let responses = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_preset_synthesis_resident: db lock: {}", e);
                return;
            }
        };
        let ts: String = conn.query_row(
            "SELECT created_at FROM messages WHERE project_id = ?1 AND message_type = 'user' ORDER BY created_at DESC LIMIT 1",
            params![&project_id],
            |row| row.get(0),
        ).unwrap_or_default();

        let mut stmt = match conn.prepare(
            "SELECT sender_name, content FROM messages
             WHERE project_id = ?1 AND message_type = 'response' AND sender_id != 'user'
               AND created_at > ?2
             ORDER BY created_at ASC LIMIT 50",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("trigger_preset_synthesis_resident: prepare: {}", e);
                return;
            }
        };
        let rows: Vec<(String, String)> = stmt
            .query_map(params![&project_id, &ts], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        rows
    };

    if responses.is_empty() {
        info!("trigger_preset_synthesis_resident: no responses, skip");
        return;
    }

    let current_round_text: String = responses
        .iter()
        .map(|(name, content)| format!("【{}】\n{}\n", name, content))
        .collect::<Vec<_>>()
        .join("\n---\n\n");

    // The lead's resident process already has full history context; just send the synthesis request.
    let synthesis_prompt = format!(
        "以下是本轮各角色的分析结果：\n\n{}\n\n---\n\n用户原始输入：{}\n\n\
         请执行你的「第三步：汇总并输出本轮文档」，按模板输出完整的评审分析文档。\
         包括：各角色分析摘要、共识、分歧、Gap/灰色地带、下一轮建议议题。",
        current_round_text, user_content
    );

    register_awaiting_synthesis(&project_id, &lead_project_agent_id);

    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_preset_synthesis_resident: db lock: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            &lead_project_agent_id,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_preset_synthesis_resident: project path: {}", e);
                return;
            }
        }
    };

    let app_c = app.clone();
    let db_c = db.clone();
    let reg_c = registry.clone();
    let paid = lead_project_agent_id.clone();
    let aid = lead_agent_id.clone();
    let pid = project_id.clone();
    let pp = project_path.clone();
    tokio::spawn(async move {
        let run_id =
            match ensure_preset_agent_running(app_c, db_c, reg_c.clone(), paid, aid, pp, pid).await
            {
                Ok(rid) => rid,
                Err(e) => {
                    log::warn!(
                        "trigger_preset_synthesis_resident: ensure lead running: {}",
                        e
                    );
                    return;
                }
            };

        let json_msg = crate::process::registry::build_user_message(&synthesis_prompt);
        if let Err(e) = reg_c.send_to_process_async(&run_id, &json_msg).await {
            log::warn!("trigger_preset_synthesis_resident: send to lead: {}", e);
        } else {
            info!("trigger_preset_synthesis_resident: sent synthesis request to lead");
        }
    });
}

/// Resident-process version of trigger_cross_challenge.
/// Evaluates consensus level from synthesis content and routes to debate or final report.
fn trigger_cross_challenge_resident(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    synthesis_content: String,
) {
    let triggered = CROSS_CHALLENGE_TRIGGERED.get_or_init(|| Mutex::new(HashSet::new()));
    let is_first = {
        let mut guard = match triggered.lock() {
            Ok(g) => g,
            Err(e) => {
                log::warn!("trigger_cross_challenge_resident: lock: {}", e);
                return;
            }
        };
        guard.insert(project_id.clone())
    };
    if !is_first {
        info!(
            "trigger_cross_challenge_resident: already triggered for project={}, skip",
            project_id
        );
        return;
    }

    let consensus = detect_consensus_level(&synthesis_content);
    info!(
        "trigger_cross_challenge_resident: consensus={:?} for project={}",
        consensus, project_id
    );

    if consensus == ConsensusLevel::High {
        info!("trigger_cross_challenge_resident: HIGH consensus → final report");
        emit_system_notification(
            &app,
            &db,
            &project_id,
            "✅ 各角色已达成高度共识，无需交叉辩论 — 组长正在撰写最终评审报告...",
        );
        trigger_final_report_resident(app, db, registry, project_id, synthesis_content);
        return;
    }

    info!(
        "trigger_cross_challenge_resident: {:?} consensus → cross-challenge",
        consensus
    );

    let members = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_cross_challenge_resident: db lock: {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("trigger_cross_challenge_resident: prepare: {}", e);
                return;
            }
        };
        let ms: Vec<(String, String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        ms
    };

    let lead = members
        .iter()
        .find(|m| m.2 == "review_lead" || m.2 == "teamlead");
    let Some((lead_aid, lead_paid, _lead_rt, _lead_name)) = lead else {
        log::warn!("trigger_cross_challenge_resident: no lead found");
        return;
    };

    emit_system_notification(
        &app,
        &db,
        &project_id,
        "🔥 进入交叉辩论阶段 — 各角色将针对分歧展开深入辩论...",
    );

    let challenge_prompt = format!(
        "以下是你刚刚输出的第一轮综合文档：\n\n{}\n\n---\n\n\
         现在进入【交叉辩论阶段】。请执行你的「第四步：交叉辩论指令」：\n\
         1. 从综合文档中提取 2-3 个最关键的分歧点或灰色地带\n\
         2. 对每个分歧，指定 2-3 个最相关的角色进行辩论\n\
         3. 最后，请魔鬼代言人对目前所有共识做一次终极压力测试\n\n\
         请直接输出辩论指令。",
        synthesis_content
    );

    // Mark the lead's next response as cross_challenge so handle_outgoing can dispatch debate
    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_cross_challenge_resident: db lock: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            lead_paid,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_cross_challenge_resident: project path: {}", e);
                return;
            }
        }
    };

    let app_c = app.clone();
    let db_c = db.clone();
    let reg_c = registry.clone();
    let paid = lead_paid.clone();
    let aid = lead_aid.clone();
    let pid = project_id.clone();
    let pp = project_path;
    tokio::spawn(async move {
        let run_id =
            match ensure_preset_agent_running(app_c, db_c, reg_c.clone(), paid, aid, pp, pid).await
            {
                Ok(rid) => rid,
                Err(e) => {
                    log::warn!("trigger_cross_challenge_resident: ensure lead: {}", e);
                    return;
                }
            };

        let json_msg = crate::process::registry::build_user_message(&challenge_prompt);
        if let Err(e) = reg_c.send_to_process_async(&run_id, &json_msg).await {
            log::warn!("trigger_cross_challenge_resident: send to lead: {}", e);
        } else {
            info!("trigger_cross_challenge_resident: sent challenge request to lead");
            // After lead responds with directives, dispatch_cross_debate_resident will be
            // triggered from handle_outgoing when it detects "交叉辩论指令" in the response.
        }
    });
}

/// Resident-process version of dispatch_cross_debate.
/// Sends debate directives to all non-lead resident processes via stdin.
fn dispatch_cross_debate_resident(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    debate_directives: String,
) {
    info!("dispatch_cross_debate_resident: project={}", project_id);

    let members = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("dispatch_cross_debate_resident: db lock: {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("dispatch_cross_debate_resident: prepare: {}", e);
                return;
            }
        };
        let ms: Vec<(String, String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        ms
    };

    let non_lead: Vec<_> = members
        .iter()
        .filter(|m| m.2 != "review_lead" && m.2 != "teamlead")
        .collect();

    if non_lead.is_empty() {
        return;
    }

    let non_lead_count = non_lead.len();

    // Register round tracker for debate completion → triggers debate summary synthesis
    let lead = members
        .iter()
        .find(|m| m.2 == "review_lead" || m.2 == "teamlead");
    let user_content = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("dispatch_cross_debate_resident: db lock: {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT content FROM messages WHERE project_id = ?1 AND sender_id = 'user' ORDER BY created_at ASC LIMIT 1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        ).unwrap_or_default()
    };
    let working_dir = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("dispatch_cross_debate_resident: db lock: {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_default()
    };

    if let Some((lead_aid, lead_paid, lead_rt, _lead_name)) = lead {
        let lead_sp = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("dispatch_cross_debate_resident: db lock: {}", e);
                    return;
                }
            };
            conn.query_row(
                "SELECT system_prompt FROM agents WHERE id = ?1",
                params![lead_aid],
                |row| row.get::<_, String>(0),
            )
            .unwrap_or_default()
        };
        let tracker = PresetRoundTracker {
            expected_count: non_lead_count,
            received: Mutex::new(HashSet::new()),
            db: db.clone(),
            registry: registry.clone(),
            project_id: project_id.clone(),
            user_content,
            working_dir: working_dir.clone(),
            lead_agent_id: lead_aid.clone(),
            lead_project_agent_id: lead_paid.clone(),
            lead_system_prompt: lead_sp,
            lead_role_type: lead_rt.clone(),
        };
        let pending = PRESET_ROUND_TRACKER.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut guard) = pending.lock() {
            guard.insert(project_id.clone(), tracker);
        }
    }

    emit_system_notification(
        &app,
        &db,
        &project_id,
        &format!(
            "💬 交叉辩论开始 — {} 位专家正在就分歧展开深入讨论...",
            non_lead_count
        ),
    );

    let debate_prompt = format!(
        "以下是组长发出的交叉辩论指令，请根据你的专业角色立场回应其中涉及你的辩论议题。\n\
         如果你没有被直接点名，也请对与你专业相关的议题发表深度观点。\n\n\
         ---\n\n{}\n\n---\n\n请直接给出你的辩论立场和论据，不要询问用户。",
        debate_directives
    );
    let json_debate = crate::process::registry::build_user_message(&debate_prompt);

    for (agent_id, project_agent_id, _role_type, _name) in &non_lead {
        let project_path = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("dispatch_cross_debate_resident: db lock: {}", e);
                    continue;
                }
            };
            match crate::commands::agents::get_project_path_for_project_agent(
                &conn,
                &project_id,
                project_agent_id,
            ) {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("dispatch_cross_debate_resident: path: {}", e);
                    continue;
                }
            }
        };

        let app_c = app.clone();
        let db_c = db.clone();
        let reg_c = registry.clone();
        let paid = (*project_agent_id).clone();
        let aid = (*agent_id).clone();
        let pid = project_id.clone();
        let pp = project_path;
        let msg = json_debate.clone();
        tokio::spawn(async move {
            match ensure_preset_agent_running(
                app_c,
                db_c,
                reg_c.clone(),
                paid,
                aid.clone(),
                pp,
                pid,
            )
            .await
            {
                Ok(rid) => {
                    if let Err(e) = reg_c.send_to_process_async(&rid, &msg).await {
                        log::warn!(
                            "dispatch_cross_debate_resident: send to {} failed: {}",
                            aid,
                            e
                        );
                    }
                }
                Err(e) => {
                    log::warn!(
                        "dispatch_cross_debate_resident: start {} failed: {}",
                        aid,
                        e
                    );
                }
            }
        });
    }
}

/// Resident-process version of trigger_final_report.
/// Sends final report request to the lead's resident process via stdin.
fn trigger_final_report_resident(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    synthesis_content: String,
) {
    info!("trigger_final_report_resident: project={}", project_id);

    let lead = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report_resident: db lock: {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1 AND COALESCE(a.role_type, 'teammate') IN ('review_lead', 'teamlead')
             LIMIT 1"
        ) {
            Ok(s) => s,
            Err(e) => { log::warn!("trigger_final_report_resident: prepare: {}", e); return; }
        };
        stmt.query_row(params![&project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok()
    };

    let Some((lead_aid, lead_paid)) = lead else {
        log::warn!("trigger_final_report_resident: no lead found");
        return;
    };

    let user_content = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report_resident: db lock: {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT content FROM messages WHERE project_id = ?1 AND sender_id = 'user' ORDER BY created_at ASC LIMIT 1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        ).unwrap_or_default()
    };

    let final_report_prompt = format!(
        "以下是你刚刚输出的综合文档：\n\n{}\n\n---\n\n\
         用户原始输入：{}\n\n---\n\n\
         经过评估，各角色在核心问题上已达成高度共识，无需交叉辩论。\n\n\
         请直接执行你的「第五步：最终报告」，整合所有分析，输出完整的《项目评审分析报告》。\n\n\
         注意：\n\
         - 由于跳过了交叉辩论环节，报告中「交叉辩论记录」和「挑战与回应」部分可以简要说明「各角色已达成共识，无需交叉辩论」\n\
         - 其余部分正常输出，确保报告完整",
        synthesis_content, user_content
    );

    register_awaiting_synthesis(&project_id, &lead_paid);

    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report_resident: db lock: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            &lead_paid,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_final_report_resident: path: {}", e);
                return;
            }
        }
    };

    let reg_c = registry.clone();
    let paid = lead_paid.clone();
    let aid = lead_aid.clone();
    let pid = project_id.clone();
    let pp = project_path;
    tokio::spawn(async move {
        let run_id =
            match ensure_preset_agent_running(app, db, reg_c.clone(), paid, aid, pp, pid).await {
                Ok(rid) => rid,
                Err(e) => {
                    log::warn!("trigger_final_report_resident: ensure lead: {}", e);
                    return;
                }
            };

        let json_msg = crate::process::registry::build_user_message(&final_report_prompt);
        if let Err(e) = reg_c.send_to_process_async(&run_id, &json_msg).await {
            log::warn!("trigger_final_report_resident: send to lead: {}", e);
        } else {
            info!("trigger_final_report_resident: sent final report request to lead");
        }
    });
}

/// Ensure a preset (review-analysis) agent has a resident process running.
/// If already running, returns its run_id. Otherwise, starts via `start_teammate_agent_core`.
/// Waits briefly for the process stdin to become ready before returning.
async fn ensure_preset_agent_running(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_agent_id: String,
    agent_id: String,
    project_path: String,
    project_id: String,
) -> Result<String, String> {
    // Check if a resident process already exists for this project_agent
    if let Some(rid) = registry.find_teammate_run_id(&project_path, &agent_id) {
        info!(
            "ensure_preset_agent_running: reusing existing run_id={} for agent={}",
            rid, agent_id
        );
        return Ok(rid);
    }
    if registry.exists(&project_agent_id).unwrap_or(false) {
        info!(
            "ensure_preset_agent_running: reusing project_agent_id={} for agent={}",
            project_agent_id, agent_id
        );
        return Ok(project_agent_id);
    }

    info!(
        "ensure_preset_agent_running: starting resident process for agent={}",
        agent_id
    );
    let run_id = crate::commands::teammate::start_teammate_agent_core(
        app,
        project_agent_id,
        agent_id.clone(),
        project_path,
        project_id,
        None,
        db,
        registry,
    )
    .map_err(|e| format!("Failed to start preset resident agent {}: {}", agent_id, e))?;

    tokio::time::sleep(std::time::Duration::from_millis(800)).await;

    Ok(run_id)
}

/// DEPRECATED: spawn a preset agent in one-shot (`-p`) mode.
/// Current default is resident-process + stdin messaging.
/// This function is intentionally kept for compatibility fallback and rollback safety.
/// Output is captured and fed through handle_outgoing.
/// broadcast_id semantics:
/// - Some("xxx") → non-lead agent, decrement counter on completion
/// - Some("__synthesis__") → synthesis request, mark result as "synthesis" message type
/// - None → normal oneshot (e.g., lead's initial framing response)
fn spawn_preset_agent_oneshot(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    agent_id: String,
    project_agent_id: String,
    project_path: String,
    system_prompt: String,
    prompt: String,
    broadcast_id: Option<String>,
) -> Result<(), String> {
    let claude_path = crate::commands::teammate::find_claude_bin(&app)
        .map_err(|e| format!("find_claude_bin: {}", e))?;

    let run_id = format!("preset-oneshot-{}", Uuid::new_v4());
    let mut args = vec![
        "-p".to_string(),
        prompt,
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--dangerously-skip-permissions".to_string(),
    ];
    if !system_prompt.is_empty() {
        args.push("--system-prompt".to_string());
        args.push(system_prompt);
    }
    let model = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT model FROM agents WHERE id = ?1",
            params![&agent_id],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_else(|_| "sonnet".to_string())
    };
    if !model.is_empty() {
        args.push("--model".to_string());
        args.push(model);
    }

    let mut cmd = crate::commands::teammate::create_command_with_env(&claude_path);
    cmd.args(&args)
        .current_dir(&project_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn preset oneshot: {}", e))?;
    let stdout = child.stdout.take().ok_or("No stdout")?;
    let stderr = child.stderr.take().ok_or("No stderr")?;
    let pid = child.id().unwrap_or(0);

    info!(
        "spawn_preset_agent_oneshot: pid={} agent={} run_id={}",
        pid, agent_id, run_id
    );

    let agent_name = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT name FROM agents WHERE id = ?1",
            params![&agent_id],
            |row| row.get::<_, String>(0),
        )
        .unwrap_or_else(|_| "preset-agent".to_string())
    };

    registry
        .register_process(
            run_id.clone(),
            agent_id.clone(),
            agent_name,
            pid,
            project_path.clone(),
            "preset-oneshot".to_string(),
            "sonnet".to_string(),
            child,
        )
        .map_err(|e| format!("register preset oneshot: {}", e))?;

    let app_c = app.clone();
    let rid = run_id.clone();
    let paid = project_agent_id.clone();
    let pid_s = project_id.clone();
    let aid = agent_id.clone();
    let reg = registry.clone();
    let bid = broadcast_id.clone();
    let db_c = db.clone();

    // Drain stderr in a separate task to avoid pipe deadlock
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut err_reader = BufReader::new(stderr);
        let mut err_lines = err_reader.lines();
        while let Ok(Some(line)) = err_lines.next_line().await {
            log::debug!("preset-oneshot stderr: {}", line);
        }
    });

    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        let mut full_response = String::new();
        let mut line_count = 0u32;

        // Token usage accumulator
        let mut total_input_tokens: u64 = 0;
        let mut total_output_tokens: u64 = 0;
        let mut total_cache_creation_tokens: u64 = 0;
        let mut total_cache_read_tokens: u64 = 0;
        let mut cost_usd: f64 = 0.0;
        let mut model_name = String::new();
        let mut duration_ms: u64 = 0;
        let mut num_turns: u64 = 0;

        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() {
                continue;
            }
            line_count += 1;

            if line_count <= 5 {
                let preview: String = line.chars().take(200).collect();
                info!("preset-oneshot[{}] stdout: {}", aid, preview);
            }

            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) {
                let msg_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("");

                // "result" event: final text + cost/duration stats
                if msg_type == "result" {
                    if let Some(result_text) = json.get("result").and_then(|v| v.as_str()) {
                        full_response = result_text.to_string();
                    }
                    if let Some(c) = json.get("cost_usd").and_then(|v| v.as_f64()) {
                        cost_usd = c;
                    }
                    if let Some(d) = json.get("duration_ms").and_then(|v| v.as_u64()) {
                        duration_ms = d;
                    }
                    if let Some(n) = json.get("num_turns").and_then(|v| v.as_u64()) {
                        num_turns = n;
                    }
                }
                // "assistant" event: contains message.content[].text, thinking blocks, and usage
                else if msg_type == "assistant" {
                    // Extract usage from message.usage
                    if let Some(usage) = json.get("message").and_then(|m| m.get("usage")) {
                        if let Some(v) = usage.get("input_tokens").and_then(|t| t.as_u64()) {
                            total_input_tokens = v;
                        }
                        if let Some(v) = usage.get("output_tokens").and_then(|t| t.as_u64()) {
                            total_output_tokens = v;
                        }
                        if let Some(v) = usage
                            .get("cache_creation_input_tokens")
                            .and_then(|t| t.as_u64())
                        {
                            total_cache_creation_tokens = v;
                        }
                        if let Some(v) = usage
                            .get("cache_read_input_tokens")
                            .and_then(|t| t.as_u64())
                        {
                            total_cache_read_tokens = v;
                        }
                    }
                    if let Some(m) = json
                        .get("message")
                        .and_then(|m| m.get("model"))
                        .and_then(|v| v.as_str())
                    {
                        model_name = m.to_string();
                    }
                    if let Some(content) = json
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|c| c.as_array())
                    {
                        let mut text_parts = Vec::new();
                        for item in content {
                            let item_type = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                            if item_type == "text" {
                                if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                                    if !text.is_empty() {
                                        text_parts.push(text.to_string());
                                    }
                                }
                            } else if item_type == "thinking" {
                                if let Some(thinking) =
                                    item.get("thinking").and_then(|t| t.as_str())
                                {
                                    if !thinking.is_empty() {
                                        // Get agent display info for thinking message
                                        let (t_name, t_icon, t_color) = {
                                            let conn = db_c.lock().unwrap();
                                            conn.query_row(
                                                    "SELECT name, icon, color FROM agents WHERE id = ?1",
                                                    params![&aid],
                                                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?))
                                                ).unwrap_or(("preset-agent".to_string(), None, None))
                                        };
                                        let thinking_msg = Message {
                                            id: Uuid::new_v4().to_string(),
                                            project_id: pid_s.clone(),
                                            sender_id: aid.clone(),
                                            sender_name: t_name,
                                            target_id: String::new(),
                                            target_name: None,
                                            content: thinking.to_string(),
                                            message_type: "thinking".to_string(),
                                            created_at: chrono::Utc::now().to_rfc3339(),
                                            sender_avatar: t_icon,
                                            sender_color: t_color,
                                            json_content: None,
                                        };
                                        // Save thinking to DB
                                        {
                                            let conn = db_c.lock().unwrap();
                                            let _ = conn.execute(
                                                    "INSERT INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, message_type, created_at, json_content) \
                                                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                                                    params![
                                                        thinking_msg.id, thinking_msg.project_id, thinking_msg.sender_id, thinking_msg.sender_name,
                                                        thinking_msg.target_id, thinking_msg.target_name, thinking_msg.content, thinking_msg.message_type,
                                                        thinking_msg.created_at, thinking_msg.json_content,
                                                    ],
                                                );
                                        }
                                        // Emit to frontend
                                        let channel = format!("new-message:{}", pid_s);
                                        let _ = app_c.emit(&channel, &thinking_msg);
                                    }
                                }
                            }
                        }
                        if !text_parts.is_empty() {
                            full_response = text_parts.join("\n");
                        }
                    }
                }
            } else {
                // Non-JSON line — might be plain text output
                let preview: String = line.chars().take(200).collect();
                info!("preset-oneshot[{}] non-json line: {}", aid, preview);
                if full_response.is_empty() {
                    full_response = line;
                } else {
                    full_response.push('\n');
                    full_response.push_str(&line);
                }
            }
        }

        info!(
            "preset-oneshot[{}] finished: {} lines, response_len={}, tokens(in={}, out={}), cost={:.6}",
            aid,
            line_count,
            full_response.len(),
            total_input_tokens,
            total_output_tokens,
            cost_usd
        );
        let _ = reg.unregister_process(rid.clone());

        if !full_response.is_empty() {
            // Get agent display info
            let (agent_name_disp, agent_icon, agent_color, agent_role_type) = {
                let conn = db_c.lock().unwrap();
                let result = conn.query_row(
                        "SELECT name, icon, color, COALESCE(role_type, 'teammate') FROM agents WHERE id = ?1",
                        params![&aid],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?, row.get::<_, String>(3)?))
                    );
                result.unwrap_or((
                    "preset-agent".to_string(),
                    None,
                    None,
                    "teammate".to_string(),
                ))
            };

            let is_synthesis_from_registry = take_awaiting_synthesis(&pid_s, &rid);
            let is_synthesis_from_broadcast = bid.as_deref() == Some("__synthesis__");
            let is_synthesis = is_synthesis_from_registry || is_synthesis_from_broadcast;
            let msg_type = if is_synthesis {
                "synthesis"
            } else {
                "response"
            };

            // Build json_content with usage stats for token tracking
            let usage_json = serde_json::json!({
                "usage": {
                    "input_tokens": total_input_tokens,
                    "output_tokens": total_output_tokens,
                    "cache_creation_input_tokens": total_cache_creation_tokens,
                    "cache_read_input_tokens": total_cache_read_tokens,
                },
                "cost_usd": cost_usd,
                "model": model_name,
                "duration_ms": duration_ms,
                "num_turns": num_turns,
                "role_type": agent_role_type,
            });

            let msg = Message {
                id: Uuid::new_v4().to_string(),
                project_id: pid_s.clone(),
                sender_id: aid.clone(),
                sender_name: agent_name_disp,
                target_id: String::new(),
                target_name: None,
                content: full_response,
                message_type: msg_type.to_string(),
                created_at: chrono::Utc::now().to_rfc3339(),
                sender_avatar: agent_icon,
                sender_color: agent_color,
                json_content: Some(usage_json.to_string()),
            };

            // Save to DB
            {
                let conn = db_c.lock().unwrap();
                let _ = conn.execute(
                        "INSERT INTO messages (id, project_id, sender_id, sender_name, target_id, target_name, content, message_type, created_at, json_content) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            msg.id, msg.project_id, msg.sender_id, msg.sender_name,
                            msg.target_id, msg.target_name, msg.content, msg.message_type,
                            msg.created_at, msg.json_content,
                        ],
                    );
            }

            // Emit to frontend (must match the channel listened by ProjectChatView)
            let channel = format!("new-message:{}", pid_s);
            let _ = app_c.emit(&channel, &msg);

            if is_synthesis {
                // Save synthesis document
                let working_dir_for_doc = {
                    let conn = db_c.lock().unwrap();
                    conn.query_row(
                        "SELECT working_dir FROM projects WHERE id = ?1",
                        params![&pid_s],
                        |row| row.get::<_, String>(0),
                    )
                    .unwrap_or_default()
                };
                let round = get_review_round(&db_c, &pid_s);
                let is_post_debate = {
                    let triggered =
                        CROSS_CHALLENGE_TRIGGERED.get_or_init(|| Mutex::new(HashSet::new()));
                    triggered
                        .lock()
                        .map(|g| g.contains(&pid_s))
                        .unwrap_or(false)
                };
                let doc_filename = if is_post_debate {
                    format!("round-{}-debate-summary.md", round)
                } else {
                    format!("round-{}-synthesis.md", round)
                };
                if let Err(e) =
                    save_review_document(&working_dir_for_doc, &pid_s, &doc_filename, &msg.content)
                {
                    log::warn!("save_review_document({}): {}", doc_filename, e);
                }

                emit_system_notification(&app_c, &db_c, &pid_s, "📝 本轮评审总结已完成");
            }

            // DEPRECATED legacy branch (oneshot era):
            // after synthesis saved, run distillation then trigger oneshot cross-challenge.
            // Resident flow uses `trigger_cross_challenge_resident` in `handle_outgoing` above.
            if is_synthesis {
                let app_d = app_c.clone();
                let db_d = db_c.clone();
                let reg_d = reg.clone();
                let pid_d = pid_s.clone();
                let synthesis_content = msg.content.clone();
                tokio::spawn(async move {
                    if let Err(e) = run_context_distillation(
                        app_d.clone(),
                        db_d.clone(),
                        reg_d.clone(),
                        pid_d.clone(),
                    )
                    .await
                    {
                        log::warn!("run_context_distillation: {}", e);
                    }
                    // After distillation, trigger cross-challenge if first synthesis
                    trigger_cross_challenge(app_d, db_d, reg_d, pid_d, synthesis_content);
                });
            }

            // __cross_challenge__: lead finished generating debate directives → dispatch to all non-lead agents
            if bid.as_deref() == Some("__cross_challenge__") && !msg.content.is_empty() {
                // Save debate directives document
                let wd_for_debate = {
                    let conn = db_c.lock().unwrap();
                    conn.query_row(
                        "SELECT working_dir FROM projects WHERE id = ?1",
                        params![&pid_s],
                        |row| row.get::<_, String>(0),
                    )
                    .unwrap_or_default()
                };
                let round = get_review_round(&db_c, &pid_s);
                let debate_filename = format!("round-{}-debate-directives.md", round);
                if let Err(e) =
                    save_review_document(&wd_for_debate, &pid_s, &debate_filename, &msg.content)
                {
                    log::warn!("save_review_document({}): {}", debate_filename, e);
                }

                let app_e = app_c.clone();
                let db_e = db_c.clone();
                let reg_e = reg.clone();
                let pid_e = pid_s.clone();
                let debate_directives = msg.content.clone();
                dispatch_cross_debate(app_e, db_e, reg_e, pid_e, debate_directives);
            }

            // __final_report__: lead finished generating final report (consensus was HIGH)
            if bid.as_deref() == Some("__final_report__") && !msg.content.is_empty() {
                let wd_for_report = {
                    let conn = db_c.lock().unwrap();
                    conn.query_row(
                        "SELECT working_dir FROM projects WHERE id = ?1",
                        params![&pid_s],
                        |row| row.get::<_, String>(0),
                    )
                    .unwrap_or_default()
                };
                if let Err(e) =
                    save_review_document(&wd_for_report, &pid_s, "final-report.md", &msg.content)
                {
                    log::warn!("save_review_document(final-report.md): {}", e);
                }
                emit_system_notification(
                    &app_c,
                    &db_c,
                    &pid_s,
                    "📋 最终评审报告已生成！可在工作目录 .vibe-team-workspace/review-docs/ 中查看完整报告。",
                );
            }
        }

        info!(
            "spawn_preset_agent_oneshot: process finished, agent={}",
            paid
        );
        // Note: synthesis trigger is now handled via PRESET_ROUND_TRACKER message-level tracking
        // in handle_outgoing, not via process-exit counting.
    });

    Ok(())
}

/// DEPRECATED legacy synthesis path (oneshot-based).
/// Current default synthesis path is `trigger_preset_synthesis_resident`.
/// Triggered when all non-lead preset agents finish: collect their responses, send to lead for synthesis.
fn trigger_preset_synthesis(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    user_content: String,
    working_dir: String,
    lead_agent_id: String,
    lead_project_agent_id: String,
    lead_system_prompt: String,
    lead_role_type: String,
) {
    info!(
        "trigger_preset_synthesis: collecting responses for project={}",
        project_id
    );

    // Collect current-round responses: only those after the last user message (the trigger for this round)
    let (responses, last_user_ts) = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_preset_synthesis: db lock error: {}", e);
                return;
            }
        };
        // Find the timestamp of the most recent user message (this round's trigger)
        let ts: String = conn.query_row(
            "SELECT created_at FROM messages WHERE project_id = ?1 AND message_type = 'user' ORDER BY created_at DESC LIMIT 1",
            params![&project_id],
            |row| row.get(0),
        ).unwrap_or_default();

        let mut stmt = match conn.prepare(
            "SELECT sender_name, content FROM messages
             WHERE project_id = ?1 AND message_type = 'response' AND sender_id != 'user'
               AND created_at > ?2
             ORDER BY created_at ASC
             LIMIT 50",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("trigger_preset_synthesis: prepare error: {}", e);
                return;
            }
        };
        let rows: Vec<(String, String)> = stmt
            .query_map(params![&project_id, &ts], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        (rows, ts)
    };

    if responses.is_empty() {
        info!("trigger_preset_synthesis: no responses found, skip synthesis");
        return;
    }

    let current_round_text: String = responses
        .iter()
        .map(|(name, content)| format!("【{}】\n{}\n", name, content))
        .collect::<Vec<_>>()
        .join("\n---\n\n");

    // Build full history context (all messages before the current round's user message)
    let prior_history = if last_user_ts.is_empty() {
        String::new()
    } else {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_preset_synthesis: db lock prior_history: {}", e);
                return;
            }
        };
        let mut stmt = match conn.prepare(
            "SELECT sender_name, content, message_type FROM messages
             WHERE project_id = ?1 AND message_type IN ('user', 'response', 'synthesis')
               AND created_at < ?2
             ORDER BY created_at ASC",
        ) {
            Ok(s) => s,
            Err(_) => return,
        };
        let rows: Vec<(String, String, String)> = stmt
            .query_map(params![&project_id, &last_user_ts], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();

        if rows.is_empty() {
            String::new()
        } else {
            rows.iter()
                .map(|(name, content, mtype)| {
                    let tag = match mtype.as_str() {
                        "user" => "用户",
                        "synthesis" => "组长综合结论",
                        _ => name.as_str(),
                    };
                    format!("【{}】\n{}", tag, content)
                })
                .collect::<Vec<_>>()
                .join("\n\n---\n\n")
        }
    };

    let synthesis_prompt = if prior_history.is_empty() {
        format!(
            "以下是团队各角色对用户想法的分析：\n\n{}\n\n---\n\n用户原始输入：{}\n\n\
             请作为组长，执行你的「第三步：汇总并输出本轮文档」，按模板输出完整的评审分析文档。\
             包括：各角色分析摘要、共识、分歧、Gap/灰色地带、下一轮建议议题。",
            current_round_text, user_content
        )
    } else {
        format!(
            "## 之前轮次的讨论历史\n\n{}\n\n---\n\n## 本轮用户回复\n\n{}\n\n---\n\n## 本轮各角色分析\n\n{}\n\n---\n\n\
             请作为组长，结合之前的讨论历史和用户的最新回复，执行你的「第三步：汇总并输出本轮文档」，按模板输出完整的评审分析文档。\
             包括：各角色分析摘要、共识、分歧、Gap/灰色地带、下一轮建议议题。\
             特别注意：用户的回复「{}」是对上一轮总结中提出的问题的直接回答，请以此为基础推进分析。",
            prior_history, user_content, current_round_text, user_content
        )
    };

    let memory = read_agent_memory(&working_dir, &project_id, &lead_role_type);
    let final_prompt = if memory.is_empty() {
        lead_system_prompt
    } else {
        format!("{}\n\n---\n\n## 讨论记忆\n\n{}", lead_system_prompt, memory)
    };

    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_preset_synthesis: db lock error: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            &lead_project_agent_id,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_preset_synthesis: project path error: {}", e);
                return;
            }
        }
    };

    info!("trigger_preset_synthesis: spawning lead agent for synthesis");
    if let Err(e) = spawn_preset_agent_oneshot(
        app,
        db,
        registry,
        project_id,
        lead_agent_id,
        lead_project_agent_id,
        project_path,
        final_prompt,
        synthesis_prompt,
        Some("__synthesis__".to_string()),
    ) {
        log::warn!("trigger_preset_synthesis: failed to spawn lead: {}", e);
    }
}

/// DEPRECATED legacy cross-challenge path (oneshot-based).
/// Current default path is `trigger_cross_challenge_resident`.
/// After first synthesis, decide next step based on consensus level:
/// - HIGH consensus: skip debate, trigger lead to produce final report directly
/// - MEDIUM/LOW consensus: trigger cross-challenge debate among relevant roles
/// Only fires once per project to prevent infinite synthesis→challenge→synthesis loops.
fn trigger_cross_challenge(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    synthesis_content: String,
) {
    let triggered = CROSS_CHALLENGE_TRIGGERED.get_or_init(|| Mutex::new(HashSet::new()));
    let is_first = {
        let mut guard = match triggered.lock() {
            Ok(g) => g,
            Err(e) => {
                log::warn!("trigger_cross_challenge: lock error: {}", e);
                return;
            }
        };
        guard.insert(project_id.clone())
    };
    if !is_first {
        info!(
            "trigger_cross_challenge: already triggered for project={}, skip",
            project_id
        );
        return;
    }

    let consensus = detect_consensus_level(&synthesis_content);
    info!(
        "trigger_cross_challenge: consensus={:?} for project={}",
        consensus, project_id
    );

    if consensus == ConsensusLevel::High {
        info!("trigger_cross_challenge: HIGH consensus, skipping debate → final report");
        emit_system_notification(
            &app,
            &db,
            &project_id,
            "✅ 各角色已达成高度共识，无需交叉辩论 — 组长正在撰写最终评审报告...",
        );
        trigger_final_report(app, db, registry, project_id, synthesis_content);
        return;
    }

    info!(
        "trigger_cross_challenge: {:?} consensus, proceeding with cross-challenge",
        consensus
    );

    let (working_dir, members) = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_cross_challenge: db lock: {}", e);
                return;
            }
        };
        let wd: String = conn
            .query_row(
                "SELECT working_dir FROM projects WHERE id = ?1",
                params![&project_id],
                |row| row.get(0),
            )
            .unwrap_or_default();
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.system_prompt, a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("trigger_cross_challenge: prepare: {}", e);
                return;
            }
        };
        let ms: Vec<(String, String, String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3).unwrap_or_default(),
                    row.get::<_, String>(4)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        (wd, ms)
    };

    if members.is_empty() {
        return;
    }

    emit_system_notification(
        &app,
        &db,
        &project_id,
        "🔥 进入交叉辩论阶段 — 各角色将针对分歧展开深入辩论...",
    );

    let challenge_prompt = format!(
        "以下是你刚刚输出的第一轮综合文档：\n\n{}\n\n---\n\n\
         现在进入【交叉辩论阶段】。请执行以下任务：\n\n\
         1. 从综合文档中提取 2-3 个最关键的分歧点或灰色地带\n\
         2. 对每个分歧，指定 2-3 个最相关的角色进行辩论\n\
         3. 对每个灰色地带，指定最相关的角色进行深入分析\n\
         4. 最后，请魔鬼代言人对目前所有角色的共识做一次终极压力测试\n\n\
         请直接输出辩论指令，格式如下：\n\n\
         ---\n\
         ## 交叉辩论指令\n\n\
         ### 辩论议题 1：{{议题描述}}\n\
         参与者：{{角色A}}、{{角色B}}\n\
         辩论焦点：{{具体要辩论的问题}}\n\
         请 {{角色A}} 和 {{角色B}} 就此问题展开深入辩论，各自给出论据。\n\n\
         ### 辩论议题 2：{{议题描述}}\n\
         ...\n\n\
         ### 终极挑战\n\
         请魔鬼代言人对以上所有共识进行最后一轮压力测试。\n\
         ---\n\n\
         注意：你的输出将被系统解析，辩论指令中提到的角色将被自动通知。请确保角色名称精确匹配团队成员名称。",
        synthesis_content
    );

    // Find the lead agent
    let lead = members
        .iter()
        .find(|m| m.2 == "review_lead" || m.2 == "teamlead");
    let Some((lead_aid, lead_paid, lead_rt, lead_sp, _lead_name)) = lead else {
        log::warn!("trigger_cross_challenge: no lead found");
        return;
    };

    let memory = read_agent_memory(&working_dir, &project_id, lead_rt);
    let final_system_prompt = if memory.is_empty() {
        lead_sp.clone()
    } else {
        format!("{}\n\n---\n\n## 讨论记忆\n\n{}", lead_sp, memory)
    };

    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_cross_challenge: db lock: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            lead_paid,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_cross_challenge: project path: {}", e);
                return;
            }
        }
    };

    // Spawn the lead to generate cross-challenge directives;
    // "__cross_challenge__" triggers automatic dispatch to all non-lead agents upon completion.
    info!("trigger_cross_challenge: spawning lead for cross-challenge directives");
    if let Err(e) = spawn_preset_agent_oneshot(
        app,
        db,
        registry,
        project_id,
        lead_aid.clone(),
        lead_paid.clone(),
        project_path,
        final_system_prompt,
        challenge_prompt,
        Some("__cross_challenge__".to_string()),
    ) {
        log::warn!("trigger_cross_challenge: failed to spawn lead: {}", e);
    }
}

/// DEPRECATED legacy debate dispatch path (oneshot-based).
/// Current default path is `dispatch_cross_debate_resident`.
/// After the lead generates cross-challenge directives, dispatch them to all non-lead agents.
/// Each agent responds to the debate topics from their role perspective.
/// When all complete, triggers the lead to produce a debate summary (synthesis).
fn dispatch_cross_debate(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    debate_directives: String,
) {
    info!("dispatch_cross_debate: starting for project={}", project_id);

    let (working_dir, members) = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("dispatch_cross_debate: db lock: {}", e);
                return;
            }
        };
        let wd: String = conn
            .query_row(
                "SELECT working_dir FROM projects WHERE id = ?1",
                params![&project_id],
                |row| row.get(0),
            )
            .unwrap_or_default();
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.system_prompt, a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("dispatch_cross_debate: prepare: {}", e);
                return;
            }
        };
        let ms: Vec<(String, String, String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3).unwrap_or_default(),
                    row.get::<_, String>(4)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        (wd, ms)
    };

    if members.is_empty() {
        return;
    }

    let lead = members
        .iter()
        .find(|m| m.2 == "review_lead" || m.2 == "teamlead");
    let non_lead: Vec<_> = members
        .iter()
        .filter(|m| m.2 != "review_lead" && m.2 != "teamlead")
        .collect();

    if non_lead.is_empty() {
        return;
    }

    let non_lead_count = non_lead.len();

    // Collect user's original content for synthesis context
    let user_content = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("dispatch_cross_debate: db lock: {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT content FROM messages WHERE project_id = ?1 AND sender_id = 'user' ORDER BY created_at ASC LIMIT 1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        ).unwrap_or_default()
    };

    // Register message-level completion tracker (replaces PRESET_BROADCAST_PENDING)
    if let Some((lead_aid, lead_paid, lead_rt, lead_sp, _)) = lead {
        let tracker = PresetRoundTracker {
            expected_count: non_lead_count,
            received: Mutex::new(HashSet::new()),
            db: db.clone(),
            registry: registry.clone(),
            project_id: project_id.clone(),
            user_content,
            working_dir: working_dir.clone(),
            lead_agent_id: lead_aid.clone(),
            lead_project_agent_id: lead_paid.clone(),
            lead_system_prompt: lead_sp.clone(),
            lead_role_type: lead_rt.clone(),
        };
        let pending = PRESET_ROUND_TRACKER.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut guard) = pending.lock() {
            guard.insert(project_id.clone(), tracker);
        }
        info!(
            "dispatch_cross_debate: registered round tracker, expected_count={}",
            non_lead_count
        );
    }

    emit_system_notification(
        &app,
        &db,
        &project_id,
        &format!(
            "💬 交叉辩论开始 — {} 位专家正在就分歧展开深入讨论...",
            non_lead_count
        ),
    );

    let debate_prompt = format!(
        "以下是组长发出的交叉辩论指令，请根据你的专业角色立场回应其中涉及你的辩论议题。\n\
         如果你没有被直接点名，也请对与你专业相关的议题发表深度观点。\n\n\
         ---\n\n{}\n\n---\n\n\
         请直接给出你的辩论立场和论据，不要询问用户。",
        debate_directives
    );

    for (agent_id, project_agent_id, role_type, system_prompt, _name) in &non_lead {
        let memory = read_agent_memory(&working_dir, &project_id, role_type);
        let final_prompt = if memory.is_empty() {
            system_prompt.clone()
        } else {
            format!("{}\n\n---\n\n## 讨论记忆\n\n{}", system_prompt, memory)
        };

        let project_path = {
            let conn = match db.lock() {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("dispatch_cross_debate: db lock: {}", e);
                    continue;
                }
            };
            match crate::commands::agents::get_project_path_for_project_agent(
                &conn,
                &project_id,
                project_agent_id,
            ) {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("dispatch_cross_debate: project path: {}", e);
                    continue;
                }
            }
        };

        if let Err(e) = spawn_preset_agent_oneshot(
            app.clone(),
            db.clone(),
            registry.clone(),
            project_id.clone(),
            agent_id.clone(),
            project_agent_id.clone(),
            project_path,
            final_prompt,
            debate_prompt.clone(),
            None, // broadcast_id no longer needed; synthesis via PRESET_ROUND_TRACKER
        ) {
            log::warn!("dispatch_cross_debate: skip agent {} ({})", agent_id, e);
        }
    }

    info!(
        "dispatch_cross_debate: dispatched {} agents for debate",
        non_lead_count
    );
}

/// DEPRECATED legacy final-report path (oneshot-based).
/// Current default path is `trigger_final_report_resident`.
/// When consensus is HIGH, skip cross-challenge and ask the lead to produce the final report directly.
fn trigger_final_report(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    registry: Arc<ProcessRegistry>,
    project_id: String,
    synthesis_content: String,
) {
    info!("trigger_final_report: starting for project={}", project_id);

    let (working_dir, members) = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report: db lock: {}", e);
                return;
            }
        };
        let wd: String = conn
            .query_row(
                "SELECT working_dir FROM projects WHERE id = ?1",
                params![&project_id],
                |row| row.get(0),
            )
            .unwrap_or_default();
        let mut stmt = match conn.prepare(
            "SELECT a.id, pa.id, COALESCE(a.role_type, 'teammate'), a.system_prompt, a.name
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1",
        ) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("trigger_final_report: prepare: {}", e);
                return;
            }
        };
        let ms: Vec<(String, String, String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3).unwrap_or_default(),
                    row.get::<_, String>(4)?,
                ))
            })
            .ok()
            .map(|iter| iter.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        (wd, ms)
    };

    if members.is_empty() {
        return;
    }

    let lead = members
        .iter()
        .find(|m| m.2 == "review_lead" || m.2 == "teamlead");
    let Some((lead_aid, lead_paid, lead_rt, lead_sp, _lead_name)) = lead else {
        log::warn!("trigger_final_report: no lead found");
        return;
    };

    let memory = read_agent_memory(&working_dir, &project_id, lead_rt);
    let final_system_prompt = if memory.is_empty() {
        lead_sp.clone()
    } else {
        format!("{}\n\n---\n\n## 讨论记忆\n\n{}", lead_sp, memory)
    };

    let project_path = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report: db lock: {}", e);
                return;
            }
        };
        match crate::commands::agents::get_project_path_for_project_agent(
            &conn,
            &project_id,
            lead_paid,
        ) {
            Ok(p) => p,
            Err(e) => {
                log::warn!("trigger_final_report: project path: {}", e);
                return;
            }
        }
    };

    let user_content = {
        let conn = match db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("trigger_final_report: db lock: {}", e);
                return;
            }
        };
        conn.query_row(
            "SELECT content FROM messages WHERE project_id = ?1 AND sender_id = 'user' ORDER BY created_at ASC LIMIT 1",
            params![&project_id],
            |row| row.get::<_, String>(0),
        ).unwrap_or_default()
    };

    let final_report_prompt = format!(
        "以下是你刚刚输出的综合文档：\n\n{}\n\n---\n\n\
         用户原始输入：{}\n\n---\n\n\
         经过评估，各角色在核心问题上已达成高度共识，无需交叉辩论。\n\n\
         请直接执行你的「第五步：最终报告」，整合所有分析，输出完整的《项目评审分析报告》。\n\n\
         注意：\n\
         - 由于跳过了交叉辩论环节，报告中「交叉辩论记录」和「挑战与回应」部分可以简要说明「各角色已达成共识，无需交叉辩论」\n\
         - 其余部分正常输出，确保报告完整",
        synthesis_content, user_content
    );

    info!("trigger_final_report: spawning lead for final report");
    if let Err(e) = spawn_preset_agent_oneshot(
        app,
        db,
        registry,
        project_id,
        lead_aid.clone(),
        lead_paid.clone(),
        project_path,
        final_system_prompt,
        final_report_prompt,
        Some("__final_report__".to_string()),
    ) {
        log::warn!("trigger_final_report: failed to spawn lead: {}", e);
    }
}

/// DEPRECATED legacy context distillation path (oneshot memory bridge).
/// Resident-process mode keeps conversational context in-process and does not require distillation.
/// Kept temporarily for compatibility fallback.
/// After synthesis is saved, run context distillation to extract incremental prompts for each role.
async fn run_context_distillation(
    app: AppHandle,
    db: Arc<Mutex<Connection>>,
    _registry: Arc<ProcessRegistry>,
    project_id: String,
) -> Result<(), String> {
    let (working_dir, preset_id) = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let wd: String = conn
            .query_row(
                "SELECT working_dir FROM projects WHERE id = ?1",
                params![&project_id],
                |row| row.get(0),
            )
            .unwrap_or_default();
        let pid = get_project_preset_id(&conn, &project_id);
        (wd, pid)
    };

    if preset_id.is_none() {
        return Ok(());
    }

    info!(
        "run_context_distillation: starting for project {}",
        project_id
    );

    // Collect all discussion messages
    let discussion_text = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT sender_name, content, message_type FROM messages \
                 WHERE project_id = ?1 AND message_type IN ('user', 'response', 'synthesis') \
                 ORDER BY created_at ASC LIMIT 200",
            )
            .map_err(|e| e.to_string())?;
        let rows: Vec<(String, String, String)> = stmt
            .query_map(params![&project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        rows.iter()
            .map(|(name, content, mtype)| {
                let tag = match mtype.as_str() {
                    "synthesis" => "综合结论",
                    "user" => "用户",
                    _ => name.as_str(),
                };
                format!("【{}】\n{}\n", tag, content)
            })
            .collect::<String>()
    };

    if discussion_text.is_empty() {
        return Ok(());
    }

    // Collect role types of all members
    let role_types: Vec<String> = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT COALESCE(a.role_type, 'teammate') FROM agents a \
                 INNER JOIN project_agents pa ON a.id = pa.agent_id \
                 WHERE pa.project_id = ?1",
            )
            .map_err(|e| e.to_string())?;
        stmt.query_map(params![&project_id], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect()
    };

    let role_list = role_types
        .iter()
        .map(|r| format!("- {}", r))
        .collect::<Vec<_>>()
        .join("\n");

    let distill_prompt = format!(
        "你是一个信息提取专家。请基于以下多角色讨论记录，为每个角色提取「讨论记忆」。\n\n\
            要求：\n\
            1. 只提取讨论中**明确出现**的信息，不推断\n\
            2. 每个角色的记忆应该是对该角色后续分析**有价值**的信息\n\
            3. 包括：已确认的共识、与该角色相关的关键发现、待深入的开放问题、其他角色对该角色的挑战或补充\n\
            4. 对 devils_advocate（魔鬼代言人）特殊处理：只提取「尚未被充分质疑的假设」，不提取共识结论\n\
            5. 每个角色的记忆控制在 300 字以内\n\n\
            角色列表：\n{}\n\n\
            讨论记录：\n{}\n\n\
            请严格按以下格式输出（每个角色一个 section，用 === 分隔）：\n\n\
            ===ROLE:role_type===\n记忆内容\n===END===\n\n\
            例如：\n===ROLE:product_planner===\n1. MVP 功能集已确定为...\n===END===",
        role_list, discussion_text
    );

    let distill_system = "你是评审讨论记忆提取器。只输出结构化的角色记忆，不输出其他内容。";

    let claude_path = crate::commands::teammate::find_claude_bin(&app)
        .map_err(|e| format!("find_claude_bin for distillation: {}", e))?;

    let mut args = vec![
        "-p".to_string(),
        distill_prompt,
        "--system-prompt".to_string(),
        distill_system.to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--dangerously-skip-permissions".to_string(),
        "--model".to_string(),
        "sonnet".to_string(),
    ];

    let mut cmd = crate::commands::teammate::create_command_with_env(&claude_path);
    cmd.args(&args)
        .current_dir(&working_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn distillation: {}", e))?;
    let stdout = child.stdout.take().ok_or("No stdout for distillation")?;
    let stderr = child.stderr.take();

    // Drain stderr in a separate task to avoid pipe deadlock
    if let Some(stderr) = stderr {
        tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut r = BufReader::new(stderr);
            let mut l = r.lines();
            while let Ok(Some(_)) = l.next_line().await {}
        });
    }

    let pid_str = project_id.clone();
    let wd = working_dir.clone();

    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        let mut full_output = String::new();

        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() {
                continue;
            }
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) {
                let msg_type = json.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if msg_type == "result" {
                    if let Some(text) = json.get("result").and_then(|v| v.as_str()) {
                        full_output = text.to_string();
                    }
                } else if msg_type == "assistant" {
                    if let Some(content) = json
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|c| c.as_array())
                    {
                        let mut parts = Vec::new();
                        for item in content {
                            if item.get("type").and_then(|v| v.as_str()) == Some("text") {
                                if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                                    if !text.is_empty() {
                                        parts.push(text.to_string());
                                    }
                                }
                            }
                        }
                        if !parts.is_empty() {
                            full_output = parts.join("\n");
                        }
                    }
                }
            } else {
                if full_output.is_empty() {
                    full_output = line;
                } else {
                    full_output.push('\n');
                    full_output.push_str(&line);
                }
            }
        }

        let _ = child.wait().await;

        if full_output.is_empty() {
            log::warn!("run_context_distillation: no output from distillation process");
            return;
        }

        info!(
            "run_context_distillation: parsing output ({} chars)",
            full_output.len()
        );

        // Parse ===ROLE:xxx=== ... ===END=== sections
        let re = regex::Regex::new(r"===ROLE:(\w+)===\s*([\s\S]*?)===END===").unwrap();
        for cap in re.captures_iter(&full_output) {
            let role = &cap[1];
            let memory = cap[2].trim();
            if !memory.is_empty() {
                if let Err(e) = write_agent_memory(&wd, &pid_str, role, memory) {
                    log::warn!("run_context_distillation: write {} failed: {}", role, e);
                } else {
                    info!(
                        "run_context_distillation: wrote memory for role={} ({} chars)",
                        role,
                        memory.len()
                    );
                }
            }
        }

        info!(
            "run_context_distillation: completed for project {}",
            pid_str
        );
    });

    Ok(())
}

// ── Resume impl MessageMiddleware ──

impl MessageMiddleware {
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

                    if let Some((target_agent_id, _)) =
                        self.find_agent_by_name(project_id, &agent_name)?
                    {
                        let project_path = self.get_project_path(project_id)?;

                        if let Some(target_run_id) = self
                            .registry
                            .find_teammate_run_id(&project_path, &target_agent_id)
                        {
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
                                .map_err(|e| {
                                    format!("project_agent_id not found for @{}: {}", agent_name, e)
                                })?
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
                                    if let Err(e) = self
                                        .registry
                                        .send_to_process_async(&session_id, &json_message)
                                        .await
                                    {
                                        log::warn!(
                                            "Auto-started @{} but failed to send message: {}",
                                            agent_name,
                                            e
                                        );
                                    }
                                }
                                Err(e) => {
                                    log::warn!("Failed to auto-start agent @{}: {}", agent_name, e);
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
            registry
                .send_to_process_async(&run_id, &json_message)
                .await?;
            Ok(())
        }
        MessageTarget::ProjectAgentId(pa_id) => {
            info!("Forwarding message to project_agent_id: {}", pa_id);
            registry
                .send_to_process_async(&pa_id, &json_message)
                .await?;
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

    #[test]
    fn test_workspace_has_executable_plan_root_plan_md() {
        let tmp = std::env::temp_dir().join(format!(
            "vibe-plan-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("PLAN.md"), "# p").unwrap();
        assert!(workspace_has_executable_plan(tmp.to_str().unwrap()));
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn test_workspace_has_executable_plan_phases_plan() {
        let tmp = std::env::temp_dir().join(format!(
            "vibe-plan-test2-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        let phase = tmp.join(".planning").join("phases").join("01-phase");
        std::fs::create_dir_all(&phase).unwrap();
        std::fs::write(phase.join("auth-PLAN.md"), "# p").unwrap();
        assert!(workspace_has_executable_plan(tmp.to_str().unwrap()));
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn test_workspace_has_executable_plan_negative() {
        let tmp = std::env::temp_dir().join(format!(
            "vibe-plan-test3-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        assert!(!workspace_has_executable_plan(tmp.to_str().unwrap()));
        std::fs::remove_dir_all(&tmp).ok();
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
        conn.execute(
            "INSERT INTO projects (id, name, working_dir) VALUES ('proj-1', 'P', '/tmp')",
            [],
        )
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
        assert!(
            mw.find_active_task_for_test("task:pa-1:task-1", "testing")
                .is_none()
        );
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
    fn test_parse_username_target_with_hyphen() {
        let content = "@mac-dev Please help me";
        let result = MessageMiddleware::parse_message_target(content);
        assert!(result.is_some());

        let (target, message) = result.unwrap();
        match target {
            MessageTarget::AgentName(name) => {
                assert_eq!(name, "mac-dev");
                assert_eq!(message, "@mac-dev Please help me");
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

    #[test]
    fn test_extract_create_agent_directives_multiple() {
        let content = "\
[CREATE_AGENT:type=frontend,name=mac-dev]
[CREATE_AGENT:type=backend]
[CREATE_AGENT:type=qa,name=qa_bot]";

        let directives = MessageMiddleware::extract_create_agent_directives(content);

        assert_eq!(directives.len(), 3);
        assert_eq!(directives[0].role_type, "frontend");
        assert_eq!(directives[0].name.as_deref(), Some("mac-dev"));
        assert_eq!(directives[1].role_type, "backend");
        assert_eq!(directives[1].name, None);
        assert_eq!(directives[2].role_type, "qa");
        assert_eq!(directives[2].name.as_deref(), Some("qa_bot"));
    }

    #[test]
    fn test_extract_planned_teammate_directives_from_json_code_block() {
        let content = r##"下面是规划结果：
```json
{
  "kind": "plan-dev-team",
  "project": "CRT",
  "roles": ["desktop", "qa"],
  "teammates": [
    {
      "role_type": "desktop",
      "name": "Ivy",
      "nickname": "艾薇",
      "gender": "女",
      "role_name": "Desktop Developer",
      "model": "opus",
      "color": "#123456",
      "tools": ["Read", "Glob", "WebFetch"],
      "settings": {"max_turns": 8, "background": true, "memory": "project"},
      "hooks": {"pre_tool_use":[{"matcher":"Write","hooks":[{"type":"command","command":"echo pre"}]}]},
      "enable_file_read": true,
      "enable_file_write": false,
      "enable_network": true,
      "prompt": "你负责 macOS 原生窗口与系统集成。"
    },
    {
      "role_type": "qa",
      "role_name": "QA Engineer",
      "prompt": "你负责桌面端回归与发布前验收。"
    }
  ]
}
```"##;

        let directives = MessageMiddleware::extract_planned_teammate_directives(content);

        assert_eq!(directives.len(), 2);
        assert_eq!(directives[0].role_type, "desktop");
        assert_eq!(directives[0].name.as_deref(), Some("Ivy"));
        assert_eq!(directives[0].nickname.as_deref(), Some("艾薇"));
        assert_eq!(directives[0].gender.as_deref(), Some("女"));
        assert_eq!(directives[0].role_name.as_deref(), Some("Desktop Developer"));
        assert_eq!(directives[0].model.as_deref(), Some("opus"));
        assert_eq!(directives[0].color.as_deref(), Some("#123456"));
        let tools: Vec<String> = serde_json::from_str(
            directives[0]
                .tools_json
                .as_deref()
                .expect("tools_json should be present"),
        )
        .expect("tools_json should be valid");
        assert_eq!(tools, vec!["Read", "Glob", "WebFetch"]);
        let settings: serde_json::Value = serde_json::from_str(
            directives[0]
                .settings_json
                .as_deref()
                .expect("settings_json should be present"),
        )
        .expect("settings_json should be valid");
        assert_eq!(settings["max_turns"].as_u64(), Some(8));
        assert_eq!(settings["background"].as_bool(), Some(true));
        assert_eq!(settings["memory"].as_str(), Some("project"));
        let hooks: serde_json::Value = serde_json::from_str(
            directives[0]
                .hooks_json
                .as_deref()
                .expect("hooks_json should be present"),
        )
        .expect("hooks_json should be valid");
        assert_eq!(
            hooks["pre_tool_use"][0]["matcher"].as_str(),
            Some("Write")
        );
        assert_eq!(
            hooks["pre_tool_use"][0]["hooks"][0]["command"].as_str(),
            Some("echo pre")
        );
        assert_eq!(directives[0].enable_file_read, Some(true));
        assert_eq!(directives[0].enable_file_write, Some(false));
        assert_eq!(directives[0].enable_network, Some(true));
        assert_eq!(
            directives[0].prompt.as_deref(),
            Some("你负责 macOS 原生窗口与系统集成。")
        );
        assert_eq!(directives[1].role_type, "qa");
        assert_eq!(directives[1].role_name.as_deref(), Some("QA Engineer"));
    }

    #[test]
    fn test_extract_planned_teammate_directives_requires_teammates_array() {
        let content = r#"```json
{"kind":"plan-dev-team","project":"x","roles":["frontend","backend"]}
```"#;

        let directives = MessageMiddleware::extract_planned_teammate_directives(content);
        assert!(directives.is_empty());
    }

    #[test]
    fn test_is_success_result_output_matches_user_visible_final_result() {
        let output = r#"{"type":"result","subtype":"success","result":"需要你选择技术方案"}"#;
        assert!(is_success_result_output(output));
    }

    #[test]
    fn test_is_success_result_output_ignores_non_success_results() {
        let output = r#"{"type":"result","subtype":"error","result":"oops"}"#;
        assert!(!is_success_result_output(output));
    }

    #[test]
    fn test_parse_agent_output_treats_non_visible_system_messages_as_init() {
        let mw = MessageMiddleware::new(
            Arc::new(Mutex::new(Connection::open_in_memory().expect("in-memory db"))),
            Arc::new(ProcessRegistry::new()),
        );
        let output =
            r#"{"type":"system","subtype":"hook_started","hook_name":"SessionStart:startup"}"#;

        let (message_type, content) = mw.parse_agent_output(output).expect("parse output");

        assert!(matches!(message_type, MessageType::Init));
        assert_eq!(content, output);
    }

    #[test]
    fn test_derive_storage_message_id_distinguishes_assistant_blocks_with_same_payload_id() {
        let text_output = r#"{"type":"assistant","message":{"id":"msg-1","content":[{"type":"text","text":"hello"}]}}"#;
        let tool_output = r#"{"type":"assistant","message":{"id":"msg-1","content":[{"type":"tool_use","id":"tool-1","name":"AskUserQuestion","input":{"questions":[]}}]}}"#;

        let text_id = derive_storage_message_id(text_output).expect("text storage id");
        let tool_id = derive_storage_message_id(tool_output).expect("tool storage id");

        assert_ne!(text_id, tool_id);
        assert!(text_id.starts_with("msg-1:"));
        assert!(tool_id.starts_with("msg-1:"));
    }

    #[test]
    fn test_derive_storage_message_id_is_stable_for_same_output() {
        let output = r#"{"type":"assistant","message":{"id":"msg-2","content":[{"type":"text","text":"hello"}]}}"#;

        let first = derive_storage_message_id(output).expect("first id");
        let second = derive_storage_message_id(output).expect("second id");

        assert_eq!(first, second);
    }

    #[test]
    fn test_extract_ask_user_tool_use_ids_from_assistant_output() {
        let output = r#"{"type":"assistant","message":{"id":"msg-3","content":[{"type":"tool_use","id":"tool-9","name":"AskUserQuestion","input":{"questions":[]}}]}}"#;
        assert_eq!(extract_ask_user_tool_use_ids(output), vec!["tool-9".to_string()]);
    }

    #[test]
    fn test_extract_error_tool_result_id_from_user_output() {
        let output = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tool-9","content":"Answer questions?","is_error":true}]}}"#;
        assert_eq!(
            extract_error_tool_result_tool_use_id(output),
            Some("tool-9".to_string())
        );
    }

    #[test]
    fn test_should_suppress_output_while_waiting_for_ask_user() {
        let assistant = r#"{"type":"assistant","message":{"id":"msg-4","content":[{"type":"text","text":"fallback"}]}}"#;
        let result = r#"{"type":"result","subtype":"success","result":"fallback"}"#;
        let system = r#"{"type":"system","subtype":"task_progress","description":"working"}"#;

        assert!(should_suppress_output_while_waiting_for_ask_user(assistant));
        assert!(should_suppress_output_while_waiting_for_ask_user(result));
        assert!(!should_suppress_output_while_waiting_for_ask_user(system));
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
        assert!(
            json.unwrap()["notes"]
                .as_str()
                .unwrap()
                .contains("密码校验")
        );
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
