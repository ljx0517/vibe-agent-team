use super::agents::{
    AgentDb, is_agent_name_unique_in_project, pm_role_prompt, teamlead_role_prompt,
};
use super::name_generator::{get_random_color, random_english_name};
use super::teammate::create_command_with_env;
use anyhow::Result;
use rusqlite::{Connection, Result as SqliteResult, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

/// Represents metadata about a database table
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TableInfo {
    pub name: String,
    pub row_count: i64,
    pub columns: Vec<ColumnInfo>,
}

/// Represents metadata about a table column
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ColumnInfo {
    pub cid: i32,
    pub name: String,
    pub type_name: String,
    pub notnull: bool,
    pub dflt_value: Option<String>,
    pub pk: bool,
}

/// Represents a page of table data
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TableData {
    pub table_name: String,
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Map<String, JsonValue>>,
    pub total_rows: i64,
    pub page: i64,
    pub page_size: i64,
    pub total_pages: i64,
}

/// SQL query result
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<JsonValue>>,
    pub rows_affected: Option<i64>,
    pub last_insert_rowid: Option<i64>,
}

/// List all tables in the database
#[tauri::command]
pub async fn storage_list_tables(db: State<'_, AgentDb>) -> Result<Vec<TableInfo>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Query for all tables
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .map_err(|e| e.to_string())?;

    let table_names: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<SqliteResult<Vec<_>>>()
        .map_err(|e| e.to_string())?;

    drop(stmt);

    let mut tables = Vec::new();

    for table_name in table_names {
        // Get row count
        let row_count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {}", table_name), [], |row| {
                row.get(0)
            })
            .unwrap_or(0);

        // Get column information
        let mut pragma_stmt = conn
            .prepare(&format!("PRAGMA table_info({})", table_name))
            .map_err(|e| e.to_string())?;

        let columns: Vec<ColumnInfo> = pragma_stmt
            .query_map([], |row| {
                Ok(ColumnInfo {
                    cid: row.get(0)?,
                    name: row.get(1)?,
                    type_name: row.get(2)?,
                    notnull: row.get::<_, i32>(3)? != 0,
                    dflt_value: row.get(4)?,
                    pk: row.get::<_, i32>(5)? != 0,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<SqliteResult<Vec<_>>>()
            .map_err(|e| e.to_string())?;

        tables.push(TableInfo {
            name: table_name,
            row_count,
            columns,
        });
    }

    Ok(tables)
}

/// Read table data with pagination
#[tauri::command]
#[allow(non_snake_case)]
pub async fn storage_read_table(
    db: State<'_, AgentDb>,
    tableName: String,
    page: i64,
    pageSize: i64,
    searchQuery: Option<String>,
) -> Result<TableData, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate table name to prevent SQL injection
    if !is_valid_table_name(&conn, &tableName)? {
        return Err("Invalid table name".to_string());
    }

    // Get column information
    let mut pragma_stmt = conn
        .prepare(&format!("PRAGMA table_info({})", tableName))
        .map_err(|e| e.to_string())?;

    let columns: Vec<ColumnInfo> = pragma_stmt
        .query_map([], |row| {
            Ok(ColumnInfo {
                cid: row.get(0)?,
                name: row.get(1)?,
                type_name: row.get(2)?,
                notnull: row.get::<_, i32>(3)? != 0,
                dflt_value: row.get(4)?,
                pk: row.get::<_, i32>(5)? != 0,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<SqliteResult<Vec<_>>>()
        .map_err(|e| e.to_string())?;

    drop(pragma_stmt);

    // Build query with optional search
    let (query, count_query) = if let Some(search) = &searchQuery {
        // Create search conditions for all text columns
        let search_conditions: Vec<String> = columns
            .iter()
            .filter(|col| col.type_name.contains("TEXT") || col.type_name.contains("VARCHAR"))
            .map(|col| format!("{} LIKE '%{}%'", col.name, search.replace("'", "''")))
            .collect();

        if search_conditions.is_empty() {
            (
                format!("SELECT * FROM {} LIMIT ? OFFSET ?", tableName),
                format!("SELECT COUNT(*) FROM {}", tableName),
            )
        } else {
            let where_clause = search_conditions.join(" OR ");
            (
                format!(
                    "SELECT * FROM {} WHERE {} LIMIT ? OFFSET ?",
                    tableName, where_clause
                ),
                format!("SELECT COUNT(*) FROM {} WHERE {}", tableName, where_clause),
            )
        }
    } else {
        (
            format!("SELECT * FROM {} LIMIT ? OFFSET ?", tableName),
            format!("SELECT COUNT(*) FROM {}", tableName),
        )
    };

    // Get total row count
    let total_rows: i64 = conn
        .query_row(&count_query, [], |row| row.get(0))
        .unwrap_or(0);

    // Calculate pagination
    let offset = (page - 1) * pageSize;
    let total_pages = (total_rows as f64 / pageSize as f64).ceil() as i64;

    // Query data
    let mut data_stmt = conn.prepare(&query).map_err(|e| e.to_string())?;

    let rows: Vec<Map<String, JsonValue>> = data_stmt
        .query_map(params![pageSize, offset], |row| {
            let mut row_map = Map::new();

            for (idx, col) in columns.iter().enumerate() {
                let value = match row.get_ref(idx)? {
                    ValueRef::Null => JsonValue::Null,
                    ValueRef::Integer(i) => JsonValue::Number(serde_json::Number::from(i)),
                    ValueRef::Real(f) => {
                        if let Some(n) = serde_json::Number::from_f64(f) {
                            JsonValue::Number(n)
                        } else {
                            JsonValue::String(f.to_string())
                        }
                    }
                    ValueRef::Text(s) => JsonValue::String(String::from_utf8_lossy(s).to_string()),
                    ValueRef::Blob(b) => JsonValue::String(base64::Engine::encode(
                        &base64::engine::general_purpose::STANDARD,
                        b,
                    )),
                };
                row_map.insert(col.name.clone(), value);
            }

            Ok(row_map)
        })
        .map_err(|e| e.to_string())?
        .collect::<SqliteResult<Vec<_>>>()
        .map_err(|e| e.to_string())?;

    Ok(TableData {
        table_name: tableName,
        columns,
        rows,
        total_rows,
        page,
        page_size: pageSize,
        total_pages,
    })
}

/// Update a row in a table
#[tauri::command]
#[allow(non_snake_case)]
pub async fn storage_update_row(
    db: State<'_, AgentDb>,
    tableName: String,
    primaryKeyValues: HashMap<String, JsonValue>,
    updates: HashMap<String, JsonValue>,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate table name
    if !is_valid_table_name(&conn, &tableName)? {
        return Err("Invalid table name".to_string());
    }

    // Build UPDATE query
    let set_clauses: Vec<String> = updates
        .keys()
        .enumerate()
        .map(|(idx, key)| format!("{} = ?{}", key, idx + 1))
        .collect();

    let where_clauses: Vec<String> = primaryKeyValues
        .keys()
        .enumerate()
        .map(|(idx, key)| format!("{} = ?{}", key, idx + updates.len() + 1))
        .collect();

    let query = format!(
        "UPDATE {} SET {} WHERE {}",
        tableName,
        set_clauses.join(", "),
        where_clauses.join(" AND ")
    );

    // Prepare parameters
    let mut params: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

    // Add update values
    for value in updates.values() {
        params.push(json_to_sql_value(value)?);
    }

    // Add where clause values
    for value in primaryKeyValues.values() {
        params.push(json_to_sql_value(value)?);
    }

    // Execute update
    conn.execute(
        &query,
        rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
    )
    .map_err(|e| format!("Failed to update row: {}", e))?;

    Ok(())
}

/// Delete a row from a table
#[tauri::command]
#[allow(non_snake_case)]
pub async fn storage_delete_row(
    db: State<'_, AgentDb>,
    tableName: String,
    primaryKeyValues: HashMap<String, JsonValue>,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate table name
    if !is_valid_table_name(&conn, &tableName)? {
        return Err("Invalid table name".to_string());
    }

    // Build DELETE query
    let where_clauses: Vec<String> = primaryKeyValues
        .keys()
        .enumerate()
        .map(|(idx, key)| format!("{} = ?{}", key, idx + 1))
        .collect();

    let query = format!(
        "DELETE FROM {} WHERE {}",
        tableName,
        where_clauses.join(" AND ")
    );

    // Prepare parameters
    let params: Vec<Box<dyn rusqlite::ToSql>> = primaryKeyValues
        .values()
        .map(json_to_sql_value)
        .collect::<Result<Vec<_>, _>>()?;

    // Execute delete
    conn.execute(
        &query,
        rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
    )
    .map_err(|e| format!("Failed to delete row: {}", e))?;

    Ok(())
}

/// Delete multiple rows from a table (batch operation)
#[tauri::command]
#[allow(non_snake_case)]
pub async fn storage_delete_rows(
    db: State<'_, AgentDb>,
    tableName: String,
    primaryKeyValuesArray: Vec<HashMap<String, JsonValue>>,
) -> Result<usize, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate table name
    if !is_valid_table_name(&conn, &tableName)? {
        return Err("Invalid table name".to_string());
    }

    // Get primary key columns for the table
    let mut pragma_stmt = conn
        .prepare(&format!("PRAGMA table_info({})", tableName))
        .map_err(|e| e.to_string())?;

    let pk_columns: Vec<String> = pragma_stmt
        .query_map([], |row| {
            let pk: i32 = row.get::<_, i32>(5)?;
            let name: String = row.get(1)?;
            Ok((pk != 0, name))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .filter(|(pk, _)| *pk)
        .map(|(_, name)| name)
        .collect();

    drop(pragma_stmt);

    if pk_columns.is_empty() {
        return Err("Table has no primary key".to_string());
    }

    // Use transaction for batch delete
    let mut total_deleted = 0;

    conn.execute("BEGIN TRANSACTION", [])
        .map_err(|e| format!("Failed to begin transaction: {}", e))?;

    for primaryKeyValues in primaryKeyValuesArray {
        // Build DELETE query
        let where_clauses: Vec<String> = pk_columns
            .iter()
            .enumerate()
            .map(|(idx, key)| format!("{} = ?{}", key, idx + 1))
            .collect();

        let query = format!(
            "DELETE FROM {} WHERE {}",
            tableName,
            where_clauses.join(" AND ")
        );

        // Prepare parameters
        let params: Vec<Box<dyn rusqlite::ToSql>> = pk_columns
            .iter()
            .filter_map(|col| primaryKeyValues.get(col))
            .map(json_to_sql_value)
            .collect::<Result<Vec<_>, _>>()?;

        // Execute delete
        let deleted = conn
            .execute(
                &query,
                rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
            )
            .map_err(|e| {
                let _ = conn.execute("ROLLBACK", []);
                format!("Failed to delete row: {}", e)
            })?;

        total_deleted += deleted;
    }

    conn.execute("COMMIT", [])
        .map_err(|e| format!("Failed to commit transaction: {}", e))?;

    Ok(total_deleted)
}

/// Insert a new row into a table
#[tauri::command]
#[allow(non_snake_case)]
pub async fn storage_insert_row(
    db: State<'_, AgentDb>,
    tableName: String,
    values: HashMap<String, JsonValue>,
) -> Result<i64, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Validate table name
    if !is_valid_table_name(&conn, &tableName)? {
        return Err("Invalid table name".to_string());
    }

    // Build INSERT query
    let columns: Vec<&String> = values.keys().collect();
    let placeholders: Vec<String> = (1..=columns.len()).map(|i| format!("?{}", i)).collect();

    let query = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        tableName,
        columns
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        placeholders.join(", ")
    );

    // Prepare parameters
    let params: Vec<Box<dyn rusqlite::ToSql>> = values
        .values()
        .map(json_to_sql_value)
        .collect::<Result<Vec<_>, _>>()?;

    // Execute insert
    conn.execute(
        &query,
        rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
    )
    .map_err(|e| format!("Failed to insert row: {}", e))?;

    Ok(conn.last_insert_rowid())
}

/// Execute a raw SQL query
#[tauri::command]
pub async fn storage_execute_sql(
    db: State<'_, AgentDb>,
    query: String,
) -> Result<QueryResult, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    // Check if it's a SELECT query
    let is_select = query.trim().to_uppercase().starts_with("SELECT");

    if is_select {
        // Handle SELECT queries
        let mut stmt = conn.prepare(&query).map_err(|e| e.to_string())?;
        let column_count = stmt.column_count();

        // Get column names
        let columns: Vec<String> = (0..column_count)
            .map(|i| stmt.column_name(i).unwrap_or("").to_string())
            .collect();

        // Execute query and collect results
        let rows: Vec<Vec<JsonValue>> = stmt
            .query_map([], |row| {
                let mut row_values = Vec::new();
                for i in 0..column_count {
                    let value = match row.get_ref(i)? {
                        ValueRef::Null => JsonValue::Null,
                        ValueRef::Integer(n) => JsonValue::Number(serde_json::Number::from(n)),
                        ValueRef::Real(f) => {
                            if let Some(n) = serde_json::Number::from_f64(f) {
                                JsonValue::Number(n)
                            } else {
                                JsonValue::String(f.to_string())
                            }
                        }
                        ValueRef::Text(s) => {
                            JsonValue::String(String::from_utf8_lossy(s).to_string())
                        }
                        ValueRef::Blob(b) => JsonValue::String(base64::Engine::encode(
                            &base64::engine::general_purpose::STANDARD,
                            b,
                        )),
                    };
                    row_values.push(value);
                }
                Ok(row_values)
            })
            .map_err(|e| e.to_string())?
            .collect::<SqliteResult<Vec<_>>>()
            .map_err(|e| e.to_string())?;

        Ok(QueryResult {
            columns,
            rows,
            rows_affected: None,
            last_insert_rowid: None,
        })
    } else {
        // Handle non-SELECT queries (INSERT, UPDATE, DELETE, etc.)
        let rows_affected = conn.execute(&query, []).map_err(|e| e.to_string())?;

        Ok(QueryResult {
            columns: vec![],
            rows: vec![],
            rows_affected: Some(rows_affected as i64),
            last_insert_rowid: Some(conn.last_insert_rowid()),
        })
    }
}

/// Reset the entire database (with confirmation)
#[tauri::command]
pub async fn storage_reset_database(app: AppHandle) -> Result<(), String> {
    {
        // Drop all existing tables within a scoped block
        let db_state = app.state::<AgentDb>();
        let conn = db_state.0.lock().map_err(|e| e.to_string())?;

        // Disable foreign key constraints temporarily to allow dropping tables
        conn.execute("PRAGMA foreign_keys = OFF", [])
            .map_err(|e| format!("Failed to disable foreign keys: {}", e))?;

        // Drop tables - order doesn't matter with foreign keys disabled
        conn.execute("DROP TABLE IF EXISTS agent_runs", [])
            .map_err(|e| format!("Failed to drop agent_runs table: {}", e))?;
        conn.execute("DROP TABLE IF EXISTS agents", [])
            .map_err(|e| format!("Failed to drop agents table: {}", e))?;
        conn.execute("DROP TABLE IF EXISTS app_settings", [])
            .map_err(|e| format!("Failed to drop app_settings table: {}", e))?;
        conn.execute("DROP TABLE IF EXISTS providers", [])
            .map_err(|e| format!("Failed to drop providers table: {}", e))?;

        // Re-enable foreign key constraints
        conn.execute("PRAGMA foreign_keys = ON", [])
            .map_err(|e| format!("Failed to re-enable foreign keys: {}", e))?;

        // Connection is automatically dropped at end of scope
    }

    // Re-initialize the database which will recreate all tables empty
    let new_conn = init_database(&app).map_err(|e| format!("Failed to reset database: {}", e))?;

    // Update the managed state with the new connection
    {
        let db_state = app.state::<AgentDb>();
        let mut conn_guard = db_state.0.lock().map_err(|e| e.to_string())?;
        *conn_guard = new_conn;
    }

    // Run VACUUM to optimize the database
    {
        let db_state = app.state::<AgentDb>();
        let conn = db_state.0.lock().map_err(|e| e.to_string())?;
        conn.execute("VACUUM", []).map_err(|e| e.to_string())?;
    }

    Ok(())
}

/// Helper function to validate table name exists
fn is_valid_table_name(conn: &Connection, table_name: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
            params![table_name],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;

    Ok(count > 0)
}

/// Helper function to convert JSON value to SQL value
fn json_to_sql_value(value: &JsonValue) -> Result<Box<dyn rusqlite::ToSql>, String> {
    match value {
        JsonValue::Null => Ok(Box::new(rusqlite::types::Null)),
        JsonValue::Bool(b) => Ok(Box::new(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Box::new(i))
            } else if let Some(f) = n.as_f64() {
                Ok(Box::new(f))
            } else {
                Err("Invalid number value".to_string())
            }
        }
        JsonValue::String(s) => Ok(Box::new(s.clone())),
        _ => Err("Unsupported value type".to_string()),
    }
}

/// Initialize the agents database (re-exported from agents module)
use super::agents::init_database;

fn truncate_for_user_message(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max_chars {
        t.to_string()
    } else {
        format!("{}…", t.chars().take(max_chars).collect::<String>())
    }
}

fn write_project_command_markdown(
    workspace_path: &str,
    command_name: &str,
    markdown: &str,
) -> Result<PathBuf, String> {
    let commands_dir = std::path::Path::new(workspace_path)
        .join(".claude")
        .join("commands");
    std::fs::create_dir_all(&commands_dir)
        .map_err(|e| format!("Failed to create project command directory: {}", e))?;
    let command_path = commands_dir.join(format!("{}.md", command_name));
    std::fs::write(&command_path, markdown)
        .map_err(|e| format!("Failed to write project command {}: {}", command_name, e))?;
    Ok(command_path)
}

fn write_project_command_sidecar(
    workspace_path: &str,
    file_name: &str,
    content: &str,
) -> Result<PathBuf, String> {
    let commands_dir = std::path::Path::new(workspace_path)
        .join(".claude")
        .join("commands");
    std::fs::create_dir_all(&commands_dir)
        .map_err(|e| format!("Failed to create project command directory: {}", e))?;
    let file_path = commands_dir.join(file_name);
    std::fs::write(&file_path, content).map_err(|e| {
        format!(
            "Failed to write project command sidecar {}: {}",
            file_name, e
        )
    })?;
    Ok(file_path)
}

fn write_project_skill_markdown(
    workspace_path: &str,
    skill_name: &str,
    markdown: &str,
) -> Result<PathBuf, String> {
    let skill_dir = std::path::Path::new(workspace_path)
        .join(".claude")
        .join("skills")
        .join(skill_name);
    std::fs::create_dir_all(&skill_dir)
        .map_err(|e| format!("Failed to create skill directory for {}: {}", skill_name, e))?;
    let skill_path = skill_dir.join("SKILL.md");
    std::fs::write(&skill_path, markdown)
        .map_err(|e| format!("Failed to write {} SKILL.md: {}", skill_name, e))?;
    Ok(skill_path)
}

fn write_project_skill_sidecar(
    workspace_path: &str,
    skill_name: &str,
    file_name: &str,
    content: &str,
) -> Result<PathBuf, String> {
    let skill_dir = std::path::Path::new(workspace_path)
        .join(".claude")
        .join("skills")
        .join(skill_name);
    std::fs::create_dir_all(&skill_dir).map_err(|e| {
        format!(
            "Failed to create skill directory for {} sidecar {}: {}",
            skill_name, file_name, e
        )
    })?;
    let file_path = skill_dir.join(file_name);
    std::fs::write(&file_path, content).map_err(|e| {
        format!(
            "Failed to write {} sidecar {}: {}",
            skill_name, file_name, e
        )
    })?;
    Ok(file_path)
}

#[derive(Debug, Clone)]
struct ProjectTeamRuntimeInstallManifest {
    create_project_team_skill_path: PathBuf,
    create_project_team_pm_prompt_path: PathBuf,
    generate_teammate_skill_path: PathBuf,
    generate_teammate_pm_prompt_path: PathBuf,
    generate_teammate_teamlead_prompt_path: PathBuf,
    plan_dev_team_skill_path: PathBuf,
    agent_team_comms_skill_path: PathBuf,
    agent_team_comms_examples_path: PathBuf,
    agent_team_comms_team_roles_path: PathBuf,
    agent_team_comms_git_workflow_path: PathBuf,
    task_execution_skill_path: PathBuf,
    message_humanizer_skill_path: PathBuf,
}

impl ProjectTeamRuntimeInstallManifest {
    fn labeled_paths(&self) -> Vec<(&'static str, &PathBuf)> {
        vec![
            ("create_skill", &self.create_project_team_skill_path),
            ("create_pm_prompt", &self.create_project_team_pm_prompt_path),
            ("generate_skill", &self.generate_teammate_skill_path),
            ("generate_pm_prompt", &self.generate_teammate_pm_prompt_path),
            (
                "generate_teamlead_prompt",
                &self.generate_teammate_teamlead_prompt_path,
            ),
            ("plan_skill", &self.plan_dev_team_skill_path),
            ("agent_team_comms_skill", &self.agent_team_comms_skill_path),
            (
                "agent_team_comms_examples",
                &self.agent_team_comms_examples_path,
            ),
            (
                "agent_team_comms_team_roles",
                &self.agent_team_comms_team_roles_path,
            ),
            (
                "agent_team_comms_git_workflow",
                &self.agent_team_comms_git_workflow_path,
            ),
            ("task_execution_skill", &self.task_execution_skill_path),
            (
                "message_humanizer_skill",
                &self.message_humanizer_skill_path,
            ),
        ]
    }

    fn ensure_exists(&self) -> Result<(), String> {
        for (label, path) in self.labeled_paths() {
            if !path.exists() {
                return Err(format!("missing {} at {}", label, path.display()));
            }
        }
        Ok(())
    }

    fn summary(&self) -> String {
        self.labeled_paths()
            .into_iter()
            .map(|(label, path)| format!("{}={}", label, path.display()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn log_project_team_runtime_installation(
    label: &str,
    manifest: &ProjectTeamRuntimeInstallManifest,
) -> Result<(), String> {
    manifest
        .ensure_exists()
        .map_err(|e| format!("项目创建前置文件自检失败：{}", e))?;
    log::info!(
        "[project-team] {} install self-check ok: {}",
        label,
        manifest.summary()
    );
    Ok(())
}

fn install_project_team_runtime_files(
    workspace_path: &str,
    gsdt_enabled: bool,
) -> Result<ProjectTeamRuntimeInstallManifest, String> {
    // 即使主流程已经改走 Rust 代码生成核心 Team Lead / PM，
    // 这里仍暂时保留并安装 `create-project-team` / `generate-teammate`
    // 等项目级运行时文件，供 legacy 回滚、手动调试与后续 PM 技能链路使用。
    let create_project_team_skill_path = write_project_skill_markdown(
        workspace_path,
        "create-project-team",
        include_str!("templates/create-project-team/SKILL.md"),
    )?;
    let create_project_team_pm_prompt_path = write_project_skill_sidecar(
        workspace_path,
        "create-project-team",
        "pm-role-prompt.md",
        &pm_role_prompt(gsdt_enabled),
    )?;

    let agent_team_comms_skill_path = write_project_skill_markdown(
        workspace_path,
        "agent-team-comms",
        include_str!("templates/agent-team-comms/SKILL.md"),
    )?;
    let agent_team_comms_examples_path = write_project_skill_sidecar(
        workspace_path,
        "agent-team-comms",
        "examples.md",
        include_str!("templates/agent-team-comms/examples.md"),
    )?;
    let agent_team_comms_team_roles_path = write_project_skill_sidecar(
        workspace_path,
        "agent-team-comms",
        "team-roles.md",
        include_str!("templates/agent-team-comms/team-roles.md"),
    )?;
    let agent_team_comms_git_workflow_path = write_project_skill_sidecar(
        workspace_path,
        "agent-team-comms",
        "git-workflow.md",
        include_str!("templates/agent-team-comms/git-workflow.md"),
    )?;

    let task_execution_skill_path = write_project_skill_markdown(
        workspace_path,
        "task-execution",
        include_str!("templates/task-execution/SKILL.md"),
    )?;
    let message_humanizer_skill_path = write_project_skill_markdown(
        workspace_path,
        "message-humanizer",
        include_str!("templates/message-humanizer/SKILL.md"),
    )?;

    let generate_teammate_pm_prompt_content = pm_role_prompt(gsdt_enabled);
    let generate_teammate_teamlead_prompt_content = teamlead_role_prompt(gsdt_enabled);
    let generate_teammate_skill_path = write_project_skill_markdown(
        workspace_path,
        "generate-teammate",
        include_str!("templates/generate-teammate/SKILL.md"),
    )?;
    let generate_teammate_pm_prompt_path = write_project_skill_sidecar(
        workspace_path,
        "generate-teammate",
        "pm-role-prompt.md",
        &generate_teammate_pm_prompt_content,
    )?;
    let generate_teammate_teamlead_prompt_path = write_project_skill_sidecar(
        workspace_path,
        "generate-teammate",
        "teamlead-role-prompt.md",
        &generate_teammate_teamlead_prompt_content,
    )?;
    let plan_dev_team_skill_path = write_project_skill_markdown(
        workspace_path,
        "plan-dev-team",
        include_str!("templates/plan-dev-team/SKILL.md"),
    )?;

    Ok(ProjectTeamRuntimeInstallManifest {
        create_project_team_skill_path,
        create_project_team_pm_prompt_path,
        generate_teammate_skill_path,
        generate_teammate_pm_prompt_path,
        generate_teammate_teamlead_prompt_path,
        plan_dev_team_skill_path,
        agent_team_comms_skill_path,
        agent_team_comms_examples_path,
        agent_team_comms_team_roles_path,
        agent_team_comms_git_workflow_path,
        task_execution_skill_path,
        message_humanizer_skill_path,
    })
}

fn detect_unknown_skill_message(stdout: &str, stderr: &str) -> Option<String> {
    stdout
        .lines()
        .chain(stderr.lines())
        .find(|line| line.contains("Unknown skill:"))
        .map(|line| line.trim().to_string())
}

async fn run_claude_command_with_logging(
    mut cmd: tokio::process::Command,
    project_id: &str,
    label: &str,
    timeout: std::time::Duration,
) -> Result<(std::process::ExitStatus, String, String), String> {
    use std::sync::{Arc, Mutex};

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 Claude Code：{}", e))?;
    let pid = child.id().unwrap_or(0);
    log::info!(
        "[project-team] Claude process spawned: project_id={} label={} pid={}",
        project_id,
        label,
        pid
    );

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Claude Code stdout 未启用".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Claude Code stderr 未启用".to_string())?;

    let stdout_capture = Arc::new(Mutex::new(String::new()));
    let stderr_capture = Arc::new(Mutex::new(String::new()));

    let stdout_capture_task = Arc::clone(&stdout_capture);
    let project_id_stdout = project_id.to_string();
    let label_stdout = label.to_string();
    let stdout_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        let mut line_count = 0usize;
        while let Ok(Some(line)) = lines.next_line().await {
            line_count += 1;
            if let Ok(mut captured) = stdout_capture_task.lock() {
                captured.push_str(&line);
                captured.push('\n');
            }
            if line_count <= 8 {
                log::info!(
                    "[project-team] Claude stdout project_id={} label={} line#{}: {}",
                    project_id_stdout,
                    label_stdout,
                    line_count,
                    truncate_for_user_message(&line, 300)
                );
            } else if line_count == 9 {
                log::info!(
                    "[project-team] Claude stdout project_id={} label={} has >8 lines; suppressing further per-line logs",
                    project_id_stdout,
                    label_stdout
                );
            }
            if line.contains("Unknown skill:") {
                log::error!(
                    "[project-team] Claude stdout reported unknown skill: project_id={} label={} msg={}",
                    project_id_stdout,
                    label_stdout,
                    line
                );
            }
        }
        line_count
    });

    let stderr_capture_task = Arc::clone(&stderr_capture);
    let project_id_stderr = project_id.to_string();
    let label_stderr = label.to_string();
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut line_count = 0usize;
        while let Ok(Some(line)) = lines.next_line().await {
            line_count += 1;
            if let Ok(mut captured) = stderr_capture_task.lock() {
                captured.push_str(&line);
                captured.push('\n');
            }
            if line_count <= 8 {
                log::warn!(
                    "[project-team] Claude stderr project_id={} label={} line#{}: {}",
                    project_id_stderr,
                    label_stderr,
                    line_count,
                    truncate_for_user_message(&line, 300)
                );
            } else if line_count == 9 {
                log::warn!(
                    "[project-team] Claude stderr project_id={} label={} has >8 lines; suppressing further per-line logs",
                    project_id_stderr,
                    label_stderr
                );
            }
            if line.contains("Unknown skill:") {
                log::error!(
                    "[project-team] Claude stderr reported unknown skill: project_id={} label={} msg={}",
                    project_id_stderr,
                    label_stderr,
                    line
                );
            }
        }
        line_count
    });

    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(wait_res) => wait_res.map_err(|e| format!("等待 Claude Code 退出失败：{}", e))?,
        Err(_) => {
            log::error!(
                "[project-team] Claude process timed out: project_id={} label={} pid={} timeout_s={}",
                project_id,
                label,
                pid,
                timeout.as_secs()
            );
            let _ = child.kill().await;
            let _ = child.wait().await;
            let stdout_lines = match stdout_task.await {
                Ok(n) => n,
                Err(e) => {
                    log::warn!(
                        "[project-team] stdout task join failed after timeout: {}",
                        e
                    );
                    0
                }
            };
            let stderr_lines = match stderr_task.await {
                Ok(n) => n,
                Err(e) => {
                    log::warn!(
                        "[project-team] stderr task join failed after timeout: {}",
                        e
                    );
                    0
                }
            };
            let stdout_text = stdout_capture
                .lock()
                .map(|captured| captured.clone())
                .unwrap_or_default();
            let stderr_text = stderr_capture
                .lock()
                .map(|captured| captured.clone())
                .unwrap_or_default();
            log::error!(
                "[project-team] Timeout details: project_id={} label={} stdout_lines={} stderr_lines={} stdout_preview={} stderr_preview={}",
                project_id,
                label,
                stdout_lines,
                stderr_lines,
                truncate_for_user_message(&stdout_text, 400),
                truncate_for_user_message(&stderr_text, 400)
            );
            let detail =
                detect_unknown_skill_message(&stdout_text, &stderr_text).unwrap_or_else(|| {
                    if !stderr_text.trim().is_empty() {
                        format!("stderr: {}", truncate_for_user_message(&stderr_text, 240))
                    } else if !stdout_text.trim().is_empty() {
                        format!("stdout: {}", truncate_for_user_message(&stdout_text, 240))
                    } else {
                        "Claude 没有输出任何可见日志".to_string()
                    }
                });
            return Err(format!(
                "Claude Code 执行超时（{} 秒）。{}",
                timeout.as_secs(),
                detail
            ));
        }
    };

    let stdout_lines = match stdout_task.await {
        Ok(n) => n,
        Err(e) => {
            log::warn!("[project-team] stdout task join failed: {}", e);
            0
        }
    };
    let stderr_lines = match stderr_task.await {
        Ok(n) => n,
        Err(e) => {
            log::warn!("[project-team] stderr task join failed: {}", e);
            0
        }
    };
    let stdout_text = stdout_capture
        .lock()
        .map(|captured| captured.clone())
        .unwrap_or_default();
    let stderr_text = stderr_capture
        .lock()
        .map(|captured| captured.clone())
        .unwrap_or_default();
    log::info!(
        "[project-team] Claude process finished: project_id={} label={} pid={} exit={:?} stdout_lines={} stderr_lines={} stdout_len={} stderr_len={}",
        project_id,
        label,
        pid,
        status.code(),
        stdout_lines,
        stderr_lines,
        stdout_text.len(),
        stderr_text.len()
    );

    Ok((status, stdout_text, stderr_text))
}

