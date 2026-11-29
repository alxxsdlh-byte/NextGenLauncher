//! Manifiesto de versiones de Mojang, resolución de `inheritsFrom`, reglas,
//! librerías, nativos, assets y jar del cliente.

use crate::download::{emit_progress, fetch, fetch_all, DlItem};
use crate::state::AppState;
use crate::util;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct McVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub release_time: String,
    #[serde(default)]
    pub sha1: String,
}

/// Lista oficial de versiones (con caché para modo sin conexión).
pub async fn manifest(state: &AppState) -> Result<Vec<McVersion>> {
    let cache = state.cache_dir().join("version_manifest_v2.json");
    let fetched = async {
        let r = state.http.get(MANIFEST_URL).send().await?.error_for_status()?;
        r.text().await
    }
    .await;
    let text = match fetched {
        Ok(t) => {
            let _ = std::fs::create_dir_all(state.cache_dir());
            let _ = std::fs::write(&cache, &t);
            t
        }
        Err(e) => std::fs::read_to_string(&cache)
            .map_err(|_| anyhow!("Sin conexión y sin caché del manifiesto: {e}"))?,
    };
    let v: Value = serde_json::from_str(&text)?;
    Ok(serde_json::from_value(v["versions"].clone())?)
}

pub fn version_json_path(state: &AppState, id: &str) -> PathBuf {
    state.versions_dir().join(id).join(format!("{id}.json"))
}

/// Carga el JSON de una versión; si es vanilla y no existe, lo descarga.
pub async fn load_version_json(state: &AppState, id: &str) -> Result<Value> {
    let p = version_json_path(state, id);
    if !p.exists() {
        let list = manifest(state).await?;
        let v = list
            .iter()
            .find(|v| v.id == id)
            .ok_or_else(|| anyhow!("Versión {id} no encontrada en el manifiesto"))?;
        fetch(
            &state.http,
            &DlItem {
                url: v.url.clone(),
                path: p.clone(),
                sha1: (!v.sha1.is_empty()).then(|| v.sha1.clone()),
                size: None,
            },
        )
        .await?;
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(&p)?)?)
}

/// Resuelve la cadena `inheritsFrom` y devuelve un JSON combinado.
pub async fn resolve(state: &AppState, id: &str) -> Result<Value> {
    let mut chain = vec![load_version_json(state, id).await?];
    loop {
        let parent = chain
            .last()
            .and_then(|v| v.get("inheritsFrom"))
            .and_then(|v| v.as_str())
            .map(String::from);
        let Some(parent) = parent else { break };
        if chain.len() > 6 {
            bail!("Cadena inheritsFrom demasiado larga");
        }
        chain.push(load_version_json(state, &parent).await?);
    }
    let mut merged = chain.pop().unwrap();
    if merged.get("jar").is_none() {
        let base = merged["id"].as_str().unwrap_or(id).to_string();
        merged["jar"] = json!(base);
    }
    while let Some(child) = chain.pop() {
        merged = merge(merged, child);
    }
    Ok(merged)
}

fn lib_key(name: &str) -> String {
    let base = name.split('@').next().unwrap_or(name);
    let p: Vec<&str> = base.split(':').collect();
    match p.len() {
        n if n >= 4 => format!("{}:{}:{}", p[0], p[1], p[3]),
        n if n >= 2 => format!("{}:{}", p[0], p[1]),
        _ => name.to_string(),
    }
}

