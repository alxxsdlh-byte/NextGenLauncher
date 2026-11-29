//! Mods, resource packs y shaders: archivos locales + Modrinth + CurseForge.

use crate::db::{self, Instance};
use crate::download::{emit_progress, fetch, DlItem};
use crate::state::AppState;
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use tauri::AppHandle;
use urlencoding::encode;

const MODRINTH: &str = "https://api.modrinth.com/v2";
const CURSEFORGE: &str = "https://api.curseforge.com/v1";
const MC_GAME_ID: u32 = 432;

pub fn content_dir(state: &AppState, instance_id: &str, kind: &str) -> Result<PathBuf> {
    let sub = match kind {
        "mod" => "mods",
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        other => bail!("Tipo de contenido desconocido: {other}"),
    };
    let p = state.instance_game_dir(instance_id).join(sub);
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LocalContent {
    pub file_name: String,
    pub display_name: String,
    pub enabled: bool,
    pub size: u64,
    pub is_dir: bool,
    pub title: Option<String>,
    pub source: Option<String>,
    pub project_id: Option<String>,
}

pub fn list_local(state: &AppState, instance_id: &str, kind: &str) -> Result<Vec<LocalContent>> {
    let dir = content_dir(state, instance_id, kind)?;
    let records = {
        let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
        db::content_records(&conn, instance_id, kind)?
    };
    let mut out = vec![];
    for e in std::fs::read_dir(&dir)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let meta = e.metadata()?;
        let enabled = !name.ends_with(".disabled");
        let display = name.trim_end_matches(".disabled").to_string();
        let valid = meta.is_dir()
            || display.ends_with(".jar")
            || display.ends_with(".zip")
            || display.ends_with(".litemod");
        if !valid {
            continue;
        }
        let rec = records.iter().find(|r| r.file_name == name || r.file_name == display);
        out.push(LocalContent {
            file_name: name,
            display_name: display,
            enabled,
            size: meta.len(),
            is_dir: meta.is_dir(),
            title: rec.map(|r| r.title.clone()),
            source: rec.map(|r| r.source.clone()),
            project_id: rec.map(|r| r.project_id.clone()),
        });
    }
    out.sort_by_key(|c| c.display_name.to_lowercase());
    Ok(out)
}

pub fn toggle(state: &AppState, instance_id: &str, kind: &str, file_name: &str) -> Result<String> {
    let dir = content_dir(state, instance_id, kind)?;
    let from = dir.join(file_name);
    let new_name = if let Some(base) = file_name.strip_suffix(".disabled") {
        base.to_string()
    } else {
        format!("{file_name}.disabled")
    };
    std::fs::rename(&from, dir.join(&new_name))?;
    let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
    db::rename_content(&conn, instance_id, kind, file_name, &new_name)?;
    Ok(new_name)
}

pub fn remove(state: &AppState, instance_id: &str, kind: &str, file_name: &str) -> Result<()> {
    let dir = content_dir(state, instance_id, kind)?;
    let p = dir.join(file_name);
    if p.is_dir() {
        std::fs::remove_dir_all(&p)?;
    } else if p.exists() {
        std::fs::remove_file(&p)?;
    }
    let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
    db::delete_content(&conn, instance_id, kind, file_name)?;
    Ok(())
}

pub fn add_local(state: &AppState, instance_id: &str, kind: &str, paths: &[String]) -> Result<usize> {
    let dir = content_dir(state, instance_id, kind)?;
    let mut n = 0;
    for p in paths {
        let src = PathBuf::from(p);
        let Some(name) = src.file_name() else { continue };
        std::fs::copy(&src, dir.join(name))?;
        n += 1;
    }
    Ok(n)
}

// ------------------------------------------------------------------ search

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon_url: String,
    pub downloads: u64,
    pub source: String,
    pub url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    pub total: u64,
}

fn modrinth_type(kind: &str) -> &'static str {
    match kind {
        "resourcepack" => "resourcepack",
        "shader" => "shader",
        _ => "mod",
    }
}

