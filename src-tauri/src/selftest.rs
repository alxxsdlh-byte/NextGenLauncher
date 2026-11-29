//! Autoprueba de extremo a extremo (solo builds de depuración).
//! `NEXTGEN_SELFTEST=1.21.1:fabric cargo run` instala la versión, la lanza con
//! una cuenta de prueba, imprime la consola y cierra el juego tras unos segundos.

use crate::db::{self, Instance};
use crate::launch::{self, LaunchAuth};
use crate::state::AppState;
use crate::{loaders, util};
use tauri::{AppHandle, Listener, Manager};

pub fn start(app: AppHandle, spec: String) {
    app.listen_any("game-log", |e| println!("[log] {}", e.payload()));
    app.listen_any("game-state", |e| println!("[state] {}", e.payload()));
    tauri::async_runtime::spawn(async move {
        let code = match run(&app, &spec).await {
            Ok(()) => 0,
            Err(e) => {
                println!("[selftest] ERROR: {e:#}");
                1
            }
        };
        app.exit(code);
    });
}

async fn run(app: &AppHandle, spec: &str) -> anyhow::Result<()> {
    let state = app.state::<AppState>();
    let (mc, loader) = spec.split_once(':').unwrap_or((spec, "vanilla"));
    let loader_version = if loader == "vanilla" {
        String::new()
    } else {
        let v = loaders::list_versions(&state, loader, mc).await?;
        v.iter().find(|x| x.stable).or(v.first()).ok_or_else(|| anyhow::anyhow!("sin versiones"))?.version.clone()
    };
    println!("[selftest] {mc} {loader} {loader_version}");
    let inst = Instance {
        id: format!("selftest-{mc}-{loader}"),
        name: format!("selftest {mc} {loader}"),
        mc_version: mc.into(),
        loader: loader.into(),
        loader_version,
        version_id: String::new(),
        installed: false,
        java_path: String::new(),
        min_ram: 1024,
        max_ram: 3072,
        jvm_args: String::new(),
        width: 0,
        height: 0,
        created_at: util::now(),
        last_played: 0,
        playtime: 0,
    };
    {
        let c = state.db.lock().unwrap();
        let _ = db::delete_instance(&c, &inst.id);
        db::insert_instance(&c, &inst)?;
    }
    let t = std::time::Instant::now();
    crate::commands::do_install(app, &state, &inst).await?;
    println!("[selftest] instalado en {:?}", t.elapsed());
    let inst = { db::get_instance(&state.db.lock().unwrap(), &inst.id)? };
    if let Ok(mods) = std::env::var("NEXTGEN_SELFTEST_MODS") {
        for m in mods.split(',') {
            let done = crate::content::modrinth_install(app, &state, &inst, m, "mod").await?;
            println!("[selftest] modrinth {m}: {done:?}");
        }
        let local = crate::content::list_local(&state, &inst.id, "mod")?;
        println!("[selftest] mods en carpeta: {:?}", local.iter().map(|c| c.title.clone().unwrap_or(c.display_name.clone())).collect::<Vec<_>>());
    }
    launch::launch(
        app.clone(),
        inst.clone(),
        LaunchAuth {
            username: "SelfTest".into(),
            uuid: crate::auth::offline_uuid("SelfTest"),
            access_token: "0".into(),
            xuid: "0".into(),
            user_type: "legacy".into(),
        },
    )
    .await?;
    let secs: u64 = std::env::var("NEXTGEN_SELFTEST_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
    let still = state.running.lock().await.remove(&inst.id);
    match still {
        Some(tx) => {
            let _ = tx.send(());
            println!("[selftest] OK: el juego seguía ejecutándose tras {secs}s");
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            Ok(())
        }
        None => anyhow::bail!("el juego terminó antes de {secs}s"),
    }
}
