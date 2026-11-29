//! Construcción de la línea de comandos de Java y ejecución del juego.

use crate::db::Instance;
use crate::minecraft::{self, collect_args};
use crate::state::AppState;
use crate::util;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

/// Flags de JVM optimizados (basados en los flags de Aikar para G1GC).
pub const OPTIMIZED_FLAGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:+AlwaysPreTouch",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:InitiatingHeapOccupancyPercent=15",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:+PerfDisableSharedMem",
    "-XX:MaxTenuringThreshold=1",
];

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub instance_id: String,
    pub line: String,
    pub stream: String,
}

impl LogLine {
    pub fn new(id: &str, line: &str, stream: &str) -> Self {
        LogLine {
            instance_id: id.into(),
            line: line.into(),
            stream: stream.into(),
        }
    }
}

pub fn emit_log(app: &AppHandle, id: &str, line: &str, stream: &str) {
    let _ = app.emit("game-log", LogLine::new(id, line, stream));
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub instance_id: String,
    pub running: bool,
    pub exit_code: Option<i32>,
}

pub struct LaunchAuth {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub xuid: String,
    pub user_type: String,
}

pub async fn launch(app: AppHandle, inst: Instance, auth: LaunchAuth) -> Result<()> {
    let state = app.state::<AppState>();
    let id = inst.id.clone();
    let game_dir = state.instance_game_dir(&id);
    std::fs::create_dir_all(&game_dir)?;

    emit_log(&app, &id, &format!("[NextGen] Preparando {} ({})", inst.name, inst.version_id), "launcher");
    let prepared = minecraft::prepare(&app, &state, &inst.version_id, &game_dir).await?;

    let java: PathBuf = if !inst.java_path.trim().is_empty() {
        PathBuf::from(inst.java_path.trim())
    } else {
        crate::java::ensure(&app, &state, prepared.java_major).await?
    };
    emit_log(&app, &id, &format!("[NextGen] Java: {} (requerido: {})", java.display(), prepared.java_major), "launcher");

    // Nativos
    let natives_dir = state.instance_dir(&id).join("natives");
    let _ = std::fs::remove_dir_all(&natives_dir);
    std::fs::create_dir_all(&natives_dir)?;
    for (jar, flat) in &prepared.natives {
        if jar.exists() {
            if let Err(e) = util::extract_zip(jar, &natives_dir, *flat) {
                emit_log(&app, &id, &format!("[NextGen] Aviso al extraer nativos {}: {e}", jar.display()), "launcher");
            }
        }
    }

    let mut cp: Vec<String> = prepared.classpath.iter().map(|p| p.display().to_string()).collect();
    if prepared.client_jar.exists() {
        cp.push(prepared.client_jar.display().to_string());
    }
    let classpath = cp.join(util::cp_sep());
    let v = &prepared.version;
    let version_name = v["id"].as_str().unwrap_or(&inst.version_id).to_string();

    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", auth.username.clone()),
        ("version_name", version_name.clone()),
        ("game_directory", game_dir.display().to_string()),
        ("assets_root", prepared.assets_root.display().to_string()),
        ("game_assets", prepared.game_assets.display().to_string()),
        ("assets_index_name", prepared.asset_index.clone()),
        ("auth_uuid", auth.uuid.clone()),
        ("auth_access_token", auth.access_token.clone()),
        ("auth_session", format!("token:{}:{}", auth.access_token, auth.uuid)),
        ("auth_xuid", auth.xuid.clone()),
        ("clientid", String::new()),
        ("user_type", auth.user_type.clone()),
        ("user_properties", "{}".into()),
        ("version_type", v["type"].as_str().unwrap_or("release").to_string()),
        ("natives_directory", natives_dir.display().to_string()),
        ("launcher_name", "NextGenLauncher".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("classpath", classpath.clone()),
        ("classpath_separator", util::cp_sep().into()),
        ("library_directory", state.libraries_dir().display().to_string()),
        ("resolution_width", inst.width.to_string()),
        ("resolution_height", inst.height.to_string()),
    ]);
    let subst = |s: &str| -> String {
        let mut out = s.to_string();
        if out.contains("${") {
            for (k, val) in &vars {
                out = out.replace(&format!("${{{k}}}"), val);
            }
        }
        out
    };

    let min_ram = inst.min_ram.max(256);
    let max_ram = inst.max_ram.max(min_ram);
    let mut args: Vec<String> = vec![format!("-Xms{min_ram}M"), format!("-Xmx{max_ram}M")];
    let optimized = state.setting("optimized_flags").map(|v| v == "true").unwrap_or(true);
    if optimized && prepared.java_major >= 8 {
        args.extend(OPTIMIZED_FLAGS.iter().map(|s| s.to_string()));
    }
    args.extend(inst.jvm_args.split_whitespace().map(String::from));

    let mut jvm = vec![];
    if v["arguments"]["jvm"].is_array() {
        collect_args(&v["arguments"]["jvm"], &mut jvm);
    } else {
        jvm.extend(
            [
                "-Djava.library.path=${natives_directory}",
                "-Dminecraft.launcher.brand=${launcher_name}",
                "-Dminecraft.launcher.version=${launcher_version}",
                "-cp",
                "${classpath}",
            ]
            .map(String::from),
        );
    }
    args.extend(jvm.iter().map(|a| subst(a)));
    if let Some(l) = &prepared.log_arg {
        args.push(l.clone());
    }
    args.push(
        v["mainClass"]
            .as_str()
            .context("El JSON de versión no tiene mainClass")?
            .to_string(),
    );

    let mut game = vec![];
    if v["arguments"]["game"].is_array() {
        collect_args(&v["arguments"]["game"], &mut game);
    } else if let Some(s) = v["minecraftArguments"].as_str() {
        game.extend(s.split_whitespace().map(String::from));
    }
    args.extend(game.iter().map(|a| subst(a)));
    if inst.width > 0 && inst.height > 0 {
        args.extend(["--width".into(), inst.width.to_string(), "--height".into(), inst.height.to_string()]);
    }

    // Log de la línea de comandos sin el token.
    let token = auth.access_token.clone();
    let censor = move |s: &str| -> String {
        if token.len() > 8 {
            s.replace(&token, "********")
        } else {
            s.to_string()
        }
    };
    emit_log(&app, &id, &format!("[NextGen] {} {}", java.display(), censor(&args.join(" "))), "launcher");

    let mut cmd = tokio::process::Command::new(&java);
    cmd.args(&args)
        .current_dir(&game_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    util::hide_console(&mut cmd);
    let mut child = cmd.spawn().with_context(|| format!("No se pudo iniciar Java en {}", java.display()))?;

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    for (pipe, stream) in [(Box::new(stdout) as Box<dyn tokio::io::AsyncRead + Unpin + Send>, "stdout"), (Box::new(stderr), "stderr")] {
        let app2 = app.clone();
        let id2 = id.clone();
        let censor2 = censor.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(pipe).lines();
            let mut xml = Log4jXml::default();
            while let Ok(Some(l)) = lines.next_line().await {
                for out in xml.feed(&l) {
                    emit_log(&app2, &id2, &censor2(&out), stream);
                }
            }
        });
    }

    let (tx, rx) = oneshot::channel::<()>();
    state.running.lock().await.insert(id.clone(), tx);
    let _ = app.emit("game-state", GameState { instance_id: id.clone(), running: true, exit_code: None });

    let started = util::now();
    let app2 = app.clone();
    tokio::spawn(async move {
        let code = tokio::select! {
            status = child.wait() => status.ok().and_then(|s| s.code()),
            _ = rx => {
                let _ = child.kill().await;
                Some(-1)
            }
        };
        let state = app2.state::<AppState>();
        state.running.lock().await.remove(&id);
        if let Ok(db) = state.db.lock() {
            let _ = crate::db::add_playtime(&db, &id, started, util::now() - started);
        }
        emit_log(&app2, &id, &format!("[NextGen] El juego terminó con código {}", code.map(|c| c.to_string()).unwrap_or("?".into())), "launcher");
        let _ = app2.emit("game-state", GameState { instance_id: id, running: false, exit_code: code });
    });
    Ok(())
}