/// 项目后台初始化失败：写入 `init_error`、结束「初始化中」状态，并通知前端（不再走完成流程）。
fn record_project_initialization_failure(app: &AppHandle, project_id: &str, error: &str) {
    if let Ok(conn) = init_database(app) {
        if let Err(e) = conn.execute(
            "UPDATE projects SET initializing = 0, init_error = ?1, updated_at = datetime('now') WHERE id = ?2",
            params![error, project_id],
        ) {
            log::error!("record_project_initialization_failure: DB update failed: {}", e);
        }
    } else {
        log::error!("record_project_initialization_failure: could not open DB");
    }
    let _ = app.emit(
        "project-initialization-failed",
        serde_json::json!({
            "project_id": project_id,
            "error": error,
        }),
    );
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "failed",
            "message": format!("创建失败：{}", error),
        }),
    );
}

/// Directory status for workspace validation
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DirectoryStatus {
    pub is_empty: bool,
    pub has_workspace_marker: bool,
    pub is_valid_workspace: bool,
    pub error: Option<String>,
}

/// Check directory status for workspace validation
#[tauri::command]
pub async fn check_directory_status(path: String) -> Result<DirectoryStatus, String> {
    use std::fs;

    let path_obj = std::path::Path::new(&path);

    if !path_obj.exists() {
        return Ok(DirectoryStatus {
            is_empty: true,
            has_workspace_marker: false,
            is_valid_workspace: false,
            error: Some("目录不存在".to_string()),
        });
    }

    if !path_obj.is_dir() {
        return Ok(DirectoryStatus {
            is_empty: true,
            has_workspace_marker: false,
            is_valid_workspace: false,
            error: Some("所选路径不是目录".to_string()),
        });
    }

    // Check for .vibe-team-workspace directory (workspace root, contains e.g. docs/)
    let workspace_dir = path_obj.join(".vibe-team-workspace");
    let has_workspace_marker = workspace_dir.is_dir();

    // Read directory contents
    let entries = fs::read_dir(path_obj).map_err(|e| e.to_string())?;

    // Filter out hidden files/directories (starting with .)
    let visible_entries: Vec<_> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            !name_str.starts_with('.')
        })
        .collect();

    let is_empty = visible_entries.is_empty();

    Ok(DirectoryStatus {
        is_empty,
        has_workspace_marker,
        is_valid_workspace: is_empty || has_workspace_marker,
        error: None,
    })
}