fn merge(parent: Value, child: Value) -> Value {
    let mut out = parent.clone();
    {
        let obj = out.as_object_mut().expect("version json object");
        if let Some(c) = child.as_object() {
            for (k, v) in c {
                if !matches!(k.as_str(), "libraries" | "arguments" | "inheritsFrom") {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
        // Librerías del hijo primero; las del padre con la misma clave se descartan.
        let child_libs = child["libraries"].as_array().cloned().unwrap_or_default();
        let keys: HashSet<String> = child_libs
            .iter()
            .filter_map(|l| l["name"].as_str())
            .map(lib_key)
            .collect();
        let mut libs = child_libs;
        for l in parent["libraries"].as_array().cloned().unwrap_or_default() {
            if let Some(n) = l["name"].as_str() {
                if keys.contains(&lib_key(n)) {
                    continue;
                }
            }
            libs.push(l);
        }
        obj.insert("libraries".into(), Value::Array(libs));

        if child.get("arguments").is_some() || parent.get("arguments").is_some() {
            let mut args = json!({ "game": [], "jvm": [] });
            for key in ["game", "jvm"] {
                let mut a = parent["arguments"][key].as_array().cloned().unwrap_or_default();
                a.extend(child["arguments"][key].as_array().cloned().unwrap_or_default());
                args[key] = Value::Array(a);
            }
            obj.insert("arguments".into(), args);
        }
        obj.remove("inheritsFrom");
    }
    out
}

fn our_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x86_64",
    }
}

/// Evalúa reglas `allow`/`disallow` por SO/arquitectura. Las reglas con
/// `features` (demo, resolución personalizada, quick play) se consideran falsas.
pub fn rules_allow(rules: Option<&Value>) -> bool {
    let Some(rules) = rules.and_then(|r| r.as_array()) else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        let allow = r["action"].as_str() == Some("allow");
        let mut matches = true;
        if let Some(os) = r.get("os") {
            if let Some(n) = os["name"].as_str() {
                if n != util::os_name() {
                    matches = false;
                }
            }
            if let Some(a) = os["arch"].as_str() {
                if a != our_arch() {
                    matches = false;
                }
            }
        }
        if r.get("features").is_some() {
            matches = false;
        }
        if matches {
            allowed = allow;
        }
    }
    allowed
}

/// Filtra nativos de LWJGL 3 por arquitectura (natives-windows, -x86, -arm64...).
fn native_classifier_ok(cls: &str) -> bool {
    let prefix = match util::os_name() {
        "windows" => "natives-windows",
        "osx" => "natives-macos",
        _ => "natives-linux",
    };
    let Some(rest) = cls.strip_prefix(prefix) else {
        return false;
    };
    let arch = std::env::consts::ARCH;
    match rest {
        "" => arch == "x86_64",
        "-x86" => arch == "x86",
        "-arm64" | "-aarch_64" | "-aarch64" => arch == "aarch64",
        "-arm32" => arch == "arm",
        _ => false,
    }
}

#[derive(Default)]
pub struct LibPlan {
    pub classpath: Vec<PathBuf>,
    /// (jar, aplanar) — `true` para nativos LWJGL3, `false` para nativos legacy.
    pub natives: Vec<(PathBuf, bool)>,
    pub downloads: Vec<DlItem>,
}

fn dl_from(obj: &Value, path: PathBuf) -> Option<DlItem> {
    let url = obj["url"].as_str().unwrap_or("");
    if url.is_empty() {
        return None;
    }
    Some(DlItem {
        url: url.to_string(),
        path,
        sha1: obj["sha1"].as_str().map(String::from),
        size: obj["size"].as_u64(),
    })
}

