import { useCallback, useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  api,
  errMsg,
  formatBytes,
  formatPlaytime,
  KIND_LABEL,
  LOADER_LABEL,
  type ContentKind,
  type Instance,
  type JavaInstall,
  type LocalContent,
  type SystemInfo,
} from "../api";
import { useStore } from "../store";
import { Icon } from "../components/Icon";
import { ContentBrowser } from "../components/ContentBrowser";
import { VersionPicker, type VersionChoice } from "../components/VersionPicker";

type Tab = "mod" | "resourcepack" | "shader" | "browse" | "console" | "settings";

export default function InstanceView({ id, back }: { id: string; back: () => void }) {
  const { instances, running, busy, play, stop, install } = useStore();
  const inst = instances.find((i) => i.id === id);
  const [tab, setTab] = useState<Tab>("mod");
  const [contentVersion, setContentVersion] = useState(0);

  useEffect(() => {
    if (running.has(id)) setTab("console");
  }, [running, id]);

  if (!inst) {
    return (
      <div className="page">
        <button className="btn ghost" onClick={back}>
          <Icon name="back" /> Volver
        </button>
      </div>
    );
  }
  const isRunning = running.has(id);
  const isBusy = busy.has(id);

  const tabs: { key: Tab; label: string }[] = [
    { key: "mod", label: "Mods" },
    { key: "resourcepack", label: "Resource packs" },
    { key: "shader", label: "Shaders" },
    { key: "browse", label: "Descargar contenido" },
    { key: "console", label: "Consola" },
    { key: "settings", label: "Configuración" },
  ];

  return (
    <div className="page">
      <header className="inst-header">
        <button className="btn ghost icon" onClick={back} title="Volver">
          <Icon name="back" />
        </button>
        <div className={`inst-icon big loader-${inst.loader}`}>{inst.name.slice(0, 1).toUpperCase()}</div>
        <div className="grow">
          <h1>{inst.name}</h1>
          <p className="muted">
            Minecraft {inst.mcVersion} · {LOADER_LABEL[inst.loader]} {inst.loader !== "vanilla" && inst.loaderVersion} · Jugado {formatPlaytime(inst.playtime)}
          </p>
        </div>
        <div className="row">
          {!inst.installed && !isRunning && (
            <button className="btn ghost" disabled={isBusy} onClick={() => install(inst)}>
              <Icon name="download" /> Instalar
            </button>
          )}
          <button className="btn ghost icon" title="Abrir carpeta" onClick={async () => api.openPath(await api.instancePath(inst.id))}>
            <Icon name="folder" />
          </button>
          {isRunning ? (
            <button className="btn danger" onClick={() => stop(inst.id)}>
              <Icon name="stop" /> Cerrar juego
            </button>
          ) : (
            <button
              className="btn primary big"
              disabled={isBusy}
              onClick={() => {
                setTab("console");
                play(inst);
              }}
            >
              <Icon name="play" /> {isBusy ? "Preparando…" : "Jugar"}
            </button>
          )}
        </div>
      </header>

      <div className="tabs">
        {tabs.map((t) => (
          <button key={t.key} className={tab === t.key ? "tab active" : "tab"} onClick={() => setTab(t.key)}>
            {t.label}
          </button>
        ))}
      </div>

      <div className="tab-body">
        {(tab === "mod" || tab === "resourcepack" || tab === "shader") && (
          <ContentList key={tab + contentVersion} instance={inst} kind={tab} onBrowse={() => setTab("browse")} />
        )}
        {tab === "browse" && <ContentBrowser instance={inst} onInstalled={() => setContentVersion((v) => v + 1)} />}
        {tab === "console" && <Console instanceId={inst.id} />}
        {tab === "settings" && <InstanceSettings instance={inst} onDeleted={back} />}
      </div>
    </div>
  );
}

