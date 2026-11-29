//! Instalación de mod loaders: Fabric, Quilt, Forge y NeoForge.

use crate::download::emit_progress;
use crate::minecraft;
use crate::state::AppState;
use crate::util;
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersion {
    /// Identificador completo usado para instalar.
    pub version: String,
    /// Texto a mostrar.
    pub label: String,
    pub stable: bool,
}

const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

fn maven_versions(xml: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = xml;
    while let Some(s) = rest.find("<version>") {
        let after = &rest[s + 9..];
        let Some(e) = after.find("</version>") else { break };
        out.push(after[..e].trim().to_string());
        rest = &after[e..];
    }
    out
}

/// "21.1.77" -> "1.21.1", "20.4.237" -> "1.20.4", "21.0.x" -> "1.21", "26.1.0.3" -> "26.1".
pub fn neoforge_mc_version(v: &str) -> Option<String> {
    let parts: Vec<&str> = v.split(['.', '-']).collect();
    let major: u32 = parts.first()?.parse().ok()?;
    let minor: u32 = parts.get(1)?.parse().ok()?;
    if major >= 25 {
        // Esquema por año de Minecraft (26.1, 26.1.1...).
        let patch: u32 = if parts.len() >= 4 { parts.get(2)?.parse().unwrap_or(0) } else { 0 };
        return Some(if patch == 0 { format!("{major}.{minor}") } else { format!("{major}.{minor}.{patch}") });
    }
    Some(if minor == 0 { format!("1.{major}") } else { format!("1.{major}.{minor}") })
}

fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

/// Más nuevas primero (los maven-metadata.xml no vienen ordenados).
fn sort_desc(v: &mut [LoaderVersion]) {
    v.sort_by(|a, b| version_key(&b.version).cmp(&version_key(&a.version)));
}

pub async fn list_versions(state: &AppState, loader: &str, mc: &str) -> Result<Vec<LoaderVersion>> {
    let http = &state.http;
    match loader {
        "fabric" | "quilt" => {
            let url = if loader == "fabric" {
                format!("https://meta.fabricmc.net/v2/versions/loader/{mc}")
            } else {
                format!("https://meta.quiltmc.org/v3/versions/loader/{mc}")
            };
            let v: Vec<Value> = http.get(url).send().await?.error_for_status()?.json().await?;
            Ok(v.iter()
                .filter_map(|e| {
                    let ver = e["loader"]["version"].as_str()?.to_string();
                    let stable = e["loader"]["stable"]
                        .as_bool()
                        .unwrap_or(!ver.contains("beta") && !ver.contains("pre"));
                    Some(LoaderVersion { label: ver.clone(), version: ver, stable })
                })
                .collect())
        }
        "forge" => {
            let xml = http
                .get(format!("{FORGE_MAVEN}/maven-metadata.xml"))
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let prefix = format!("{mc}-");
            let mut out: Vec<LoaderVersion> = maven_versions(&xml)
                .into_iter()
                .filter(|v| v.starts_with(&prefix))
                .map(|v| LoaderVersion {
                    label: v[prefix.len()..].to_string(),
                    version: v,
                    stable: true,
                })
                .collect();
            sort_desc(&mut out);
            Ok(out)
        }
        "neoforge" => {
            let xml = http
                .get(format!("{NEOFORGE_MAVEN}/maven-metadata.xml"))
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let mut out: Vec<LoaderVersion> = maven_versions(&xml)
                .into_iter()
                .filter(|v| neoforge_mc_version(v).as_deref() == Some(mc))
                .map(|v| LoaderVersion {
                    label: v.clone(),
                    stable: !v.contains("beta") && !v.contains("alpha"),
                    version: v,
                })
                .collect();
            sort_desc(&mut out);
            Ok(out)
        }
        "vanilla" => Ok(vec![]),
        other => bail!("Loader desconocido: {other}"),
    }
}

/// Fabric/Quilt: descarga el perfil JSON y lo guarda como versión.
pub async fn install_fabric_like(state: &AppState, loader: &str, mc: &str, loader_version: &str) -> Result<String> {
    let url = if loader == "fabric" {
        format!("https://meta.fabricmc.net/v2/versions/loader/{mc}/{loader_version}/profile/json")
    } else {
        format!("https://meta.quiltmc.org/v3/versions/loader/{mc}/{loader_version}/profile/json")
    };
    let profile: Value = state.http.get(url).send().await?.error_for_status()?.json().await?;
    let id = profile["id"]
        .as_str()
        .ok_or_else(|| anyhow!("Perfil de {loader} sin id"))?
        .to_string();
    let p = minecraft::version_json_path(state, &id);
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(&p, serde_json::to_string_pretty(&profile)?)?;
    Ok(id)
}