pub fn plan_libraries(state: &AppState, version: &Value) -> LibPlan {
    let libdir = state.libraries_dir();
    let mut plan = LibPlan::default();
    let mut seen = HashSet::new();
    let empty = vec![];
    for lib in version["libraries"].as_array().unwrap_or(&empty) {
        if !rules_allow(lib.get("rules")) {
            continue;
        }
        let Some(name) = lib["name"].as_str() else { continue };
        let parts: Vec<&str> = name.split('@').next().unwrap_or(name).split(':').collect();
        let classifier = parts.get(3).copied().unwrap_or("");
        let is_new_native = classifier.starts_with("natives-");
        if is_new_native && !native_classifier_ok(classifier) {
            continue;
        }
        let downloads = lib.get("downloads");
        let legacy_natives = lib.get("natives");
        let mut main: Option<PathBuf> = None;

        if let Some(a) = downloads.and_then(|d| d.get("artifact")) {
            if let Some(rel) = a["path"].as_str().map(String::from).or_else(|| util::maven_path(name)) {
                let p = libdir.join(&rel);
                if let Some(d) = dl_from(a, p.clone()) {
                    plan.downloads.push(d);
                }
                main = Some(p);
            }
        } else if legacy_natives.is_none() {
            // Estilo Maven (Fabric, Quilt, Forge antiguo)
            if let Some(rel) = util::maven_path(name) {
                let base = lib["url"].as_str().unwrap_or("https://libraries.minecraft.net/");
                let base = if base.ends_with('/') { base.to_string() } else { format!("{base}/") };
                let p = libdir.join(&rel);
                plan.downloads.push(DlItem {
                    url: format!("{base}{rel}"),
                    path: p.clone(),
                    sha1: lib["sha1"].as_str().map(String::from),
                    size: lib["size"].as_u64(),
                });
                main = Some(p);
            }
        }

        if let Some(p) = main {
            if is_new_native {
                plan.natives.push((p.clone(), true));
            }
            if seen.insert(p.clone()) {
                plan.classpath.push(p);
            }
        }

        if let Some(n) = legacy_natives {
            if let Some(cls) = n[util::os_name()].as_str() {
                let bits = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
                let cls = cls.replace("${arch}", bits);
                if let Some(c) = downloads.and_then(|d| d.get("classifiers")).and_then(|c| c.get(&cls)) {
                    if let Some(rel) = c["path"].as_str().map(String::from).or_else(|| util::maven_path(&format!("{name}:{cls}"))) {
                        let p = libdir.join(rel);
                        if let Some(d) = dl_from(c, p.clone()) {
                            plan.downloads.push(d);
                        }
                        plan.natives.push((p, false));
                    }
                } else if let Some(rel) = util::maven_path(&format!("{name}:{cls}")) {
                    let base = lib["url"].as_str().unwrap_or("https://libraries.minecraft.net/");
                    let base = if base.ends_with('/') { base.to_string() } else { format!("{base}/") };
                    let p = libdir.join(&rel);
                    plan.downloads.push(DlItem { url: format!("{base}{rel}"), path: p.clone(), sha1: None, size: None });
                    plan.natives.push((p, false));
                }
            }
        }
    }
    plan
}

pub struct Prepared {
    pub version: Value,
    pub classpath: Vec<PathBuf>,
    pub natives: Vec<(PathBuf, bool)>,
    pub client_jar: PathBuf,
    pub asset_index: String,
    pub assets_root: PathBuf,
    pub game_assets: PathBuf,
    pub java_major: u32,
    pub log_arg: Option<String>,
}

/// Garantiza que todos los archivos de la versión estén descargados.
pub async fn prepare(app: &AppHandle, state: &AppState, version_id: &str, game_dir: &Path) -> Result<Prepared> {
    emit_progress(app, "Resolviendo versión", 0, 1);
    let version = resolve(state, version_id).await?;
    let plan = plan_libraries(state, &version);
    let mut downloads = plan.downloads.clone();

    let jar_id = version["jar"].as_str().unwrap_or(version_id).to_string();
    let client_jar = state.versions_dir().join(&jar_id).join(format!("{jar_id}.jar"));
    if let Some(c) = version["downloads"].get("client") {
        if let Some(d) = dl_from(c, client_jar.clone()) {
            downloads.push(d);
        }
    }

    let mut log_arg = None;
    if let Some(l) = version["logging"]["client"].as_object() {
        let file = &l["file"];
        if let Some(fid) = file["id"].as_str() {
            let p = state.assets_dir().join("log_configs").join(fid);
            if let Some(d) = dl_from(file, p.clone()) {
                downloads.push(d);
                if let Some(arg) = l.get("argument").and_then(|a| a.as_str()) {
                    log_arg = Some(arg.replace("${path}", &p.display().to_string()));
                }
            }
        }
    }

    fetch_all(app, &state.http, downloads, "Descargando librerías").await?;

    // Como el launcher oficial: las versiones heredadas usan una copia del jar
    // del padre con el nombre de la versión hija (Forge la excluye vía -DignoreList).
    let mut client_jar = client_jar;
    let final_id = version["id"].as_str().unwrap_or(version_id).to_string();
    if final_id != jar_id && client_jar.exists() {
        let child_jar = state.versions_dir().join(&final_id).join(format!("{final_id}.jar"));
        let same = std::fs::metadata(&child_jar).ok().map(|m| m.len()) == std::fs::metadata(&client_jar).ok().map(|m| m.len());
        if !same {
            std::fs::create_dir_all(child_jar.parent().unwrap())?;
            std::fs::copy(&client_jar, &child_jar)?;
        }
        client_jar = child_jar;
    }
    let (asset_index, assets_root, game_assets) = ensure_assets(app, state, &version, game_dir).await?;
    let java_major = version["javaVersion"]["majorVersion"].as_u64().unwrap_or(8) as u32;

    Ok(Prepared {
        version,
        classpath: plan.classpath,
        natives: plan.natives,
        client_jar,
        asset_index,
        assets_root,
        game_assets,
        java_major,
        log_arg,
    })
}

