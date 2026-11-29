//! Persistencia en SQLite: cuentas, instancias, ajustes y contenido instalado.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS accounts (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL,
    username      TEXT NOT NULL,
    uuid          TEXT NOT NULL,
    access_token  TEXT NOT NULL DEFAULT '',
    refresh_token TEXT NOT NULL DEFAULT '',
    expires_at    INTEGER NOT NULL DEFAULT 0,
    xuid          TEXT NOT NULL DEFAULT '',
    owns_game     INTEGER NOT NULL DEFAULT 0,
    active        INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS instances (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    mc_version     TEXT NOT NULL,
    loader         TEXT NOT NULL DEFAULT 'vanilla',
    loader_version TEXT NOT NULL DEFAULT '',
    version_id     TEXT NOT NULL DEFAULT '',
    installed      INTEGER NOT NULL DEFAULT 0,
    java_path      TEXT NOT NULL DEFAULT '',
    min_ram        INTEGER NOT NULL DEFAULT 1024,
    max_ram        INTEGER NOT NULL DEFAULT 4096,
    jvm_args       TEXT NOT NULL DEFAULT '',
    width          INTEGER NOT NULL DEFAULT 0,
    height         INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL,
    last_played    INTEGER NOT NULL DEFAULT 0,
    playtime       INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS content (
    instance_id  TEXT NOT NULL,
    kind         TEXT NOT NULL,
    file_name    TEXT NOT NULL,
    source       TEXT NOT NULL,
    project_id   TEXT NOT NULL,
    version_id   TEXT NOT NULL,
    title        TEXT NOT NULL,
    installed_at INTEGER NOT NULL,
    PRIMARY KEY (instance_id, kind, file_name)
);
"#;

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

// ---------------------------------------------------------------- settings

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn all_settings(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut st = conn.prepare("SELECT key, value FROM settings")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- accounts

#[derive(Debug, Clone)]
pub struct Account {
    pub id: String,
    pub kind: String, // "msa" | "offline"
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub xuid: String,
    pub owns_game: bool,
    pub active: bool,
}

/// Lo que se envía a la interfaz (sin tokens).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub kind: String,
    pub username: String,
    pub uuid: String,
    pub owns_game: bool,
    pub active: bool,
}

impl From<&Account> for AccountInfo {
    fn from(a: &Account) -> Self {
        AccountInfo {
            id: a.id.clone(),
            kind: a.kind.clone(),
            username: a.username.clone(),
            uuid: a.uuid.clone(),
            owns_game: a.owns_game,
            active: a.active,
        }
    }
}

fn row_account(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        kind: r.get(1)?,
        username: r.get(2)?,
        uuid: r.get(3)?,
        access_token: r.get(4)?,
        refresh_token: r.get(5)?,
        expires_at: r.get(6)?,
        xuid: r.get(7)?,
        owns_game: r.get::<_, i64>(8)? != 0,
        active: r.get::<_, i64>(9)? != 0,
    })
}

const ACCOUNT_COLS: &str =
    "id, kind, username, uuid, access_token, refresh_token, expires_at, xuid, owns_game, active";

