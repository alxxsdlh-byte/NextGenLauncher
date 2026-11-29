use rusqlite::Connection;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::sync::oneshot;

/// Estado global compartido por todos los comandos.
///
/// La carpeta raíz replica la estructura de `.minecraft` (libraries/, versions/,
/// assets/) para que los instaladores oficiales de Forge/NeoForge funcionen
/// directamente sobre ella. Las instancias viven en `instances/<id>/`.
pub struct AppState {
    pub db: Mutex<Connection>,
    pub root: PathBuf,
    pub http: reqwest::Client,
    /// Instancias en ejecución: id -> canal para pedir que se cierre el proceso.
    pub running: tokio::sync::Mutex<HashMap<String, oneshot::Sender<()>>>,
}

impl AppState {
    pub fn libraries_dir(&self) -> PathBuf {
        self.root.join("libraries")
    }
    pub fn versions_dir(&self) -> PathBuf {
        self.root.join("versions")
    }
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn java_dir(&self) -> PathBuf {
        self.root.join("java")
    }
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }
    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }
    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances_dir().join(id)
    }
    pub fn instance_game_dir(&self, id: &str) -> PathBuf {
        self.instance_dir(id).join("minecraft")
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        let db = self.db.lock().ok()?;
        crate::db::get_setting(&db, key)
    }
}
