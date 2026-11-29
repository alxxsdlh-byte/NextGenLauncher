import { useEffect, useRef, useState } from "react";
import { api, errMsg, formatNumber, KIND_LABEL, type ContentKind, type Instance, type SearchHit, type Source } from "../api";
import { useStore } from "../store";
import { Icon } from "./Icon";

/** Buscador de Modrinth / CurseForge filtrado por la versión y loader de la instancia. */
export function ContentBrowser({ instance, initialKind = "mod", onInstalled }: { instance: Instance; initialKind?: ContentKind; onInstalled?: () => void }) {
  const { toast } = useStore();
  const [source, setSource] = useState<Source>("modrinth");
  const [kind, setKind] = useState<ContentKind>(initialKind);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [total, setTotal] = useState(0);
  const [offset, setOffset] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [installing, setInstalling] = useState<Set<string>>(new Set());
  const debounce = useRef<number>();

  const run = async (off: number) => {
    setLoading(true);
    setError("");
    try {
      const r = await api.search({
        source,
        query,
        kind,
        mcVersion: instance.mcVersion,
        loader: kind === "mod" ? instance.loader : undefined,
        offset: off,
      });
      setHits(r.hits);
      setTotal(r.total);
      setOffset(off);
    } catch (e) {
      setHits([]);
      setError(errMsg(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    window.clearTimeout(debounce.current);
    debounce.current = window.setTimeout(() => run(0), 350);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, kind, source, instance.id]);

  const install = async (h: SearchHit) => {
    setInstalling((s) => new Set(s).add(h.id));
    try {
      const done = await api.installContent(instance.id, h.source, h.id, kind);
      toast("ok", `Instalado: ${done.join(", ")}`);
      onInstalled?.();
    } catch (e) {
      toast("error", errMsg(e));
    } finally {
      setInstalling((s) => {
        const n = new Set(s);
        n.delete(h.id);
        return n;
      });
    }
  };

  const vanillaMods = kind === "mod" && instance.loader === "vanilla";

  return (
    <div className="browser">
      <div className="browser-bar">
        <div className="seg">
          {(["modrinth", "curseforge"] as Source[]).map((s) => (
            <button key={s} className={source === s ? "active" : ""} onClick={() => setSource(s)}>
              {s === "modrinth" ? "Modrinth" : "CurseForge"}
            </button>
          ))}
        </div>
        <div className="seg">
          {(Object.keys(KIND_LABEL) as ContentKind[]).map((k) => (
            <button key={k} className={kind === k ? "active" : ""} onClick={() => setKind(k)}>
              {KIND_LABEL[k]}
            </button>
          ))}
        </div>
        <input className="search grow" placeholder={`Buscar ${KIND_LABEL[kind].toLowerCase()}…`} value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>

      {vanillaMods && <div className="warn-box">Esta instancia es Vanilla: los mods necesitan Fabric, Quilt, Forge o NeoForge. Cambia el loader en Configuración.</div>}
      {error && <div className="error-box">{error}</div>}

      <div className="hits">
        {loading && hits.length === 0 && <div className="muted pad">Buscando…</div>}
        {!loading && hits.length === 0 && !error && <div className="muted pad">Sin resultados para {instance.mcVersion}.</div>}
        {hits.map((h) => (
          <div key={h.source + h.id} className="hit">
            {h.iconUrl ? <img src={h.iconUrl} alt="" loading="lazy" /> : <div className="hit-ph" />}
            <div className="hit-body">
              <div className="hit-title">
                <strong>{h.title}</strong>
                {h.author && <span className="muted small">por {h.author}</span>}
              </div>
              <p className="muted small">{h.description}</p>
              <span className="muted small">
                <Icon name="download" size={12} /> {formatNumber(h.downloads)}
              </span>
            </div>
            <div className="hit-actions">
              <button className="btn primary" disabled={installing.has(h.id) || vanillaMods} onClick={() => install(h)}>
                {installing.has(h.id) ? "Instalando…" : "Instalar"}
              </button>
              {h.url && (
                <button className="btn ghost icon" title="Ver en la web" onClick={() => api.openUrl(h.url)}>
                  <Icon name="link" />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>

      {total > 20 && (
        <div className="pager">
          <button className="btn ghost" disabled={offset === 0 || loading} onClick={() => run(Math.max(0, offset - 20))}>
            Anterior
          </button>
          <span className="muted">
            {offset + 1}–{Math.min(offset + 20, total)} de {formatNumber(total)}
          </span>
          <button className="btn ghost" disabled={offset + 20 >= total || loading} onClick={() => run(offset + 20)}>
            Siguiente
          </button>
        </div>
      )}
    </div>
  );
}