fn installer_version_id(jar: &Path) -> Result<String> {
    let f = std::fs::File::open(jar)?;
    let mut zip = zip::ZipArchive::new(f)?;
    if let Ok(mut e) = zip.by_name("version.json") {
        let mut s = String::new();
        e.read_to_string(&mut s)?;
        let v: Value = serde_json::from_str(&s)?;
        if let Some(id) = v["id"].as_str() {
            return Ok(id.to_string());
        }
    }
    let mut e = zip.by_name("install_profile.json")?;
    let mut s = String::new();
    e.read_to_string(&mut s)?;
    let v: Value = serde_json::from_str(&s)?;
    v["versionInfo"]["id"]
        .as_str()
        .or_else(|| v["version"].as_str())
        .map(String::from)
        .ok_or_else(|| anyhow!("No se pudo leer el id de versión del instalador"))
}

async fn run_installer(app: &AppHandle, java: &Path, jar: &Path, flag: &str, root: &Path, instance_id: &str) -> Result<bool> {
    let mut cmd = tokio::process::Command::new(java);
    cmd.arg("-jar")
        .arg(jar)
        .arg(flag)
        .arg(root)
        .current_dir(jar.parent().unwrap())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null());
    util::hide_console(&mut cmd);
    let mut child = cmd.spawn().context("No se pudo ejecutar el instalador")?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (a1, a2) = (app.clone(), app.clone());
    let (i1, i2) = (instance_id.to_string(), instance_id.to_string());
    let t1 = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            crate::launch::emit_log(&a1, &i1, &l, "installer");
        }
    });
    let t2 = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            crate::launch::emit_log(&a2, &i2, &l, "installer");
        }
    });
    let status = child.wait().await?;
    let _ = t1.await;
    let _ = t2.await;
    Ok(status.success())
}

/// Forge/NeoForge: descarga y ejecuta el instalador oficial en modo cliente
/// sobre la carpeta raíz (estructura compatible con .minecraft).
pub async fn install_forge_like(app: &AppHandle, state: &AppState, loader: &str, mc: &str, version: &str, instance_id: &str) -> Result<String> {
    let url = if loader == "forge" {
        format!("{FORGE_MAVEN}/{version}/forge-{version}-installer.jar")
    } else {
        format!("{NEOFORGE_MAVEN}/{version}/neoforge-{version}-installer.jar")
    };
    let dir = state.cache_dir().join("installers");
    std::fs::create_dir_all(&dir)?;
    let jar = dir.join(format!("{loader}-{version}-installer.jar"));
    crate::download::fetch_with_progress(app, &state.http, &url, &jar, &format!("Descargando instalador de {loader}")).await?;
    let id = installer_version_id(&jar)?;

    // El instalador exige un launcher_profiles.json en la carpeta destino.
    let profiles = state.root.join("launcher_profiles.json");
    if !profiles.exists() {
        std::fs::write(&profiles, r#"{"profiles":{},"selectedProfile":null}"#)?;
    }

    // Java adecuado para la versión de Minecraft.
    let vanilla = minecraft::resolve(state, mc).await?;
    let major = vanilla["javaVersion"]["majorVersion"].as_u64().unwrap_or(8) as u32;
    let java = crate::java::ensure(app, state, major).await?;

    emit_progress(app, &format!("Ejecutando instalador de {loader}"), 0, 1);
    let _ = app.emit("game-log", crate::launch::LogLine::new(instance_id, &format!("[NextGen] Ejecutando instalador {loader} {version}"), "launcher"));
    let mut ok = run_installer(app, &java, &jar, "--installClient", &state.root, instance_id).await?;
    if !ok {
        ok = run_installer(app, &java, &jar, "--install-client", &state.root, instance_id).await?;
    }
    if !ok || !minecraft::version_json_path(state, &id).exists() {
        bail!("El instalador de {loader} falló. Revisa la consola de la instancia.");
    }
    emit_progress(app, &format!("Ejecutando instalador de {loader}"), 1, 1);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neoforge_mapping() {
        assert_eq!(neoforge_mc_version("21.1.77").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_mc_version("20.4.237").as_deref(), Some("1.20.4"));
        assert_eq!(neoforge_mc_version("21.0.10-beta").as_deref(), Some("1.21"));
    }
    #[test]
    fn maven_parse() {
        let xml = "<versions><version>1.20.1-47.2.0</version><version>1.20.1-47.3.0</version></versions>";
        assert_eq!(maven_versions(xml), vec!["1.20.1-47.2.0", "1.20.1-47.3.0"]);
    }
}