/// Convierte la salida XML de log4j (configuración de logging de Mojang) en
/// líneas legibles `[hora] [hilo/NIVEL]: mensaje`. Las líneas que no son XML pasan tal cual.
#[derive(Default)]
struct Log4jXml {
    prefix: String,
    in_cdata: bool,
}

fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let start = line.find(&key)? + key.len();
    let end = line[start..].find('"')?;
    Some(&line[start..start + end])
}

impl Log4jXml {
    fn feed(&mut self, line: &str) -> Vec<String> {
        let t = line.trim();
        if self.in_cdata {
            if let Some(end) = line.find("]]>") {
                self.in_cdata = false;
                let s = &line[..end];
                return if s.is_empty() { vec![] } else { vec![s.to_string()] };
            }
            return vec![line.to_string()];
        }
        if t.starts_with("<log4j:Event") {
            let level = attr(t, "level").unwrap_or("INFO");
            let thread = attr(t, "thread").unwrap_or("main");
            let time = attr(t, "timestamp")
                .and_then(|ms| ms.parse::<i64>().ok())
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
                .unwrap_or_default();
            self.prefix = format!("[{time}] [{thread}/{level}]: ");
            return vec![];
        }
        if t.starts_with("</log4j:Event") || t == "</log4j:Message>" || t == "</log4j:Throwable>" {
            return vec![];
        }
        for tag in ["<log4j:Message><![CDATA[", "<log4j:Throwable><![CDATA["] {
            if let Some(rest) = t.strip_prefix(tag) {
                let prefix = if tag.contains("Message") { self.prefix.clone() } else { String::new() };
                if let Some(end) = rest.find("]]>") {
                    return vec![format!("{prefix}{}", &rest[..end])];
                }
                self.in_cdata = true;
                return vec![format!("{prefix}{rest}")];
            }
        }
        vec![line.to_string()]
    }
}

#[cfg(test)]
mod tests {
    use super::Log4jXml;
    #[test]
    fn parses_log4j_xml() {
        let mut p = Log4jXml::default();
        assert!(p.feed(r#"  <log4j:Event logger="x" timestamp="1700000000000" level="WARN" thread="Render thread">"#).is_empty());
        let out = p.feed("    <log4j:Message><![CDATA[Hola mundo]]></log4j:Message>");
        assert!(out[0].ends_with("[Render thread/WARN]: Hola mundo"));
        assert!(p.feed("  </log4j:Event>").is_empty());
        assert_eq!(p.feed("    <log4j:Message><![CDATA[Loading 2 mods:")[0].ends_with("Loading 2 mods:"), true);
        assert_eq!(p.feed("\t- a"), vec!["\t- a".to_string()]);
        assert_eq!(p.feed("\t- b]]></log4j:Message>"), vec!["\t- b".to_string()]);
        assert_eq!(p.feed("plain line"), vec!["plain line".to_string()]);
    }
}