pub async fn modrinth_search(state: &AppState, query: &str, kind: &str, mc: Option<&str>, loader: Option<&str>, offset: u32) -> Result<SearchResult> {
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{}", modrinth_type(kind))]];
    if let Some(v) = mc.filter(|v| !v.is_empty()) {
        facets.push(vec![format!("versions:{v}")]);
    }
    if kind == "mod" {
        if let Some(l) = loader.filter(|l| !l.is_empty() && *l != "vanilla") {
            let mut f = vec![format!("categories:{l}")];
            if l == "quilt" {
                f.push("categories:fabric".into());
            }
            facets.push(f);
        }
    }
    let index = if query.trim().is_empty() { "downloads" } else { "relevance" };
    let url = format!(
        "{MODRINTH}/search?query={}&facets={}&limit=20&offset={offset}&index={index}",
        encode(query),
        encode(&serde_json::to_string(&facets)?)
    );
    let v: Value = state.http.get(url).send().await?.error_for_status()?.json().await?;
    let hits = v["hits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|h| SearchHit {
            id: h["project_id"].as_str().unwrap_or_default().into(),
            slug: h["slug"].as_str().unwrap_or_default().into(),
            title: h["title"].as_str().unwrap_or_default().into(),
            description: h["description"].as_str().unwrap_or_default().into(),
            author: h["author"].as_str().unwrap_or_default().into(),
            icon_url: h["icon_url"].as_str().unwrap_or_default().into(),
            downloads: h["downloads"].as_u64().unwrap_or(0),
            source: "modrinth".into(),
            url: format!(
                "https://modrinth.com/{}/{}",
                modrinth_type(kind),
                h["slug"].as_str().unwrap_or_default()
            ),
        })
        .collect();
    Ok(SearchResult {
        hits,
        total: v["total_hits"].as_u64().unwrap_or(0),
    })
}

fn modrinth_loaders(inst: &Instance) -> Vec<String> {
    match inst.loader.as_str() {
        "quilt" => vec!["quilt".into(), "fabric".into()],
        l => vec![l.to_string()],
    }
}

/// Instala un proyecto de Modrinth y sus dependencias obligatorias.
pub async fn modrinth_install(app: &AppHandle, state: &AppState, inst: &Instance, project_id: &str, kind: &str) -> Result<Vec<String>> {
    if kind == "mod" && inst.loader == "vanilla" {
        bail!("Esta instancia es vanilla: crea una con Fabric, Forge, NeoForge o Quilt para usar mods.");
    }
    let dir = content_dir(state, &inst.id, kind)?;
    let mut queue = vec![project_id.to_string()];
    let mut visited = HashSet::new();
    let mut installed = vec![];
    while let Some(pid) = queue.pop() {
        if !visited.insert(pid.clone()) {
            continue;
        }
        let existing = {
            let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
            db::find_content_by_project(&conn, &inst.id, kind, "modrinth", &pid)?
        };
        if pid != project_id && existing.is_some() {
            continue; // dependencia ya instalada
        }
        let mut url = format!(
            "{MODRINTH}/project/{pid}/version?game_versions={}",
            encode(&json!([inst.mc_version]).to_string())
        );
        if kind == "mod" {
            url.push_str(&format!("&loaders={}", encode(&json!(modrinth_loaders(inst)).to_string())));
        }
        let versions: Vec<Value> = state.http.get(url).send().await?.error_for_status()?.json().await?;
        let Some(ver) = versions.first() else {
            if pid == project_id {
                bail!("No hay ninguna versión compatible con Minecraft {} / {}", inst.mc_version, inst.loader);
            }
            continue;
        };
        let files = ver["files"].as_array().cloned().unwrap_or_default();
        let file = files
            .iter()
            .find(|f| f["primary"].as_bool() == Some(true))
            .or(files.first())
            .ok_or_else(|| anyhow!("La versión no tiene archivos"))?;
        let fname = crate::util::sanitize_file_name(file["filename"].as_str().unwrap_or("mod.jar"));
        let project: Value = state.http.get(format!("{MODRINTH}/project/{pid}")).send().await?.error_for_status()?.json().await?;
        let title = project["title"].as_str().unwrap_or(&fname).to_string();
        emit_progress(app, &format!("Instalando {title}"), 0, 1);

        if let Some(old) = existing {
            if old != fname {
                let _ = remove(state, &inst.id, kind, &old);
            }
        }
        fetch(
            &state.http,
            &DlItem {
                url: file["url"].as_str().unwrap_or_default().into(),
                path: dir.join(&fname),
                sha1: file["hashes"]["sha1"].as_str().map(String::from),
                size: None,
            },
        )
        .await?;
        {
            let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
            db::insert_content(&conn, &inst.id, kind, &fname, "modrinth", &pid, ver["id"].as_str().unwrap_or_default(), &title)?;
        }
        emit_progress(app, &format!("Instalando {title}"), 1, 1);
        installed.push(title);
        for dep in ver["dependencies"].as_array().cloned().unwrap_or_default() {
            if dep["dependency_type"].as_str() == Some("required") {
                if let Some(p) = dep["project_id"].as_str() {
                    queue.push(p.to_string());
                }
            }
        }
    }
    Ok(installed)
}