pub fn list_accounts(conn: &Connection) -> Result<Vec<Account>> {
    let mut st = conn.prepare(&format!(
        "SELECT {ACCOUNT_COLS} FROM accounts ORDER BY created_at"
    ))?;
    let rows = st.query_map([], row_account)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn active_account(conn: &Connection) -> Result<Option<Account>> {
    Ok(conn
        .query_row(
            &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE active = 1 LIMIT 1"),
            [],
            row_account,
        )
        .optional()?)
}

pub fn upsert_account(conn: &Connection, a: &Account) -> Result<()> {
    conn.execute(
        "INSERT INTO accounts(id, kind, username, uuid, access_token, refresh_token, expires_at, xuid, owns_game, active, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)
         ON CONFLICT(id) DO UPDATE SET username = excluded.username, access_token = excluded.access_token,
            refresh_token = excluded.refresh_token, expires_at = excluded.expires_at, xuid = excluded.xuid,
            owns_game = excluded.owns_game",
        params![
            a.id,
            a.kind,
            a.username,
            a.uuid,
            a.access_token,
            a.refresh_token,
            a.expires_at,
            a.xuid,
            a.owns_game as i64,
            crate::util::now()
        ],
    )?;
    Ok(())
}

pub fn set_active_account(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("UPDATE accounts SET active = (id = ?1)", [id])?;
    Ok(())
}

pub fn remove_account(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
    // Si se borró la activa, activar la primera que quede.
    if active_account(conn)?.is_none() {
        conn.execute(
            "UPDATE accounts SET active = 1 WHERE id = (SELECT id FROM accounts ORDER BY created_at LIMIT 1)",
            [],
        )?;
    }
    Ok(())
}

pub fn has_owned_msa(conn: &Connection) -> Result<bool> {
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM accounts WHERE kind = 'msa' AND owns_game = 1",
        [],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

// ---------------------------------------------------------------- instances

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: String,
    pub version_id: String,
    pub installed: bool,
    pub java_path: String,
    pub min_ram: i64,
    pub max_ram: i64,
    pub jvm_args: String,
    pub width: i64,
    pub height: i64,
    pub created_at: i64,
    pub last_played: i64,
    pub playtime: i64,
}

const INSTANCE_COLS: &str = "id, name, mc_version, loader, loader_version, version_id, installed, java_path, min_ram, max_ram, jvm_args, width, height, created_at, last_played, playtime";

fn row_instance(r: &Row) -> rusqlite::Result<Instance> {
    Ok(Instance {
        id: r.get(0)?,
        name: r.get(1)?,
        mc_version: r.get(2)?,
        loader: r.get(3)?,
        loader_version: r.get(4)?,
        version_id: r.get(5)?,
        installed: r.get::<_, i64>(6)? != 0,
        java_path: r.get(7)?,
        min_ram: r.get(8)?,
        max_ram: r.get(9)?,
        jvm_args: r.get(10)?,
        width: r.get(11)?,
        height: r.get(12)?,
        created_at: r.get(13)?,
        last_played: r.get(14)?,
        playtime: r.get(15)?,
    })
}

pub fn list_instances(conn: &Connection) -> Result<Vec<Instance>> {
    let mut st = conn.prepare(&format!(
        "SELECT {INSTANCE_COLS} FROM instances ORDER BY last_played DESC, created_at DESC"
    ))?;
    let rows = st.query_map([], row_instance)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn get_instance(conn: &Connection, id: &str) -> Result<Instance> {
    Ok(conn.query_row(
        &format!("SELECT {INSTANCE_COLS} FROM instances WHERE id = ?1"),
        [id],
        row_instance,
    )?)
}

pub fn insert_instance(conn: &Connection, i: &Instance) -> Result<()> {
    conn.execute(
        &format!("INSERT INTO instances({INSTANCE_COLS}) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)"),
        params![
            i.id, i.name, i.mc_version, i.loader, i.loader_version, i.version_id, i.installed as i64,
            i.java_path, i.min_ram, i.max_ram, i.jvm_args, i.width, i.height, i.created_at,
            i.last_played, i.playtime
        ],
    )?;
    Ok(())
}

/// Actualiza los campos editables por el usuario.
pub fn update_instance_settings(conn: &Connection, i: &Instance) -> Result<()> {
    conn.execute(
        "UPDATE instances SET name = ?2, java_path = ?3, min_ram = ?4, max_ram = ?5, jvm_args = ?6,
            width = ?7, height = ?8 WHERE id = ?1",
        params![i.id, i.name, i.java_path, i.min_ram, i.max_ram, i.jvm_args, i.width, i.height],
    )?;
    Ok(())
}

/// Cambia versión/loader (requiere reinstalar).
pub fn update_instance_version(conn: &Connection, id: &str, mc: &str, loader: &str, loader_version: &str) -> Result<()> {
    conn.execute(
        "UPDATE instances SET mc_version = ?2, loader = ?3, loader_version = ?4, installed = 0, version_id = '' WHERE id = ?1",
        params![id, mc, loader, loader_version],
    )?;
    Ok(())
}

pub fn mark_installed(conn: &Connection, id: &str, version_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE instances SET installed = 1, version_id = ?2 WHERE id = ?1",
        params![id, version_id],
    )?;
    Ok(())
}

pub fn add_playtime(conn: &Connection, id: &str, started: i64, seconds: i64) -> Result<()> {
    conn.execute(
        "UPDATE instances SET last_played = ?2, playtime = playtime + ?3 WHERE id = ?1",
        params![id, started, seconds],
    )?;
    Ok(())
}

pub fn delete_instance(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM instances WHERE id = ?1", [id])?;
    conn.execute("DELETE FROM content WHERE instance_id = ?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- content

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentRecord {
    pub file_name: String,
    pub source: String,
    pub project_id: String,
    pub version_id: String,
    pub title: String,
}

pub fn content_records(conn: &Connection, instance_id: &str, kind: &str) -> Result<Vec<ContentRecord>> {
    let mut st = conn.prepare(
        "SELECT file_name, source, project_id, version_id, title FROM content WHERE instance_id = ?1 AND kind = ?2",
    )?;
    let rows = st.query_map(params![instance_id, kind], |r| {
        Ok(ContentRecord {
            file_name: r.get(0)?,
            source: r.get(1)?,
            project_id: r.get(2)?,
            version_id: r.get(3)?,
            title: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find_content_by_project(conn: &Connection, instance_id: &str, kind: &str, source: &str, project_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT file_name FROM content WHERE instance_id = ?1 AND kind = ?2 AND source = ?3 AND project_id = ?4",
            params![instance_id, kind, source, project_id],
            |r| r.get(0),
        )
        .optional()?)
}

#[allow(clippy::too_many_arguments)]
pub fn insert_content(conn: &Connection, instance_id: &str, kind: &str, file_name: &str, source: &str, project_id: &str, version_id: &str, title: &str) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO content(instance_id, kind, file_name, source, project_id, version_id, title, installed_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![instance_id, kind, file_name, source, project_id, version_id, title, crate::util::now()],
    )?;
    Ok(())
}

pub fn rename_content(conn: &Connection, instance_id: &str, kind: &str, from: &str, to: &str) -> Result<()> {
    conn.execute(
        "UPDATE content SET file_name = ?4 WHERE instance_id = ?1 AND kind = ?2 AND file_name = ?3",
        params![instance_id, kind, from, to],
    )?;
    Ok(())
}

pub fn delete_content(conn: &Connection, instance_id: &str, kind: &str, file_name: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM content WHERE instance_id = ?1 AND kind = ?2 AND file_name = ?3",
        params![instance_id, kind, file_name],
    )?;
    Ok(())
}