async fn ensure_assets(app: &AppHandle, state: &AppState, version: &Value, game_dir: &Path) -> Result<(String, PathBuf, PathBuf)> {
    let idx = &version["assetIndex"];
    let id = idx["id"]
        .as_str()
        .or_else(|| version["assets"].as_str())
        .unwrap_or("legacy")
        .to_string();
    let assets = state.assets_dir();
    let index_path = assets.join("indexes").join(format!("{id}.json"));
    if let Some(url) = idx["url"].as_str() {
        fetch(
            &state.http,
            &DlItem {
                url: url.to_string(),
                path: index_path.clone(),
                sha1: idx["sha1"].as_str().map(String::from),
                size: None,
            },
        )
        .await?;
    }
    if !index_path.exists() {
        return Ok((id, assets.clone(), assets));
    }
    let index: Value = serde_json::from_str(&std::fs::read_to_string(&index_path)?)?;
    let empty = serde_json::Map::new();
    let objects = index["objects"].as_object().unwrap_or(&empty);
    let mut items = Vec::with_capacity(objects.len());
    for o in objects.values() {
        let Some(hash) = o["hash"].as_str() else { continue };
        if hash.len() < 2 {
            continue;
        }
        let sub = &hash[..2];
        items.push(DlItem {
            url: format!("https://resources.download.minecraft.net/{sub}/{hash}"),
            path: assets.join("objects").join(sub).join(hash),
            sha1: Some(hash.to_string()),
            size: o["size"].as_u64(),
        });
    }
    fetch_all(app, &state.http, items, "Descargando assets").await?;

    let is_virtual = index["virtual"].as_bool() == Some(true);
    let map_res = index["map_to_resources"].as_bool() == Some(true);
    let mut game_assets = assets.clone();
    if is_virtual || map_res {
        let target = if map_res {
            game_dir.join("resources")
        } else {
            assets.join("virtual").join(&id)
        };
        for (name, o) in objects {
            let Some(hash) = o["hash"].as_str() else { continue };
            let dst = target.join(name);
            if dst.exists() {
                continue;
            }
            if let Some(p) = dst.parent() {
                std::fs::create_dir_all(p)?;
            }
            let src = assets.join("objects").join(&hash[..2]).join(hash);
            let _ = std::fs::copy(src, dst);
        }
        game_assets = target;
    }
    Ok((id, assets, game_assets))
}

/// Recoge argumentos (cadenas o `{rules, value}`) de un array del JSON.
pub fn collect_args(list: &Value, out: &mut Vec<String>) {
    let Some(arr) = list.as_array() else { return };
    for a in arr {
        if let Some(s) = a.as_str() {
            out.push(s.to_string());
        } else if a.is_object() && rules_allow(a.get("rules")) {
            match &a["value"] {
                Value::String(s) => out.push(s.clone()),
                Value::Array(v) => out.extend(v.iter().filter_map(|x| x.as_str().map(String::from))),
                _ => {}
            }
        }
    }
}
