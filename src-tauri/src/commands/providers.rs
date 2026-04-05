//! SQLite `providers` table: one row per preset; `config_json` holds Anthropic-style fields.

use crate::commands::agents::AgentDb;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::State;
use uuid::Uuid;

/// Avoid running dev-file import twice when `init_database` is invoked multiple times in one process.
static SYNC_DEV_PROVIDERS_RAN: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfigPayload {
    pub base_url: String,
    pub auth_token: String,
    pub model: String,
    #[serde(default)]
    pub small_fast_model: String,
    #[serde(default)]
    pub default_haiku_model: String,
    #[serde(default)]
    pub default_sonnet_model: String,
    #[serde(default)]
    pub default_opus_model: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub config: ProviderConfigPayload,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertProviderArgs {
    pub id: Option<String>,
    pub name: String,
    pub config: ProviderConfigPayload,
}

/// `TAURI_DEV=1`（或 `true`）时，从本地 JSON 导入到 `providers` 表（密钥不进 Git）。
pub fn sync_dev_providers_from_file(conn: &Connection) -> Result<(), String> {
    if !is_tauri_dev_for_local_providers_file() {
        return Ok(());
    }
    if SYNC_DEV_PROVIDERS_RAN.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let path = resolve_dev_providers_json_path();
    if !path.exists() {
        log::debug!(
            "TAURI_DEV: optional dev providers file not found: {:?}",
            path
        );
        return Ok(());
    }

    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {:?}: {}", path, e))?;
    let entries: Vec<DevProviderFileEntry> =
        serde_json::from_str(&text).map_err(|e| format!("parse {:?}: {}", path, e))?;

    let mut n = 0usize;
    for entry in entries {
        validate_config(&entry.config).map_err(|e| {
            format!(
                "provider {:?}: {}",
                entry.name.as_str(),
                e
            )
        })?;
        let id = entry
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let name = entry.name.trim().to_string();
        if name.is_empty() {
            return Err("provider name is required in dev providers file".to_string());
        }
        let config_json = serde_json::to_string(&entry.config).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO providers (id, name, config_json) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                config_json = excluded.config_json",
            params![id, name, config_json],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }

    log::info!(
        "TAURI_DEV: imported {} provider(s) from {:?}",
        n,
        path
    );
    Ok(())
}

fn is_tauri_dev_for_local_providers_file() -> bool {
    matches!(
        std::env::var("TAURI_DEV").ok().as_deref(),
        Some("1") | Some("true") | Some("True")
    )
}

fn resolve_dev_providers_json_path() -> PathBuf {
    if let Ok(p) = std::env::var("VIBE_DEV_PROVIDERS_JSON") {
        let t = p.trim();
        if !t.is_empty() {
            return PathBuf::from(t);
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("llm-providers.dev.json")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DevProviderFileEntry {
    id: Option<String>,
    name: String,
    config: ProviderConfigPayload,
}

fn validate_config(c: &ProviderConfigPayload) -> Result<(), String> {
    if c.base_url.trim().is_empty() {
        return Err("ANTHROPIC_BASE_URL (BASE_URL) is required".to_string());
    }
    if c.auth_token.trim().is_empty() {
        return Err("ANTHROPIC_AUTH_TOKEN (AUTH_TOKEN) is required".to_string());
    }
    if c.model.trim().is_empty() {
        return Err("ANTHROPIC_MODEL (MODEL) is required".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn list_providers(db: State<'_, AgentDb>) -> Result<Vec<ProviderRow>, String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, name, config_json FROM providers ORDER BY datetime(created_at) ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows: Vec<(String, String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut out = Vec::with_capacity(rows.len());
    for (id, name, config_json) in rows {
        let config: ProviderConfigPayload =
            serde_json::from_str(&config_json).map_err(|e| {
                format!("Invalid config_json for provider {}: {}", id, e)
            })?;
        out.push(ProviderRow { id, name, config });
    }
    Ok(out)
}

#[tauri::command]
pub async fn upsert_provider(
    db: State<'_, AgentDb>,
    args: UpsertProviderArgs,
) -> Result<ProviderRow, String> {
    validate_config(&args.config)?;
    let name = args.name.trim().to_string();
    if name.is_empty() {
        return Err("Display name is required".to_string());
    }

    let id = args
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let config_json =
        serde_json::to_string(&args.config).map_err(|e| e.to_string())?;

    let conn = db.0.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO providers (id, name, config_json) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            config_json = excluded.config_json",
        params![id, name, config_json],
    )
    .map_err(|e| e.to_string())?;

    Ok(ProviderRow {
        id,
        name,
        config: args.config,
    })
}

#[tauri::command]
pub async fn delete_provider(db: State<'_, AgentDb>, id: String) -> Result<(), String> {
    let conn = db.0.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM providers WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}