// -------------------------------------------------------------- CurseForge

fn cf_key(state: &AppState) -> Result<String> {
    if let Some(k) = state.setting("curseforge_api_key").filter(|k| !k.trim().is_empty()) {
        return Ok(k.trim().to_string());
    }
    if let Some(k) = option_env!("NEXTGEN_CF_API_KEY") {
        if !k.is_empty() {
            return Ok(k.to_string());
        }
    }
    bail!("CurseForge requiere una API key. Consíguela gratis en console.curseforge.com y pégala en Ajustes.")
}

fn cf_class(kind: &str) -> u32 {
    match kind {
        "resourcepack" => 12,
        "shader" => 6552,
        _ => 6,
    }
}

fn cf_loader(loader: &str) -> Option<u32> {
    match loader {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

pub async fn curseforge_search(state: &AppState, query: &str, kind: &str, mc: Option<&str>, loader: Option<&str>, offset: u32) -> Result<SearchResult> {
    let key = cf_key(state)?;
    let mut url = format!(
        "{CURSEFORGE}/mods/search?gameId={MC_GAME_ID}&classId={}&searchFilter={}&sortField=2&sortOrder=desc&pageSize=20&index={offset}",
        cf_class(kind),
        encode(query)
    );
    if let Some(v) = mc.filter(|v| !v.is_empty()) {
        url.push_str(&format!("&gameVersion={}", encode(v)));
    }
    if kind == "mod" {
        if let Some(t) = loader.and_then(cf_loader) {
            url.push_str(&format!("&modLoaderType={t}"));
        }
    }
    let v: Value = state.http.get(url).header("x-api-key", key).send().await?.error_for_status()?.json().await?;
    let hits = v["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|h| SearchHit {
            id: h["id"].as_u64().unwrap_or(0).to_string(),
            slug: h["slug"].as_str().unwrap_or_default().into(),
            title: h["name"].as_str().unwrap_or_default().into(),
            description: h["summary"].as_str().unwrap_or_default().into(),
            author: h["authors"][0]["name"].as_str().unwrap_or_default().into(),
            icon_url: h["logo"]["thumbnailUrl"].as_str().unwrap_or_default().into(),
            downloads: h["downloadCount"].as_f64().unwrap_or(0.0) as u64,
            source: "curseforge".into(),
            url: h["links"]["websiteUrl"].as_str().unwrap_or_default().into(),
        })
        .collect();
    Ok(SearchResult {
        hits,
        total: v["pagination"]["totalCount"].as_u64().unwrap_or(0).min(10_000),
    })
}

async fn cf_files(state: &AppState, key: &str, mod_id: &str, mc: &str, loader: Option<u32>) -> Result<Vec<Value>> {
    let mut url = format!("{CURSEFORGE}/mods/{mod_id}/files?gameVersion={}&pageSize=50", encode(mc));
    if let Some(t) = loader {
        url.push_str(&format!("&modLoaderType={t}"));
    }
    let v: Value = state.http.get(url).header("x-api-key", key).send().await?.error_for_status()?.json().await?;
    let mut files = v["data"].as_array().cloned().unwrap_or_default();
    files.sort_by(|a, b| b["fileDate"].as_str().unwrap_or("").cmp(a["fileDate"].as_str().unwrap_or("")));
    Ok(files)
}

pub async fn curseforge_install(app: &AppHandle, state: &AppState, inst: &Instance, mod_id: &str, kind: &str) -> Result<Vec<String>> {
    if kind == "mod" && inst.loader == "vanilla" {
        bail!("Esta instancia es vanilla: crea una con un mod loader para usar mods.");
    }
    let key = cf_key(state)?;
    let dir = content_dir(state, &inst.id, kind)?;
    let mut queue = vec![mod_id.to_string()];
    let mut visited = HashSet::new();
    let mut installed = vec![];
    while let Some(mid) = queue.pop() {
        if !visited.insert(mid.clone()) {
            continue;
        }
        let existing = {
            let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
            db::find_content_by_project(&conn, &inst.id, kind, "curseforge", &mid)?
        };
        if mid != mod_id && existing.is_some() {
            continue;
        }
        let loader = if kind == "mod" { cf_loader(&inst.loader) } else { None };
        let mut files = cf_files(state, &key, &mid, &inst.mc_version, loader).await?;
        if files.is_empty() && inst.loader == "quilt" {
            files = cf_files(state, &key, &mid, &inst.mc_version, Some(4)).await?;
        }
        let Some(file) = files.iter().find(|f| f["isAvailable"].as_bool() != Some(false)).cloned() else {
            if mid == mod_id {
                bail!("No hay archivo compatible con Minecraft {} / {}", inst.mc_version, inst.loader);
            }
            continue;
        };
        let file_id = file["id"].as_u64().unwrap_or(0);
        let fname = crate::util::sanitize_file_name(file["fileName"].as_str().unwrap_or("mod.jar"));
        let url = match file["downloadUrl"].as_str() {
            Some(u) if !u.is_empty() => u.to_string(),
            _ => format!(
                "https://edge.forgecdn.net/files/{}/{}/{}",
                file_id / 1000,
                file_id % 1000,
                encode(&fname)
            ),
        };
        let sha1 = file["hashes"]
            .as_array()
            .and_then(|h| h.iter().find(|x| x["algo"].as_u64() == Some(1)))
            .and_then(|x| x["value"].as_str())
            .map(String::from);
        let info: Value = state
            .http
            .get(format!("{CURSEFORGE}/mods/{mid}"))
            .header("x-api-key", &key)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let title = info["data"]["name"].as_str().unwrap_or(&fname).to_string();
        emit_progress(app, &format!("Instalando {title}"), 0, 1);
        if let Some(old) = existing {
            if old != fname {
                let _ = remove(state, &inst.id, kind, &old);
            }
        }
        fetch(&state.http, &DlItem { url, path: dir.join(&fname), sha1, size: None }).await?;
        {
            let conn = state.db.lock().map_err(|_| anyhow!("db bloqueada"))?;
            db::insert_content(&conn, &inst.id, kind, &fname, "curseforge", &mid, &file_id.to_string(), &title)?;
        }
        emit_progress(app, &format!("Instalando {title}"), 1, 1);
        installed.push(title);
        for dep in file["dependencies"].as_array().cloned().unwrap_or_default() {
            if dep["relationType"].as_u64() == Some(3) {
                if let Some(id) = dep["modId"].as_u64() {
                    queue.push(id.to_string());
                }
            }
        }
    }
    Ok(installed)
}
