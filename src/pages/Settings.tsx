import { useEffect, useState } from "react";
import { api, errMsg, type SystemInfo } from "../api";
import { useStore } from "../store";
import { Icon } from "../components/Icon";

export default function SettingsPage() {
  const { toast } = useStore();
  const [s, setS] = useState<Record<string, string>>({});
  const [sys, setSys] = useState<SystemInfo | null>(null);

  useEffect(() => {
    api.getSettings().then(setS).catch((e) => toast("error", errMsg(e)));
    api.systemInfo().then(setSys);
  }, [toast]);

  const save = async (key: string, value: string) => {
    setS((p) => ({ ...p, [key]: value }));
    try {
      await api.setSetting(key, value);
    } catch (e) {
      toast("error", errMsg(e));
    }
  };

  const bool = (key: string, def: boolean) => (s[key] === undefined ? def : s[key] === "true");
  const totalRam = sys?.totalRamMb ?? 8192;
  const defMax = Number(s.default_max_ram ?? Math.min(8192, Math.max(2048, Math.floor(totalRam / 2 / 512) * 512)));

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Ajustes</h1>
          <p className="muted">Configuración global del launcher.</p>
        </div>
      </header>

      <div className="settings-grid">
        <section className="card pad">
          <h3>Rendimiento</h3>
          <label className="check">
            <input type="checkbox" checked={bool("optimized_flags", true)} onChange={(e) => save("optimized_flags", String(e.target.checked))} />
            Usar flags JVM optimizados (G1GC, estilo Aikar)
          </label>
          <label className="check">
            <input type="checkbox" checked={bool("java_auto_download", true)} onChange={(e) => save("java_auto_download", String(e.target.checked))} />
            Descargar Java automáticamente cuando falte
          </label>
          <label className="field">
            <span>RAM máxima por defecto para nuevas instancias: {(defMax / 1024).toFixed(1)} GB</span>
            <input type="range" min={1024} max={Math.max(2048, totalRam - 1024)} step={256} value={defMax} onChange={(e) => save("default_max_ram", e.target.value)} />
          </label>
        </section>

        <section className="card pad">
          <h3>Microsoft</h3>
          <p className="muted small">
            Client ID de una aplicación de Azure (cuentas personales, flujo de dispositivo público). Las apps nuevas deben ser aprobadas por Mojang para la API de
            Minecraft. Consulta el README.
          </p>
          <label className="field">
            <span>Azure Client ID</span>
            <input value={s.msa_client_id ?? ""} placeholder="00000000-0000-0000-0000-000000000000" onChange={(e) => save("msa_client_id", e.target.value)} />
          </label>
        </section>

        <section className="card pad">
          <h3>CurseForge</h3>
          <p className="muted small">La API de CurseForge requiere una clave gratuita (console.curseforge.com). Modrinth funciona sin clave.</p>
          <label className="field">
            <span>API key</span>
            <input type="password" value={s.curseforge_api_key ?? ""} placeholder="$2a$10$…" onChange={(e) => save("curseforge_api_key", e.target.value)} />
          </label>
        </section>

        <section className="card pad">
          <h3>Sistema</h3>
          {sys && (
            <ul className="kv">
              <li>
                <span>Versión</span>
                <span>NextGen Launcher {sys.version}</span>
              </li>
              <li>
                <span>SO</span>
                <span>
                  {sys.os} ({sys.arch})
                </span>
              </li>
              <li>
                <span>RAM</span>
                <span>
                  {(sys.totalRamMb / 1024).toFixed(1)} GB ({(sys.availableRamMb / 1024).toFixed(1)} GB libres)
                </span>
              </li>
              <li>
                <span>CPUs</span>
                <span>{sys.cpus}</span>
              </li>
              <li>
                <span>Datos</span>
                <span className="mono small">{sys.dataDir}</span>
              </li>
            </ul>
          )}
          {sys && (
            <button className="btn ghost" onClick={() => api.openPath(sys.dataDir)}>
              <Icon name="folder" /> Abrir carpeta de datos
            </button>
          )}
        </section>
      </div>
    </div>
  );
}
