import { useState } from "react";
import { api, errMsg, formatPlaytime, LOADER_LABEL } from "../api";
import { useStore } from "../store";
import { Icon } from "../components/Icon";
import { VersionPicker, type VersionChoice } from "../components/VersionPicker";

export default function InstancesPage({ open }: { open: (id: string) => void }) {
  const { instances, running, busy, play, stop, refreshInstances, toast } = useStore();
  const [creating, setCreating] = useState(false);
  const [query, setQuery] = useState("");

  const list = instances.filter((i) => i.name.toLowerCase().includes(query.toLowerCase()));

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Instancias</h1>
          <p className="muted">Cada instancia tiene sus propios mods, mundos y ajustes.</p>
        </div>
        <div className="row">
          <input className="search" placeholder="Filtrar…" value={query} onChange={(e) => setQuery(e.target.value)} />
          <button className="btn primary" onClick={() => setCreating(true)}>
            <Icon name="plus" /> Nueva instancia
          </button>
        </div>
      </header>

      {list.length === 0 ? (
        <div className="empty">
          <h3>No hay instancias</h3>
          <p className="muted">Crea tu primera instancia para empezar a jugar.</p>
          <button className="btn primary" onClick={() => setCreating(true)}>
            <Icon name="plus" /> Crear instancia
          </button>
        </div>
      ) : (
        <div className="grid">
          {list.map((i) => {
            const isRunning = running.has(i.id);
            const isBusy = busy.has(i.id);
            return (
              <div key={i.id} className="card instance-card" onDoubleClick={() => open(i.id)}>
                <div className={`inst-icon loader-${i.loader}`}>{i.name.slice(0, 1).toUpperCase()}</div>
                <div className="inst-info" onClick={() => open(i.id)}>
                  <strong title={i.name}>{i.name}</strong>
                  <span className="muted">
                    {i.mcVersion} · {LOADER_LABEL[i.loader]}
                  </span>
                  <span className="muted small">
                    {isRunning ? "En ejecución" : i.installed ? `Jugado: ${formatPlaytime(i.playtime)}` : "Sin instalar"}
                  </span>
                </div>
                <div className="inst-actions">
                  {isRunning ? (
                    <button className="btn danger" onClick={() => stop(i.id)}>
                      <Icon name="stop" /> Cerrar
                    </button>
                  ) : (
                    <button className="btn primary" disabled={isBusy} onClick={() => play(i)}>
                      <Icon name="play" /> {isBusy ? "Preparando…" : "Jugar"}
                    </button>
                  )}
                  <button className="btn ghost icon" title="Abrir carpeta" onClick={async () => api.openPath(await api.instancePath(i.id))}>
                    <Icon name="folder" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {creating && (
        <CreateInstanceModal
          onClose={() => setCreating(false)}
          onCreated={async (id) => {
            setCreating(false);
            await refreshInstances();
            toast("ok", "Instancia creada. Se descargará al pulsar Jugar o Instalar.");
            open(id);
          }}
        />
      )}
    </div>
  );
}

function CreateInstanceModal({ onClose, onCreated }: { onClose: () => void; onCreated: (id: string) => void }) {
  const [name, setName] = useState("");
  const [choice, setChoice] = useState<VersionChoice>({ mcVersion: "", loader: "vanilla", loaderVersion: "" });
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const autoName = choice.mcVersion ? `${choice.mcVersion}${choice.loader !== "vanilla" ? " " + LOADER_LABEL[choice.loader] : ""}` : "";

  const create = async () => {
    setSaving(true);
    setError("");
    try {
      const inst = await api.createInstance({ name: name.trim() || autoName, ...choice });
      onCreated(inst.id);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal wide" onClick={(e) => e.stopPropagation()}>
        <h2>Nueva instancia</h2>
        <label className="field">
          <span>Nombre</span>
          <input value={name} placeholder={autoName || "Mi instancia"} onChange={(e) => setName(e.target.value)} autoFocus />
        </label>
        <VersionPicker value={choice} onChange={setChoice} />
        {error && <div className="error-box">{error}</div>}
        <div className="modal-actions">
          <button className="btn ghost" onClick={onClose}>
            Cancelar
          </button>
          <button
            className="btn primary"
            disabled={saving || !choice.mcVersion || (choice.loader !== "vanilla" && !choice.loaderVersion)}
            onClick={create}
          >
            Crear
          </button>
        </div>
      </div>
    </div>
  );
}
