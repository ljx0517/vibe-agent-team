use anyhow::Result;
use chrono;
use dirs;
use log::{debug, error, info, warn};
use reqwest;
use rusqlite::{Connection, Result as SqliteResult, params};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Command as StdCommand;
use std::process::Stdio;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

// Sidecar support removed; using system binary execution only
use tokio::io::{AsyncBufReadExt, BufReader as TokioBufReader};
use tokio::process::Command;

/// Finds the full path to the claude binary
/// This is necessary because macOS apps have a limited PATH environment
fn find_claude_binary(app_handle: &AppHandle) -> Result<String, String> {
    crate::claude_binary::find_claude_binary(app_handle)
}

/// Represents a CC Agent stored in the database
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Agent {
    pub id: Option<String>,
    pub name: String,
    pub icon: String,
    pub color: Option<String>,
    pub nickname: Option<String>,
    pub gender: Option<String>,
    pub agent_type: String,
    pub system_prompt: String,
    pub default_task: Option<String>,
    pub model: String,
    pub tools: Option<String>, // JSON array of tools
    pub enable_file_read: bool,
    pub enable_file_write: bool,
    pub enable_network: bool,
    pub hooks: Option<String>,     // JSON string of hooks configuration
    pub settings: Option<String>,  // JSON string of agent settings
    pub role_type: Option<String>, // "teamlead" or "teammate"
    pub created_at: String,
    pub updated_at: String,
    /// project_agents.id — agent 在某个项目中的席位 ID，仅 list_project_agents 返回时携带
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_agent_id: Option<String>,
    /// 该成员在此项目中使用的 Git 仓库地址（仅 list_project_agents 返回时携带）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_repo: Option<String>,
    /// 该成员在此项目中使用的 Git 分支（仅 list_project_agents 返回时携带）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    /// 该成员专属工作目录（配置了 git_repo 时自动 clone 到此路径，格式 branch@agent_name）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
}

/// Represents an agent execution run
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentRun {
    pub id: Option<String>,
    pub agent_id: String,
    pub agent_name: String,
    pub agent_icon: String,
    pub task: String,
    pub model: String,
    pub project_path: String,
    pub session_id: String, // UUID session ID from Claude Code
    pub status: String,     // 'pending', 'running', 'completed', 'failed', 'cancelled'
    pub pid: Option<u32>,
    pub process_started_at: Option<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
}

/// Represents runtime metrics calculated from JSONL
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentRunMetrics {
    pub duration_ms: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub message_count: Option<i64>,
}

/// Combined agent run with real-time metrics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AgentRunWithMetrics {
    #[serde(flatten)]
    pub run: AgentRun,
    pub metrics: Option<AgentRunMetrics>,
    pub output: Option<String>, // Real-time JSONL content
}

/// Agent export format
#[derive(Debug, Serialize, Deserialize)]
pub struct AgentExport {
    pub version: u32,
    pub exported_at: String,
    pub agent: AgentData,
}

/// Agent data within export
#[derive(Debug, Serialize, Deserialize)]
pub struct AgentData {
    pub name: String,
    pub icon: String,
    pub system_prompt: String,
    pub default_task: Option<String>,
    pub model: String,
    pub hooks: Option<String>,
}

/// Database connection state (Arc for sharing across async tasks)
pub struct AgentDb(pub std::sync::Arc<std::sync::Mutex<Connection>>);

/// Real-time JSONL reading and processing functions
impl AgentRunMetrics {
    /// Calculate metrics from JSONL content
    pub fn from_jsonl(jsonl_content: &str) -> Self {
        let mut total_tokens = 0i64;
        let mut cost_usd = 0.0f64;
        let mut message_count = 0i64;
        let mut start_time: Option<chrono::DateTime<chrono::Utc>> = None;
        let mut end_time: Option<chrono::DateTime<chrono::Utc>> = None;

        for line in jsonl_content.lines() {
            if let Ok(json) = serde_json::from_str::<JsonValue>(line) {
                message_count += 1;

                // Track timestamps
                if let Some(timestamp_str) = json.get("timestamp").and_then(|t| t.as_str()) {
                    if let Ok(timestamp) = chrono::DateTime::parse_from_rfc3339(timestamp_str) {
                        let utc_time = timestamp.with_timezone(&chrono::Utc);
                        if start_time.is_none() || utc_time < start_time.unwrap() {
                            start_time = Some(utc_time);
                        }
                        if end_time.is_none() || utc_time > end_time.unwrap() {
                            end_time = Some(utc_time);
                        }
                    }
                }

                // Extract token usage - check both top-level and nested message.usage
                let usage = json
                    .get("usage")
                    .or_else(|| json.get("message").and_then(|m| m.get("usage")));

                if let Some(usage) = usage {
                    if let Some(input_tokens) = usage.get("input_tokens").and_then(|t| t.as_i64()) {
                        total_tokens += input_tokens;
                    }
                    if let Some(output_tokens) = usage.get("output_tokens").and_then(|t| t.as_i64())
                    {
                        total_tokens += output_tokens;
                    }
                }

                // Extract cost information
                if let Some(cost) = json.get("cost").and_then(|c| c.as_f64()) {
                    cost_usd += cost;
                }
            }
        }

        let duration_ms = match (start_time, end_time) {
            (Some(start), Some(end)) => Some((end - start).num_milliseconds()),
            _ => None,
        };

        Self {
            duration_ms,
            total_tokens: if total_tokens > 0 {
                Some(total_tokens)
            } else {
                None
            },
            cost_usd: if cost_usd > 0.0 { Some(cost_usd) } else { None },
            message_count: if message_count > 0 {
                Some(message_count)
            } else {
                None
            },
        }
    }
}

/// Read JSONL content from a session file
pub async fn read_session_jsonl(session_id: &str, project_path: &str) -> Result<String, String> {
    let claude_dir = dirs::home_dir()
        .ok_or("Failed to get home directory")?
        .join(".claude")
        .join("projects");

    // Encode project path to match Claude Code's directory naming
    let encoded_project = project_path.replace('/', "-");
    let project_dir = claude_dir.join(&encoded_project);
    let session_file = project_dir.join(format!("{}.jsonl", session_id));

    if !session_file.exists() {
        return Err(format!(
            "Session file not found: {}",
            session_file.display()
        ));
    }

    match tokio::fs::read_to_string(&session_file).await {
        Ok(content) => Ok(content),
        Err(e) => Err(format!("Failed to read session file: {}", e)),
    }
}

/// Get agent run with real-time metrics
pub async fn get_agent_run_with_metrics(run: AgentRun) -> AgentRunWithMetrics {
    match read_session_jsonl(&run.session_id, &run.project_path).await {
        Ok(jsonl_content) => {
            let metrics = AgentRunMetrics::from_jsonl(&jsonl_content);
            AgentRunWithMetrics {
                run,
                metrics: Some(metrics),
                output: Some(jsonl_content),
            }
        }
        Err(e) => {
            log::warn!("Failed to read JSONL for session {}: {}", run.session_id, e);
            AgentRunWithMetrics {
                run,
                metrics: None,
                output: None,
            }
        }
    }
}

/// 判断当前是否为测试环境（通过环境变量，便于真实调用 LLM 的测试使用独立测试 DB）
fn is_test_run() -> bool {
    std::env::var("VIBE_AGENT_TEAM_TEST").is_ok()
        || std::env::var("VIBE_AGENT_TEAM_TEST_DB").is_ok()
}

/// 返回当前应使用的数据库文件路径。测试模式下使用独立测试 DB，不触碰正式数据。
pub fn get_database_path(app: &AppHandle) -> std::path::PathBuf {
    if let Ok(p) = std::env::var("VIBE_AGENT_TEAM_TEST_DB") {
        return std::path::PathBuf::from(p);
    }
    if std::env::var("VIBE_AGENT_TEAM_TEST").is_ok() {
        return std::env::temp_dir().join("vibe_agent_team_test.db");
    }
    let app_dir = app
        .path()
        .app_data_dir()
        .expect("Failed to get app data dir");
    app_dir.join("VibeAgentTeam.db")
}

/// Initialize the agents database
pub fn init_database(app: &AppHandle) -> SqliteResult<Connection> {
    let db_path = get_database_path(app);
    if !is_test_run() {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).expect("Failed to create app data dir");
        }
    }
    init_database_with_path(&db_path)
}

