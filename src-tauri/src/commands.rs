//! Comandos expuestos al frontend (invoke).

use crate::auth;
use crate::content::{self, LocalContent, SearchResult};
use crate::db::{self, AccountInfo, Instance};
use crate::java::{self, JavaInstall};
use crate::launch::{self, LaunchAuth};
use crate::loaders::{self, LoaderVersion};
use crate::minecraft::{self, McVersion};
use crate::state::AppState;
use crate::util;
use anyhow::anyhow;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

type R<T> = Result<T, String>;

fn ae(e: anyhow::Error) -> String {
    format!("{e:#}")
}
fn se<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn with_db<T>(state: &AppState, f: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<T>) -> R<T> {
    let conn = state.db.lock().map_err(|_| "La base de datos está bloqueada".to_string())?;
    f(&conn).map_err(ae)
}

// ------------------------------------------------------------------ sistema

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub cpus: usize,
    pub os: String,
    pub arch: String,
    pub data_dir: String,
    pub version: String,
}

#[tauri::command]
pub fn system_info(state: State<'_, AppState>) -> SystemInfo {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    SystemInfo {
        total_ram_mb: sys.total_memory() / 1024 / 1024,
        available_ram_mb: sys.available_memory() / 1024 / 1024,
        cpus: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        data_dir: state.root.display().to_string(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

#[tauri::command]
pub fn open_path(app: AppHandle, path: String) -> R<()> {
    std::fs::create_dir_all(&path).ok();
    app.opener().open_path(path, None::<&str>).map_err(se)
}

#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> R<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("URL no permitida".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(se)
}

// ------------------------------------------------------------------ ajustes

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> R<HashMap<String, String>> {
    with_db(&state, |c| Ok(db::all_settings(c)?.into_iter().collect()))
}

#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> R<()> {
    const ALLOWED: &[&str] = &[
        "msa_client_id",
        "curseforge_api_key",
        "default_min_ram",
        "default_max_ram",
        "optimized_flags",
        "java_auto_download",
        "close_on_launch",
    ];
    if !ALLOWED.contains(&key.as_str()) {
        return Err(format!("Ajuste desconocido: {key}"));
    }
    with_db(&state, |c| db::set_setting(c, &key, &value))
}

// ------------------------------------------------------------------ versiones

#[tauri::command]
pub async fn list_mc_versions(state: State<'_, AppState>) -> R<Vec<McVersion>> {
    minecraft::manifest(&state).await.map_err(ae)
}

#[tauri::command]
pub async fn list_loader_versions(state: State<'_, AppState>, loader: String, mc_version: String) -> R<Vec<LoaderVersion>> {
    loaders::list_versions(&state, &loader, &mc_version).await.map_err(ae)
}

// ------------------------------------------------------------------ instancias

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewInstance {
    pub name: String,
    pub mc_version: String,
    pub loader: String,
    pub loader_version: String,
}

#[tauri::command]
pub fn list_instances(state: State<'_, AppState>) -> R<Vec<Instance>> {
    with_db(&state, db::list_instances)
}

#[tauri::command]
pub fn get_instance(state: State<'_, AppState>, id: String) -> R<Instance> {
    with_db(&state, |c| db::get_instance(c, &id))
}

fn default_ram(state: &AppState) -> (i64, i64) {
    let min = state.setting("default_min_ram").and_then(|v| v.parse().ok());
    let max = state.setting("default_max_ram").and_then(|v| v.parse().ok());
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let total = (sys.total_memory() / 1024 / 1024) as i64;
    // Recomendación: la mitad de la RAM, entre 2 y 8 GB.
    let rec = (total / 2).clamp(2048, 8192);
    (min.unwrap_or(1024), max.unwrap_or(rec))
}