/// Create .vibe-team-workspace directory and default docs subfolder
#[tauri::command]
pub async fn create_workspace_marker(path: String) -> Result<(), String> {
    use std::fs;

    let path_obj = std::path::Path::new(&path);

    if !path_obj.exists() || !path_obj.is_dir() {
        return Err("无效的目录路径".to_string());
    }

    let workspace_dir = path_obj.join(".vibe-team-workspace");
    if workspace_dir.exists() && !workspace_dir.is_dir() {
        fs::remove_file(&workspace_dir).map_err(|e| {
            format!(
                ".vibe-team-workspace 已存在且为文件，请手动删除后重试: {}",
                e
            )
        })?;
    }
    let docs_dir = workspace_dir.join("docs");
    fs::create_dir_all(&docs_dir)
        .map_err(|e| format!("创建 .vibe-team-workspace/docs 失败: {}", e))?;

    Ok(())
}

/// Selected teamlead info when creating a project
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SelectedTeamlead {
    pub id: String, // agent id
    pub name: String,
    pub nickname: Option<String>,
    pub gender: Option<String>,
    pub prompt: String,
    pub model: Option<String>,
    pub color: Option<String>,
}

/// Project creation input
#[derive(Debug, Serialize, Deserialize)]
pub struct CreateProjectInput {
    pub name: String,
    pub project_code: Option<String>,
    pub description: String,
    pub work_dir: String,
    pub prompt: Option<String>,
    pub teamlead: Option<SelectedTeamlead>, // If provided, use existing teamlead instead of creating new one
    pub pm: Option<SelectedTeamlead>, // If provided, use existing PM instead of creating new one
    /// When true, auto-install GSDT (Get Shit Done Team) in workspace; default false.
    #[serde(default)]
    pub gsdt_enabled: Option<bool>,
    /// When true (and `gsdt_enabled`), emit `gsdt-auto-start` after project init so chat runs `/gsdt:new-project --auto`; default false.
    #[serde(default)]
    pub gsdt_auto_start: Option<bool>,
}

/// Project creation result
#[derive(Debug, Serialize, Deserialize)]
pub struct CreateProjectResult {
    pub project_id: String,
    pub workspace_id: String,
    pub members: Vec<TeamMember>,
}

/// Create a new project with associated workspace (synchronous, returns immediately)
#[tauri::command]
pub async fn storage_create_project(
    db: State<'_, AgentDb>,
    app: AppHandle,
    input: CreateProjectInput,
) -> Result<CreateProjectResult, String> {
    log::info!("[PIPELINE] ====== PROJECT CREATION START ======");
    log::info!(
        "[PIPELINE] project_name={}, work_dir={}",
        input.name,
        input.work_dir
    );

    let project_id = Uuid::new_v4().to_string();
    let workspace_id = Uuid::new_v4().to_string();

    log::info!(
        "[PIPELINE] project_id={}, workspace_id={}",
        project_id,
        workspace_id
    );

    let gsdt_enabled = input.gsdt_enabled.unwrap_or(false);
    let gsdt_auto_start = input.gsdt_auto_start.unwrap_or(false);
    // Insert project and workspace with a scoped lock
    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        // Insert into projects table (initializing = 1 means "initializing")
        conn.execute(
            "INSERT INTO projects (id, name, project_code, description, working_dir, prompt, initializing, gsdt_enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, datetime('now'), datetime('now'))",
            params![project_id, input.name, input.project_code, input.description, input.work_dir, input.prompt, if gsdt_enabled { 1i32 } else { 0i32 }],
        )
        .map_err(|e| format!("创建项目失败: {}", e))?;

        log::info!("Project inserted into database with initializing=1");

        // Insert into workspaces table
        conn.execute(
            "INSERT INTO workspaces (id, name, path, created_at, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
            params![workspace_id, input.name, input.work_dir],
        )
        .map_err(|e| format!("创建工作空间失败: {}", e))?;

        log::info!("create workspace in: {}", input.work_dir);
    }

    // Ensure .vibe-team-workspace directory and default docs/ subfolder exist
    let work_dir_path = std::path::Path::new(&input.work_dir);
    if work_dir_path.exists() && work_dir_path.is_dir() {
        let workspace_dir = work_dir_path.join(".vibe-team-workspace");
        if workspace_dir.exists() && !workspace_dir.is_dir() {
            let _ = std::fs::remove_file(&workspace_dir);
        }
        let docs_dir = workspace_dir.join("docs");
        let _ = std::fs::create_dir_all(&docs_dir);
    }

    // Spawn background task to execute project team skill
    log::info!("Starting background task for project team skill...");

    // Emit initial progress AFTER returning to frontend (so frontend has the project in list)
    // Use tokio::spawn to defer the event until after this function returns
    let app_for_deferred = app.clone();
    let project_id_for_deferred = project_id.clone();
    tokio::spawn(async move {
        // Small delay to ensure frontend has updated its project list
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        let _ = app_for_deferred.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id_for_deferred,
                "step": "starting",
                "message": "启动后台任务..."
            }),
        );
    });

    let app_clone = app.clone();
    let project_description = input.description.clone();
    let project_path = input.work_dir.clone();
    let project_name = input.name.clone();
    let project_id_clone = project_id.clone();
    let existing_teamlead = input.teamlead.clone();
    let existing_teamlead_id = existing_teamlead.as_ref().map(|t| t.id.clone());
    let existing_pm = input.pm.clone();
    let existing_pm_id = existing_pm.as_ref().map(|t| t.id.clone());

    // Execute skill in background task (non-blocking)
    tokio::spawn(async move {
        log::info!(
            "[Background Task] Starting project team skill for project: {}",
            project_name
        );
        log::info!("[Background Task] Project ID: {}", project_id_clone);
        log::info!("[Background Task] Working directory: {}", project_path);
        log::info!("[Background Task] GSDT enabled: {}", gsdt_enabled);

        // 2026-04: 创建项目主路径改为 Rust 代码生成，避免正常创建流程依赖 Claude/Skill stdout JSON。
        // legacy 的 `execute_project_team_skill` 仍保留在下方，暂时用于回滚/调试，不再作为默认入口。
        let members = match execute_project_team_via_code(
            &app_clone,
            project_id_clone.clone(),
            project_name.clone(),
            project_description.clone(),
            project_path.clone(),
            existing_teamlead.clone(),
            existing_pm.clone(),
            gsdt_enabled,
        )
        .await
        {
            Ok(m) => m,
            Err(e) => {
                log::error!(
                    "[project-team] execute_project_team_via_code failed: project_id={} project_name={} work_dir={} error={}",
                    project_id_clone,
                    project_name,
                    project_path,
                    e
                );
                record_project_initialization_failure(&app_clone, &project_id_clone, &e);
                return;
            }
        };

        // Emit progress: executing claude completed
        let _ = app_clone.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id_clone,
                "step": "executing_claude",
                "message": "调用 Claude Code 完成，正在保存团队成员..."
            }),
        );

        // Save members to agents table
        let total_members = members.len();
        match init_database(&app_clone) {
            Ok(conn) => {
                // Emit progress: saving agents
                let _ = app_clone.emit(
                    "project-progress",
                    serde_json::json!({
                        "project_id": project_id_clone,
                        "step": "saving_agents",
                        "message": format!("正在保存团队成员 ({}/{})...", 0, total_members)
                    }),
                );

                let mut saved_count = 0;
                for member in members {
                    // Enforce unique name per project: skip duplicate names in this batch
                    if let Ok(unique) = is_agent_name_unique_in_project(
                        &conn,
                        &project_id_clone,
                        &member.name,
                        None,
                    ) {
                        if !unique {
                            log::error!(
                                "Skipping duplicate name in project: 「{}」 already exists in project",
                                member.name
                            );
                            continue;
                        }
                    }
                    // Use existing agent_id when user selected existing teamlead or existing pm
                    let agent_id =
                        if member.role_type == "teamlead" && existing_teamlead_id.is_some() {
                            existing_teamlead_id.clone().unwrap()
                        } else if member.role_type == "pm" && existing_pm_id.is_some() {
                            existing_pm_id.clone().unwrap()
                        } else {
                            Uuid::new_v4().to_string()
                        };
                    let color = member.color.clone();
                    let icon = color.clone().unwrap_or_else(|| "🤖".to_string());
                    let nickname = member.nickname.clone();
                    let gender = member.gender.clone();
                    let agent_type = member.agent_type.clone();
                    let system_prompt = member.prompt.clone().unwrap_or_default();
                    let model = member.model.clone().unwrap_or_else(|| "sonnet".to_string());
                    let role_type = member.role_type.clone();

                    match conn.execute(
                        "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, model, role_type, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, datetime('now'), datetime('now'))",
                        params![agent_id, member.name, icon, color, nickname, gender, agent_type, system_prompt, model, role_type],
                    ) {
                        Ok(_) => {
                            // Also insert into project_agents table
                            let project_agent_uuid = Uuid::new_v4().to_string();
                            if let Err(e) = conn.execute(
                                "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
                                 VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
                                params![project_agent_uuid, project_id_clone, agent_id],
                            ) {
                                log::error!("Failed to create project_agent: {}", e);
                            } else {
                                log::info!("[PIPELINE] agent_added: project_agent_id={}, agent_id={}", project_agent_uuid, agent_id);
                            }

                            saved_count += 1;
                            log::info!("[PIPELINE] agent_created: name={}, role={}, project={}", member.name, role_type, project_id_clone);
                            // Emit progress for each saved agent
                            let _ = app_clone.emit("project-progress", serde_json::json!({
                                "project_id": project_id_clone,
                                "step": "saving_agents",
                                "message": format!("正在保存团队成员 ({}/{})...", saved_count, total_members)
                            }));
                        }
                        Err(e) => {
                            log::error!("Failed to create agent {}: {}", member.name, e);
                        }
                    }
                }

                log::info!("Saved {}/{} team members", saved_count, total_members);

                // If existing_teamlead is provided, link it to the new project (project_agents only)
                if let Some(ref teamlead) = existing_teamlead {
                    if is_agent_name_unique_in_project(
                        &conn,
                        &project_id_clone,
                        &teamlead.name,
                        None,
                    )
                    .unwrap_or(false)
                    {
                        log::info!("Linking existing teamlead to project: {}", teamlead.name);
                        let project_agent_uuid = Uuid::new_v4().to_string();
                        if let Err(e) = conn.execute(
                            "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
                             VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
                            params![project_agent_uuid, project_id_clone, teamlead.id],
                        ) {
                            log::error!("Failed to link existing teamlead to project_agents: {}", e);
                        } else {
                            log::info!("Existing teamlead linked to project via project_agents table");
                        }
                    } else {
                        log::warn!(
                            "Skipping existing teamlead: name 「{}」 already exists in project",
                            teamlead.name
                        );
                    }
                }
                // If existing_pm is provided, link it to the new project (project_agents only)
                if let Some(ref pm) = existing_pm {
                    if is_agent_name_unique_in_project(&conn, &project_id_clone, &pm.name, None)
                        .unwrap_or(false)
                    {
                        log::info!("Linking existing PM to project: {}", pm.name);
                        let project_agent_uuid = Uuid::new_v4().to_string();
                        if let Err(e) = conn.execute(
                            "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
                             VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
                            params![project_agent_uuid, project_id_clone, pm.id],
                        ) {
                            log::error!("Failed to link existing PM to project_agents: {}", e);
                        } else {
                            log::info!("Existing PM linked to project via project_agents table");
                        }
                    } else {
                        log::warn!(
                            "Skipping existing PM: name 「{}」 already exists in project",
                            pm.name
                        );
                    }
                }

                let n_linked: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM project_agents WHERE project_id = ?1",
                        params![project_id_clone],
                        |row| row.get(0),
                    )
                    .unwrap_or(0);
                if n_linked == 0 {
                    let msg = "未能创建任何群成员（请检查磁盘权限或数据库是否可写）".to_string();
                    log::error!("{}", msg);
                    record_project_initialization_failure(&app_clone, &project_id_clone, &msg);
                    return;
                }

                // Mark project as initialized
                if let Err(e) = conn.execute(
                            "UPDATE projects SET initializing = 0, init_error = NULL, updated_at = datetime('now') WHERE id = ?1",
                            params![project_id_clone],
        ) {
            log::error!("Failed to update project initialization status: {}", e);
        } else {
            // Emit completion progress
            let _ = app_clone.emit("project-progress", serde_json::json!({
                "project_id": project_id_clone,
                "step": "completed",
                "message": "完成！"
            }));

            log::info!("[PIPELINE] ====== PROJECT CREATION END ====== project_id={}", project_id_clone);
            let _ = app_clone.emit("project-initialized", &project_id_clone);

            if gsdt_enabled && gsdt_auto_start {
                log::info!(
                    "[PIPELINE] GSDT auto-start: emitting gsdt-auto-start for project_id={}",
                    project_id_clone
                );
                let payload = serde_json::json!({
                    "project_id": project_id_clone,
                    "description": project_description,
                    "project_name": project_name,
                });
                let _ = app_clone.emit("gsdt-auto-start", payload);
            } else if gsdt_enabled && !gsdt_auto_start {
                log::info!(
                    "[PIPELINE] GSDT enabled but gsdt_auto_start=false, skipping gsdt-auto-start for project_id={}",
                    project_id_clone
                );
            }
        }
            }
            Err(e) => {
                log::error!("Failed to open database in background: {}", e);
            }
        }
    });

    log::info!("========== Project creation request completed ==========");
    log::info!("Returning to frontend immediately. Background task will complete asynchronously.");
    log::info!("Project ID: {}, Workspace ID: {}", project_id, workspace_id);

    // Return immediately with empty members - frontend will receive updates via events
    Ok(CreateProjectResult {
        project_id: project_id.clone(),
        workspace_id,
        members: Vec::new(), // Members will be populated by background task and sent via events
    })
}

