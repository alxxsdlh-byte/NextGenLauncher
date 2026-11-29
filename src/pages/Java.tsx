import { useEffect, useState } from "react";
import { api, errMsg, type JavaInstall } from "../api";
import { useStore } from "../store";
import { Icon } from "../components/Icon";

const MAJORS = [8, 17, 21, 25];

export default function JavaPage() {
  const { toast } = useStore();
  const [list, setList] = useState<JavaInstall[] | null>(null);
  const [downloading, setDownloading] = useState<number | null>(null);

  const load = () => {
    setList(null);
    api.javaList().then(setList).catch((e) => toast("error", errMsg(e)));
  };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps

  const download = async (m: number) => {
    setDownloading(m);
    try {
      await api.downloadJava(m);
      toast("ok", `Java ${m} instalado`);
      load();
    } catch (e) {
      toast("error", errMsg(e));
    } finally {
      setDownloading(null);
    }
  };

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Java</h1>
          <p className="muted">
            NextGen elige automáticamente la versión correcta (Java 8 para ≤1.16, 17 para 1.17–1.20.4, 21 para 1.20.5+) y la descarga si falta.
          </p>
        </div>
        <button className="btn ghost" onClick={load}>
          <Icon name="refresh" /> Volver a detectar
        </button>
      </header>

      <section className="card pad">
        <h3>Descargar Eclipse Temurin</h3>
        <div className="row">
          {MAJORS.map((m) => (
            <button key={m} className="btn ghost" disabled={downloading !== null} onClick={() => download(m)}>
              <Icon name="download" /> {downloading === m ? "Descargando…" : `Java ${m}`}
            </button>
          ))}
        </div>
      </section>

      <h3 className="section-title">Instalaciones detectadas</h3>
      {list === null ? (
        <div className="muted pad">Buscando instalaciones…</div>
      ) : list.length === 0 ? (
        <div className="empty small">
          <p className="muted">No se encontró Java. Se descargará automáticamente al jugar.</p>
        </div>
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th>Versión</th>
              <th>Ruta</th>
              <th>Arq.</th>
              <th>Origen</th>
            </tr>
          </thead>
          <tbody>
            {list.map((j) => (
              <tr key={j.path}>
                <td>
                  <strong>Java {j.major}</strong>
                  <div className="muted small">{j.version}</div>
                </td>
                <td className="mono small">{j.path}</td>
                <td>{j.arch}</td>
                <td>{j.managed ? <span className="badge">NextGen</span> : <span className="muted">Sistema</span>}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
