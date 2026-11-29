//! Detección de instalaciones de Java y descarga automática (Eclipse Temurin).

use crate::download::fetch_with_progress;
use crate::state::AppState;
use crate::util;
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstall {
    pub path: String,
    pub major: u32,
    pub version: String,
    pub arch: String,
    pub managed: bool,
}

/// Parsea la salida de `java -version`.
pub fn parse_version(out: &str) -> Option<(String, u32)> {
    let start = out.find("version \"")? + 9;
    let rest = &out[start..];
    let end = rest.find('"')?;
    let ver = rest[..end].to_string();
    let major = if let Some(r) = ver.strip_prefix("1.") {
        r.split(['.', '_', '-', '+']).next()?.parse().ok()?
    } else {
        ver.split(['.', '_', '-', '+']).next()?.parse().ok()?
    };
    Some((ver, major))
}

async fn probe(bin: &Path, managed: bool) -> Option<JavaInstall> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("-version");
    util::hide_console(&mut cmd);
    let out = tokio::time::timeout(std::time::Duration::from_secs(8), cmd.output())
        .await
        .ok()?
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let (version, major) = parse_version(&text)?;
    let arch = if text.contains("64-Bit") || text.contains("64-bit") { "x64" } else { "x86" };
    Some(JavaInstall {
        path: bin.display().to_string(),
        major,
        version,
        arch: arch.into(),
        managed,
    })
}

fn candidate_homes(state: &AppState) -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = vec![];
    if let Ok(rd) = std::fs::read_dir(state.java_dir()) {
        for e in rd.flatten() {
            v.push((e.path(), true));
        }
    }
    if let Ok(h) = std::env::var("JAVA_HOME") {
        v.push((PathBuf::from(h), false));
    }
    let mut bases: Vec<PathBuf> = vec![];
    if cfg!(windows) {
        for env in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(pf) = std::env::var(env) {
                for vendor in [
                    "Java",
                    "Eclipse Adoptium",
                    "Eclipse Foundation",
                    "AdoptOpenJDK",
                    "Zulu",
                    "Microsoft",
                    "BellSoft",
                    "Amazon Corretto",
                    "Semeru",
                ] {
                    bases.push(PathBuf::from(&pf).join(vendor));
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            bases.push(PathBuf::from(appdata).join(".minecraft").join("runtime"));
        }
    } else {
        bases.push("/usr/lib/jvm".into());
        bases.push("/usr/lib64/jvm".into());
        bases.push("/opt/java".into());
        bases.push("/opt/jdk".into());
        if let Ok(home) = std::env::var("HOME") {
            bases.push(PathBuf::from(&home).join(".sdkman/candidates/java"));
            bases.push(PathBuf::from(&home).join(".jdks"));
        }
    }
    for b in bases {
        if let Ok(rd) = std::fs::read_dir(&b) {
            for e in rd.flatten() {
                v.push((e.path(), false));
            }
        }
    }
    v
}

/// Lista todas las instalaciones de Java encontradas.
pub async fn detect(state: &AppState) -> Vec<JavaInstall> {
    let mut bins: Vec<(PathBuf, bool)> = vec![];
    for (home, managed) in candidate_homes(state) {
        if let Some(b) = util::find_java_bin(&home, 3) {
            bins.push((b, managed));
        }
    }
    // java del PATH
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let b = dir.join(util::java_exe_name());
            if b.is_file() {
                bins.push((b, false));
            }
        }
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    for (b, managed) in bins {
        let key = std::fs::canonicalize(&b).unwrap_or(b.clone());
        if !seen.insert(key) {
            continue;
        }
        if let Some(j) = probe(&b, managed).await {
            out.push(j);
        }
    }
    out.sort_by(|a, b| b.major.cmp(&a.major).then(b.managed.cmp(&a.managed)));
    out
}

/// Descarga Eclipse Temurin (JRE) de la versión mayor indicada.
pub async fn download(app: &AppHandle, state: &AppState, major: u32) -> Result<JavaInstall> {
    let os = if cfg!(windows) { "windows" } else { "linux" };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86" => "x86",
        _ => "x64",
    };
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let mut url = format!(
        "https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/jre/hotspot/normal/eclipse"
    );
    // Algunas versiones no publican JRE para todas las plataformas: probar JDK.
    let head = state.http.head(&url).send().await;
    if !matches!(head, Ok(ref r) if r.status().is_success()) {
        url = format!("https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/jdk/hotspot/normal/eclipse");
    }
    let archive = state.cache_dir().join(format!("temurin-{major}.{ext}"));
    let task = format!("Descargando Java {major}");
    fetch_with_progress(app, &state.http, &url, &archive, &task)
        .await
        .with_context(|| format!("No se pudo descargar Java {major}"))?;
    let dest = state.java_dir().join(format!("temurin-{major}"));
    if dest.exists() {
        let _ = std::fs::remove_dir_all(&dest);
    }
    std::fs::create_dir_all(&dest)?;
    crate::download::emit_progress(app, &format!("Extrayendo Java {major}"), 0, 1);
    let (a, d) = (archive.clone(), dest.clone());
    tokio::task::spawn_blocking(move || util::extract_archive_full(&a, &d)).await??;
    let _ = std::fs::remove_file(&archive);
    crate::download::emit_progress(app, &format!("Extrayendo Java {major}"), 1, 1);
    let bin = util::find_java_bin(&dest, 3).ok_or_else(|| anyhow!("No se encontró bin/java tras extraer"))?;
    probe(&bin, true)
        .await
        .ok_or_else(|| anyhow!("El Java descargado no responde"))
}

/// Devuelve un ejecutable de Java de la versión mayor requerida,
/// descargándolo si no hay uno compatible y la descarga automática está activa.
pub async fn ensure(app: &AppHandle, state: &AppState, major: u32) -> Result<PathBuf> {
    let installs = detect(state).await;
    if let Some(j) = installs.iter().find(|j| j.major == major && j.arch != "x86") {
        return Ok(PathBuf::from(&j.path));
    }
    let auto = state.setting("java_auto_download").map(|v| v != "false").unwrap_or(true);
    if !auto {
        bail!("No se encontró Java {major}. Instálalo o activa la descarga automática en Ajustes.");
    }
    let j = download(app, state, major).await?;
    Ok(PathBuf::from(j.path))
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("openjdk version \"21.0.2\" 2024-01-16").unwrap().1, 21);
        assert_eq!(parse_version("java version \"1.8.0_381\"").unwrap().1, 8);
        assert_eq!(parse_version("openjdk version \"17\" 2021-09-14").unwrap().1, 17);
    }
}
