use anyhow::{Context, Result};
use std::fs;
use std::io;
use std::path::Path;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Nombre de SO tal y como aparece en los JSON de versión de Mojang.
pub fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn cp_sep() -> &'static str {
    if cfg!(windows) {
        ";"
    } else {
        ":"
    }
}

pub fn java_exe_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

/// `grupo:artefacto:versión[:clasificador][@ext]` -> ruta relativa estilo Maven.
pub fn maven_path(name: &str) -> Option<String> {
    let (name, ext) = match name.split_once('@') {
        Some((n, e)) => (n, e),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let file = if parts.len() > 3 {
        format!("{artifact}-{version}-{}.{ext}", parts[3])
    } else {
        format!("{artifact}-{version}.{ext}")
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

/// Oculta la ventana de consola de procesos hijos en Windows.
pub fn hide_console(cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

/// Extrae un zip/jar. Con `natives_flat` solo extrae bibliotecas nativas
/// (.dll/.so/.dylib/.jnilib) aplanando rutas; si no, extrae todo menos META-INF.
pub fn extract_zip(archive: &Path, dest: &Path, natives_flat: bool) -> Result<()> {
    let file = fs::File::open(archive).with_context(|| format!("abriendo {}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file)?;
    fs::create_dir_all(dest)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if natives_flat {
            let lower = rel_str.to_lowercase();
            let is_native = [".dll", ".so", ".dylib", ".jnilib"]
                .iter()
                .any(|e| lower.ends_with(e));
            if entry.is_dir() || !is_native {
                continue;
            }
            let Some(fname) = rel.file_name() else { continue };
            let out = dest.join(fname);
            let mut f = fs::File::create(&out)?;
            io::copy(&mut entry, &mut f)?;
        } else {
            if rel_str.starts_with("META-INF") {
                continue;
            }
            let out = dest.join(&rel);
            if entry.is_dir() {
                fs::create_dir_all(&out)?;
            } else {
                if let Some(p) = out.parent() {
                    fs::create_dir_all(p)?;
                }
                let mut f = fs::File::create(&out)?;
                io::copy(&mut entry, &mut f)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if let Some(mode) = entry.unix_mode() {
                        let _ = fs::set_permissions(&out, fs::Permissions::from_mode(mode));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Extrae un archivo de Java (zip en Windows, tar.gz en Linux) completo.
pub fn extract_archive_full(archive: &Path, dest: &Path) -> Result<()> {
    let name = archive.to_string_lossy().to_lowercase();
    if name.ends_with(".zip") {
        let file = fs::File::open(archive)?;
        let mut zip = zip::ZipArchive::new(file)?;
        zip.extract(dest)?;
    } else {
        let file = fs::File::open(archive)?;
        let gz = flate2::read::GzDecoder::new(file);
        let mut tar = tar::Archive::new(gz);
        tar.set_preserve_permissions(true);
        tar.unpack(dest)?;
    }
    Ok(())
}

/// Busca `bin/java` dentro de un directorio (hasta 3 niveles).
pub fn find_java_bin(dir: &Path, depth: u32) -> Option<std::path::PathBuf> {
    let candidate = dir.join("bin").join(java_exe_name());
    if candidate.is_file() {
        return Some(candidate);
    }
    if depth == 0 {
        return None;
    }
    for e in fs::read_dir(dir).ok()?.flatten() {
        if e.path().is_dir() {
            if let Some(p) = find_java_bin(&e.path(), depth - 1) {
                return Some(p);
            }
        }
    }
    None
}

pub fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect()
}