/// Complete project initialization (called after background skill execution)
#[tauri::command]
pub async fn complete_project_initialization(
    db: State<'_, AgentDb>,
    project_id: String,
) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    conn.execute(
        "UPDATE projects SET initializing = 0, init_error = NULL, updated_at = datetime('now') WHERE id = ?1",
        params![project_id],
    )
    .map_err(|e| format!("更新项目初始化状态失败: {}", e))?;

    log::info!("Project {} initialization completed", project_id);

    Ok(())
}

/// Project with workspace info
#[derive(Debug, Serialize, Deserialize)]
pub struct ProjectWithWorkspace {
    pub project_id: String,
    pub project_name: String,
    pub project_code: Option<String>,
    pub description: Option<String>,
    pub workspace_id: String,
    pub workspace_path: String,
    pub initializing: bool,
    pub preset_id: Option<String>,
    /// When true, GSDT middleware/install apply to this project (user can toggle after creation).
    #[serde(default)]
    pub gsdt_enabled: bool,
    /// 后台创建群成员失败时的错误说明（成功创建后为 null）。
    #[serde(default)]
    pub init_error: Option<String>,
}

/// List all projects with their workspaces
#[tauri::command]
pub async fn storage_list_projects(
    db: State<'_, AgentDb>,
) -> Result<Vec<ProjectWithWorkspace>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.project_code, p.description, w.id, w.path, COALESCE(p.initializing, 0) as initializing, p.preset_id, COALESCE(p.gsdt_enabled, 0) as gsdt_enabled, p.init_error
             FROM projects p
             LEFT JOIN workspaces w ON w.name = p.name
             ORDER BY p.created_at DESC",
        )
        .map_err(|e| e.to_string())?;

    let projects = stmt
        .query_map([], |row| {
            Ok(ProjectWithWorkspace {
                project_id: row.get(0)?,
                project_name: row.get(1)?,
                project_code: row.get(2)?,
                description: row.get(3)?,
                workspace_id: row.get(4)?,
                workspace_path: row.get(5)?,
                initializing: row.get::<_, i32>(6)? != 0,
                preset_id: row.get(7)?,
                gsdt_enabled: row.get::<_, i32>(8)? != 0,
                init_error: row.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(projects)
}

/// Toggle GSDT for an existing project: updates `gsdt_enabled` in DB.
/// When enabling (`gsdt_enabled == true`), runs `install_gsdt_in_workspace` in the project's `working_dir` asynchronously (same as at-create flow).
#[tauri::command]
pub async fn storage_set_project_gsdt_enabled(
    db: State<'_, AgentDb>,
    app: AppHandle,
    project_id: String,
    gsdt_enabled: bool,
) -> Result<(), String> {
    let workspace_path: String = {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE projects SET gsdt_enabled = ?1, updated_at = datetime('now') WHERE id = ?2",
            params![if gsdt_enabled { 1i32 } else { 0i32 }, &project_id],
        )
        .map_err(|e| format!("更新项目 GSDT 开关失败: {}", e))?;
        conn.query_row(
            "SELECT working_dir FROM projects WHERE id = ?1",
            params![&project_id],
            |row| row.get(0),
        )
        .map_err(|e| format!("项目不存在: {}", e))?
    };

    if gsdt_enabled {
        let app_clone = app.clone();
        let pid = project_id.clone();
        let wp = workspace_path.clone();
        tokio::spawn(async move {
            let _ = app_clone.emit(
                "project-progress",
                serde_json::json!({
                    "project_id": pid,
                    "step": "installing_gsd",
                    "message": "正在安装 GSDT (Get Shit Done Team)..."
                }),
            );
            let gsd_result = install_gsdt_in_workspace(&app_clone, &wp);
            let (success, detail) = match &gsd_result {
                Ok(out) if out.status.success() => (true, None::<String>),
                Ok(out) => (
                    false,
                    Some(String::from_utf8_lossy(&out.stderr).to_string()),
                ),
                Err(e) => (false, Some(e.to_string())),
            };
            if success {
                log::info!("GSDT installed after enable for project {} in {}", pid, wp);
            } else {
                log::warn!(
                    "GSDT install after enable failed for project {}: {:?}",
                    pid,
                    detail
                );
            }
            let _ = app_clone.emit(
                "gsdt-install-result",
                serde_json::json!({
                    "project_id": pid,
                    "success": success,
                    "detail": detail,
                }),
            );
        });
    } else {
        log::info!(
            "GSDT disabled for project {} (DB updated; existing .claude files not removed)",
            project_id
        );
    }

    Ok(())
}

/// Legacy command retained temporarily for manual rollback/debugging.
/// Normal project creation has switched to `execute_project_team_via_code`.
/// Create project team skill and invoke it
/// This method:
/// 1. Creates the SKILL.md file in .claude/skills/create-project-team/
/// 2. Invokes the /create-project-team skill with project details
#[tauri::command]
pub async fn create_project_team_skill(
    app: AppHandle,
    project_name: String,
    project_description: String,
    workspace_path: String,
) -> Result<String, String> {
    log::info!("Creating project team skill for: {}", project_name);

    let install_manifest = install_project_team_runtime_files(&workspace_path, false)?;
    log_project_team_runtime_installation("legacy", &install_manifest)?;

    // 3. Find Claude binary and invoke the skill
    let claude_path = crate::claude_binary::find_claude_binary(&app)?;

    // Build the skill invocation command
    let skill_invocation = format!(
        "\"/create-project-team \\\"{}\\\" \\\"{}\\\" \\\"{}\\\"\"",
        project_name, project_description, workspace_path
    );

    // Step 2: Execute the skill via claude CLI (no --init, directory already created above)
    let mut cmd = create_command_with_env(&claude_path);
    cmd.kill_on_drop(true);
    cmd.arg("--print")
        .arg("--dangerously-skip-permissions")
        .arg(&skill_invocation)
        .current_dir(&workspace_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    log::info!(
        "Executing: claude --print --dangerously-skip-permissions {}",
        skill_invocation
    );

    let (status, stdout, stderr) = run_claude_command_with_logging(
        cmd,
        project_name.as_str(),
        "create-project-team",
        std::time::Duration::from_secs(120),
    )
    .await?;

    if let Some(unknown_skill) = detect_unknown_skill_message(&stdout, &stderr) {
        log::error!(
            "[project-team] Claude did not discover project skill: project={} msg={} create_skill={} generate_skill={}",
            project_name,
            unknown_skill,
            install_manifest.create_project_team_skill_path.display(),
            install_manifest.generate_teammate_skill_path.display()
        );
        return Err(format!(
            "Claude CLI 未识别项目命令：{}。请检查 `{}` 是否被当前 Claude 版本识别。",
            unknown_skill,
            install_manifest.create_project_team_skill_path.display()
        ));
    }

    if !status.success() {
        log::error!("Claude Code execution failed: {}", stderr);
        return Err(format!("Skill execution failed: {}", stderr));
    }

    log::info!("Skill execution output: {}", stdout);

    Ok(format!(
        "Skill created and executed successfully. Output:\n{}",
        stdout
    ))
}

/// Team member data from skill output.
/// Supports both snake_case (Rust) and camelCase (Claude CLI / JS) when deserializing.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TeamMember {
    #[serde(alias = "agentId")]
    pub agent_id: String,
    pub name: String,
    pub nickname: Option<String>,
    pub gender: Option<String>,
    #[serde(alias = "agentType")]
    pub agent_type: String,
    pub model: Option<String>,
    pub prompt: Option<String>,
    pub color: Option<String>,
    pub cwd: Option<String>,
    #[serde(alias = "roleType")]
    pub role_type: String, // "teamlead" or "teammate", "mobile" .etc
}

#[derive(Debug)]
struct CodeProjectTeamBuildResult {
    team_name: String,
    config_path: PathBuf,
    members_to_create: Vec<TeamMember>,
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn normalize_project_name(project_name: &str) -> String {
    project_name.trim().to_string()
}

fn summarize_project_description(project_name: &str, project_description: &str) -> String {
    let normalized = project_description
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return format!(
            "这是一个名为「{}」的新项目，当前处于 MVP 规划阶段。",
            project_name
        );
    }

    let max_chars = 180usize;
    let summary: String = normalized.chars().take(max_chars).collect();
    if normalized.chars().count() > max_chars {
        format!("{}…", summary.trim_end())
    } else {
        normalized
    }
}

fn slugify_project_team_name(project_name: &str) -> String {
    let mut slug = String::new();
    let mut previous_dash = false;
    for ch in project_name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            previous_dash = false;
        } else if !previous_dash {
            slug.push('-');
            previous_dash = true;
        }
    }

    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "project-team".to_string()
    } else {
        slug
    }
}

fn allocate_project_team_name(project_name: &str, workspace_path: &str) -> String {
    let base = slugify_project_team_name(project_name);
    let workspace_root = Path::new(workspace_path);
    let teams_root = workspace_root.join(".claude").join("teams");

    for idx in 0usize.. {
        let candidate = if idx == 0 {
            base.clone()
        } else {
            format!("{}-{}", base, idx + 1)
        };
        if !workspace_root.join(&candidate).exists() && !teams_root.join(&candidate).exists() {
            return candidate;
        }
    }

    unreachable!("project team name allocation should always terminate")
}

fn default_core_member_prompt(role_type: &str, gsdt_enabled: bool) -> String {
    match role_type {
        "teamlead" => teamlead_role_prompt(gsdt_enabled),
        "pm" => pm_role_prompt(gsdt_enabled),
        other => panic!(
            "unsupported core role_type for project team codegen: {}",
            other
        ),
    }
}

fn build_selected_core_member(
    selected: &SelectedTeamlead,
    role_type: &str,
    project_name: &str,
    team_cwd: &str,
    gsdt_enabled: bool,
) -> TeamMember {
    let fallback_prompt = default_core_member_prompt(role_type, gsdt_enabled);
    TeamMember {
        agent_id: format!("{}@{}", selected.name, project_name),
        name: selected.name.clone(),
        nickname: selected
            .nickname
            .clone()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| Some(selected.name.clone())),
        gender: selected
            .gender
            .clone()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| Some("男".to_string())),
        agent_type: "general-purpose".to_string(),
        model: Some(
            selected
                .model
                .clone()
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "sonnet".to_string()),
        ),
        prompt: Some(if selected.prompt.trim().is_empty() {
            fallback_prompt
        } else {
            selected.prompt.clone()
        }),
        color: Some(selected.color.clone().unwrap_or_else(get_random_color)),
        cwd: Some(team_cwd.to_string()),
        role_type: role_type.to_string(),
    }
}

fn build_generated_core_member(
    role_type: &str,
    project_name: &str,
    team_cwd: &str,
    gsdt_enabled: bool,
    excluded_names: &[String],
) -> TeamMember {
    let generated = loop {
        let candidate = random_english_name(None);
        if !excluded_names
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&candidate.en))
        {
            break candidate;
        }
    };

    TeamMember {
        agent_id: format!("{}@{}", generated.en, project_name),
        name: generated.en.clone(),
        nickname: Some(generated.zh.clone()),
        gender: Some(generated.gender.clone()),
        agent_type: "general-purpose".to_string(),
        model: Some("sonnet".to_string()),
        prompt: Some(default_core_member_prompt(role_type, gsdt_enabled)),
        color: Some(get_random_color()),
        cwd: Some(team_cwd.to_string()),
        role_type: role_type.to_string(),
    }
}

fn team_member_to_config_json(member: &TeamMember, joined_at: u64, team_cwd: &str) -> JsonValue {
    json!({
        "agentId": member.agent_id.clone(),
        "name": member.name.clone(),
        "nickname": member.nickname.clone().unwrap_or_else(|| member.name.clone()),
        "gender": member.gender.clone().unwrap_or_default(),
        "agentType": member.agent_type.clone(),
        "color": member.color.clone().unwrap_or_default(),
        "model": member.model.clone().unwrap_or_default(),
        "role_type": member.role_type.clone(),
        "prompt": member.prompt.clone().unwrap_or_default(),
        "joinedAt": joined_at,
        "tmuxPaneId": "",
        "cwd": member.cwd.clone().unwrap_or_else(|| team_cwd.to_string()),
        "subscriptions": Vec::<String>::new(),
    })
}

fn build_project_team_via_code(
    project_name: &str,
    project_description: &str,
    workspace_path: &str,
    existing_teamlead: Option<SelectedTeamlead>,
    existing_pm: Option<SelectedTeamlead>,
    gsdt_enabled: bool,
) -> Result<CodeProjectTeamBuildResult, String> {
    use std::fs;

    let project_name = normalize_project_name(project_name);
    if project_name.is_empty() {
        return Err("项目名称不能为空".to_string());
    }

    let project_description_summary =
        summarize_project_description(&project_name, project_description);
    let team_name = allocate_project_team_name(&project_name, workspace_path);
    let workspace_root = Path::new(workspace_path);
    let team_dir = workspace_root.join(&team_name);
    let team_cwd = team_dir.display().to_string();
    let config_dir = workspace_root
        .join(".claude")
        .join("teams")
        .join(&team_name);
    let tasks_dir = workspace_root
        .join(".claude")
        .join("tasks")
        .join(&team_name);
    let config_path = config_dir.join("config.json");

    fs::create_dir_all(&team_dir).map_err(|e| format!("创建项目代码目录失败: {}", e))?;
    fs::create_dir_all(&config_dir).map_err(|e| format!("创建团队配置目录失败: {}", e))?;
    fs::create_dir_all(&tasks_dir).map_err(|e| format!("创建团队任务目录失败: {}", e))?;

    let teamlead_member = existing_teamlead
        .as_ref()
        .map(|selected| {
            build_selected_core_member(selected, "teamlead", &project_name, &team_cwd, gsdt_enabled)
        })
        .unwrap_or_else(|| {
            build_generated_core_member("teamlead", &project_name, &team_cwd, gsdt_enabled, &[])
        });

    let pm_excluded_names = vec![teamlead_member.name.clone()];
    let pm_member = existing_pm
        .as_ref()
        .map(|selected| {
            build_selected_core_member(selected, "pm", &project_name, &team_cwd, gsdt_enabled)
        })
        .unwrap_or_else(|| {
            build_generated_core_member(
                "pm",
                &project_name,
                &team_cwd,
                gsdt_enabled,
                &pm_excluded_names,
            )
        });

    let created_at = current_unix_ms();
    let config_json = json!({
        "name": project_name.clone(),
        "description": format!(
            "{}｜团队：Team Lead {}, PM {}",
            project_description_summary,
            teamlead_member.name.clone(),
            pm_member.name.clone()
        ),
        "createdAt": created_at,
        "leadAgentId": teamlead_member.agent_id.clone(),
        "leadSessionId": Uuid::new_v4().to_string(),
        "configPath": config_path.display().to_string(),
        "members": [
            team_member_to_config_json(&teamlead_member, created_at, &team_cwd),
            team_member_to_config_json(&pm_member, created_at, &team_cwd),
        ],
    });
    let config_str = serde_json::to_string_pretty(&config_json)
        .map_err(|e| format!("序列化团队配置失败: {}", e))?;
    std::fs::write(&config_path, config_str).map_err(|e| format!("写入团队配置失败: {}", e))?;

    let mut members_to_create = Vec::new();
    if existing_teamlead.is_none() {
        members_to_create.push(teamlead_member);
    }
    if existing_pm.is_none() {
        members_to_create.push(pm_member);
    }

    Ok(CodeProjectTeamBuildResult {
        team_name,
        config_path,
        members_to_create,
    })
}