function ContentList({ instance, kind, onBrowse }: { instance: Instance; kind: ContentKind; onBrowse: () => void }) {
  const { toast } = useStore();
  const [items, setItems] = useState<LocalContent[]>([]);
  const [filter, setFilter] = useState("");

  const load = useCallback(() => {
    api.content(instance.id, kind).then(setItems).catch((e) => toast("error", errMsg(e)));
  }, [instance.id, kind, toast]);
  useEffect(load, [load]);

  const addLocal = async () => {
    const sel = await openDialog({
      multiple: true,
      filters: [{ name: KIND_LABEL[kind], extensions: kind === "mod" ? ["jar"] : ["zip"] }],
    });
    if (!sel) return;
    const paths = Array.isArray(sel) ? sel : [sel];
    try {
      const n = await api.addLocalContent(instance.id, kind, paths);
      toast("ok", `${n} archivo(s) añadidos`);
      load();
    } catch (e) {
      toast("error", errMsg(e));
    }
  };

  const shown = items.filter((i) => (i.title ?? i.displayName).toLowerCase().includes(filter.toLowerCase()));

  return (
    <div>
      <div className="row toolbar">
        <input className="search grow" placeholder="Filtrar…" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <button className="btn ghost" onClick={addLocal}>
          <Icon name="plus" /> Añadir archivo
        </button>
        <button className="btn ghost" onClick={async () => api.openPath(await api.contentPath(instance.id, kind))}>
          <Icon name="folder" /> Carpeta
        </button>
        <button className="btn ghost icon" title="Recargar" onClick={load}>
          <Icon name="refresh" />
        </button>
        <button className="btn primary" onClick={onBrowse}>
          <Icon name="search" /> Buscar en Modrinth / CurseForge
        </button>
      </div>
      {kind === "shader" && instance.loader !== "vanilla" && (
        <p className="muted small">Los shaders necesitan Iris (Fabric/Quilt) u Oculus/OptiFine (Forge). Instálalo desde la pestaña Mods.</p>
      )}
      {shown.length === 0 ? (
        <div className="empty small">
          <p className="muted">No hay {KIND_LABEL[kind].toLowerCase()} instalados.</p>
        </div>
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th style={{ width: 60 }}>Activo</th>
              <th>Nombre</th>
              <th>Origen</th>
              <th>Tamaño</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {shown.map((c) => (
              <tr key={c.fileName} className={c.enabled ? "" : "disabled"}>
                <td>
                  <label className="switch">
                    <input
                      type="checkbox"
                      checked={c.enabled}
                      onChange={async () => {
                        try {
                          await api.toggleContent(instance.id, kind, c.fileName);
                          load();
                        } catch (e) {
                          toast("error", errMsg(e));
                        }
                      }}
                    />
                    <span />
                  </label>
                </td>
                <td>
                  <strong>{c.title ?? c.displayName}</strong>
                  {c.title && <div className="muted small">{c.displayName}</div>}
                </td>
                <td className="muted">{c.source === "modrinth" ? "Modrinth" : c.source === "curseforge" ? "CurseForge" : "Local"}</td>
                <td className="muted">{c.isDir ? "Carpeta" : formatBytes(c.size)}</td>
                <td className="right">
                  <button
                    className="btn ghost icon"
                    title="Eliminar"
                    onClick={async () => {
                      if (!confirm(`¿Eliminar ${c.displayName}?`)) return;
                      try {
                        await api.deleteContent(instance.id, kind, c.fileName);
                        load();
                      } catch (e) {
                        toast("error", errMsg(e));
                      }
                    }}
                  >
                    <Icon name="trash" />
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

function Console({ instanceId }: { instanceId: string }) {
  const { logs, logVersion, clearLogs } = useStore();
  const ref = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  const [filter, setFilter] = useState("");
  const lines = logs(instanceId);

  useEffect(() => {
    if (follow && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [logVersion, follow]);

  const shown = filter ? lines.filter((l) => l.line.toLowerCase().includes(filter.toLowerCase())) : lines;

  const levelClass = (l: string, stream: string) => {
    if (stream === "launcher") return "log-launcher";
    if (/\b(ERROR|FATAL|Exception|SEVERE)\b/.test(l)) return "log-error";
    if (/\bWARN(ING)?\b/.test(l)) return "log-warn";
    if (stream === "stderr") return "log-stderr";
    return "";
  };

  return (
    <div className="console-wrap">
      <div className="row toolbar">
        <input className="search grow" placeholder="Filtrar log…" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <label className="check">
          <input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} /> Auto-scroll
        </label>
        <button className="btn ghost" onClick={() => navigator.clipboard.writeText(lines.map((l) => l.line).join("\n"))}>
          Copiar
        </button>
        <button className="btn ghost" onClick={() => clearLogs(instanceId)}>
          Limpiar
        </button>
      </div>
      <div className="console" ref={ref}>
        {shown.length === 0 && <div className="muted">La salida del juego aparecerá aquí.</div>}
        {shown.map((l, i) => (
          <div key={i} className={levelClass(l.line, l.stream)}>
            {l.line}
          </div>
        ))}
      </div>
    </div>
  );
}

function InstanceSettings({ instance, onDeleted }: { instance: Instance; onDeleted: () => void }) {
  const { refreshInstances, toast, running } = useStore();
  const [form, setForm] = useState<Instance>(instance);
  const [sys, setSys] = useState<SystemInfo | null>(null);
  const [javas, setJavas] = useState<JavaInstall[]>([]);
  const [changing, setChanging] = useState(false);
  const [choice, setChoice] = useState<VersionChoice>({
    mcVersion: instance.mcVersion,
    loader: instance.loader,
    loaderVersion: instance.loaderVersion,
  });

  useEffect(() => {
    api.systemInfo().then(setSys);
    api.javaList().then(setJavas).catch(() => {});
  }, []);

  const totalRam = sys?.totalRamMb ?? 8192;
  const recommended = Math.min(8192, Math.max(2048, Math.floor(totalRam / 2 / 512) * 512));
  const set = <K extends keyof Instance>(k: K, v: Instance[K]) => setForm((f) => ({ ...f, [k]: v }));

  const save = async () => {
    try {
      await api.updateInstance({ ...form, minRam: Math.min(form.minRam, form.maxRam) });
      await refreshInstances();
      toast("ok", "Ajustes guardados");
    } catch (e) {
      toast("error", errMsg(e));
    }
  };

  const applyVersion = async () => {
    try {
      await api.changeVersion(instance.id, choice.mcVersion, choice.loader, choice.loaderVersion);
      await refreshInstances();
      setChanging(false);
      toast("ok", "Versión cambiada. Se reinstalará al jugar.");
    } catch (e) {
      toast("error", errMsg(e));
    }
  };

  return (
    <div className="settings-grid">
      <section className="card pad">
        <h3>General</h3>
        <label className="field">
          <span>Nombre</span>
          <input value={form.name} onChange={(e) => set("name", e.target.value)} />
        </label>
        <div className="field">
          <span>Versión</span>
          <div className="row">
            <code>
              {instance.mcVersion} · {LOADER_LABEL[instance.loader]} {instance.loaderVersion}
            </code>
            <button className="btn ghost" onClick={() => setChanging((c) => !c)}>
              Cambiar
            </button>
          </div>
        </div>
        {changing && (
          <>
            <VersionPicker value={choice} onChange={setChoice} />
            <button className="btn primary" disabled={choice.loader !== "vanilla" && !choice.loaderVersion} onClick={applyVersion}>
              Aplicar versión
            </button>
          </>
        )}
        <div className="row">
          <label className="field grow">
            <span>Ancho de ventana</span>
            <input type="number" min={0} value={form.width} onChange={(e) => set("width", Number(e.target.value))} placeholder="0 = por defecto" />
          </label>
          <label className="field grow">
            <span>Alto de ventana</span>
            <input type="number" min={0} value={form.height} onChange={(e) => set("height", Number(e.target.value))} />
          </label>
        </div>
      </section>

      <section className="card pad">
        <h3>Memoria</h3>
        <p className="muted small">
          RAM del sistema: {(totalRam / 1024).toFixed(1)} GB · Recomendado: {(recommended / 1024).toFixed(1)} GB.
          {form.maxRam > totalRam * 0.75 && <span className="warn-text"> Asignar más del 75% puede ralentizar el sistema.</span>}
        </p>
        <label className="field">
          <span>Máxima (-Xmx): {(form.maxRam / 1024).toFixed(1)} GB</span>
          <input type="range" min={1024} max={Math.max(2048, totalRam - 1024)} step={256} value={form.maxRam} onChange={(e) => set("maxRam", Number(e.target.value))} />
        </label>
        <label className="field">
          <span>Mínima (-Xms): {(form.minRam / 1024).toFixed(1)} GB</span>
          <input type="range" min={256} max={form.maxRam} step={256} value={Math.min(form.minRam, form.maxRam)} onChange={(e) => set("minRam", Number(e.target.value))} />
        </label>
        <button className="btn ghost" onClick={() => setForm((f) => ({ ...f, maxRam: recommended, minRam: Math.min(1024, recommended) }))}>
          Usar recomendado
        </button>
      </section>

      <section className="card pad">
        <h3>Java</h3>
        <label className="field">
          <span>Ejecutable</span>
          <select value={form.javaPath} onChange={(e) => set("javaPath", e.target.value)}>
            <option value="">Automático (según la versión de Minecraft)</option>
            {javas.map((j) => (
              <option key={j.path} value={j.path}>
                Java {j.major} ({j.version}) — {j.path}
              </option>
            ))}
            {form.javaPath && !javas.some((j) => j.path === form.javaPath) && <option value={form.javaPath}>{form.javaPath}</option>}
          </select>
        </label>
        <label className="field">
          <span>Argumentos JVM adicionales</span>
          <input value={form.jvmArgs} onChange={(e) => set("jvmArgs", e.target.value)} placeholder="-Dfml.ignoreInvalidMinecraftCertificates=true" />
        </label>
        <p className="muted small">Los flags G1GC optimizados se activan/desactivan globalmente en Ajustes.</p>
      </section>

      <section className="card pad danger-zone">
        <h3>Zona peligrosa</h3>
        <p className="muted small">Borra la instancia con sus mundos, mods y capturas. No se puede deshacer.</p>
        <button
          className="btn danger"
          disabled={running.has(instance.id)}
          onClick={async () => {
            if (!confirm(`¿Eliminar "${instance.name}" y todos sus mundos? Esta acción no se puede deshacer.`)) return;
            try {
              await api.deleteInstance(instance.id);
              await refreshInstances();
              onDeleted();
            } catch (e) {
              toast("error", errMsg(e));
            }
          }}
        >
          <Icon name="trash" /> Eliminar instancia
        </button>
      </section>

      <div className="save-bar">
        <button className="btn primary" onClick={save}>
          <Icon name="check" /> Guardar cambios
        </button>
      </div>
    </div>
  );
}