#[tauri::command]
pub fn create_instance(state: State<'_, AppState>, payload: NewInstance) -> R<Instance> {
    let name = payload.name.trim();
    if name.is_empty() {
        return Err("El nombre no puede estar vacío".into());
    }
    if !["vanilla", "fabric", "quilt", "forge", "neoforge"].contains(&payload.loader.as_str()) {
        return Err("Loader no válido".into());
    }
    if payload.loader != "vanilla" && payload.loader_version.is_empty() {
        return Err("Selecciona una versión del loader".into());
    }
    let (min_ram, max_ram) = default_ram(&state);
    let inst = Instance {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_string(),
        mc_version: payload.mc_version,
        loader: payload.loader,
        loader_version: payload.loader_version,
        version_id: String::new(),
        installed: false,
        java_path: String::new(),
        min_ram,
        max_ram,
        jvm_args: String::new(),
        width: 0,
        height: 0,
        created_at: util::now(),
        last_played: 0,
        playtime: 0,
    };
    std::fs::create_dir_all(state.instance_game_dir(&inst.id)).map_err(se)?;
    with_db(&state, |c| db::insert_instance(c, &inst))?;
    Ok(inst)
}

#[tauri::command]
pub fn update_instance(state: State<'_, AppState>, instance: Instance) -> R<Instance> {
    if instance.name.trim().is_empty() {
        return Err("El nombre no puede estar vacío".into());
    }
    with_db(&state, |c| {
        db::update_instance_settings(c, &instance)?;
        db::get_instance(c, &instance.id)
    })
}

#[tauri::command]
pub fn change_instance_version(state: State<'_, AppState>, id: String, mc_version: String, loader: String, loader_version: String) -> R<Instance> {
    with_db(&state, |c| {
        db::update_instance_version(c, &id, &mc_version, &loader, &loader_version)?;
        db::get_instance(c, &id)
    })
}

#[tauri::command]
pub async fn delete_instance(state: State<'_, AppState>, id: String) -> R<()> {
    if state.running.lock().await.contains_key(&id) {
        return Err("Cierra el juego antes de borrar la instancia".into());
    }
    let dir = state.instance_dir(&id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(se)?;
    }
    with_db(&state, |c| db::delete_instance(c, &id))
}

#[tauri::command]
pub fn instance_path(state: State<'_, AppState>, id: String) -> String {
    state.instance_game_dir(&id).display().to_string()
}

pub(crate) async fn do_install(app: &AppHandle, state: &AppState, inst: &Instance) -> anyhow::Result<String> {
    let mc = inst.mc_version.as_str();
    let version_id = match inst.loader.as_str() {
        "vanilla" => mc.to_string(),
        "fabric" | "quilt" => loaders::install_fabric_like(state, &inst.loader, mc, &inst.loader_version).await?,
        "forge" | "neoforge" => {
            // El instalador necesita el cliente vanilla completo.
            minecraft::prepare(app, state, mc, &state.instance_game_dir(&inst.id)).await?;
            loaders::install_forge_like(app, state, &inst.loader, mc, &inst.loader_version, &inst.id).await?
        }
        other => return Err(anyhow!("Loader desconocido: {other}")),
    };
    minecraft::prepare(app, state, &version_id, &state.instance_game_dir(&inst.id)).await?;
    let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
    db::mark_installed(&conn, &inst.id, &version_id)?;
    Ok(version_id)
}

#[tauri::command]
pub async fn install_instance(app: AppHandle, state: State<'_, AppState>, id: String) -> R<Instance> {
    let inst = with_db(&state, |c| db::get_instance(c, &id))?;
    do_install(&app, &state, &inst).await.map_err(ae)?;
    with_db(&state, |c| db::get_instance(c, &id))
}