/// When `VIBE_PROJECT_SKILL_TIMING=1` or `true`, logs phase durations for [`execute_project_team_skill`].
fn project_skill_timing_enabled() -> bool {
    matches!(
        std::env::var("VIBE_PROJECT_SKILL_TIMING").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    )
}

/// Primary Rust implementation used by project creation.
/// It deterministically creates the Team Lead / PM config on disk and returns only
/// the members that still need DB rows (reused existing core roles are excluded).
pub async fn execute_project_team_via_code(
    app: &AppHandle,
    project_id: String,
    project_name: String,
    project_description: String,
    workspace_path: String,
    existing_teamlead: Option<SelectedTeamlead>,
    existing_pm: Option<SelectedTeamlead>,
    gsdt_enabled: bool,
) -> Result<Vec<TeamMember>, String> {
    let timing_start = Instant::now();

    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "preparing",
            "message": "准备环境..."
        }),
    );

    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "writing_skill",
            "message": "写入项目运行时文件..."
        }),
    );

    let install_manifest = install_project_team_runtime_files(&workspace_path, gsdt_enabled)?;
    let install_label = format!("project_id={} create-project-team-code", project_id);
    log_project_team_runtime_installation(&install_label, &install_manifest)?;

    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "building_team_config",
            "message": "使用内置代码生成核心团队..."
        }),
    );

    let build_result = build_project_team_via_code(
        &project_name,
        &project_description,
        &workspace_path,
        existing_teamlead,
        existing_pm,
        gsdt_enabled,
    )?;
    log::info!(
        "[project-team] code path built config: project_id={} team_name={} config_path={} members_to_create={}",
        project_id,
        build_result.team_name,
        build_result.config_path.display(),
        build_result.members_to_create.len()
    );

    if gsdt_enabled {
        let cwd_resolved = std::path::Path::new(&workspace_path)
            .canonicalize()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| workspace_path.clone());
        log::info!(
            "GSDT install: target cwd = {} (user work_dir; Command::current_dir for install)",
            cwd_resolved
        );
        let _ = app.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id,
                "step": "installing_gsd",
                "message": "正在安装 GSDT (Get Shit Done Team)..."
            }),
        );
        let gsd_result = install_gsdt_in_workspace(app, &workspace_path);
        match gsd_result {
            Ok(ref out) if out.status.success() => {
                log::info!("GSDT installed successfully in {}", cwd_resolved);
            }
            Ok(ref out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                log::warn!(
                    "GSDT install failed (project creation succeeded): {}",
                    stderr
                );
                let _ = app.emit("project-progress", serde_json::json!({
                    "project_id": project_id,
                    "step": "installing_gsd",
                    "message": "GSDT 安装失败，可稍后在项目根手动执行: npx gsdt@latest --claude --local（或 node third/cli-tools/get-shit-done-team/bin/install.js --claude --local）"
                }));
            }
            Err(e) => {
                log::warn!(
                    "GSDT install skipped (node/npx not available or error): {}",
                    e
                );
                let _ = app.emit("project-progress", serde_json::json!({
                    "project_id": project_id,
                    "step": "installing_gsd",
                    "message": "GSDT 安装跳过（node/npx 不可用），可稍后手动执行: npx gsdt@latest --claude --local"
                }));
            }
        }
    } else {
        log::info!(
            "gsdt_enabled=false: skipping GSDT install and any GSDT CLI invocation for this project"
        );
        let _ = app.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id,
                "step": "installing_gsd",
                "message": "未启用 GSDT，跳过安装"
            }),
        );
    }

    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} total_ms={}",
            project_id,
            timing_start.elapsed().as_millis()
        );
    }

    Ok(build_result.members_to_create)
}

