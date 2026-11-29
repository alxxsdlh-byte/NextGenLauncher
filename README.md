# NextGen Launcher

Launcher de **Minecraft: Java Edition** para Windows 10/11 y Ubuntu, inspirado en Prism Launcher.
Construido con **Tauri 2 + React + TypeScript** (interfaz) y **Rust** (backend).

> Proyecto no oficial. No está afiliado a Mojang ni a Microsoft.

## Funciones

| Área | Qué hace |
| --- | --- |
| **Cuentas** | Inicio de sesión Microsoft (OAuth 2.0 *device code* → Xbox Live → XSTS → Minecraft Services), verificación de propiedad del juego y renovación automática de tokens. |
| **Modo offline legítimo** | Igual que Prism: solo se pueden crear cuentas offline después de haber verificado una cuenta Microsoft que posee el juego. UUID offline idéntico al de vanilla (`OfflinePlayer:<nombre>`). |
| **Instancias** | Crear, editar, cambiar versión/loader, borrar, abrir carpeta. Cada instancia tiene su propio `.minecraft` (mundos, mods, configs). Tiempo de juego y última partida. |
| **Versiones** | Manifiesto oficial de Mojang: releases, snapshots, beta y alpha. Librerías, nativos (LWJGL 2 y 3), assets (incluidos los formatos legacy/virtual) y log4j con verificación SHA‑1 y descargas paralelas. |
| **Mod loaders** | **Fabric** y **Quilt** (perfiles de meta), **Forge** y **NeoForge** (instalador oficial en modo cliente). |
| **Contenido** | Búsqueda e instalación desde **Modrinth** y **CurseForge**, filtrado por versión y loader, con dependencias obligatorias. Mods, **resource packs** y **shaders**. Activar/desactivar (`.disabled`), borrar, añadir archivos locales. |
| **Java** | Detecta instalaciones (JAVA_HOME, PATH, Program Files, `/usr/lib/jvm`, SDKMAN…), elige la versión mayor que pide cada versión de Minecraft y descarga **Eclipse Temurin** automáticamente si falta. |
| **Rendimiento** | RAM mínima/máxima por instancia con recomendación según la RAM del sistema, flags G1GC optimizados (estilo Aikar), argumentos JVM propios, resolución de ventana. |
| **Consola** | Salida del juego e instaladores en tiempo real, coloreada por nivel, filtrable, copiable, con el token de acceso censurado. Botón para cerrar el juego. |
| **Persistencia** | **SQLite** (`launcher.db`): cuentas, instancias, ajustes y contenido instalado. |
| **Instaladores** | **EXE** (NSIS) para Windows, **AppImage** y **DEB** para Ubuntu. |

## Descargar

Los instaladores se generan con GitHub Actions. Ve a **Releases** (o a la pestaña **Actions → Build → Artifacts**).

- Windows 10/11: `NextGen Launcher_x.y.z_x64-setup.exe`
- Ubuntu 22.04+: `nextgen-launcher_x.y.z_amd64.deb` o `NextGen Launcher_x.y.z_amd64.AppImage`

## Configuración necesaria

### Microsoft (Azure Client ID)

Microsoft exige que cada launcher use su propio *Client ID* de Azure:

1. Entra en <https://portal.azure.com> → **App registrations** → **New registration**.
2. Tipos de cuenta: *Personal Microsoft accounts only*.
3. En **Authentication**, activa **Allow public client flows**.
4. Copia el *Application (client) ID* y pégalo en **Ajustes → Microsoft** dentro del launcher
   (o compílalo con la variable de entorno `NEXTGEN_MSA_CLIENT_ID`).
5. Las aplicaciones nuevas deben ser aprobadas por Mojang para usar la API de Minecraft:
   <https://aka.ms/mce-reviewappid>. Hasta entonces, `login_with_xbox` responde 403 y el launcher lo indica.

### CurseForge (API key)

Modrinth no necesita clave. Para CurseForge solicita una clave gratuita en <https://console.curseforge.com>
y pégala en **Ajustes → CurseForge** (o compila con `NEXTGEN_CF_API_KEY`).

## Compilar desde el código

Requisitos: Node.js 20+, Rust estable, y:

- **Windows**: Visual Studio Build Tools con "Desarrollo de escritorio con C++" y WebView2 (incluido en Windows 11).
- **Ubuntu**:
  ```bash
  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf libssl-dev file
  ```

```bash
npm install
npm run tauri dev                              # modo desarrollo
npx tauri build --bundles nsis                 # Windows → EXE
npx tauri build --bundles deb,appimage         # Ubuntu → DEB + AppImage
cd src-tauri && cargo test                     # tests del backend
```

Para publicar una versión: `git tag v0.1.0 && git push --tags`. El workflow adjunta los instaladores a la release.

## Estructura

```
src/                      Interfaz React + TypeScript
  pages/                  Instancias, detalle de instancia, Explorar, Cuentas, Java, Ajustes
  components/             Selector de versiones, buscador de contenido, iconos
  store.tsx               Estado global + eventos del backend (progreso, logs, estado del juego)
src-tauri/src/            Backend en Rust
  auth.rs                 Microsoft OAuth / Xbox / Minecraft Services, cuentas offline
  minecraft.rs            Manifiesto, inheritsFrom, reglas, librerías, nativos, assets
  loaders.rs              Fabric, Quilt, Forge, NeoForge
  java.rs                 Detección y descarga de Java (Temurin)
  launch.rs               Argumentos JVM/juego, proceso, consola, tiempo de juego
  content.rs              Mods, resource packs, shaders; Modrinth y CurseForge
  db.rs                   SQLite
  download.rs             Descargas paralelas con SHA-1 y reintentos
```

Los datos se guardan en `%APPDATA%\com.nextgen.launcher` (Windows) o `~/.local/share/com.nextgen.launcher` (Linux),
con la misma estructura que `.minecraft` (`libraries/`, `versions/`, `assets/`) más `instances/` y `java/`.

## Licencia

MIT. Minecraft es una marca de Mojang Studios.