/// Initialize the agents database with a given path
pub fn init_database_with_path(db_path: &std::path::Path) -> SqliteResult<Connection> {
    let conn = Connection::open(db_path)?;

    // Create agents table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS agents (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            icon TEXT NOT NULL,
            color TEXT,
            nickname TEXT,
            gender TEXT,
            agent_type TEXT NOT NULL DEFAULT 'general-purpose',
            system_prompt TEXT NOT NULL,
            default_task TEXT,
            model TEXT NOT NULL DEFAULT 'sonnet',
            tools TEXT,
            enable_file_read BOOLEAN NOT NULL DEFAULT 1,
            enable_file_write BOOLEAN NOT NULL DEFAULT 1,
            enable_network BOOLEAN NOT NULL DEFAULT 0,
            hooks TEXT,
            settings TEXT,
            role_type TEXT DEFAULT 'teammate',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create agent_runs table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS agent_runs (
            id TEXT PRIMARY KEY,
            agent_id TEXT NOT NULL,
            agent_name TEXT NOT NULL,
            agent_icon TEXT NOT NULL,
            task TEXT NOT NULL,
            model TEXT NOT NULL,
            project_path TEXT NOT NULL,
            session_id TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            pid INTEGER,
            process_started_at TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            completed_at TEXT,
            FOREIGN KEY (agent_id) REFERENCES agents(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Drop old columns that are no longer needed (data is now read from JSONL files)
    // Note: SQLite doesn't support DROP COLUMN, so we'll ignore errors for existing columns
    let _ = conn.execute(
        "UPDATE agent_runs SET session_id = '' WHERE session_id IS NULL",
        [],
    );
    let _ = conn.execute("UPDATE agent_runs SET status = 'completed' WHERE status IS NULL AND completed_at IS NOT NULL", []);
    let _ = conn.execute("UPDATE agent_runs SET status = 'failed' WHERE status IS NULL AND completed_at IS NOT NULL AND session_id = ''", []);
    let _ = conn.execute(
        "UPDATE agent_runs SET status = 'pending' WHERE status IS NULL",
        [],
    );

    // Create trigger to update the updated_at timestamp
    conn.execute(
        "CREATE TRIGGER IF NOT EXISTS update_agent_timestamp 
         AFTER UPDATE ON agents 
         FOR EACH ROW
         BEGIN
             UPDATE agents SET updated_at = CURRENT_TIMESTAMP WHERE id = NEW.id;
         END",
        [],
    )?;

    // Create settings table for app-wide settings
    conn.execute(
        "CREATE TABLE IF NOT EXISTS app_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create trigger to update the updated_at timestamp
    conn.execute(
        "CREATE TRIGGER IF NOT EXISTS update_app_settings_timestamp
         AFTER UPDATE ON app_settings
         FOR EACH ROW
         BEGIN
             UPDATE app_settings SET updated_at = CURRENT_TIMESTAMP WHERE key = NEW.key;
         END",
        [],
    )?;

    // Create workspaces table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS workspaces (
            id TEXT PRIMARY KEY,
            task_id TEXT,
            path TEXT,
            branch TEXT NOT NULL DEFAULT 'main',
            agent_working_dir TEXT,
            setup_completed_at TEXT,
            archived BOOLEAN NOT NULL DEFAULT 0,
            pinned BOOLEAN NOT NULL DEFAULT 0,
            name TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create projects table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS projects (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            project_code TEXT,
            description TEXT,
            working_dir TEXT,
            prompt TEXT,
            initializing INTEGER NOT NULL DEFAULT 1,
            remote_project_id TEXT,
            gsdt_enabled INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create repos table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS repos (
            id TEXT PRIMARY KEY,
            path TEXT NOT NULL,
            name TEXT NOT NULL,
            display_name TEXT,
            setup_script TEXT,
            cleanup_script TEXT,
            archive_script TEXT,
            copy_files TEXT,
            parallel_setup_script BOOLEAN NOT NULL DEFAULT 0,
            dev_server_script TEXT,
            default_target_branch TEXT,
            default_working_dir TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;

    // Create agent_repos table (workspace-repo relationship)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS agent_repos (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            repo_id TEXT NOT NULL,
            target_branch TEXT NOT NULL DEFAULT 'main',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE,
            FOREIGN KEY (repo_id) REFERENCES repos(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Create project_agents table (project-agent relationship)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS project_agents (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            target_branch TEXT NOT NULL DEFAULT 'main',
            project_prompt TEXT,
            session_id TEXT,
            git_repo TEXT,
            git_branch TEXT,
            work_dir TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE,
            FOREIGN KEY (agent_id) REFERENCES agents(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Migration: add git_repo, git_branch, work_dir to project_agents if missing (existing DBs)
    let _ = conn.execute("ALTER TABLE project_agents ADD COLUMN git_repo TEXT", []);
    let _ = conn.execute("ALTER TABLE project_agents ADD COLUMN git_branch TEXT", []);
    let _ = conn.execute("ALTER TABLE project_agents ADD COLUMN work_dir TEXT", []);
    // Drop legacy BMAD column if present (SQLite 3.35+)
    let _ = conn.execute("ALTER TABLE projects DROP COLUMN bmad_enabled", []);
    // Legacy `gsd_enabled` → `gsdt_enabled` (ignore error if already migrated or only `gsdt_enabled` exists)
    let _ = conn.execute(
        "ALTER TABLE projects RENAME COLUMN gsd_enabled TO gsdt_enabled",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE projects ADD COLUMN gsdt_enabled INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute("ALTER TABLE projects ADD COLUMN preset_id TEXT", []);
    let _ = conn.execute("ALTER TABLE projects ADD COLUMN init_error TEXT", []);

    // Create messages table
    conn.execute(
        "CREATE TABLE IF NOT EXISTS messages (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            sender_id TEXT NOT NULL,
            sender_name TEXT NOT NULL,
            target_id TEXT NOT NULL,
            target_name TEXT,
            content TEXT NOT NULL,
            json_content TEXT,
            message_type TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    conn.execute(
        "CREATE TABLE IF NOT EXISTS answered_tool_uses (
            project_id TEXT NOT NULL,
            session_id TEXT NOT NULL,
            tool_use_id TEXT NOT NULL,
            result_content TEXT NOT NULL,
            is_error INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            PRIMARY KEY (project_id, session_id, tool_use_id),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Create tasks table (kanban board)
    // status: draft | open | in_progress | completed | interrupted
    conn.execute(
        "CREATE TABLE IF NOT EXISTS tasks (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT,
            status TEXT NOT NULL DEFAULT 'draft',
            task_type TEXT NOT NULL DEFAULT 'task',
            role_type TEXT,
            assignee_agent_id TEXT,
            assignee_project_agent_id TEXT,
            assignee_agent_name TEXT,
            assignee_agent_icon TEXT,
            session_id TEXT,
            last_checkpoint_id TEXT,
            parent_task_id TEXT,
            source_message_id TEXT,
            crash_count INTEGER NOT NULL DEFAULT 0,
            qa_crash_count INTEGER NOT NULL DEFAULT 0,
            qa_fail_count INTEGER NOT NULL DEFAULT 0,
            qa_notes TEXT,
            touches_files TEXT,
            assigned_at TEXT,
            started_execution_at TEXT,
            completed_at TEXT,
            wave INTEGER,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Migration: add touches_files column if it doesn't exist
    let _ = conn.execute("ALTER TABLE tasks ADD COLUMN touches_files TEXT", []);

    // Migration: add wave column if it doesn't exist
    let _ = conn.execute("ALTER TABLE tasks ADD COLUMN wave INTEGER", []);

    conn.execute(
        "CREATE TRIGGER IF NOT EXISTS update_task_timestamp
         AFTER UPDATE ON tasks
         FOR EACH ROW
         BEGIN
             UPDATE tasks SET updated_at = CURRENT_TIMESTAMP WHERE id = NEW.id;
         END",
        [],
    )?;

    // GSD plan assignments: minimal runtime state when using GSD files as task source
    conn.execute(
        "CREATE TABLE IF NOT EXISTS gsd_assignments (
            project_id TEXT NOT NULL,
            plan_id TEXT NOT NULL,
            phase_dir TEXT NOT NULL,
            wave INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'open',
            assignee_project_agent_id TEXT,
            assignee_agent_id TEXT,
            assignee_agent_name TEXT,
            assignee_agent_icon TEXT,
            session_id TEXT,
            touches_files TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            PRIMARY KEY (project_id, plan_id),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;
    let _ = conn.execute(
        "ALTER TABLE gsd_assignments ADD COLUMN touches_files TEXT",
        [],
    );

    // Requirement states: tracks requirement gathering workflow
    // States: init -> collecting -> reviewing -> finalized
    conn.execute(
        "CREATE TABLE IF NOT EXISTS requirement_states (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            state TEXT NOT NULL DEFAULT 'init',
            requirements_doc_path TEXT,
            gsd_triggered INTEGER DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Requirement reviews: stores review comments from each role
    conn.execute(
        "CREATE TABLE IF NOT EXISTS requirement_reviews (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            round INTEGER NOT NULL DEFAULT 1,
            agent_role TEXT NOT NULL,
            content TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // GSD evaluations: tracks GSD option evaluation workflow
    // Status: pending -> evaluating -> completed
    conn.execute(
        "CREATE TABLE IF NOT EXISTS gsd_evaluations (
            id TEXT PRIMARY KEY,
            project_id TEXT NOT NULL,
            phase_number TEXT,
            gsd_options TEXT NOT NULL,
            evaluation_round INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'pending',
            decision TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // GSD evaluation reviews: stores evaluation comments from each role
    // review_type: 'discussion' (discuss-phase team input) or 'evaluation' (plan-phase option evaluation)
    conn.execute(
        "CREATE TABLE IF NOT EXISTS gsd_evaluation_reviews (
            id TEXT PRIMARY KEY,
            evaluation_id TEXT NOT NULL,
            agent_role TEXT NOT NULL,
            review_type TEXT NOT NULL DEFAULT 'discussion',
            option_index INTEGER NOT NULL,
            option_title TEXT,
            pros TEXT,
            cons TEXT,
            recommendation INTEGER,
            feasibility TEXT,
            risks TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (evaluation_id) REFERENCES gsd_evaluations(id) ON DELETE CASCADE
        )",
        [],
    )?;

    // Add review_type column if not exists (for existing databases)
    let _ = conn.execute(
        "ALTER TABLE gsd_evaluation_reviews ADD COLUMN review_type TEXT NOT NULL DEFAULT 'discussion'",
        [],
    );

    // LLM provider presets (Anthropic-compatible env), config stored as JSON
    conn.execute(
        "CREATE TABLE IF NOT EXISTS providers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            config_json TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;
    conn.execute(
        "CREATE TRIGGER IF NOT EXISTS update_providers_timestamp
         AFTER UPDATE ON providers
         FOR EACH ROW
         BEGIN
             UPDATE providers SET updated_at = CURRENT_TIMESTAMP WHERE id = NEW.id;
         END",
        [],
    )?;

    if let Err(e) = crate::commands::providers::sync_dev_providers_from_file(&conn) {
        log::warn!("sync_dev_providers_from_file: {}", e);
    }

    Ok(conn)
}

/// List all agents
#[tauri::command]
pub async fn list_agents(db: State<'_, AgentDb>) -> Result<Vec<Agent>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare("SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;

    let agents = stmt
        .query_map([], |row| {
            Ok(Agent {
                id: Some(row.get(0)?),
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                nickname: row.get(4)?,
                gender: row.get(5)?,
                agent_type: row
                    .get::<_, String>(6)
                    .unwrap_or_else(|_| "general-purpose".to_string()),
                system_prompt: row.get(7)?,
                default_task: row.get(8)?,
                model: row
                    .get::<_, String>(9)
                    .unwrap_or_else(|_| "sonnet".to_string()),
                tools: row.get(10)?,
                enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                enable_network: row.get::<_, bool>(13).unwrap_or(false),
                hooks: row.get(14)?,
                settings: row.get(15)?,
                role_type: row.get(16).ok(),
                created_at: row.get(17)?,
                updated_at: row.get(18)?,
                project_agent_id: None,
                git_repo: None,
                git_branch: None,
                work_dir: None,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(agents)
}

/// Create a new agent
/// List teamlead agents (role_type = 'teamlead')
#[tauri::command]
pub async fn list_teamleads(db: State<'_, AgentDb>) -> Result<Vec<Agent>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE role_type = 'teamlead' ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;

    let agents = stmt
        .query_map([], |row| {
            Ok(Agent {
                id: Some(row.get(0)?),
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                nickname: row.get(4)?,
                gender: row.get(5)?,
                agent_type: row
                    .get::<_, String>(6)
                    .unwrap_or_else(|_| "general-purpose".to_string()),
                system_prompt: row.get(7)?,
                default_task: row.get(8)?,
                model: row
                    .get::<_, String>(9)
                    .unwrap_or_else(|_| "sonnet".to_string()),
                tools: row.get(10)?,
                enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                enable_network: row.get::<_, bool>(13).unwrap_or(false),
                hooks: row.get(14)?,
                settings: row.get(15)?,
                role_type: row.get(16).ok(),
                created_at: row.get(17)?,
                updated_at: row.get(18)?,
                project_agent_id: None,
                git_repo: None,
                git_branch: None,
                work_dir: None,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(agents)
}

/// List PM agents (role_type = 'pm')
#[tauri::command]
pub async fn list_pms(db: State<'_, AgentDb>) -> Result<Vec<Agent>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE role_type = 'pm' ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;

    let agents = stmt
        .query_map([], |row| {
            Ok(Agent {
                id: Some(row.get(0)?),
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                nickname: row.get(4)?,
                gender: row.get(5)?,
                agent_type: row
                    .get::<_, String>(6)
                    .unwrap_or_else(|_| "general-purpose".to_string()),
                system_prompt: row.get(7)?,
                default_task: row.get(8)?,
                model: row
                    .get::<_, String>(9)
                    .unwrap_or_else(|_| "sonnet".to_string()),
                tools: row.get(10)?,
                enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                enable_network: row.get::<_, bool>(13).unwrap_or(false),
                hooks: row.get(14)?,
                settings: row.get(15)?,
                role_type: row.get(16).ok(),
                created_at: row.get(17)?,
                updated_at: row.get(18)?,
                project_agent_id: None,
                git_repo: None,
                git_branch: None,
                work_dir: None,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    Ok(agents)
}

/// Check if an agent name is unique within a project.
/// Returns true if no other agent in the project has this name (or only the excluded agent does).
/// Used to enforce one name per project for @mention routing.
pub fn is_agent_name_unique_in_project(
    conn: &Connection,
    project_id: &str,
    agent_name: &str,
    exclude_agent_id: Option<&str>,
) -> Result<bool, String> {
    let count: i32 = match exclude_agent_id {
        None => conn.query_row(
            "SELECT COUNT(*) FROM project_agents pa
             INNER JOIN agents a ON pa.agent_id = a.id
             WHERE pa.project_id = ?1 AND a.name = ?2",
            params![project_id, agent_name],
            |row| row.get(0),
        ),
        Some(exclude_id) => conn.query_row(
            "SELECT COUNT(*) FROM project_agents pa
             INNER JOIN agents a ON pa.agent_id = a.id
             WHERE pa.project_id = ?1 AND a.name = ?2 AND a.id != ?3",
            params![project_id, agent_name, exclude_id],
            |row| row.get(0),
        ),
    }
    .map_err(|e| e.to_string())?;
    Ok(count == 0)
}

/// Sanitize a string for use as a directory name (replace / and spaces, remove invalid chars).
fn sanitize_for_dir_name(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return "default".to_string();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '/' | '\\' => out.push('-'),
            ' ' | '\t' => out.push('-'),
            '@' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => out.push('_'),
            c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => out.push(c),
            _ => out.push('_'),
        }
    }
    if out.is_empty() {
        "default".to_string()
    } else {
        out
    }
}

/// Compute agent work dir name: "branch@agent_name" for unique clone path under working_dir.
pub fn compute_agent_work_dir_name(branch: &str, agent_name: &str) -> String {
    format!(
        "{}@{}",
        sanitize_for_dir_name(branch),
        sanitize_for_dir_name(agent_name)
    )
}

/// Clone a git repo (branch) into dest_path. Idempotent: if dest_path exists and has .git, skip.
fn clone_repo_for_agent(url: &str, branch: &str, dest_path: &Path) -> Result<(), String> {
    let dest_path = dest_path.to_path_buf();
    if dest_path.exists() {
        if dest_path.join(".git").exists() {
            log::info!(
                "clone_repo_for_agent: path already exists and is git repo, skipping: {:?}",
                dest_path
            );
            return Ok(());
        }
        return Err(format!(
            "目录已存在且不是 Git 仓库: {}",
            dest_path.display()
        ));
    }
    if let Some(p) = dest_path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("创建父目录失败: {}", e))?;
    }
    let url = url.to_string();
    let branch = branch.to_string();
    let output = StdCommand::new("git")
        .args([
            "clone",
            "-b",
            &branch,
            "--",
            &url,
            dest_path.to_str().unwrap_or(""),
        ])
        .output()
        .map_err(|e| format!("执行 git clone 失败: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git clone 失败: {}", stderr.trim()));
    }
    Ok(())
}

/// Get project path for a project_agent: work_dir if set, else project working_dir.
pub fn get_project_path_for_project_agent(
    conn: &Connection,
    project_id: &str,
    project_agent_id: &str,
) -> Result<String, String> {
    conn.query_row(
        "SELECT COALESCE(pa.work_dir, p.working_dir) FROM project_agents pa
         INNER JOIN projects p ON pa.project_id = p.id
         WHERE pa.project_id = ?1 AND pa.id = ?2",
        params![project_id, project_agent_id],
        |row| row.get::<_, String>(0),
    )
    .map_err(|e| format!("Project or project agent not found: {}", e))
}

/// Add an agent to a project (via project_agents table)
#[tauri::command]
pub async fn add_agent_to_project(
    db: State<'_, AgentDb>,
    project_id: String,
    agent_id: String,
    project_prompt: Option<String>,
    git_repo: Option<String>,
    git_branch: Option<String>,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Enforce unique name per project: get agent name and check no other member has it
    let agent_name: String = conn
        .query_row(
            "SELECT name FROM agents WHERE id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .map_err(|e| {
            if let rusqlite::Error::QueryReturnedNoRows = e {
                "Agent not found".to_string()
            } else {
                e.to_string()
            }
        })?;
    if !is_agent_name_unique_in_project(&conn, &project_id, &agent_name, None)? {
        return Err(format!(
            "项目内已存在名为「{}」的成员，请使用其他名字或先修改已有成员名称。",
            agent_name
        ));
    }

    let project_agent_uuid = Uuid::new_v4().to_string();
    log::info!(
        "[PIPELINE] add_agent_to_project: project={}, agent_id={}, agent_name={}, project_agent_id={}",
        project_id,
        agent_id,
        agent_name,
        project_agent_uuid
    );

    // Insert into project_agents table
    let result = conn.execute(
        "INSERT INTO project_agents (id, project_id, agent_id, project_prompt, git_repo, git_branch, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'), datetime('now'))",
        params![project_agent_uuid, project_id, agent_id, project_prompt, git_repo, git_branch],
    );
    match result {
        Ok(rows) => log::info!(
            "add_agent_to_project: inserted {} rows, id={}",
            rows,
            project_agent_uuid
        ),
        Err(e) => log::error!("add_agent_to_project: failed to insert: {}", e),
    }

    // Auto-clone when git_repo and git_branch are set
    let (git_repo, git_branch) = match (git_repo.as_deref(), git_branch.as_deref()) {
        (Some(r), Some(b)) if !r.trim().is_empty() && !b.trim().is_empty() => {
            (r.trim().to_string(), b.trim().to_string())
        }
        _ => return Ok(()),
    };
    let working_dir: String = conn
        .query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .map_err(|e| format!("项目不存在或无 working_dir: {}", e))?;
    let dir_name = compute_agent_work_dir_name(&git_branch, &agent_name);
    let agent_work_dir = Path::new(&working_dir).join(&dir_name);
    let agent_work_dir_str = agent_work_dir.to_string_lossy().to_string();

    drop(conn);

    clone_repo_for_agent(&git_repo, &git_branch, &agent_work_dir)?;

    let conn = db.0.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE project_agents SET work_dir = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![&agent_work_dir_str, &project_agent_uuid],
    )
    .map_err(|e| e.to_string())?;
    log::info!(
        "add_agent_to_project: cloned repo to work_dir={}",
        agent_work_dir_str
    );

    Ok(())
}

/// Update session_id for a project-agent relationship
#[tauri::command]
pub async fn update_project_agent_session(
    db: State<'_, AgentDb>,
    project_agent_id: String,
    session_id: String,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let result = conn.execute(
        "UPDATE project_agents SET session_id = ?1, updated_at = datetime('now') WHERE id = ?2",
        params![session_id, project_agent_id],
    );

    match result {
        Ok(rows) => {
            if rows == 0 {
                return Err(format!("Project agent not found: {}", project_agent_id));
            }
            log::info!(
                "Updated session_id for project_agent_id={}",
                project_agent_id
            );
        }
        Err(e) => {
            log::error!("Failed to update session_id: {}", e);
            return Err(e.to_string());
        }
    }

    Ok(())
}

/// Get session_id for a project-agent relationship
#[tauri::command]
pub async fn get_project_agent_session(
    db: State<'_, AgentDb>,
    project_agent_id: String,
) -> Result<Option<String>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let session_id: Option<String> = conn
        .query_row(
            "SELECT session_id FROM project_agents WHERE id = ?1",
            params![project_agent_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    Ok(session_id)
}

/// Check if an agent belongs to any project
#[tauri::command]
pub async fn is_agent_in_project(db: State<'_, AgentDb>, agent_id: String) -> Result<bool, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let count: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM project_agents WHERE agent_id = ?1",
            params![agent_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    Ok(count > 0)
}

/// List agents for a specific project (via project_agents table)
#[tauri::command]
pub async fn list_project_agents(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<Vec<Agent>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Query agents via project_agents table (the canonical way)
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name, a.icon, a.color, a.nickname, a.gender,
                    a.agent_type, a.system_prompt, a.default_task, a.model, a.tools,
                    a.enable_file_read, a.enable_file_write, a.enable_network,
                    a.hooks, a.settings, a.role_type, a.created_at, a.updated_at,
                    pa.id as project_agent_id, pa.git_repo, pa.git_branch, pa.work_dir
             FROM agents a
             INNER JOIN project_agents pa ON a.id = pa.agent_id
             WHERE pa.project_id = ?1
             ORDER BY a.created_at DESC",
        )
        .map_err(|e| e.to_string())?;

    let agents = stmt
        .query_map([&project_id], |row| {
            Ok(Agent {
                id: Some(row.get(0)?),
                name: row.get(1)?,
                icon: row.get(2)?,
                color: row.get(3)?,
                nickname: row.get(4)?,
                gender: row.get(5)?,
                agent_type: row.get(6)?,
                system_prompt: row.get(7)?,
                default_task: row.get(8)?,
                model: row.get(9)?,
                tools: row.get(10)?,
                enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                enable_network: row.get::<_, bool>(13).unwrap_or(false),
                hooks: row.get(14)?,
                settings: row.get(15)?,
                role_type: row.get(16).ok(),
                created_at: row.get(17)?,
                updated_at: row.get(18)?,
                project_agent_id: row.get(19).ok(),
                git_repo: row.get(20).ok(),
                git_branch: row.get(21).ok(),
                work_dir: row.get(22).ok(),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(agents)
}

#[tauri::command]
pub async fn create_agent(
    db: State<'_, AgentDb>,
    name: String,
    icon: String,
    color: Option<String>,
    nickname: Option<String>,
    gender: Option<String>,
    agent_type: Option<String>,
    system_prompt: String,
    default_task: Option<String>,
    model: Option<String>,
    tools: Option<String>,
    enable_file_read: Option<bool>,
    enable_file_write: Option<bool>,
    enable_network: Option<bool>,
    hooks: Option<String>,
    settings: Option<String>,
    role_type: Option<String>,
) -> Result<Agent, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let model = model.unwrap_or_else(|| "sonnet".to_string());
    let agent_type = agent_type.unwrap_or_else(|| "general-purpose".to_string());
    let enable_file_read = enable_file_read.unwrap_or(true);
    let enable_file_write = enable_file_write.unwrap_or(true);
    let enable_network = enable_network.unwrap_or(false);
    let role_type = role_type.unwrap_or_else(|| "teamlead".to_string());

    let id = Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type],
    )
    .map_err(|e| e.to_string())?;

    // Fetch the created agent
    let agent = conn
        .query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get(6)?,
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get(9)?,
                    tools: row.get(10)?,
                    enable_file_read: row.get(11)?,
                    enable_file_write: row.get(12)?,
                    enable_network: row.get(13)?,
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(agent)
}

/// Update an existing agent
#[tauri::command]
pub async fn update_agent(
    db: State<'_, AgentDb>,
    id: String,
    name: String,
    icon: String,
    system_prompt: String,
    default_task: Option<String>,
    model: Option<String>,
    enable_file_read: Option<bool>,
    enable_file_write: Option<bool>,
    enable_network: Option<bool>,
    hooks: Option<String>,
    role_type: Option<String>,
    color: Option<String>,
    nickname: Option<String>,
    gender: Option<String>,
) -> Result<Agent, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let model = model.unwrap_or_else(|| "sonnet".to_string());

    // When changing name: ensure it stays unique in every project this agent belongs to
    let project_ids: Vec<String> = conn
        .prepare("SELECT project_id FROM project_agents WHERE agent_id = ?1")
        .map_err(|e| e.to_string())?
        .query_map(params![id.clone()], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<SqliteResult<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    for project_id in &project_ids {
        if !is_agent_name_unique_in_project(&conn, project_id, &name, Some(&id))? {
            return Err(format!(
                "项目内已存在名为「{}」的成员，请使用其他名字以保证 @ 提及 唯一。",
                name
            ));
        }
    }

    // Build dynamic query based on provided parameters
    let mut query =
        "UPDATE agents SET name = ?1, icon = ?2, system_prompt = ?3, default_task = ?4, model = ?5, hooks = ?6"
            .to_string();
    let mut params_vec: Vec<Box<dyn rusqlite::ToSql>> = vec![
        Box::new(name),
        Box::new(icon),
        Box::new(system_prompt),
        Box::new(default_task),
        Box::new(model),
        Box::new(hooks),
    ];
    let mut param_count = 6;

    if let Some(efr) = enable_file_read {
        param_count += 1;
        query.push_str(&format!(", enable_file_read = ?{}", param_count));
        params_vec.push(Box::new(efr));
    }
    if let Some(efw) = enable_file_write {
        param_count += 1;
        query.push_str(&format!(", enable_file_write = ?{}", param_count));
        params_vec.push(Box::new(efw));
    }
    if let Some(en) = enable_network {
        param_count += 1;
        query.push_str(&format!(", enable_network = ?{}", param_count));
        params_vec.push(Box::new(en));
    }
    if let Some(rt) = role_type {
        param_count += 1;
        query.push_str(&format!(", role_type = ?{}", param_count));
        params_vec.push(Box::new(rt));
    }
    if let Some(c) = color {
        param_count += 1;
        query.push_str(&format!(", color = ?{}", param_count));
        params_vec.push(Box::new(c));
    }
    if let Some(n) = nickname {
        param_count += 1;
        query.push_str(&format!(", nickname = ?{}", param_count));
        params_vec.push(Box::new(n));
    }
    if let Some(g) = gender {
        param_count += 1;
        query.push_str(&format!(", gender = ?{}", param_count));
        params_vec.push(Box::new(g));
    }

    param_count += 1;
    query.push_str(&format!(" WHERE id = ?{}", param_count));
    params_vec.push(Box::new(id.clone()));

    conn.execute(
        &query,
        rusqlite::params_from_iter(params_vec.iter().map(|p| p.as_ref())),
    )
    .map_err(|e| e.to_string())?;

    // Fetch the updated agent
    let agent = conn
        .query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get(6)?,
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get(9)?,
                    tools: row.get(10)?,
                    enable_file_read: row.get(11)?,
                    enable_file_write: row.get(12)?,
                    enable_network: row.get(13)?,
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(agent)
}

/// Delete an agent
#[tauri::command]
pub async fn delete_agent(db: State<'_, AgentDb>, id: String) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    conn.execute("DELETE FROM agents WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Get a single agent by ID
#[tauri::command]
pub async fn get_agent(db: State<'_, AgentDb>, id: String) -> Result<Agent, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let agent = conn
        .query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get::<_, String>(9).unwrap_or_else(|_| "sonnet".to_string()),
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(agent)
}

/// List agent runs (optionally filtered by agent_id)
#[tauri::command]
pub async fn list_agent_runs(
    db: State<'_, AgentDb>,
    agent_id: Option<String>,
) -> Result<Vec<AgentRun>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let query = if agent_id.is_some() {
        "SELECT id, agent_id, agent_name, agent_icon, task, model, project_path, session_id, status, pid, process_started_at, created_at, completed_at 
         FROM agent_runs WHERE agent_id = ?1 ORDER BY created_at DESC"
    } else {
        "SELECT id, agent_id, agent_name, agent_icon, task, model, project_path, session_id, status, pid, process_started_at, created_at, completed_at 
         FROM agent_runs ORDER BY created_at DESC"
    };

    let mut stmt = conn.prepare(query).map_err(|e| e.to_string())?;

    let run_mapper = |row: &rusqlite::Row| -> rusqlite::Result<AgentRun> {
        Ok(AgentRun {
            id: Some(row.get(0)?),
            agent_id: row.get(1)?,
            agent_name: row.get(2)?,
            agent_icon: row.get(3)?,
            task: row.get(4)?,
            model: row.get(5)?,
            project_path: row.get(6)?,
            session_id: row.get(7)?,
            status: row
                .get::<_, String>(8)
                .unwrap_or_else(|_| "pending".to_string()),
            pid: row
                .get::<_, Option<i64>>(9)
                .ok()
                .flatten()
                .map(|p| p as u32),
            process_started_at: row.get(10)?,
            created_at: row.get(11)?,
            completed_at: row.get(12)?,
        })
    };

    let runs = if let Some(aid) = agent_id {
        stmt.query_map(params![aid], run_mapper)
    } else {
        stmt.query_map(params![], run_mapper)
    }
    .map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| e.to_string())?;

    Ok(runs)
}

/// Get a single agent run by ID
#[tauri::command]
pub async fn get_agent_run(db: State<'_, AgentDb>, id: String) -> Result<AgentRun, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let run = conn
        .query_row(
            "SELECT id, agent_id, agent_name, agent_icon, task, model, project_path, session_id, status, pid, process_started_at, created_at, completed_at 
             FROM agent_runs WHERE id = ?1",
            params![id],
            |row| {
                Ok(AgentRun {
                    id: Some(row.get(0)?),
                    agent_id: row.get(1)?,
                    agent_name: row.get(2)?,
                    agent_icon: row.get(3)?,
                    task: row.get(4)?,
                    model: row.get(5)?,
                    project_path: row.get(6)?,
                    session_id: row.get(7)?,
                    status: row.get::<_, String>(8).unwrap_or_else(|_| "pending".to_string()),
                    pid: row.get::<_, Option<i64>>(9).ok().flatten().map(|p| p as u32),
                    process_started_at: row.get(10)?,
                    created_at: row.get(11)?,
                    completed_at: row.get(12)?,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(run)
}

/// Get agent run with real-time metrics from JSONL
#[tauri::command]
pub async fn get_agent_run_with_real_time_metrics(
    db: State<'_, AgentDb>,
    id: String,
) -> Result<AgentRunWithMetrics, String> {
    let run = get_agent_run(db, id).await?;
    Ok(get_agent_run_with_metrics(run).await)
}

/// List agent runs with real-time metrics from JSONL
#[tauri::command]
pub async fn list_agent_runs_with_metrics(
    db: State<'_, AgentDb>,
    agent_id: Option<String>,
) -> Result<Vec<AgentRunWithMetrics>, String> {
    let runs = list_agent_runs(db, agent_id).await?;
    let mut runs_with_metrics = Vec::new();

    for run in runs {
        let run_with_metrics = get_agent_run_with_metrics(run).await;
        runs_with_metrics.push(run_with_metrics);
    }

    Ok(runs_with_metrics)
}

/// Execute a CC agent with streaming output
#[tauri::command]
pub async fn execute_agent(
    app: AppHandle,
    agent_id: String,
    project_path: String,
    task: String,
    model: Option<String>,
    db: State<'_, AgentDb>,
    registry: State<'_, crate::process::ProcessRegistryState>,
) -> Result<String, String> {
    info!("Executing agent {} with task: {}", agent_id, task);

    // Get the agent from database
    let agent = get_agent(db.clone(), agent_id.clone()).await?;
    let execution_model = model.unwrap_or(agent.model.clone());

    // Create .claude/settings.json with agent hooks if it doesn't exist
    if let Some(hooks_json) = &agent.hooks {
        let claude_dir = std::path::Path::new(&project_path).join(".claude");
        let settings_path = claude_dir.join("settings.json");

        // Create .claude directory if it doesn't exist
        if !claude_dir.exists() {
            std::fs::create_dir_all(&claude_dir)
                .map_err(|e| format!("Failed to create .claude directory: {}", e))?;
            info!("Created .claude directory at: {:?}", claude_dir);
        }

        // Check if settings.json already exists
        if !settings_path.exists() {
            // Parse the hooks JSON
            let hooks: serde_json::Value = serde_json::from_str(hooks_json)
                .map_err(|e| format!("Failed to parse agent hooks: {}", e))?;

            // Create a settings object with just the hooks
            let settings = serde_json::json!({
                "hooks": hooks
            });

            // Write the settings file
            let settings_content = serde_json::to_string_pretty(&settings)
                .map_err(|e| format!("Failed to serialize settings: {}", e))?;

            std::fs::write(&settings_path, settings_content)
                .map_err(|e| format!("Failed to write settings.json: {}", e))?;

            info!(
                "Created settings.json with agent hooks at: {:?}",
                settings_path
            );
        } else {
            info!("settings.json already exists at: {:?}", settings_path);
        }
    }

    // Create a new run record
    let run_id = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let run_uuid = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO agent_runs (id, agent_id, agent_name, agent_icon, task, model, project_path, session_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![run_uuid, agent_id, agent.name, agent.icon, task, execution_model, project_path, ""],
        )
        .map_err(|e| e.to_string())?;
        run_uuid
    };

    // Find Claude binary
    info!("Running agent '{}'", agent.name);
    let claude_path = match find_claude_binary(&app) {
        Ok(path) => path,
        Err(e) => {
            error!("Failed to find claude binary: {}", e);
            return Err(e);
        }
    };

    // Build final system prompt: DB personal prompt + fixed role template
    let role_type = agent.role_type.as_deref().unwrap_or("teammate");
    let final_system_prompt = build_system_prompt(&agent.system_prompt, role_type);

    // Build arguments
    let args = vec![
        "-p".to_string(),
        task.clone(),
        "--system-prompt".to_string(),
        final_system_prompt,
        "--model".to_string(),
        execution_model.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--dangerously-skip-permissions".to_string(),
    ];

    // Always use system binary execution (sidecar removed)
    spawn_agent_system(
        app,
        run_id,
        agent_id,
        agent.name.clone(),
        claude_path,
        args,
        project_path,
        task,
        execution_model,
        db,
        registry,
    )
    .await
}

/// Creates a system binary command for agent execution
fn create_agent_system_command(
    claude_path: &str,
    args: Vec<String>,
    project_path: &str,
) -> Command {
    let mut cmd = create_command_with_env(claude_path);

    // Add all arguments
    for arg in args {
        cmd.arg(arg);
    }

    cmd.current_dir(project_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    cmd
}

/// Spawn agent using system binary command
async fn spawn_agent_system(
    app: AppHandle,
    run_id: String,
    agent_id: String,
    agent_name: String,
    claude_path: String,
    args: Vec<String>,
    project_path: String,
    task: String,
    execution_model: String,
    db: State<'_, AgentDb>,
    registry: State<'_, crate::process::ProcessRegistryState>,
) -> Result<String, String> {
    // Build the command
    let mut cmd = create_agent_system_command(&claude_path, args, &project_path);

    // Spawn the process
    info!("🚀 Spawning Claude system process...");
    let mut child = cmd.spawn().map_err(|e| {
        error!("❌ Failed to spawn Claude process: {}", e);
        format!("Failed to spawn Claude: {}", e)
    })?;

    info!("🔌 Using Stdio::null() for stdin - no input expected");

    // Get the PID and register the process
    let pid = child.id().unwrap_or(0);
    let now = chrono::Utc::now().to_rfc3339();
    info!("✅ Claude process spawned successfully with PID: {}", pid);

    // Update the database with PID and status
    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE agent_runs SET status = 'running', pid = ?1, process_started_at = ?2 WHERE id = ?3",
            params![pid as i64, now, run_id],
        ).map_err(|e| e.to_string())?;
        info!("📝 Updated database with running status and PID");
    }

    // Get stdout and stderr
    let stdout = child.stdout.take().ok_or("Failed to get stdout")?;
    let stderr = child.stderr.take().ok_or("Failed to get stderr")?;
    info!("📡 Set up stdout/stderr readers");

    // Create readers
    let stdout_reader = TokioBufReader::new(stdout);
    let stderr_reader = TokioBufReader::new(stderr);

    // Create variables we need for the spawned tasks
    let app_dir = app
        .path()
        .app_data_dir()
        .expect("Failed to get app data dir");
    let db_path = app_dir.join("VibeAgentTeam.db");

    // Shared state for collecting session ID and live output
    let session_id = std::sync::Arc::new(Mutex::new(String::new()));
    let live_output = std::sync::Arc::new(Mutex::new(String::new()));
    let start_time = std::time::Instant::now();

    // Clone variables for spawned tasks (do this BEFORE spawning)
    let app_handle = app.clone();
    let session_id_clone = session_id.clone();
    let live_output_clone = live_output.clone();
    let registry_clone = registry.0.clone();
    let first_output = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first_output_clone = first_output.clone();
    let db_path_for_stdout = db_path.clone();
    let run_id_for_stdout = run_id.clone();
    let run_id_for_stderr = run_id.clone();
    let run_id_for_wait = run_id.clone();

    // Spawn tasks to read stdout
    let stdout_task = tokio::spawn(async move {
        info!("📖 Starting to read Claude stdout...");
        let mut lines = stdout_reader.lines();
        let mut line_count = 0;

        while let Ok(Some(line)) = lines.next_line().await {
            line_count += 1;

            // Log first output
            if !first_output_clone.load(std::sync::atomic::Ordering::Relaxed) {
                info!(
                    "🎉 First output received from Claude process! Line: {}",
                    line
                );
                first_output_clone.store(true, std::sync::atomic::Ordering::Relaxed);
            }

            if line_count <= 5 {
                info!("stdout[{}]: {}", line_count, line);
            } else {
                debug!("stdout[{}]: {}", line_count, line);
            }

            // Store live output in both local buffer and registry
            if let Ok(mut output) = live_output_clone.lock() {
                output.push_str(&line);
                output.push('\n');
            }

            // Also store in process registry for cross-session access
            let _ = registry_clone.append_live_output(run_id_for_stdout.clone(), &line);

            // Extract session ID from JSONL output
            if let Ok(json) = serde_json::from_str::<JsonValue>(&line) {
                // Claude Code uses "session_id" (underscore), not "sessionId"
                if json.get("type").and_then(|t| t.as_str()) == Some("system")
                    && json.get("subtype").and_then(|s| s.as_str()) == Some("init")
                {
                    if let Some(sid) = json.get("session_id").and_then(|s| s.as_str()) {
                        if let Ok(mut current_session_id) = session_id_clone.lock() {
                            if current_session_id.is_empty() {
                                *current_session_id = sid.to_string();
                                info!("🔑 Extracted session ID: {}", sid);

                                // Update database immediately with session ID
                                if let Ok(conn) = Connection::open(&db_path_for_stdout) {
                                    match conn.execute(
                                        "UPDATE agent_runs SET session_id = ?1 WHERE id = ?2",
                                        params![sid, run_id_for_stdout.clone()],
                                    ) {
                                        Ok(rows) => {
                                            if rows > 0 {
                                                info!(
                                                    "✅ Updated agent run {} with session ID immediately",
                                                    run_id_for_stdout
                                                );
                                            }
                                        }
                                        Err(e) => {
                                            error!(
                                                "❌ Failed to update session ID immediately: {}",
                                                e
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Emit the line to the frontend with run_id for isolation
            let _ = app_handle.emit(&format!("agent-output:{}", run_id_for_stdout), &line);
            // Also emit to the generic event for backward compatibility
            let _ = app_handle.emit("agent-output", &line);
        }

        info!(
            "📖 Finished reading Claude stdout. Total lines: {}",
            line_count
        );
    });

    let app_handle_stderr = app.clone();
    let first_error = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let first_error_clone = first_error.clone();

    let stderr_task = tokio::spawn(async move {
        info!("📖 Starting to read Claude stderr...");
        let mut lines = stderr_reader.lines();
        let mut error_count = 0;

        while let Ok(Some(line)) = lines.next_line().await {
            error_count += 1;

            // Log first error
            if !first_error_clone.load(std::sync::atomic::Ordering::Relaxed) {
                warn!("⚠️ First error output from Claude process! Line: {}", line);
                first_error_clone.store(true, std::sync::atomic::Ordering::Relaxed);
            }

            error!("stderr[{}]: {}", error_count, line);
            // Emit error lines to the frontend with run_id for isolation
            let _ = app_handle_stderr.emit(&format!("agent-error:{}", run_id_for_stderr), &line);
            // Also emit to the generic event for backward compatibility
            let _ = app_handle_stderr.emit("agent-error", &line);
        }

        if error_count > 0 {
            warn!(
                "📖 Finished reading Claude stderr. Total error lines: {}",
                error_count
            );
        } else {
            info!("📖 Finished reading Claude stderr. No errors.");
        }
    });

    // Register the process in the registry for live output tracking (after stdout/stderr setup)
    registry
        .0
        .register_process(
            run_id.clone(),
            agent_id,
            agent_name,
            pid,
            project_path.clone(),
            task.clone(),
            execution_model.clone(),
            child,
        )
        .map_err(|e| format!("Failed to register process: {}", e))?;
    info!("📋 Registered process in registry");

    let db_path_for_monitor = db_path.clone(); // Clone for the monitor task
    let run_id_for_monitor_inside = run_id_for_wait.clone();

    // Monitor process status and wait for completion
    tokio::spawn(async move {
        info!("🕐 Starting process monitoring...");

        // Wait for first output with timeout
        for i in 0..300 {
            // 30 seconds (300 * 100ms)
            if first_output.load(std::sync::atomic::Ordering::Relaxed) {
                info!(
                    "✅ Output detected after {}ms, continuing normal execution",
                    i * 100
                );
                break;
            }

            if i == 299 {
                warn!("⏰ TIMEOUT: No output from Claude process after 30 seconds");
                warn!("💡 This usually means:");
                warn!("   1. Claude process is waiting for user input");
                warn!("   3. Claude failed to initialize but didn't report an error");
                warn!("   4. Network connectivity issues");
                warn!("   5. Authentication issues (API key not found/invalid)");

                // Process timed out - kill it via PID
                warn!(
                    "🔍 Process likely stuck waiting for input, attempting to kill PID: {}",
                    pid
                );
                let kill_result = std::process::Command::new("kill")
                    .arg("-TERM")
                    .arg(pid.to_string())
                    .output();

                match kill_result {
                    Ok(output) if output.status.success() => {
                        warn!("🔍 Successfully sent TERM signal to process");
                    }
                    Ok(_) => {
                        warn!("🔍 Failed to kill process with TERM, trying KILL");
                        let _ = std::process::Command::new("kill")
                            .arg("-KILL")
                            .arg(pid.to_string())
                            .output();
                    }
                    Err(e) => {
                        warn!("🔍 Error killing process: {}", e);
                    }
                }

                // Update database
                if let Ok(conn) = Connection::open(&db_path_for_monitor) {
                    let _ = conn.execute(
                        "UPDATE agent_runs SET status = 'failed', completed_at = CURRENT_TIMESTAMP WHERE id = ?1",
                        params![run_id_for_monitor_inside],
                    );
                }

                let _ = app.emit("agent-complete", false);
                let _ = app.emit(
                    &format!("agent-complete:{}", run_id_for_monitor_inside),
                    false,
                );
                return;
            }

            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }

        // Wait for reading tasks to complete
        info!("⏳ Waiting for stdout/stderr reading to complete...");
        let _ = stdout_task.await;
        let _ = stderr_task.await;

        let duration_ms = start_time.elapsed().as_millis() as i64;
        info!("⏱️ Process execution took {} ms", duration_ms);

        // Get the session ID that was extracted
        let extracted_session_id = if let Ok(sid) = session_id.lock() {
            sid.clone()
        } else {
            String::new()
        };

        // Wait for process completion and update status
        info!("✅ Claude process execution monitoring complete");

        // Update the run record with session ID and mark as completed - open a new connection
        if let Ok(conn) = Connection::open(&db_path_for_monitor) {
            info!(
                "🔄 Updating database with extracted session ID: {}",
                extracted_session_id
            );
            match conn.execute(
                "UPDATE agent_runs SET session_id = ?1, status = 'completed', completed_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![extracted_session_id, run_id],
            ) {
                Ok(rows_affected) => {
                    if rows_affected > 0 {
                        info!("✅ Successfully updated agent run {} with session ID: {}", run_id, extracted_session_id);
                    } else {
                        warn!("⚠️ No rows affected when updating agent run {} with session ID", run_id);
                    }
                }
                Err(e) => {
                    error!("❌ Failed to update agent run {} with session ID: {}", run_id, e);
                }
            }
        } else {
            error!(
                "❌ Failed to open database to update session ID for run {}",
                run_id
            );
        }

        // Cleanup will be handled by the cleanup_finished_processes function

        let _ = app.emit("agent-complete", true);
        let _ = app.emit(
            &format!("agent-complete:{}", run_id_for_monitor_inside),
            true,
        );
    });

    Ok(run_id_for_wait)
}

/// List all currently running agent sessions
#[tauri::command]
pub async fn list_running_sessions(
    db: State<'_, AgentDb>,
    registry: State<'_, crate::process::ProcessRegistryState>,
) -> Result<Vec<AgentRun>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // First get all running sessions from the database
    let mut stmt = conn.prepare(
        "SELECT id, agent_id, agent_name, agent_icon, task, model, project_path, session_id, status, pid, process_started_at, created_at, completed_at 
         FROM agent_runs WHERE status = 'running' ORDER BY process_started_at DESC"
    ).map_err(|e| e.to_string())?;

    let mut runs = stmt
        .query_map([], |row| {
            Ok(AgentRun {
                id: Some(row.get(0)?),
                agent_id: row.get(1)?,
                agent_name: row.get(2)?,
                agent_icon: row.get(3)?,
                task: row.get(4)?,
                model: row.get(5)?,
                project_path: row.get(6)?,
                session_id: row.get(7)?,
                status: row
                    .get::<_, String>(8)
                    .unwrap_or_else(|_| "pending".to_string()),
                pid: row
                    .get::<_, Option<i64>>(9)
                    .ok()
                    .flatten()
                    .map(|p| p as u32),
                process_started_at: row.get(10)?,
                created_at: row.get(11)?,
                completed_at: row.get(12)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    drop(stmt);
    drop(conn);

    // Cross-check with the process registry to ensure accuracy
    // Get actually running processes from the registry
    let registry_processes = registry.0.get_running_agent_processes()?;
    let registry_run_ids: std::collections::HashSet<String> = registry_processes
        .iter()
        .map(|p| p.run_id.clone())
        .collect();

    // Filter out any database entries that aren't actually running in the registry
    // This handles cases where processes crashed without updating the database
    runs.retain(|run| {
        if let Some(ref run_id) = run.id {
            registry_run_ids.contains(run_id)
        } else {
            false
        }
    });

    Ok(runs)
}

/// Kill a running agent session
#[tauri::command]
pub async fn kill_agent_session(
    app: AppHandle,
    db: State<'_, AgentDb>,
    registry: State<'_, crate::process::ProcessRegistryState>,
    run_id: String,
) -> Result<bool, String> {
    info!("Attempting to kill agent session {}", run_id);

    // First try to kill using the process registry
    let killed_via_registry = match registry.0.kill_process(run_id.clone()).await {
        Ok(success) => {
            if success {
                info!("Successfully killed process {} via registry", run_id);
                true
            } else {
                warn!("Process {} not found in registry", run_id);
                false
            }
        }
        Err(e) => {
            warn!("Failed to kill process {} via registry: {}", run_id, e);
            false
        }
    };

    // If registry kill didn't work, try fallback with PID from database
    if !killed_via_registry {
        let pid_result = {
            let conn = db.0.lock().map_err(|e| e.to_string())?;
            conn.query_row(
                "SELECT pid FROM agent_runs WHERE id = ?1 AND status = 'running'",
                params![run_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .map_err(|e| e.to_string())?
        };

        if let Some(pid) = pid_result {
            info!("Attempting fallback kill for PID {} from database", pid);
            let _ = registry.0.kill_process_by_pid(run_id.clone(), pid as u32)?;
        }
    }

    // Update the database to mark as cancelled
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let updated = conn.execute(
        "UPDATE agent_runs SET status = 'cancelled', completed_at = CURRENT_TIMESTAMP WHERE id = ?1 AND status = 'running'",
        params![run_id],
    ).map_err(|e| e.to_string())?;

    // Emit cancellation event with run_id for proper isolation
    let _ = app.emit(&format!("agent-cancelled:{}", run_id), true);

    Ok(updated > 0 || killed_via_registry)
}

/// Get the status of a specific agent session
#[tauri::command]
pub async fn get_session_status(
    db: State<'_, AgentDb>,
    run_id: String,
) -> Result<Option<String>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    match conn.query_row(
        "SELECT status FROM agent_runs WHERE id = ?1",
        params![run_id],
        |row| row.get::<_, String>(0),
    ) {
        Ok(status) => Ok(Some(status)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Cleanup finished processes and update their status
#[tauri::command]
pub async fn cleanup_finished_processes(db: State<'_, AgentDb>) -> Result<Vec<i64>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Get all running processes
    let mut stmt = conn
        .prepare("SELECT id, pid FROM agent_runs WHERE status = 'running' AND pid IS NOT NULL")
        .map_err(|e| e.to_string())?;

    let running_processes = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    drop(stmt);

    let mut cleaned_up = Vec::new();

    for (run_id, pid) in running_processes {
        // Check if the process is still running
        let is_running = if cfg!(target_os = "windows") {
            // On Windows, use tasklist to check if process exists
            match std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {}", pid)])
                .args(["/FO", "CSV"])
                .output()
            {
                Ok(output) => {
                    let output_str = String::from_utf8_lossy(&output.stdout);
                    output_str.lines().count() > 1 // Header + process line if exists
                }
                Err(_) => false,
            }
        } else {
            // On Unix-like systems, use kill -0 to check if process exists
            match std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .output()
            {
                Ok(output) => output.status.success(),
                Err(_) => false,
            }
        };

        if !is_running {
            // Process has finished, update status
            let updated = conn.execute(
                "UPDATE agent_runs SET status = 'completed', completed_at = CURRENT_TIMESTAMP WHERE id = ?1",
                params![run_id],
            ).map_err(|e| e.to_string())?;

            if updated > 0 {
                cleaned_up.push(run_id);
                info!(
                    "Marked agent run {} as completed (PID {} no longer running)",
                    run_id, pid
                );
            }
        }
    }

    Ok(cleaned_up)
}

/// Get live output from a running process
#[tauri::command]
pub async fn get_live_session_output(
    registry: State<'_, crate::process::ProcessRegistryState>,
    run_id: String,
) -> Result<String, String> {
    registry.0.get_live_output(run_id)
}

/// Get real-time output for a running session by reading its JSONL file with live output fallback
#[tauri::command]
pub async fn get_session_output(
    db: State<'_, AgentDb>,
    registry: State<'_, crate::process::ProcessRegistryState>,
    run_id: String,
) -> Result<String, String> {
    // Get the session information
    let run = get_agent_run(db, run_id.clone()).await?;

    // If no session ID yet, try to get live output from registry
    if run.session_id.is_empty() {
        let live_output = registry.0.get_live_output(run_id)?;
        if !live_output.is_empty() {
            return Ok(live_output);
        }
        return Ok(String::new());
    }

    // Get the Claude directory
    let claude_dir = dirs::home_dir()
        .ok_or("Failed to get home directory")?
        .join(".claude");

    // Find the correct project directory by searching for the session file
    let projects_dir = claude_dir.join("projects");

    // Check if projects directory exists
    if !projects_dir.exists() {
        log::error!("Projects directory not found at: {:?}", projects_dir);
        return Err("Projects directory not found".to_string());
    }

    // Search for the session file in all project directories
    let mut session_file_path = None;
    log::info!(
        "Searching for session file {} in all project directories",
        run.session_id
    );

    if let Ok(entries) = std::fs::read_dir(&projects_dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().unwrap_or_default().to_string_lossy();
                log::debug!("Checking project directory: {}", dir_name);

                let potential_session_file = path.join(format!("{}.jsonl", run.session_id));
                if potential_session_file.exists() {
                    log::info!("Found session file at: {:?}", potential_session_file);
                    session_file_path = Some(potential_session_file);
                    break;
                } else {
                    log::debug!("Session file not found in: {}", dir_name);
                }
            }
        }
    } else {
        log::error!("Failed to read projects directory");
    }

    // If we found the session file, read it
    if let Some(session_path) = session_file_path {
        match tokio::fs::read_to_string(&session_path).await {
            Ok(content) => Ok(content),
            Err(e) => {
                log::error!(
                    "Failed to read session file {}: {}",
                    session_path.display(),
                    e
                );
                // Fallback to live output if file read fails
                let live_output = registry.0.get_live_output(run_id)?;
                Ok(live_output)
            }
        }
    } else {
        // If session file not found, try the old method as fallback
        log::warn!(
            "Session file not found for {}, trying legacy method",
            run.session_id
        );
        match read_session_jsonl(&run.session_id, &run.project_path).await {
            Ok(content) => Ok(content),
            Err(_) => {
                // Final fallback to live output
                let live_output = registry.0.get_live_output(run_id)?;
                Ok(live_output)
            }
        }
    }
}

/// Stream real-time session output by watching the JSONL file
#[tauri::command]
pub async fn stream_session_output(
    app: AppHandle,
    db: State<'_, AgentDb>,
    run_id: String,
) -> Result<(), String> {
    // Get the session information
    let run = get_agent_run(db, run_id.clone()).await?;

    // If no session ID yet, can't stream
    if run.session_id.is_empty() {
        return Err("Session not started yet".to_string());
    }

    let session_id = run.session_id.clone();
    let project_path = run.project_path.clone();

    // Spawn a task to monitor the file
    tokio::spawn(async move {
        let claude_dir = match dirs::home_dir() {
            Some(home) => home.join(".claude").join("projects"),
            None => return,
        };

        let encoded_project = project_path.replace('/', "-");
        let project_dir = claude_dir.join(&encoded_project);
        let session_file = project_dir.join(format!("{}.jsonl", session_id));

        let mut last_size = 0u64;

        // Monitor file changes continuously while session is running
        loop {
            if session_file.exists() {
                if let Ok(metadata) = tokio::fs::metadata(&session_file).await {
                    let current_size = metadata.len();

                    if current_size > last_size {
                        // File has grown, read new content
                        if let Ok(content) = tokio::fs::read_to_string(&session_file).await {
                            let _ = app
                                .emit("session-output-update", &format!("{}:{}", run_id, content));
                        }
                        last_size = current_size;
                    }
                }
            } else {
                // If session file doesn't exist yet, keep waiting
                tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
                continue;
            }

            // Check if the session is still running by querying the database
            // If the session is no longer running, stop streaming
            if let Ok(conn) = rusqlite::Connection::open(
                app.path()
                    .app_data_dir()
                    .expect("Failed to get app data dir")
                    .join("VibeAgentTeam.db"),
            ) {
                if let Ok(status) = conn.query_row(
                    "SELECT status FROM agent_runs WHERE id = ?1",
                    rusqlite::params![run_id],
                    |row| row.get::<_, String>(0),
                ) {
                    if status != "running" {
                        debug!("Session {} is no longer running, stopping stream", run_id);
                        break;
                    }
                } else {
                    // If we can't query the status, assume it's still running
                    debug!(
                        "Could not query session status for {}, continuing stream",
                        run_id
                    );
                }
            }

            tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
        }

        debug!("Stopped streaming for session {}", run_id);
    });

    Ok(())
}

/// Export a single agent to JSON format
#[tauri::command]
pub async fn export_agent(db: State<'_, AgentDb>, id: i64) -> Result<String, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Fetch the agent
    let agent = conn
        .query_row(
            "SELECT name, icon, system_prompt, default_task, model, hooks FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(serde_json::json!({
                    "name": row.get::<_, String>(0)?,
                    "icon": row.get::<_, String>(1)?,
                    "system_prompt": row.get::<_, String>(2)?,
                    "default_task": row.get::<_, Option<String>>(3)?,
                    "model": row.get::<_, String>(4)?,
                    "hooks": row.get::<_, Option<String>>(5)?
                }))
            },
        )
        .map_err(|e| format!("Failed to fetch agent: {}", e))?;

    // Create the export wrapper
    let export_data = serde_json::json!({
        "version": 1,
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "agent": agent
    });

    // Convert to pretty JSON string
    serde_json::to_string_pretty(&export_data)
        .map_err(|e| format!("Failed to serialize agent: {}", e))
}

/// Export agent to file with native dialog
#[tauri::command]
pub async fn export_agent_to_file(
    db: State<'_, AgentDb>,
    id: i64,
    file_path: String,
) -> Result<(), String> {
    // Get the JSON data
    let json_data = export_agent(db, id).await?;

    // Write to file
    std::fs::write(&file_path, json_data).map_err(|e| format!("Failed to write file: {}", e))?;

    Ok(())
}

/// Get the stored Claude binary path from settings
#[tauri::command]
pub async fn get_claude_binary_path(db: State<'_, AgentDb>) -> Result<Option<String>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    match conn.query_row(
        "SELECT value FROM app_settings WHERE key = 'claude_binary_path'",
        [],
        |row| row.get::<_, String>(0),
    ) {
        Ok(path) => Ok(Some(path)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(format!("Failed to get Claude binary path: {}", e)),
    }
}

/// Set the Claude binary path in settings
#[tauri::command]
pub async fn set_claude_binary_path(db: State<'_, AgentDb>, path: String) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate that the path exists and is executable
    let path_buf = std::path::PathBuf::from(&path);
    if !path_buf.exists() {
        return Err(format!("File does not exist: {}", path));
    }

    // Check if it's executable (on Unix systems)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::metadata(&path_buf)
            .map_err(|e| format!("Failed to read file metadata: {}", e))?;
        let permissions = metadata.permissions();
        if permissions.mode() & 0o111 == 0 {
            return Err(format!("File is not executable: {}", path));
        }
    }

    // Insert or update the setting
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES ('claude_binary_path', ?1)
         ON CONFLICT(key) DO UPDATE SET value = ?1",
        params![path],
    )
    .map_err(|e| format!("Failed to save Claude binary path: {}", e))?;

    Ok(())
}

/// List all available Claude installations on the system
#[tauri::command]
pub async fn list_claude_installations(
    _app: AppHandle,
) -> Result<Vec<crate::claude_binary::ClaudeInstallation>, String> {
    let installations = crate::claude_binary::discover_claude_installations();

    if installations.is_empty() {
        return Err("No Claude Code installations found on the system".to_string());
    }

    Ok(installations)
}

/// Full PM role template: base + optional GSDT appendix (only when project has `gsdt_enabled`).
pub fn pm_role_prompt(gsdt_enabled: bool) -> String {
    let base = include_str!("templates/role-prompts/pm-base.md");
    if gsdt_enabled {
        format!(
            "{}{}",
            base,
            include_str!("templates/role-prompts/pm-gsdt.md")
        )
    } else {
        base.to_string()
    }
}

/// Full TeamLead role template: base + optional GSDT appendix.
pub fn teamlead_role_prompt(gsdt_enabled: bool) -> String {
    let base = include_str!("templates/role-prompts/teamlead-base.md");
    if gsdt_enabled {
        format!(
            "{}{}",
            base,
            include_str!("templates/role-prompts/teamlead-gsdt.md")
        )
    } else {
        base.to_string()
    }
}

/// Strips GSDT-specific sections from stored prompts when the project does not have GSDT enabled,
/// and prepends a short constraint so the model does not suggest `/gsdt:*` flows.
pub fn apply_gsdt_policy_to_stored_prompt(
    stored: &str,
    role_type: &str,
    gsdt_enabled: bool,
) -> String {
    if gsdt_enabled {
        return stored.to_string();
    }
    let rt = role_type.trim();
    if rt != "pm" && rt != "teamlead" {
        return stored.to_string();
    }
    let stripped = match rt {
        "pm" => {
            if let Some(idx) = stored.find("\n### GSDT 与旧版 GSD") {
                stored[..idx].trim_end().to_string()
            } else {
                stored.to_string()
            }
        }
        "teamlead" => {
            if let Some(idx) = stored.find("\n### GSDT 流程中的角色") {
                stored[..idx].trim_end().to_string()
            } else {
                stored.to_string()
            }
        }
        _ => stored.to_string(),
    };
    let prefix = if rt == "pm" {
        "【本项目未启用 GSDT】请勿建议或执行 `/gsdt:*`、不要引导 GSDT 立项/阶段流程；以需求澄清、任务拆分与 @mention 协作为主。\n\n"
    } else {
        "【本项目未启用 GSDT】请勿建议或执行 `/gsdt:*`；以技术拆分、方案评审与 @mention 协作为主。\n\n"
    };
    format!("{}{}", prefix, stripped)
}

/// Specialist teammate role types that have dedicated fixed prompt templates.
pub(crate) const SPECIALIST_TEAMMATE_ROLE_TYPES: &[&str] = &[
    "frontend",
    "desktop",
    "backend",
    "qa",
    "uiux",
    "mobile",
    "devops",
    "data",
];

/// Returns the dedicated fixed role prompt for specialist teammate roles.
pub(crate) fn specialist_role_prompt(role_type: &str) -> Option<&'static str> {
    match role_type {
        "frontend" => Some(include_str!("templates/role-prompts/frontend.md")),
        "desktop" => Some(include_str!("templates/role-prompts/desktop.md")),
        "mobile" => Some(include_str!("templates/role-prompts/mobile.md")),
        "backend" => Some(include_str!("templates/role-prompts/backend.md")),
        "qa" => Some(include_str!("templates/role-prompts/qa.md")),
        "uiux" => Some(include_str!("templates/role-prompts/uiux.md")),
        "devops" => Some(include_str!("templates/role-prompts/devops.md")),
        "data" => Some(include_str!("templates/role-prompts/data.md")),
        _ => None,
    }
}

/// Returns the fixed role prompt for the given role_type, embedded at compile time.
/// Note: `pm` and `teamlead` are composed via [`pm_role_prompt`] / [`teamlead_role_prompt`]; not returned here.
fn get_role_prompt(role_type: &str) -> &'static str {
    specialist_role_prompt(role_type).unwrap_or(include_str!("templates/role-prompts/teammate.md"))
}

/// Combines the agent's personal system prompt from DB with the fixed role prompt template.
/// For PM/TeamLead, uses full template including GSDT sections (one-shot agent runs default to GSDT-capable text).
fn build_system_prompt(agent_system_prompt: &str, role_type: &str) -> String {
    let role_prompt: String = match role_type {
        "pm" => pm_role_prompt(true),
        "teamlead" => teamlead_role_prompt(true),
        _ => get_role_prompt(role_type).to_string(),
    };
    if agent_system_prompt.trim().is_empty() {
        role_prompt
    } else {
        format!(
            "{}\n\n---\n\n{}",
            agent_system_prompt.trim_end(),
            role_prompt
        )
    }
}

/// Helper function to create a tokio Command with proper environment variables
/// This ensures commands like Claude can find Node.js and other dependencies
fn create_command_with_env(program: &str) -> Command {
    // Convert std::process::Command to tokio::process::Command
    let _std_cmd = crate::claude_binary::create_command_with_env(program);

    // Create a new tokio Command from the program path
    let mut tokio_cmd = Command::new(program);

    // Copy over all environment variables from the std::process::Command
    // This is a workaround since we can't directly convert between the two types
    for (key, value) in std::env::vars() {
        if key == "PATH"
            || key == "HOME"
            || key == "USER"
            || key == "SHELL"
            || key == "LANG"
            || key == "LC_ALL"
            || key.starts_with("LC_")
            || key == "NODE_PATH"
            || key == "NVM_DIR"
            || key == "NVM_BIN"
            || key == "HOMEBREW_PREFIX"
            || key == "HOMEBREW_CELLAR"
        {
            tokio_cmd.env(&key, &value);
        }
    }

    // Add NVM support if the program is in an NVM directory
    if program.contains("/.nvm/versions/node/") {
        if let Some(node_bin_dir) = std::path::Path::new(program).parent() {
            let current_path = std::env::var("PATH").unwrap_or_default();
            let node_bin_str = node_bin_dir.to_string_lossy();
            if !current_path.contains(&node_bin_str.as_ref()) {
                let new_path = format!("{}:{}", node_bin_str, current_path);
                tokio_cmd.env("PATH", new_path);
            }
        }
    }

    // Ensure PATH contains common Homebrew locations
    if let Ok(existing_path) = std::env::var("PATH") {
        let mut paths: Vec<&str> = existing_path.split(':').collect();
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].iter() {
            if !paths.contains(p) {
                paths.push(p);
            }
        }
        let joined = paths.join(":");
        tokio_cmd.env("PATH", joined);
    } else {
        tokio_cmd.env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin");
    }

    tokio_cmd
}

/// Import an agent from JSON data
#[tauri::command]
pub async fn import_agent(db: State<'_, AgentDb>, json_data: String) -> Result<Agent, String> {
    // Parse the JSON data
    let export_data: AgentExport =
        serde_json::from_str(&json_data).map_err(|e| format!("Invalid JSON format: {}", e))?;

    // Validate version
    if export_data.version != 1 {
        return Err(format!(
            "Unsupported export version: {}. This version of the app only supports version 1.",
            export_data.version
        ));
    }

    let agent_data = export_data.agent;
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Check if an agent with the same name already exists
    let existing_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM agents WHERE name = ?1",
            params![agent_data.name],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    // If agent with same name exists, append a suffix
    let final_name = if existing_count > 0 {
        format!("{} (Imported)", agent_data.name)
    } else {
        agent_data.name
    };

    // Create the agent
    conn.execute(
        "INSERT INTO agents (name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, enable_file_read, enable_file_write, enable_network, hooks, settings) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 1, 0, ?11, ?12)",
        params![
            final_name,
            agent_data.icon,
            None::<String> as Option<String>,
            None::<String> as Option<String>,
            None::<String> as Option<String>,
            "general-purpose",
            agent_data.system_prompt,
            agent_data.default_task,
            agent_data.model,
            agent_data.hooks,
            None::<String> as Option<String>
        ],
    )
    .map_err(|e| format!("Failed to create agent: {}", e))?;

    let id = conn.last_insert_rowid();

    // Fetch the created agent
    let agent = conn
        .query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get(9)?,
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| format!("Failed to fetch created agent: {}", e))?;

    Ok(agent)
}

/// Import agent from file
#[tauri::command]
pub async fn import_agent_from_file(
    db: State<'_, AgentDb>,
    file_path: String,
) -> Result<Agent, String> {
    // Read the file
    let mut json_data =
        std::fs::read_to_string(&file_path).map_err(|e| format!("Failed to read file: {}", e))?;

    // Normalize potential BOM and whitespace issues
    if json_data.starts_with('\u{feff}') {
        json_data = json_data.trim_start_matches('\u{feff}').to_string();
    }
    // Also trim leading/trailing whitespace to avoid parse surprises
    json_data = json_data.trim().to_string();

    // Import the agent
    import_agent(db, json_data).await
}

// GitHub Agent Import functionality

/// Represents a GitHub agent file from the API
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GitHubAgentFile {
    pub name: String,
    pub path: String,
    pub download_url: String,
    pub size: i64,
    pub sha: String,
}

/// Represents the GitHub API response for directory contents
#[derive(Debug, Deserialize)]
struct GitHubApiResponse {
    name: String,
    path: String,
    sha: String,
    size: i64,
    download_url: Option<String>,
    #[serde(rename = "type")]
    file_type: String,
}

/// Fetch list of agents from GitHub repository
#[tauri::command]
pub async fn fetch_github_agents() -> Result<Vec<GitHubAgentFile>, String> {
    info!("Fetching agents from GitHub repository...");

    let client = reqwest::Client::new();
    let url = "https://api.github.com/repos/ljx0517/vibe-agent-team/contents/cc_agents";

    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "vibe-agent-team-App")
        .send()
        .await
        .map_err(|e| format!("Failed to fetch from GitHub: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let error_text = response.text().await.unwrap_or_default();
        return Err(format!("GitHub API error ({}): {}", status, error_text));
    }

    let api_files: Vec<GitHubApiResponse> = response
        .json()
        .await
        .map_err(|e| format!("Failed to parse GitHub response: {}", e))?;

    // Filter only .vibe-agent-team-agents.json agent files
    let agent_files: Vec<GitHubAgentFile> = api_files
        .into_iter()
        .filter(|f| f.name.ends_with(".vibe-agent-team-agents.json") && f.file_type == "file")
        .filter_map(|f| {
            f.download_url.map(|download_url| GitHubAgentFile {
                name: f.name,
                path: f.path,
                download_url,
                size: f.size,
                sha: f.sha,
            })
        })
        .collect();

    info!("Found {} agents on GitHub", agent_files.len());
    Ok(agent_files)
}

/// Fetch and preview a specific agent from GitHub
#[tauri::command]
pub async fn fetch_github_agent_content(download_url: String) -> Result<AgentExport, String> {
    info!("Fetching agent content from: {}", download_url);

    let client = reqwest::Client::new();
    let response = client
        .get(&download_url)
        .header("Accept", "application/json")
        .header("User-Agent", "vibe-agent-team-App")
        .send()
        .await
        .map_err(|e| format!("Failed to download agent: {}", e))?;

    if !response.status().is_success() {
        return Err(format!(
            "Failed to download agent: HTTP {}",
            response.status()
        ));
    }

    let json_text = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response: {}", e))?;

    // Parse and validate the agent data
    let export_data: AgentExport = serde_json::from_str(&json_text)
        .map_err(|e| format!("Invalid agent JSON format: {}", e))?;

    // Validate version
    if export_data.version != 1 {
        return Err(format!(
            "Unsupported agent version: {}",
            export_data.version
        ));
    }

    Ok(export_data)
}

/// Import an agent directly from GitHub
#[tauri::command]
pub async fn import_agent_from_github(
    db: State<'_, AgentDb>,
    download_url: String,
) -> Result<Agent, String> {
    info!("Importing agent from GitHub: {}", download_url);

    // First, fetch the agent content
    let export_data = fetch_github_agent_content(download_url).await?;

    // Convert to JSON string and use existing import logic
    let json_data = serde_json::to_string(&export_data)
        .map_err(|e| format!("Failed to serialize agent data: {}", e))?;

    // Import using existing function
    import_agent(db, json_data).await
}

/// Load agent session history from JSONL file
/// Similar to Claude Code's load_session_history, but searches across all project directories
#[tauri::command]
pub async fn load_agent_session_history(
    session_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    log::info!("Loading agent session history for session: {}", session_id);

    let claude_dir = dirs::home_dir()
        .ok_or("Failed to get home directory")?
        .join(".claude");

    let projects_dir = claude_dir.join("projects");

    if !projects_dir.exists() {
        log::error!("Projects directory not found at: {:?}", projects_dir);
        return Err("Projects directory not found".to_string());
    }

    // Search for the session file in all project directories
    let mut session_file_path = None;
    log::info!(
        "Searching for session file {} in all project directories",
        session_id
    );

    if let Ok(entries) = std::fs::read_dir(&projects_dir) {
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name().unwrap_or_default().to_string_lossy();
                log::debug!("Checking project directory: {}", dir_name);

                let potential_session_file = path.join(format!("{}.jsonl", session_id));
                if potential_session_file.exists() {
                    log::info!("Found session file at: {:?}", potential_session_file);
                    session_file_path = Some(potential_session_file);
                    break;
                } else {
                    log::debug!("Session file not found in: {}", dir_name);
                }
            }
        }
    } else {
        log::error!("Failed to read projects directory");
    }

    if let Some(session_path) = session_file_path {
        let file = std::fs::File::open(&session_path)
            .map_err(|e| format!("Failed to open session file: {}", e))?;

        let reader = BufReader::new(file);
        let mut messages = Vec::new();

        for line in reader.lines() {
            if let Ok(line) = line {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) {
                    messages.push(json);
                }
            }
        }

        Ok(messages)
    } else {
        Err(format!("Session file not found: {}", session_id))
    }
}

/// Internal function to create an agent without the command wrapper
async fn create_agent_internal(
    db: &State<'_, AgentDb>,
    name: String,
    icon: String,
    system_prompt: String,
    default_task: Option<String>,
    model: Option<String>,
    enable_file_read: Option<bool>,
    enable_file_write: Option<bool>,
    enable_network: Option<bool>,
    hooks: Option<String>,
    settings: Option<String>,
) -> Result<Agent, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let model = model.unwrap_or_else(|| "sonnet".to_string());
    let enable_file_read = enable_file_read.unwrap_or(true);
    let enable_file_write = enable_file_write.unwrap_or(true);
    let enable_network = enable_network.unwrap_or(false);

    let id = Uuid::new_v4().to_string();

    conn.execute(
        "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, enable_file_read, enable_file_write, enable_network, hooks, settings) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![id, name, icon, None::<String>, None::<String>, None::<String>, "general-purpose", system_prompt, default_task, model, enable_file_read, enable_file_write, enable_network, hooks, settings],
    )
    .map_err(|e| e.to_string())?;

    // Fetch the created agent
    let agent = conn
        .query_row(
            "SELECT id, name, icon, color, nickname, gender, agent_type, system_prompt, default_task, model, tools, enable_file_read, enable_file_write, enable_network, hooks, settings, role_type, created_at, updated_at FROM agents WHERE id = ?1",
            params![id],
            |row| {
                Ok(Agent {
                    id: Some(row.get(0)?),
                    name: row.get(1)?,
                    icon: row.get(2)?,
                    color: row.get(3)?,
                    nickname: row.get(4)?,
                    gender: row.get(5)?,
                    agent_type: row.get::<_, String>(6).unwrap_or_else(|_| "general-purpose".to_string()),
                    system_prompt: row.get(7)?,
                    default_task: row.get(8)?,
                    model: row.get(9)?,
                    tools: row.get(10)?,
                    enable_file_read: row.get::<_, bool>(11).unwrap_or(true),
                    enable_file_write: row.get::<_, bool>(12).unwrap_or(true),
                    enable_network: row.get::<_, bool>(13).unwrap_or(false),
                    hooks: row.get(14)?,
                    settings: row.get(15)?,
                    role_type: row.get(16).ok(),
                    created_at: row.get(17)?,
                    updated_at: row.get(18)?,
                    project_agent_id: None,
                    git_repo: None,
                    git_branch: None,
                    work_dir: None,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(agent)
}

#[cfg(test)]
mod tests {
    use super::get_role_prompt;

    #[test]
    fn get_role_prompt_returns_specialized_desktop_prompt() {
        let prompt = get_role_prompt("desktop");
        assert!(
            prompt.contains("Desktop Developer"),
            "expected Desktop-specific prompt, got: {prompt}"
        );
        assert!(
            !prompt.contains("Teammate（团队成员）"),
            "desktop should not fall back to generic teammate prompt"
        );
    }

    #[test]
    fn get_role_prompt_returns_specialized_devops_prompt() {
        let prompt = get_role_prompt("devops");
        assert!(
            prompt.contains("DevOps"),
            "expected DevOps-specific prompt, got: {prompt}"
        );
        assert!(
            !prompt.contains("Teammate（团队成员）"),
            "devops should not fall back to generic teammate prompt"
        );
    }

    #[test]
    fn get_role_prompt_returns_specialized_data_prompt() {
        let prompt = get_role_prompt("data");
        assert!(
            prompt.contains("Data"),
            "expected Data-specific prompt, got: {prompt}"
        );
        assert!(
            !prompt.contains("Teammate（团队成员）"),
            "data should not fall back to generic teammate prompt"
        );
    }
}