/// Legacy Claude/Skill implementation retained temporarily for manual rollback/debugging.
/// Normal project creation has switched to `execute_project_team_via_code`.
/// Execute project team skill and parse members from output
pub async fn execute_project_team_skill(
    app: &AppHandle,
    project_id: String,
    project_name: String,
    project_description: String,
    workspace_path: String,
    existing_teamlead: Option<SelectedTeamlead>,
    existing_pm: Option<SelectedTeamlead>,
    gsdt_enabled: bool,
) -> Result<Vec<TeamMember>, String> {
    use std::fs;

    log::info!("Executing project team skill for: {}", project_name);
    let timing_start = Instant::now();

    // Emit progress: preparing
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "preparing",
            "message": "准备环境..."
        }),
    );

    // Emit progress: writing skill file
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "writing_skill",
            "message": "写入 Skill 文件..."
        }),
    );

    // 2. Install all runtime skills/commands used during project creation.
    let install_manifest = install_project_team_runtime_files(&workspace_path, gsdt_enabled)?;
    let install_label = format!("project_id={} create-project-team", project_id);
    log_project_team_runtime_installation(&install_label, &install_manifest)?;

    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} skill_files_ms={}",
            project_id,
            timing_start.elapsed().as_millis()
        );
    }
    let t_after_skill_files = Instant::now();

    // Emit progress: finding claude
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "finding_claude",
            "message": "查找 Claude..."
        }),
    );

    // 3. Find Claude binary and invoke the skill
    let claude_path = crate::claude_binary::find_claude_binary(app)?;

    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} find_claude_ms={}",
            project_id,
            t_after_skill_files.elapsed().as_millis()
        );
    }
    let t_before_claude_subprocess = Instant::now();

    // Build the skill invocation command
    let skill_invocation = format!(
        "\"/create-project-team \\\"{}\\\" \\\"{}\\\" \\\"{}\\\"\"",
        project_name, project_description, workspace_path
    );

    // Step 2: Execute the skill via claude CLI (directory + skills already created above)
    let mut cmd = create_command_with_env(&claude_path);
    cmd.kill_on_drop(true);
    cmd.arg("--print")
        .arg("--dangerously-skip-permissions")
        .arg(&skill_invocation)
        .current_dir(&workspace_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    log::info!("Executing Claude Code...");
    log::debug!(
        "Claude command: claude --print --dangerously-skip-permissions {}",
        skill_invocation
    );
    log::info!("Working directory: {}", workspace_path);

    // Emit initial progress: executing_claude (40%)
    let app_for_progress = app.clone();
    let project_id_for_progress = project_id.clone();
    let _ = app_for_progress.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id_for_progress,
            "step": "executing_claude",
            "message": "正在调用 Claude Code... (40%)"
        }),
    );

    // Spawn background task to send random progress updates while Claude is executing
    let app_for_random_progress = app.clone();
    let project_id_for_random = project_id.clone();
    let handle = tokio::task::spawn_blocking(move || {
        use rand::Rng;
        use std::time::Duration;

        let mut rng = rand::thread_rng();

        // Random number of progress updates: 5-10
        let num_updates = rng.gen_range(5..=10);
        log::info!(
            "[Random Progress] Will send {} progress updates",
            num_updates
        );

        for i in 1..=num_updates {
            // Wait for random duration (0.5s - 2s) between updates
            let wait_time = Duration::from_millis(rng.gen_range(500..2000));
            std::thread::sleep(wait_time);

            // Calculate progress: 40% -> 90%
            let progress = 40 + (i as f64 / num_updates as f64 * 50.0) as u32;
            let message = format!("正在调用 Claude Code... ({}%)", progress);

            log::info!(
                "[Random Progress] Emitting event with project_id: {}",
                project_id_for_random
            );
            let _ = app_for_random_progress.emit(
                "project-progress",
                serde_json::json!({
                    "project_id": project_id_for_random,
                    "step": "executing_claude",
                    "message": message
                }),
            );

            log::info!(
                "[Random Progress] Sent progress update {}/{}: {}%",
                i,
                num_updates,
                progress
            );
        }

        log::info!(
            "[Random Progress] Completed all {} progress updates",
            num_updates
        );
    });

    let claude_result = run_claude_command_with_logging(
        cmd,
        project_id.as_str(),
        "create-project-team",
        std::time::Duration::from_secs(120),
    )
    .await;
    let claude_subprocess_ms = t_before_claude_subprocess.elapsed().as_millis();
    let timed_out = matches!(&claude_result, Err(err) if err.contains("超时"));
    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} claude_subprocess_ms={} timed_out={}",
            project_id,
            claude_subprocess_ms,
            timed_out
        );
    }

    let (status, stdout, stderr_text) = match claude_result {
        Ok(output) => output,
        Err(e) => {
            handle.abort();
            return Err(e);
        }
    };

    // Wait for random progress task to finish
    let _ = handle.await;

    if let Some(unknown_skill) = detect_unknown_skill_message(&stdout, &stderr_text) {
        log::error!(
            "[project-team] Claude did not discover project skill: project_id={} msg={} create_skill={} generate_skill={}",
            project_id,
            unknown_skill,
            install_manifest.create_project_team_skill_path.display(),
            install_manifest.generate_teammate_skill_path.display()
        );
        return Err(format!(
            "Claude CLI 未识别项目命令：{}。请检查 `{}` 是否被当前 Claude 版本支持。",
            unknown_skill,
            install_manifest.create_project_team_skill_path.display()
        ));
    }

    if !status.success() {
        log::error!(
            "[project-team] Claude Code 非零退出: project_id={} exit={:?} stderr_len={} stderr_preview={}",
            project_id,
            status.code(),
            stderr_text.len(),
            truncate_for_user_message(&stderr_text, 700)
        );
        log::warn!(
            "[project-team] 非零退出后仍尝试从 stdout 解析团队 JSON: project_id={} stdout_len={} stdout_preview={}",
            project_id,
            stdout.len(),
            truncate_for_user_message(&stdout, 900)
        );
    } else if !stderr_text.trim().is_empty() {
        log::debug!(
            "[project-team] Claude Code stderr ({} chars, exit 0): {}",
            stderr_text.len(),
            truncate_for_user_message(&stderr_text, 400)
        );
    }

    let t_post_claude_start = Instant::now();
    log::info!(
        "[project-team] Claude stdout length: {} chars (project_id={})",
        stdout.len(),
        project_id
    );
    log::info!("[project-team] Claude stdout:\n{}", stdout);

    // Emit progress: parsing json
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "parsing_json",
            "message": "正在解析 JSON..."
        }),
    );

    // 4. Parse the config.json from output（或工作区/用户主目录下 .claude/teams 磁盘回退）。解析失败则返回 Err，由上层通知前端并中止。
    log::info!("Parsing JSON from Claude output...");
    let (mut members, config_path_from_skill) = parse_team_skill_output(
        &stdout,
        Some(&project_name),
        Some(project_id.as_str()),
        Some(workspace_path.as_str()),
    )
    .map_err(|parse_err| {
        log::error!(
            "[project-team] parse_team_skill_output failed: project_id={} claude_ok={} err={}",
            project_id,
            status.success(),
            parse_err
        );
        if !status.success() {
            let detail = stderr_text.trim();
            if detail.is_empty() {
                format!("创建团队失败：Claude 未成功执行。{}", parse_err)
            } else {
                format!(
                    "创建团队失败：Claude 未成功执行。{}（详情：{}）",
                    parse_err,
                    truncate_for_user_message(detail, 400)
                )
            }
        } else {
            format!("创建团队失败：{}", parse_err)
        }
    })?;

    log::info!(
        "Parsed {} team member(s) from skill output (before ensure_teamlead_and_pm)",
        members.len()
    );

    // 4b. Ensure both teamlead and pm exist (skill 可能只返回其一，此处补全)
    ensure_teamlead_and_pm(&mut members, &project_name, gsdt_enabled);
    log::info!("After ensure_teamlead_and_pm: {} members", members.len());

    // 5. If existing_teamlead is provided, replace lead agent's name, nickname, gender
    if let Some(ref teamlead) = existing_teamlead {
        log::info!(
            "Replacing lead agent with existing teamlead: {}",
            teamlead.name
        );
        for member in members.iter_mut() {
            if member.role_type == "teamlead" {
                member.name = teamlead.name.clone();
                member.nickname = teamlead.nickname.clone();
                member.gender = teamlead.gender.clone();
                // Also update agent_id to match the existing teamlead
                member.agent_id = format!("{}@{}", teamlead.name, project_name);
                log::info!(
                    "Lead agent replaced: name={}, nickname={}, gender={}",
                    member.name,
                    member.nickname.as_deref().unwrap_or(""),
                    member.gender.as_deref().unwrap_or("")
                );
                break;
            }
        }

        // 6. Update config.json file with replaced teamlead info
        if let Some(config_path_str) = config_path_from_skill.as_ref() {
            let config_path = std::path::Path::new(config_path_str);

            if config_path.exists() {
                log::info!("Updating config.json at: {:?}", config_path);

                // Re-read the existing config.json
                if let Ok(config_content) = fs::read_to_string(&config_path) {
                    if let Ok(mut config_json) =
                        serde_json::from_str::<serde_json::Value>(&config_content)
                    {
                        // Update leadAgentId
                        if let Some(lead_member) =
                            members.iter().find(|m| m.role_type == "teamlead")
                        {
                            if let Some(obj) = config_json.get_mut("leadAgentId") {
                                *obj = serde_json::Value::String(lead_member.agent_id.clone());
                            }

                            // Update members array
                            if let Some(members_arr) = config_json
                                .get_mut("members")
                                .and_then(|m| m.as_array_mut())
                            {
                                for m in members_arr {
                                    if let Some(agent_id) =
                                        m.get("agentId").and_then(|v| v.as_str())
                                    {
                                        if agent_id.contains(&project_name)
                                            || agent_id.contains("lead")
                                        {
                                            if let Some(obj) = m.as_object_mut() {
                                                obj.insert(
                                                    "agentId".to_string(),
                                                    serde_json::Value::String(
                                                        lead_member.agent_id.clone(),
                                                    ),
                                                );
                                                obj.insert(
                                                    "name".to_string(),
                                                    serde_json::Value::String(
                                                        lead_member.name.clone(),
                                                    ),
                                                );
                                                if let Some(nickname) = &lead_member.nickname {
                                                    obj.insert(
                                                        "nickname".to_string(),
                                                        serde_json::Value::String(nickname.clone()),
                                                    );
                                                }
                                                if let Some(gender) = &lead_member.gender {
                                                    obj.insert(
                                                        "gender".to_string(),
                                                        serde_json::Value::String(gender.clone()),
                                                    );
                                                }
                                                if let Some(prompt) = &lead_member.prompt {
                                                    obj.insert(
                                                        "prompt".to_string(),
                                                        serde_json::Value::String(prompt.clone()),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Write updated config.json
                            if let Ok(updated_content) = serde_json::to_string_pretty(&config_json)
                            {
                                if let Err(e) = fs::write(&config_path, updated_content) {
                                    log::error!("Failed to write config.json: {}", e);
                                } else {
                                    log::info!(
                                        "Successfully updated config.json with replaced teamlead info"
                                    );
                                }
                            }
                        }
                    }
                }
            } else {
                log::warn!("Config.json not found at: {:?}", config_path);
            }
        }
    }

    // 5b. If existing_pm is provided, replace PM member (same logic as teamlead)
    if let Some(ref pm) = existing_pm {
        log::info!("Replacing PM agent with existing pm: {}", pm.name);
        for member in members.iter_mut() {
            if member.role_type == "pm" {
                member.name = pm.name.clone();
                member.nickname = pm.nickname.clone();
                member.gender = pm.gender.clone();
                member.agent_id = format!("{}@{}", pm.name, project_name);
                log::info!(
                    "PM agent replaced: name={}, nickname={}, gender={}",
                    member.name,
                    member.nickname.as_deref().unwrap_or(""),
                    member.gender.as_deref().unwrap_or("")
                );
                break;
            }
        }

        // Update config.json with replaced PM info
        if let Some(config_path_str) = config_path_from_skill.as_ref() {
            let config_path = std::path::Path::new(config_path_str);
            if config_path.exists() {
                if let Ok(config_content) = fs::read_to_string(&config_path) {
                    if let Ok(mut config_json) =
                        serde_json::from_str::<serde_json::Value>(&config_content)
                    {
                        if let Some(pm_member) = members.iter().find(|m| m.role_type == "pm") {
                            if let Some(members_arr) = config_json
                                .get_mut("members")
                                .and_then(|m| m.as_array_mut())
                            {
                                for m in members_arr {
                                    if m.get("role_type").and_then(|v| v.as_str()) == Some("pm") {
                                        if let Some(obj) = m.as_object_mut() {
                                            obj.insert(
                                                "agentId".to_string(),
                                                serde_json::Value::String(
                                                    pm_member.agent_id.clone(),
                                                ),
                                            );
                                            obj.insert(
                                                "name".to_string(),
                                                serde_json::Value::String(pm_member.name.clone()),
                                            );
                                            if let Some(nickname) = &pm_member.nickname {
                                                obj.insert(
                                                    "nickname".to_string(),
                                                    serde_json::Value::String(nickname.clone()),
                                                );
                                            }
                                            if let Some(gender) = &pm_member.gender {
                                                obj.insert(
                                                    "gender".to_string(),
                                                    serde_json::Value::String(gender.clone()),
                                                );
                                            }
                                            if let Some(prompt) = &pm_member.prompt {
                                                obj.insert(
                                                    "prompt".to_string(),
                                                    serde_json::Value::String(prompt.clone()),
                                                );
                                            }
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        if let Ok(updated_content) = serde_json::to_string_pretty(&config_json) {
                            let _ = fs::write(&config_path, updated_content);
                            log::info!("Successfully updated config.json with replaced PM info");
                        }
                    }
                }
            }
        }
    }

    // 7. If existing_teamlead / existing_pm provided, filter out from members (reuse existing agents)
    if existing_teamlead.is_some() {
        let original_count = members.len();
        members.retain(|m| m.role_type != "teamlead");
        log::info!(
            "Filtered out teamlead member: {} -> {} members",
            original_count,
            members.len()
        );
    }
    if existing_pm.is_some() {
        let original_count = members.len();
        members.retain(|m| m.role_type != "pm");
        log::info!(
            "Filtered out pm member: {} -> {} members",
            original_count,
            members.len()
        );
    }

    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} parse_and_postprocess_ms={}",
            project_id,
            t_post_claude_start.elapsed().as_millis()
        );
    }

    // 8. When `gsdt_enabled`: auto-install GSDT only into `workspace_path` (same as DB `working_dir` / user-selected folder).
    //    When false: do not run install scripts, npx gsdt, or any other GSDT CLI — same flag gates middleware / gsdt-auto-start elsewhere.
    if gsdt_enabled {
        let t_gsdt_install = Instant::now();
        let cwd_resolved = std::path::Path::new(&workspace_path)
            .canonicalize()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| workspace_path.clone());
        log::info!(
            "GSDT install: target cwd = {} (user work_dir; Command::current_dir for install)",
            cwd_resolved
        );
        let _ = app.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id,
                "step": "installing_gsd",
                "message": "正在安装 GSDT (Get Shit Done Team)..."
            }),
        );
        let gsd_result = install_gsdt_in_workspace(app, &workspace_path);
        match gsd_result {
            Ok(ref out) if out.status.success() => {
                log::info!("GSDT installed successfully in {}", cwd_resolved);
            }
            Ok(ref out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                log::warn!(
                    "GSDT install failed (project creation succeeded): {}",
                    stderr
                );
                let _ = app.emit("project-progress", serde_json::json!({
                    "project_id": project_id,
                    "step": "installing_gsd",
                    "message": "GSDT 安装失败，可稍后在项目根手动执行: npx gsdt@latest --claude --local（或 node third/cli-tools/get-shit-done-team/bin/install.js --claude --local）"
                }));
            }
            Err(e) => {
                log::warn!(
                    "GSDT install skipped (node/npx not available or error): {}",
                    e
                );
                let _ = app.emit("project-progress", serde_json::json!({
                    "project_id": project_id,
                    "step": "installing_gsd",
                    "message": "GSDT 安装跳过（node/npx 不可用），可稍后手动执行: npx gsdt@latest --claude --local"
                }));
            }
        }
        if project_skill_timing_enabled() {
            log::info!(
                "[project-skill-timing] project_id={} gsdt_install_ms={}",
                project_id,
                t_gsdt_install.elapsed().as_millis()
            );
        }
    } else {
        log::info!(
            "gsdt_enabled=false: skipping GSDT install and any GSDT CLI invocation for this project"
        );
        let _ = app.emit(
            "project-progress",
            serde_json::json!({
                "project_id": project_id,
                "step": "installing_gsd",
                "message": "未启用 GSDT，跳过安装"
            }),
        );
    }

    if project_skill_timing_enabled() {
        log::info!(
            "[project-skill-timing] project_id={} total_ms={}",
            project_id,
            timing_start.elapsed().as_millis()
        );
    }

    Ok(members)
}

/// Ordered local `install.js` paths to try before `npx`.
/// - Tauri `Resource` bundle (`tauri.conf.json` → `gsdt/bin/install.js`)
/// - `VIBE_GSDT_INSTALL_JS` override
/// - **Debug builds**: repo `third/cli-tools/get-shit-done-team/bin/install.js` (dev 时 Resource 常未就绪，避免误走 npm)
fn gsdt_install_js_candidates(app: &AppHandle) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut push_if_file = |p: PathBuf| {
        let p = p.canonicalize().unwrap_or(p);
        if p.is_file() && !candidates.iter().any(|e| e == &p) {
            candidates.push(p);
        }
    };

    if let Ok(p) = app
        .path()
        .resolve("gsdt/bin/install.js", BaseDirectory::Resource)
    {
        push_if_file(p);
    }

    if let Ok(v) = std::env::var("VIBE_GSDT_INSTALL_JS") {
        push_if_file(PathBuf::from(v.trim()));
    }

    #[cfg(debug_assertions)]
    {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("third/cli-tools/get-shit-done-team/bin/install.js");
        push_if_file(dev);
    }

    candidates
}

/// Install GSDT into `workspace_path` (writes under `./.claude/` when `--local`).
/// 1) Prefer local `install.js` (bundled resources → env → debug repo tree)
/// 2) Last resort: `npx gsdt@latest --claude --local`（npm 无包或离线时会失败）
fn install_gsdt_in_workspace(
    app: &AppHandle,
    workspace_path: &str,
) -> std::io::Result<std::process::Output> {
    use std::process::{Command, Stdio};

    let candidates = gsdt_install_js_candidates(app);
    if candidates.is_empty() {
        log::info!(
            "GSDT install: no local install.js (Resource / VIBE_GSDT_INSTALL_JS{}); will try npx",
            if cfg!(debug_assertions) {
                " / dev repo"
            } else {
                ""
            }
        );
    }

    for bundled in candidates {
        log::info!("GSDT install: trying local install.js at {:?}", bundled);
        match Command::new("node")
            .arg(&bundled)
            .args(["--claude", "--local"])
            .current_dir(workspace_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(out) if out.status.success() => return Ok(out),
            Ok(out) => {
                log::warn!(
                    "local GSDT install.js failed (exit {:?}): {}",
                    out.status.code(),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(e) => {
                log::warn!("failed to run local install.js with node: {}", e);
            }
        }
    }

    log::info!("GSDT install: falling back to npx gsdt@latest");
    Command::new("npx")
        .args(["gsdt@latest", "--claude", "--local"])
        .current_dir(workspace_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
}

/// Ensure members list contains both a teamlead and a pm; add default member if missing.
/// 补全时使用随机英文名+性别，与 skill 行为一致；PM 与 Team Lead 不同名。
fn ensure_teamlead_and_pm(members: &mut Vec<TeamMember>, project_name: &str, gsdt_enabled: bool) {
    let has_teamlead = members.iter().any(|m| m.role_type == "teamlead");
    let has_pm = members.iter().any(|m| m.role_type == "pm");

    if !has_teamlead {
        let name = random_english_name(None);
        log::info!(
            "No teamlead in skill output, adding default Team Lead '{}' for project {}",
            name.en,
            project_name
        );
        members.insert(
            0,
            TeamMember {
                agent_id: format!("{}@{}", name.en, project_name),
                name: name.en.clone(),
                nickname: Some(name.zh.clone()),
                gender: Some(name.gender.clone()),
                agent_type: "general-purpose".to_string(),
                model: Some("sonnet".to_string()),
                prompt: Some(teamlead_role_prompt(gsdt_enabled)),
                color: Some(get_random_color()),
                cwd: None,
                role_type: "teamlead".to_string(),
            },
        );
    }
    if !has_pm {
        let used_names: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
        let name = loop {
            let n = random_english_name(None);
            if !used_names.contains(&n.en.as_str()) {
                break n;
            }
        };
        log::info!(
            "No PM in skill output, adding default PM '{}' for project {}",
            name.en,
            project_name
        );
        members.push(TeamMember {
            agent_id: format!("{}@{}", name.en, project_name),
            name: name.en.clone(),
            nickname: Some(name.zh.clone()),
            gender: Some(name.gender.clone()),
            agent_type: "general-purpose".to_string(),
            model: Some("sonnet".to_string()),
            prompt: Some(pm_role_prompt(gsdt_enabled)),
            color: Some(get_random_color()),
            cwd: None,
            role_type: "pm".to_string(),
        });
    }
}

/// Parse team config JSON from Claude stdout and optional disk fallback
/// (`<workspace>/.claude/teams` 优先，其次 `~/.claude/teams` 兼容旧路径）。
fn parse_team_skill_output(
    output: &str,
    project_name: Option<&str>,
    project_id_for_log: Option<&str>,
    workspace_path: Option<&str>,
) -> Result<(Vec<TeamMember>, Option<String>), String> {
    let pid = project_id_for_log.unwrap_or("-");
    log::debug!(
        "[project-team] Searching for JSON in skill output (project_id={} stdout_len={})",
        pid,
        output.len()
    );

    let from_stdout = try_extract_valid_team_json(output);
    let from_disk = project_name.and_then(|pn| {
        let disk = try_read_team_config_json_for_project(pn, workspace_path);
        if disk.is_none() {
            log::debug!(
                "[project-team] No **/.claude/teams/**/config.json matched project name {:?} (project_id={})",
                pn,
                pid
            );
        }
        disk
    });

    let json_str = match (from_stdout, from_disk) {
        (Some(s), _) => {
            log::info!(
                "[project-team] Using team JSON from Claude stdout (project_id={} json_len={})",
                pid,
                s.len()
            );
            s
        }
        (None, Some(s)) => {
            log::info!(
                "[project-team] No usable team JSON in stdout; using disk fallback **/.claude/teams/**/config.json (project_id={} name_match={:?} json_len={})",
                pid,
                project_name,
                s.len()
            );
            s
        }
        (None, None) => {
            log::error!(
                "[project-team] No JSON in stdout and no disk fallback (project_id={} project_name_for_disk={:?} stdout_len={})",
                pid,
                project_name,
                output.len()
            );
            return Err("Could not find JSON in skill output".to_string());
        }
    };

    log::debug!(
        "[project-team] Extracted JSON blob length: {} chars (project_id={})",
        json_str.len(),
        pid
    );

    let parsed: serde_json::Value = parse_team_json_value_flex(&json_str).map_err(|e| {
        log::error!(
            "[project-team] JSON parse failed (strict + string repair): project_id={} err={} json_preview={}",
            pid,
            e,
            truncate_for_user_message(&json_str, 500)
        );
        format!("Failed to parse JSON: {}", e)
    })?;

    log::debug!(
        "[project-team] JSON root parsed OK (project_id={} top_level_keys={:?})",
        pid,
        parsed
            .as_object()
            .map(|o| o.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_else(|| vec!["<non-object>".to_string()])
    );

    let config_path = parsed
        .get("configPath")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let members = team_members_from_parsed_json(&parsed, pid)?;
    Ok((members, config_path))
}

/// Parse team members from skill output (tests: pass `project_name: None` to skip disk fallback).
fn parse_team_members_from_output(
    output: &str,
    project_name: Option<&str>,
    workspace_path: Option<&str>,
) -> Result<Vec<TeamMember>, String> {
    parse_team_skill_output(output, project_name, None, workspace_path).map(|(m, _)| m)
}

/// Build [`TeamMember`] list from skill/config JSON (`leadAgentId` + `members` array).
fn team_members_from_parsed_json(
    parsed: &serde_json::Value,
    project_id_for_log: &str,
) -> Result<Vec<TeamMember>, String> {
    let top_keys: Vec<String> = parsed
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_else(|| vec!["<root not an object>".to_string()]);

    let lead_agent_id = parsed
        .get("leadAgentId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    log::debug!(
        "[project-team] leadAgentId={:?} (project_id={} top_level_keys={:?})",
        if lead_agent_id.is_empty() {
            None::<&str>
        } else {
            Some(lead_agent_id.as_str())
        },
        project_id_for_log,
        top_keys
    );

    let members_array = match parsed.get("members") {
        Some(v) if v.is_array() => v.as_array().expect("is_array checked"),
        Some(v) => {
            log::error!(
                "[project-team] JSON has 'members' but it is not an array (project_id={} type_hint={} preview={})",
                project_id_for_log,
                match v {
                    serde_json::Value::Null => "null",
                    serde_json::Value::Bool(_) => "bool",
                    serde_json::Value::Number(_) => "number",
                    serde_json::Value::String(_) => "string",
                    serde_json::Value::Array(_) => "array",
                    serde_json::Value::Object(_) => "object",
                },
                truncate_for_user_message(&v.to_string(), 400)
            );
            return Err("No members array in JSON".to_string());
        }
        None => {
            log::error!(
                "[project-team] JSON missing 'members' key (project_id={} top_level_keys={:?} leadAgentId_present={})",
                project_id_for_log,
                top_keys,
                parsed.get("leadAgentId").is_some()
            );
            return Err("No members array in JSON".to_string());
        }
    };

    log::debug!(
        "[project-team] Found {} entries in members[] (project_id={})",
        members_array.len(),
        project_id_for_log
    );

    let mut members = Vec::new();
    for m in members_array {
        let agent_id = m
            .get("agentId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // Prefer role_type / roleType from JSON when present; else infer: teamlead if agentId == leadAgentId, else teammate
        let role_type = m
            .get("role_type")
            .or_else(|| m.get("roleType"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if agent_id == lead_agent_id {
                    "teamlead"
                } else {
                    "teammate"
                }
            });
        let name = m
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let nickname = m
            .get("nickname")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let gender = m
            .get("gender")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let agent_type = m
            .get("agentType")
            .and_then(|v| v.as_str())
            .unwrap_or("general-purpose")
            .to_string();
        let model = m
            .get("model")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let prompt = m
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let color = m
            .get("color")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let cwd = m.get("cwd").and_then(|v| v.as_str()).map(|s| s.to_string());

        members.push(TeamMember {
            agent_id,
            name,
            nickname,
            gender,
            agent_type,
            model,
            prompt,
            color,
            cwd,
            role_type: role_type.to_string(),
        });
    }

    Ok(members)
}

/// Scan `teams_dir/*/config.json` where top-level `name` matches `project_name` (collects into `candidates`).
fn push_matching_team_configs(
    teams_dir: &std::path::Path,
    project_name: &str,
    candidates: &mut Vec<(std::time::SystemTime, String)>,
) {
    let rd = match std::fs::read_dir(teams_dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let path = entry.path().join("config.json");
        if !path.is_file() {
            continue;
        }
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let v: serde_json::Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if v.get("name").and_then(|n| n.as_str()) != Some(project_name) {
            continue;
        }
        let Some(mtime) = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
        else {
            continue;
        };
        candidates.push((mtime, content));
    }
}

/// Read `<workspace>/.claude/teams/*/config.json` and `~/.claude/teams/*/config.json` where top-level `name`
/// matches `project_name` (newest mtime wins across all locations).
fn try_read_team_config_json_for_project(
    project_name: &str,
    workspace_path: Option<&str>,
) -> Option<String> {
    let mut candidates: Vec<(std::time::SystemTime, String)> = Vec::new();

    if let Some(ws) = workspace_path {
        let teams_dir = std::path::Path::new(ws).join(".claude").join("teams");
        push_matching_team_configs(&teams_dir, project_name, &mut candidates);
    }

    if let Some(home) = dirs::home_dir() {
        let teams_dir = home.join(".claude").join("teams");
        push_matching_team_configs(&teams_dir, project_name, &mut candidates);
    }

    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by_key(|(t, _)| *t);
    candidates.pop().map(|(_, c)| c)
}

/// Escape raw U+0000–U+001F inside JSON double-quoted strings. LLMs often emit literal newlines in `prompt` fields, which is invalid JSON.
fn repair_json_unescaped_controls_in_strings(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    let mut in_string = false;
    let mut escape = false;
    for ch in input.chars() {
        if escape {
            out.push(ch);
            escape = false;
            continue;
        }
        if in_string {
            match ch {
                '\\' => {
                    out.push('\\');
                    escape = true;
                }
                '"' => {
                    out.push('"');
                    in_string = false;
                }
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    use std::fmt::Write;
                    let _ = write!(&mut out, "\\u{:04x}", c as u32);
                }
                c => out.push(c),
            }
        } else if ch == '"' {
            in_string = true;
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out
}

/// Return a string that parses as JSON, applying [`repair_json_unescaped_controls_in_strings`] when needed.
fn normalize_team_json_string(s: &str) -> Option<String> {
    if serde_json::from_str::<serde_json::Value>(s).is_ok() {
        return Some(s.to_string());
    }
    let repaired = repair_json_unescaped_controls_in_strings(s);
    serde_json::from_str::<serde_json::Value>(&repaired)
        .ok()
        .map(|_| repaired)
}

/// Parse JSON; if strict parse fails, try repairing unescaped controls inside strings (common LLM mistake).
fn parse_team_json_value_flex(json_str: &str) -> Result<serde_json::Value, serde_json::Error> {
    match serde_json::from_str(json_str) {
        Ok(v) => Ok(v),
        Err(e1) => {
            let repaired = repair_json_unescaped_controls_in_strings(json_str);
            match serde_json::from_str(&repaired) {
                Ok(v) => Ok(v),
                Err(e2) => {
                    log::debug!(
                        "[project-team] JSON parse failed (strict then repair): strict={} repair={}",
                        e1,
                        e2
                    );
                    Err(e2)
                }
            }
        }
    }
}

/// Extract balanced `{`…`}` from `start` (must point at `{`), respecting `"` strings and backslash escapes.
fn extract_balanced_json_object_from(output: &str, start: usize) -> Option<&str> {
    let bytes = output.as_bytes();
    if start >= bytes.len() || bytes[start] != b'{' {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    for i in start..bytes.len() {
        let b = bytes[i];
        if in_string {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'"' {
            in_string = true;
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(&output[start..=i]);
            }
        }
    }
    None
}

/// First JSON object in stdout (markdown ```json fences preferred). `members` is validated later.
fn try_extract_valid_team_json(output: &str) -> Option<String> {
    if let Some(s) = extract_team_json_from_markdown_fences(output) {
        log::debug!(
            "[project-team] Extracted JSON from markdown code fence ({} chars)",
            s.len()
        );
        return Some(s);
    }
    let mut search = output;
    while let Some(rel) = search.find('{') {
        let abs_start = output.len() - search.len() + rel;
        if let Some(slice) = extract_balanced_json_object_from(output, abs_start) {
            if let Some(norm) = normalize_team_json_string(slice) {
                // Validate this JSON has a "members" array before accepting it.
                // This prevents returning a partial member object when the outer
                // object has not yet been fully consumed.
                if has_members_array(norm.as_str()) {
                    log::debug!(
                        "[project-team] Extracted JSON from balanced `{{`..`}}` at offset {} ({} chars; stdout total {} chars) - validated with members array",
                        abs_start,
                        slice.len(),
                        output.len()
                    );
                    return Some(norm);
                }
                log::debug!(
                    "[project-team] Balanced JSON at offset {} has no members array (slice_len={}), skipping ahead",
                    abs_start,
                    slice.len()
                );
                // Skip past this slice entirely so we don't re-process the same chars
                let slice_end = abs_start + slice.len();
                if slice_end >= output.len() {
                    break;
                }
                search = &output[slice_end..];
                continue;
            }
            log::debug!(
                "[project-team] Balanced JSON object at offset {} still did not parse (slice_len={})",
                abs_start,
                slice.len()
            );
        }
        search = &search[rel + 1..];
        if search.is_empty() {
            break;
        }
    }
    log::debug!(
        "[project-team] No parseable JSON object with members array in stdout (len={})",
        output.len()
    );
    None
}

/// Returns true if the given JSON string contains a "members" array.
fn has_members_array(json_str: &str) -> bool {
    // Quick check: look for '"members"' followed by '[' before any closing ']' that
    // would indicate an empty or closed array. This avoids full parsing for performance.
    if let Some(mi) = json_str.find("\"members\"") {
        // Find the ':' after "members"
        if let Some(colon) = json_str[mi..].find(':') {
            // Look ahead for '[' within the next 10 chars (handles whitespace)
            let start = mi + colon + 1;
            let end = (start + 10).min(json_str.len());
            let candidate = &json_str[start..end];
            if candidate.trim().starts_with('[') {
                return true;
            }
        }
    }
    false
}

fn extract_team_json_from_markdown_fences(output: &str) -> Option<String> {
    let mut search = output;
    while let Some(idx) = search.find("```") {
        let after_ticks = &search[idx + 3..];
        let nl = after_ticks.find('\n')?;
        let lang_line = after_ticks[..nl].trim();
        let after_nl = &after_ticks[nl + 1..];
        let close_rel = after_nl.find("```")?;
        let body = after_nl[..close_rel].trim();
        let rest = &after_nl[close_rel + 3..];
        if (lang_line.eq_ignore_ascii_case("json") || lang_line.is_empty()) && body.starts_with('{')
        {
            if let Some(norm) = normalize_team_json_string(body) {
                return Some(norm);
            }
        }
        search = rest;
    }
    None
}

/// Legacy helper: first `{` through matching `}` (balanced); used by tests and simple cases.
fn find_json_brace_slice(output: &str) -> Option<&str> {
    let start = output.find('{')?;
    extract_balanced_json_object_from(output, start)
}

/// Find JSON object in output string (first `{` through last `}`); used by tests and simple cases.
fn find_json_in_output(output: &str) -> Option<&str> {
    find_json_brace_slice(output)
}

// ============================================================
// Preset Projects
// ============================================================

/// Preset project member definition (matches JSON config)
#[derive(Debug, Serialize, Deserialize, Clone)]
struct PresetMember {
    key: String,
    name: String,
    role_type: String,
    prompt_template: String,
    model: String,
    #[serde(default)]
    is_lead: bool,
    color: Option<String>,
}

/// Preset project variant (e.g. "standard" 7-person, "lite" 4-person)
#[derive(Debug, Serialize, Deserialize, Clone)]
struct PresetVariant {
    id: String,
    name: String,
    description: String,
    member_keys: Vec<String>,
}

/// Preset project definition (matches JSON config)
#[derive(Debug, Serialize, Deserialize, Clone)]
struct PresetProjectConfig {
    id: String,
    name: String,
    description: String,
    icon: String,
    gsdt_enabled: bool,
    #[serde(default)]
    variants: Vec<PresetVariant>,
    members: Vec<PresetMember>,
    skills: Vec<String>,
}

/// Variant info returned to frontend
#[derive(Debug, Serialize, Deserialize)]
pub struct PresetVariantInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub member_count: usize,
    pub member_roles: Vec<String>,
}

/// Preset project info returned to frontend
#[derive(Debug, Serialize, Deserialize)]
pub struct PresetProjectInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub member_count: usize,
    pub member_roles: Vec<String>,
    pub variants: Vec<PresetVariantInfo>,
}

/// List available preset project templates
#[tauri::command]
pub async fn storage_list_preset_projects() -> Result<Vec<PresetProjectInfo>, String> {
    let preset_jsons: Vec<&str> = vec![
        include_str!("templates/preset-projects/review-analysis-group.json"),
        include_str!("templates/preset-projects/market-analysis-group.json"),
        include_str!("templates/preset-projects/startup-evaluation-group.json"),
    ];

    let mut results = Vec::new();
    for json_str in preset_jsons {
        let config: PresetProjectConfig = serde_json::from_str(json_str)
            .map_err(|e| format!("Failed to parse preset config: {}", e))?;

        let variants: Vec<PresetVariantInfo> = config
            .variants
            .iter()
            .map(|v| {
                let variant_members: Vec<&PresetMember> = config
                    .members
                    .iter()
                    .filter(|m| v.member_keys.contains(&m.key))
                    .collect();
                PresetVariantInfo {
                    id: v.id.clone(),
                    name: v.name.clone(),
                    description: v.description.clone(),
                    member_count: variant_members.len(),
                    member_roles: variant_members.iter().map(|m| m.name.clone()).collect(),
                }
            })
            .collect();

        let default_variant = variants.first();
        let member_count = default_variant
            .map(|v| v.member_count)
            .unwrap_or(config.members.len());
        let member_roles = default_variant
            .map(|v| v.member_roles.clone())
            .unwrap_or_else(|| config.members.iter().map(|m| m.name.clone()).collect());

        results.push(PresetProjectInfo {
            id: config.id,
            name: config.name,
            description: config.description,
            icon: config.icon,
            member_count,
            member_roles,
            variants,
        });
    }

    Ok(results)
}

/// Create a project from a preset template (no Claude invocation, instant)
#[tauri::command]
pub async fn storage_create_preset_project(
    db: State<'_, AgentDb>,
    app: AppHandle,
    preset_id: String,
    project_name: String,
    work_dir: String,
    variant: Option<String>,
) -> Result<CreateProjectResult, String> {
    log::info!("[PRESET] ====== PRESET PROJECT CREATION START ======");
    log::info!(
        "[PRESET] preset_id={}, project_name={}, variant={:?}, work_dir={}",
        preset_id,
        project_name,
        variant,
        work_dir
    );

    let mut config: PresetProjectConfig = match preset_id.as_str() {
        "review-analysis-group" => serde_json::from_str(include_str!(
            "templates/preset-projects/review-analysis-group.json"
        ))
        .map_err(|e| format!("Failed to parse preset config: {}", e))?,
        "market-analysis-group" => serde_json::from_str(include_str!(
            "templates/preset-projects/market-analysis-group.json"
        ))
        .map_err(|e| format!("Failed to parse preset config: {}", e))?,
        "startup-evaluation-group" => serde_json::from_str(include_str!(
            "templates/preset-projects/startup-evaluation-group.json"
        ))
        .map_err(|e| format!("Failed to parse preset config: {}", e))?,
        _ => return Err(format!("Unknown preset_id: {}", preset_id)),
    };

    // Filter members based on selected variant
    if let Some(ref variant_id) = variant {
        if let Some(v) = config.variants.iter().find(|v| &v.id == variant_id) {
            let keys = &v.member_keys;
            config.members.retain(|m| keys.contains(&m.key));
            log::info!(
                "[PRESET] variant={}, members filtered to {}: {:?}",
                variant_id,
                config.members.len(),
                config.members.iter().map(|m| &m.name).collect::<Vec<_>>()
            );
        }
    }

    let project_id = Uuid::new_v4().to_string();
    let workspace_id = Uuid::new_v4().to_string();

    // 1. Insert project + workspace
    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;
        let display_name = if project_name.trim().is_empty() {
            &config.name
        } else {
            &project_name
        };
        conn.execute(
            "INSERT INTO projects (id, name, project_code, description, working_dir, prompt, initializing, gsdt_enabled, preset_id, created_at, updated_at)
             VALUES (?1, ?2, NULL, ?3, ?4, NULL, 0, ?5, ?6, datetime('now'), datetime('now'))",
            params![
                project_id,
                display_name,
                config.description,
                work_dir,
                if config.gsdt_enabled { 1i32 } else { 0 },
                config.id,
            ],
        ).map_err(|e| format!("创建项目失败: {}", e))?;

        conn.execute(
            "INSERT INTO workspaces (id, name, path, created_at, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
            params![workspace_id, display_name, work_dir],
        )
        .map_err(|e| format!("创建工作空间失败: {}", e))?;
    }

    // 2. Ensure workspace directories exist
    let work_dir_path = std::path::Path::new(&work_dir);
    if work_dir_path.exists() && work_dir_path.is_dir() {
        let workspace_dir = work_dir_path.join(".vibe-team-workspace");
        let docs_dir = workspace_dir.join("docs");
        let _ = std::fs::create_dir_all(&docs_dir);
    }

    // 3. Create agents from preset config (no Claude needed)
    let mut used_names: Vec<String> = Vec::new();
    let mut created_members: Vec<TeamMember> = Vec::new();

    {
        let conn = db.0.lock().map_err(|e| e.to_string())?;

        for member_config in &config.members {
            let name = loop {
                let n = random_english_name(None);
                if !used_names.contains(&n.en) {
                    break n;
                }
            };
            used_names.push(name.en.clone());

            let agent_id = Uuid::new_v4().to_string();
            let color = member_config.color.clone().unwrap_or_else(get_random_color);

            let prompt_content = match member_config.prompt_template.as_str() {
                // 开发评审组
                "review-lead.md" => include_str!("templates/analyser-role-prompts/review-lead.md"),
                "product-planner.md" => {
                    include_str!("templates/analyser-role-prompts/product-planner.md")
                }
                "requirements-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/requirements-analyst.md")
                }
                "tech-architect.md" => {
                    include_str!("templates/analyser-role-prompts/tech-architect.md")
                }
                "ux-expert.md" => include_str!("templates/analyser-role-prompts/ux-expert.md"),
                "risk-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/risk-analyst.md")
                }
                "devils-advocate.md" => {
                    include_str!("templates/analyser-role-prompts/devils-advocate.md")
                }
                "business-market-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/business-market-analyst.md")
                }
                // 市场分析组
                "market-review-lead.md" => {
                    include_str!("templates/analyser-role-prompts/market-review-lead.md")
                }
                "market-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/market-analyst.md")
                }
                "business-strategist.md" => {
                    include_str!("templates/analyser-role-prompts/business-strategist.md")
                }
                "user-researcher.md" => {
                    include_str!("templates/analyser-role-prompts/user-researcher.md")
                }
                "competitor-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/competitor-analyst.md")
                }
                "market-risk-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/market-risk-analyst.md")
                }
                "market-devils-advocate.md" => {
                    include_str!("templates/analyser-role-prompts/market-devils-advocate.md")
                }
                // 创业评估组
                "startup-review-lead.md" => {
                    include_str!("templates/analyser-role-prompts/startup-review-lead.md")
                }
                "investment-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/investment-analyst.md")
                }
                "financial-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/financial-analyst.md")
                }
                "tech-advisor.md" => {
                    include_str!("templates/analyser-role-prompts/tech-advisor.md")
                }
                "startup-risk-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/startup-risk-analyst.md")
                }
                "startup-devils-advocate.md" => {
                    include_str!("templates/analyser-role-prompts/startup-devils-advocate.md")
                }
                // 兼容旧字段（已重命名）
                "business-analyst.md" => {
                    include_str!("templates/analyser-role-prompts/product-planner.md")
                }
                "market-researcher.md" => {
                    include_str!("templates/analyser-role-prompts/requirements-analyst.md")
                }
                other => return Err(format!("Unknown prompt template: {}", other)),
            };

            conn.execute(
                "INSERT INTO agents (id, name, icon, color, nickname, gender, agent_type, system_prompt, model, role_type, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, datetime('now'), datetime('now'))",
                params![
                    agent_id,
                    name.en,
                    color,
                    color,
                    name.zh,
                    name.gender,
                    "general-purpose",
                    prompt_content,
                    member_config.model,
                    member_config.role_type,
                ],
            ).map_err(|e| format!("创建 agent 失败: {}", e))?;

            let project_agent_id = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO project_agents (id, project_id, agent_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, datetime('now'), datetime('now'))",
                params![project_agent_id, project_id, agent_id],
            )
            .map_err(|e| format!("创建 project_agent 失败: {}", e))?;

            log::info!(
                "[PRESET] agent_created: name={} ({}), role={}",
                name.en,
                member_config.name,
                member_config.role_type
            );

            created_members.push(TeamMember {
                agent_id: agent_id.clone(),
                name: name.en.clone(),
                nickname: Some(name.zh.clone()),
                gender: Some(name.gender.clone()),
                agent_type: "general-purpose".to_string(),
                model: Some(member_config.model.clone()),
                prompt: Some(prompt_content.to_string()),
                color: Some(color),
                cwd: None,
                role_type: member_config.role_type.clone(),
            });
        }
    }

    // 4. Install skills
    let workspace_path = std::path::Path::new(&work_dir);
    for skill_name in &config.skills {
        let skill_dir = workspace_path
            .join(".claude")
            .join("skills")
            .join(skill_name);
        std::fs::create_dir_all(&skill_dir)
            .map_err(|e| format!("Failed to create skill dir {}: {}", skill_name, e))?;

        match skill_name.as_str() {
            "agent-team-comms" => {
                std::fs::write(
                    skill_dir.join("SKILL.md"),
                    include_str!("templates/agent-team-comms/SKILL.md"),
                )
                .map_err(|e| format!("Failed to write agent-team-comms SKILL.md: {}", e))?;
                std::fs::write(
                    skill_dir.join("examples.md"),
                    include_str!("templates/agent-team-comms/examples.md"),
                )
                .map_err(|e| format!("Failed to write examples.md: {}", e))?;
                std::fs::write(
                    skill_dir.join("team-roles.md"),
                    include_str!("templates/agent-team-comms/team-roles.md"),
                )
                .map_err(|e| format!("Failed to write team-roles.md: {}", e))?;
                std::fs::write(
                    skill_dir.join("git-workflow.md"),
                    include_str!("templates/agent-team-comms/git-workflow.md"),
                )
                .map_err(|e| format!("Failed to write git-workflow.md: {}", e))?;
            }
            "message-humanizer" => {
                std::fs::write(
                    skill_dir.join("SKILL.md"),
                    include_str!("templates/message-humanizer/SKILL.md"),
                )
                .map_err(|e| format!("Failed to write message-humanizer SKILL.md: {}", e))?;
            }
            other => {
                log::warn!("[PRESET] Unknown skill: {}, skipping", other);
            }
        }
        log::info!("[PRESET] skill installed: {}", skill_name);
    }

    // 5. Emit completion
    let _ = app.emit(
        "project-progress",
        serde_json::json!({
            "project_id": project_id,
            "step": "completed",
            "message": "完成！"
        }),
    );
    let _ = app.emit("project-initialized", &project_id);

    log::info!(
        "[PRESET] ====== PRESET PROJECT CREATION END ====== project_id={}, {} agents created",
        project_id,
        created_members.len()
    );

    Ok(CreateProjectResult {
        project_id,
        workspace_id,
        members: created_members,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造 skill 输出的 JSON 格式（与 create-project-team skill 约定一致）
    fn sample_skill_output_json() -> String {
        // 使用转义字符串避免 raw string 中 \" 与 \"# 的结束符歧义
        "{\"leadAgentId\":\"lead@proj\",\"configPath\":\"/tmp/.claude/config.json\",\"members\":[{\"agentId\":\"lead@proj\",\"name\":\"Tech Lead\",\"nickname\":\"Lead\",\"gender\":\"male\",\"agentType\":\"general-purpose\",\"model\":\"sonnet\",\"prompt\":\"You are a tech lead.\",\"color\":\"#3B82F6\",\"role_type\":\"teamlead\"},{\"agentId\":\"dev@proj\",\"name\":\"Backend Dev\",\"nickname\":\"Dev\",\"gender\":\"male\",\"agentType\":\"general-purpose\",\"model\":\"sonnet\",\"prompt\":\"You are a backend developer.\",\"color\":\"#10B981\",\"role_type\":\"teammate\"}]}".to_string()
    }

    #[test]
    fn test_find_json_in_output() {
        let prefix = "some log line\n";
        let suffix = "\nmore logs";
        let json = sample_skill_output_json();
        let output = format!("{}{}{}", prefix, json, suffix);
        let found = find_json_in_output(&output);
        assert!(found.is_some(), "Should find JSON in output");
        let s = found.unwrap();
        assert!(s.contains("\"leadAgentId\""));
        assert!(s.contains("\"members\""));
    }

    #[test]
    fn test_find_json_in_output_no_json() {
        let output = "no json here at all";
        assert!(find_json_in_output(output).is_none());
    }

    #[test]
    fn test_parse_team_members_from_output_markdown_fence() {
        let json = sample_skill_output_json();
        let output = format!("团队创建成功。\n```json\n{}\n```\n", json);
        let members =
            parse_team_members_from_output(&output, None, None).expect("parse should succeed");
        assert_eq!(members.len(), 2);
    }

    #[test]
    fn test_parse_team_members_from_output() {
        let json = sample_skill_output_json();
        let output = format!("log line\n{}\nend", json);
        let members =
            parse_team_members_from_output(&output, None, None).expect("parse should succeed");
        assert_eq!(members.len(), 2);

        let lead = &members[0];
        assert_eq!(lead.name, "Tech Lead");
        assert_eq!(lead.agent_id, "lead@proj");
        assert_eq!(lead.role_type, "teamlead");
        assert_eq!(lead.nickname.as_deref(), Some("Lead"));
        assert_eq!(lead.model.as_deref(), Some("sonnet"));

        let dev = &members[1];
        assert_eq!(dev.name, "Backend Dev");
        assert_eq!(dev.agent_id, "dev@proj");
        assert_eq!(dev.role_type, "teammate");
    }

    #[test]
    fn test_parse_team_members_from_output_infers_role_from_lead_agent_id() {
        // 无 role_type 时根据 leadAgentId 推断
        let json = r#"{
            "leadAgentId": "only-lead",
            "members": [
                { "agentId": "only-lead", "name": "Lead" },
                { "agentId": "other", "name": "Other" }
            ]
        }"#;
        let members =
            parse_team_members_from_output(json, None, None).expect("parse should succeed");
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].role_type, "teamlead");
        assert_eq!(members[1].role_type, "teammate");
    }

    #[test]
    fn test_parse_team_members_from_output_no_members_array() {
        let json = r#"{"leadAgentId": "x"}"#;
        let err = parse_team_members_from_output(json, None, None).unwrap_err();
        // `try_extract_valid_team_json` 只接受含 `members` 数组的对象；无数组时可能无法从 stdout 提取任何 JSON。
        assert!(
            err.contains("members")
                || err.contains("No members")
                || err.contains("Could not find JSON"),
            "unexpected err: {err}"
        );
    }

    #[test]
    fn test_parse_team_members_from_output_invalid_json() {
        let output = "not json at all { broken";
        assert!(parse_team_members_from_output(output, None, None).is_err());
    }

    /// LLM 常在 prompt 字符串里输出未转义的换行，严格 JSON 会失败；应通过 repair 解析。
    #[test]
    fn test_parse_team_members_from_output_unescaped_newline_in_prompt_string() {
        let json = r#"{
            "leadAgentId": "a@p",
            "members": [
                {
                    "agentId": "a@p",
                    "name": "A",
                    "prompt": "line1
line2",
                    "role_type": "teamlead"
                }
            ]
        }"#;
        let members = parse_team_members_from_output(json, None, None)
            .expect("repair should fix newline in string");
        assert_eq!(members.len(), 1);
        assert!(members[0].prompt.as_deref().unwrap().contains("line1"));
    }

    /// 首个 `{` 不是 JSON 起点时，应跳过并找到后面的对象。
    #[test]
    fn test_parse_team_members_skips_stray_brace_before_real_json() {
        let json = r#"not json { x
{"leadAgentId":"only@p","members":[{"agentId":"only@p","name":"L","role_type":"teamlead"}]}"#;
        let members = parse_team_members_from_output(json, None, None).expect("parse");
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].name, "L");
    }

    /// JSON 之后若还有 `}`，不能用 first-last 切片；平衡括号应只取第一个对象。
    #[test]
    fn test_parse_team_members_balanced_stops_at_first_object() {
        let json = r#"{"leadAgentId":"x@p","members":[{"agentId":"x@p","name":"X","role_type":"teamlead"}]}
}"#;
        let members = parse_team_members_from_output(json, None, None).expect("parse");
        assert_eq!(members.len(), 1);
    }

    #[test]
    fn test_ensure_teamlead_and_pm_adds_pm_when_only_teamlead() {
        let mut members = vec![TeamMember {
            agent_id: "Lead@proj".to_string(),
            name: "Lead".to_string(),
            nickname: None,
            gender: None,
            agent_type: "general-purpose".to_string(),
            model: Some("sonnet".to_string()),
            prompt: None,
            color: None,
            cwd: None,
            role_type: "teamlead".to_string(),
        }];
        ensure_teamlead_and_pm(&mut members, "proj", true);
        assert_eq!(members.len(), 2);
        assert!(members.iter().any(|m| m.role_type == "teamlead"));
        assert!(members.iter().any(|m| m.role_type == "pm"));
        let pm = members.iter().find(|m| m.role_type == "pm").unwrap();
        assert!(
            pm.name != "PM" && !pm.name.is_empty(),
            "PM should have random en name"
        );
        assert_eq!(pm.agent_id, format!("{}@proj", pm.name));
        assert!(
            pm.gender
                .as_deref()
                .map_or(false, |g| g == "男" || g == "女")
        );
        assert!(pm.nickname.as_deref().map_or(false, |n| !n.is_empty()));
    }

    #[test]
    fn test_ensure_teamlead_and_pm_adds_teamlead_when_only_pm() {
        let mut members = vec![TeamMember {
            agent_id: "Emma@proj".to_string(),
            name: "Emma".to_string(),
            nickname: None,
            gender: None,
            agent_type: "general-purpose".to_string(),
            model: Some("sonnet".to_string()),
            prompt: None,
            color: None,
            cwd: None,
            role_type: "pm".to_string(),
        }];
        ensure_teamlead_and_pm(&mut members, "proj", true);
        assert_eq!(members.len(), 2);
        assert!(members.iter().any(|m| m.role_type == "teamlead"));
        assert!(members.iter().any(|m| m.role_type == "pm"));
        let tl = members.iter().find(|m| m.role_type == "teamlead").unwrap();
        assert!(!tl.name.is_empty());
        assert_eq!(tl.agent_id, format!("{}@proj", tl.name));
        assert!(
            tl.gender
                .as_deref()
                .map_or(false, |g| g == "男" || g == "女")
        );
    }

    #[test]
    fn test_ensure_teamlead_and_pm_no_op_when_both_present() {
        let mut members = vec![
            TeamMember {
                agent_id: "Lead@proj".to_string(),
                name: "Lead".to_string(),
                nickname: None,
                gender: None,
                agent_type: "general-purpose".to_string(),
                model: None,
                prompt: None,
                color: None,
                cwd: None,
                role_type: "teamlead".to_string(),
            },
            TeamMember {
                agent_id: "PM@proj".to_string(),
                name: "PM".to_string(),
                nickname: None,
                gender: None,
                agent_type: "general-purpose".to_string(),
                model: None,
                prompt: None,
                color: None,
                cwd: None,
                role_type: "pm".to_string(),
            },
        ];
        ensure_teamlead_and_pm(&mut members, "proj", true);
        assert_eq!(members.len(), 2);
    }

    #[test]
    fn test_build_project_team_via_code_writes_config_and_returns_new_members() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let workspace_path = temp_dir.path().to_str().expect("workspace path");

        let result = build_project_team_via_code(
            "AI Helper",
            "帮助独立开发者梳理需求并推进 MVP 开发。",
            workspace_path,
            None,
            None,
            false,
        )
        .expect("code path should build project team");

        assert_eq!(result.team_name, "ai-helper");
        assert_eq!(result.members_to_create.len(), 2);
        assert!(result.config_path.exists(), "config.json should be written");
        assert!(
            temp_dir.path().join(&result.team_name).is_dir(),
            "workspace project directory should be created"
        );

        let config = std::fs::read_to_string(&result.config_path).expect("read config");
        let json: serde_json::Value = serde_json::from_str(&config).expect("config json");
        let members = json
            .get("members")
            .and_then(|v| v.as_array())
            .expect("members array");

        assert_eq!(json.get("name").and_then(|v| v.as_str()), Some("AI Helper"));
        assert_eq!(members.len(), 2);
        assert_eq!(
            members[0].get("role_type").and_then(|v| v.as_str()),
            Some("teamlead")
        );
        assert_eq!(
            members[1].get("role_type").and_then(|v| v.as_str()),
            Some("pm")
        );
    }

    #[test]
    fn test_build_project_team_via_code_reuses_existing_core_members() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let workspace_path = temp_dir.path().to_str().expect("workspace path");
        let existing_teamlead = SelectedTeamlead {
            id: "teamlead-1".to_string(),
            name: "Olivia".to_string(),
            nickname: Some("奥利维娅".to_string()),
            gender: Some("女".to_string()),
            prompt: "existing teamlead prompt".to_string(),
            model: Some("sonnet".to_string()),
            color: Some("#111111".to_string()),
        };
        let existing_pm = SelectedTeamlead {
            id: "pm-1".to_string(),
            name: "Emma".to_string(),
            nickname: Some("艾玛".to_string()),
            gender: Some("女".to_string()),
            prompt: "existing pm prompt".to_string(),
            model: Some("sonnet".to_string()),
            color: Some("#222222".to_string()),
        };

        let result = build_project_team_via_code(
            "Project X",
            "一个需要保留现有核心角色的项目。",
            workspace_path,
            Some(existing_teamlead.clone()),
            Some(existing_pm.clone()),
            true,
        )
        .expect("code path should build project team");

        assert!(
            result.members_to_create.is_empty(),
            "reused core members should not be returned for DB insertion"
        );

        let config = std::fs::read_to_string(&result.config_path).expect("read config");
        let json: serde_json::Value = serde_json::from_str(&config).expect("config json");
        let members = json
            .get("members")
            .and_then(|v| v.as_array())
            .expect("members array");

        assert_eq!(
            json.get("leadAgentId").and_then(|v| v.as_str()),
            Some("Olivia@Project X")
        );
        assert_eq!(
            members[0].get("name").and_then(|v| v.as_str()),
            Some("Olivia")
        );
        assert_eq!(
            members[0].get("prompt").and_then(|v| v.as_str()),
            Some("existing teamlead prompt")
        );
        assert_eq!(
            members[1].get("name").and_then(|v| v.as_str()),
            Some("Emma")
        );
        assert_eq!(
            members[1].get("prompt").and_then(|v| v.as_str()),
            Some("existing pm prompt")
        );
    }

    #[test]
    fn test_install_project_team_runtime_files_writes_plan_dev_team_and_self_check_passes() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let workspace_path = temp_dir.path().to_str().expect("workspace path");

        let manifest = install_project_team_runtime_files(workspace_path, false)
            .expect("install project team runtime files");

        manifest
            .ensure_exists()
            .expect("install self-check should pass");

        assert!(
            manifest.plan_dev_team_skill_path.exists(),
            "plan-dev-team skill should be installed"
        );

        let pm_prompt = std::fs::read_to_string(&manifest.generate_teammate_pm_prompt_path)
            .expect("read pm prompt");
        assert!(
            pm_prompt.contains("/plan-dev-team"),
            "pm prompt should reference /plan-dev-team after installation"
        );
    }
}