async fn launch_auth(state: &AppState, acc: db::Account) -> anyhow::Result<LaunchAuth> {
    if acc.kind == "offline" {
        // Modo offline legítimo: requiere haber verificado la compra con una cuenta Microsoft.
        let ok = {
            let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
            db::has_owned_msa(&conn)?
        };
        if !ok {
            return Err(anyhow!("El modo offline requiere haber añadido antes una cuenta Microsoft que posea Minecraft."));
        }
        return Ok(LaunchAuth {
            username: acc.username,
            uuid: acc.uuid,
            access_token: "0".into(),
            xuid: "0".into(),
            user_type: "legacy".into(),
        });
    }
    let mut acc = acc;
    if acc.expires_at - util::now() < 300 {
        let cid = auth::client_id(state.setting("msa_client_id"))?;
        let ms = auth::refresh_ms(&state.http, &cid, &acc.refresh_token).await?;
        let mc = auth::ms_to_minecraft(&state.http, &ms.access_token).await?;
        acc.access_token = mc.access_token;
        acc.refresh_token = if ms.refresh_token.is_empty() { acc.refresh_token } else { ms.refresh_token };
        acc.expires_at = util::now() + mc.expires_in;
        acc.username = mc.username;
        acc.xuid = mc.xuid;
        let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
        db::upsert_account(&conn, &acc)?;
    }
    Ok(LaunchAuth {
        username: acc.username,
        uuid: acc.uuid,
        access_token: acc.access_token,
        xuid: acc.xuid,
        user_type: "msa".into(),
    })
}

#[tauri::command]
pub async fn launch_instance(app: AppHandle, state: State<'_, AppState>, id: String) -> R<()> {
    if state.running.lock().await.contains_key(&id) {
        return Err("La instancia ya se está ejecutando".into());
    }
    let account = with_db(&state, db::active_account)?
        .ok_or_else(|| "Añade una cuenta en la sección Cuentas antes de jugar".to_string())?;
    let auth = launch_auth(&state, account).await.map_err(ae)?;
    let mut inst = with_db(&state, |c| db::get_instance(c, &id))?;
    if !inst.installed || inst.version_id.is_empty() {
        do_install(&app, &state, &inst).await.map_err(ae)?;
        inst = with_db(&state, |c| db::get_instance(c, &id))?;
    }
    launch::launch(app.clone(), inst, auth).await.map_err(ae)
}

#[tauri::command]
pub async fn kill_instance(state: State<'_, AppState>, id: String) -> R<()> {
    if let Some(tx) = state.running.lock().await.remove(&id) {
        let _ = tx.send(());
    }
    Ok(())
}

#[tauri::command]
pub async fn running_instances(state: State<'_, AppState>) -> R<Vec<String>> {
    Ok(state.running.lock().await.keys().cloned().collect())
}

// ------------------------------------------------------------------ cuentas

#[tauri::command]
pub fn list_accounts(state: State<'_, AppState>) -> R<Vec<AccountInfo>> {
    with_db(&state, |c| Ok(db::list_accounts(c)?.iter().map(AccountInfo::from).collect()))
}

#[tauri::command]
pub fn add_offline_account(state: State<'_, AppState>, username: String) -> R<AccountInfo> {
    let username = username.trim().to_string();
    if !auth::valid_username(&username) {
        return Err("Nombre no válido: 3-16 caracteres, letras, números y _".into());
    }
    with_db(&state, |c| {
        if !db::has_owned_msa(c)? {
            return Err(anyhow!(
                "Para usar el modo offline primero debes iniciar sesión con una cuenta Microsoft que posea Minecraft: Java Edition."
            ));
        }
        let uuid = auth::offline_uuid(&username);
        let acc = db::Account {
            id: format!("offline-{uuid}"),
            kind: "offline".into(),
            username,
            uuid,
            access_token: String::new(),
            refresh_token: String::new(),
            expires_at: 0,
            xuid: String::new(),
            owns_game: false,
            active: false,
        };
        db::upsert_account(c, &acc)?;
        db::set_active_account(c, &acc.id)?;
        let mut info = AccountInfo::from(&acc);
        info.active = true;
        Ok(info)
    })
}

/// Indica si hay un Client ID de Azure disponible (ajuste o incrustado al compilar).
#[tauri::command]
pub fn msa_configured(state: State<'_, AppState>) -> bool {
    auth::client_id(state.setting("msa_client_id")).is_ok()
}

#[tauri::command]
pub async fn msa_start(state: State<'_, AppState>) -> R<auth::DeviceCode> {
    let cid = auth::client_id(state.setting("msa_client_id")).map_err(ae)?;
    auth::start_device_code(&state.http, &cid).await.map_err(ae)
}

