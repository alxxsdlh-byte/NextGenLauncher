//! Descargas concurrentes con verificación SHA-1, reintentos y eventos de progreso.

use anyhow::{bail, Context, Result};
use futures::stream::{self, StreamExt};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

#[derive(Clone, Debug)]
pub struct DlItem {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub task: String,
    pub current: u64,
    pub total: u64,
}

pub fn emit_progress(app: &AppHandle, task: &str, current: u64, total: u64) {
    let _ = app.emit(
        "progress",
        Progress {
            task: task.to_string(),
            current,
            total,
        },
    );
}

pub fn sha1_file(path: &Path) -> Result<String> {
    let data = std::fs::read(path)?;
    Ok(hex::encode(Sha1::digest(&data)))
}

fn is_valid(item: &DlItem) -> bool {
    let Ok(meta) = std::fs::metadata(&item.path) else {
        return false;
    };
    if let Some(size) = item.size {
        if size > 0 {
            return meta.len() == size;
        }
    }
    match &item.sha1 {
        Some(h) => sha1_file(&item.path)
            .map(|x| x.eq_ignore_ascii_case(h))
            .unwrap_or(false),
        None => meta.len() > 0,
    }
}

fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

async fn try_fetch(http: &reqwest::Client, item: &DlItem) -> Result<()> {
    let bytes = http
        .get(&item.url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    if let Some(h) = &item.sha1 {
        let got = hex::encode(Sha1::digest(&bytes));
        if !got.eq_ignore_ascii_case(h) {
            bail!("SHA-1 no coincide (esperado {h}, obtenido {got})");
        }
    }
    let tmp = part_path(&item.path);
    tokio::fs::write(&tmp, &bytes).await?;
    tokio::fs::rename(&tmp, &item.path).await?;
    Ok(())
}

/// Descarga un archivo si falta o está corrupto.
pub async fn fetch(http: &reqwest::Client, item: &DlItem) -> Result<()> {
    if is_valid(item) {
        return Ok(());
    }
    if let Some(p) = item.path.parent() {
        tokio::fs::create_dir_all(p).await?;
    }
    let mut last = None;
    for attempt in 0..3u64 {
        match try_fetch(http, item).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_millis(400 * (attempt + 1))).await;
            }
        }
    }
    Err(last.unwrap()).with_context(|| format!("descargando {}", item.url))
}

/// Descarga en paralelo (24 conexiones) emitiendo progreso.
pub async fn fetch_all(app: &AppHandle, http: &reqwest::Client, items: Vec<DlItem>, task: &str) -> Result<()> {
    let total = items.len() as u64;
    if total == 0 {
        return Ok(());
    }
    let done = Arc::new(AtomicU64::new(0));
    emit_progress(app, task, 0, total);
    let results: Vec<Result<()>> = stream::iter(items)
        .map(|it| {
            let http = http.clone();
            let done = done.clone();
            let app = app.clone();
            let task = task.to_string();
            async move {
                let r = fetch(&http, &it).await;
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                if n % 16 == 0 || n == total {
                    emit_progress(&app, &task, n, total);
                }
                r
            }
        })
        .buffer_unordered(24)
        .collect()
        .await;
    let errs: Vec<String> = results
        .into_iter()
        .filter_map(|r| r.err().map(|e| format!("{e:#}")))
        .collect();
    if !errs.is_empty() {
        bail!("{} descargas fallaron. Primera: {}", errs.len(), errs[0]);
    }
    Ok(())
}

/// Descarga un archivo grande en streaming mostrando bytes descargados.
pub async fn fetch_with_progress(app: &AppHandle, http: &reqwest::Client, url: &str, path: &Path, task: &str) -> Result<()> {
    if let Some(p) = path.parent() {
        tokio::fs::create_dir_all(p).await?;
    }
    let mut resp = http.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let tmp = part_path(path);
    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut got: u64 = 0;
    let mut last_emit = 0u64;
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        got += chunk.len() as u64;
        if got - last_emit > 512 * 1024 {
            last_emit = got;
            emit_progress(app, task, got, total);
        }
    }
    file.flush().await?;
    drop(file);
    tokio::fs::rename(&tmp, path).await?;
    emit_progress(app, task, total.max(got), total.max(got));
    Ok(())
}
