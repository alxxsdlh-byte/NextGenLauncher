//! NextGen Launcher — backend en Rust (Tauri 2).

mod auth;
mod commands;
mod content;
mod db;
mod download;
mod java;
mod launch;
mod loaders;
mod minecraft;
#[cfg(debug_assertions)]
mod selftest;
mod state;
mod util;

use state::AppState;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            std::fs::create_dir_all(&root)?;
            let conn = db::open(&root.join("launcher.db"))?;
            let http = reqwest::Client::builder()
                .user_agent(concat!("NextGenLauncher/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(std::time::Duration::from_secs(15))
                .build()?;
            app.manage(AppState {
                db: Mutex::new(conn),
                root,
                http,
                running: tokio::sync::Mutex::new(HashMap::new()),
            });
            #[cfg(debug_assertions)]
            if let Ok(spec) = std::env::var("NEXTGEN_SELFTEST") {
                selftest::start(app.handle().clone(), spec);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system_info,
            commands::open_path,
            commands::open_url,
            commands::get_settings,
            commands::set_setting,
            commands::list_mc_versions,
            commands::list_loader_versions,
            commands::list_instances,
            commands::get_instance,
            commands::create_instance,
            commands::update_instance,
            commands::change_instance_version,
            commands::delete_instance,
            commands::instance_path,
            commands::install_instance,
            commands::launch_instance,
            commands::kill_instance,
            commands::running_instances,
            commands::list_accounts,
            commands::add_offline_account,
            commands::msa_configured,
            commands::msa_start,
            commands::msa_finish,
            commands::set_active_account,
            commands::remove_account,
            commands::list_java,
            commands::download_java,
            commands::list_content,
            commands::toggle_content,
            commands::delete_content,
            commands::add_local_content,
            commands::content_path,
            commands::search_content,
            commands::install_content,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar NextGen Launcher");
}