#[tauri::command]
pub async fn msa_finish(state: State<'_, AppState>, code: auth::DeviceCode) -> R<AccountInfo> {
    let cid = auth::client_id(state.setting("msa_client_id")).map_err(ae)?;
    let ms = auth::poll_device_code(&state.http, &cid, &code).await.map_err(ae)?;
    let mc = auth::ms_to_minecraft(&state.http, &ms.access_token).await.map_err(ae)?;
    let acc = db::Account {
        id: mc.uuid.clone(),
        kind: "msa".into(),
        username: mc.username,
        uuid: mc.uuid,
        access_token: mc.access_token,
        refresh_token: ms.refresh_token,
        expires_at: util::now() + mc.expires_in,
        xuid: mc.xuid,
        owns_game: true,
        active: true,
    };
    with_db(&state, |c| {
        db::upsert_account(c, &acc)?;
        db::set_active_account(c, &acc.id)?;
        Ok(AccountInfo::from(&acc))
    })
}

#[tauri::command]
pub fn set_active_account(state: State<'_, AppState>, id: String) -> R<()> {
    with_db(&state, |c| db::set_active_account(c, &id))
}

#[tauri::command]
pub fn remove_account(state: State<'_, AppState>, id: String) -> R<()> {
    with_db(&state, |c| db::remove_account(c, &id))
}

// ------------------------------------------------------------------ java

#[tauri::command]
pub async fn list_java(state: State<'_, AppState>) -> R<Vec<JavaInstall>> {
    Ok(java::detect(&state).await)
}

#[tauri::command]
pub async fn download_java(app: AppHandle, state: State<'_, AppState>, major: u32) -> R<JavaInstall> {
    java::download(&app, &state, major).await.map_err(ae)
}

// ------------------------------------------------------------------ contenido

#[tauri::command]
pub fn list_content(state: State<'_, AppState>, instance_id: String, kind: String) -> R<Vec<LocalContent>> {
    content::list_local(&state, &instance_id, &kind).map_err(ae)
}

#[tauri::command]
pub fn toggle_content(state: State<'_, AppState>, instance_id: String, kind: String, file_name: String) -> R<String> {
    content::toggle(&state, &instance_id, &kind, &file_name).map_err(ae)
}

#[tauri::command]
pub fn delete_content(state: State<'_, AppState>, instance_id: String, kind: String, file_name: String) -> R<()> {
    content::remove(&state, &instance_id, &kind, &file_name).map_err(ae)
}

#[tauri::command]
pub fn add_local_content(state: State<'_, AppState>, instance_id: String, kind: String, paths: Vec<String>) -> R<usize> {
    content::add_local(&state, &instance_id, &kind, &paths).map_err(ae)
}

#[tauri::command]
pub fn content_path(state: State<'_, AppState>, instance_id: String, kind: String) -> R<String> {
    content::content_dir(&state, &instance_id, &kind)
        .map(|p| p.display().to_string())
        .map_err(ae)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn search_content(
    state: State<'_, AppState>,
    source: String,
    query: String,
    kind: String,
    mc_version: Option<String>,
    loader: Option<String>,
    offset: u32,
) -> R<SearchResult> {
    let r = match source.as_str() {
        "curseforge" => content::curseforge_search(&state, &query, &kind, mc_version.as_deref(), loader.as_deref(), offset).await,
        _ => content::modrinth_search(&state, &query, &kind, mc_version.as_deref(), loader.as_deref(), offset).await,
    };
    r.map_err(ae)
}

#[tauri::command]
pub async fn install_content(app: AppHandle, state: State<'_, AppState>, instance_id: String, source: String, project_id: String, kind: String) -> R<Vec<String>> {
    let inst = with_db(&state, |c| db::get_instance(c, &instance_id))?;
    let r = match source.as_str() {
        "curseforge" => content::curseforge_install(&app, &state, &inst, &project_id, &kind).await,
        _ => content::modrinth_install(&app, &state, &inst, &project_id, &kind).await,
    };
    r.map_err(ae)
}
