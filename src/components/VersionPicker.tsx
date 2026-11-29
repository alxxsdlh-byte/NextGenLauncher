import { useEffect, useMemo, useState } from "react";
import { api, errMsg, LOADER_LABEL, type Loader, type LoaderVersion, type McVersion } from "../api";

export interface VersionChoice {
  mcVersion: string;
  loader: Loader;
  loaderVersion: string;
}

const LOADERS: Loader[] = ["vanilla", "fabric", "quilt", "forge", "neoforge"];

export function VersionPicker({ value, onChange }: { value: VersionChoice; onChange: (v: VersionChoice) => void }) {
  const [versions, setVersions] = useState<McVersion[]>([]);
  const [showSnapshots, setShowSnapshots] = useState(false);
  const [showOld, setShowOld] = useState(false);
  const [filter, setFilter] = useState("");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersion[]>([]);
  const [loadingLoader, setLoadingLoader] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api
      .mcVersions()
      .then((v) => {
        setVersions(v);
        if (!value.mcVersion) {
          const latest = v.find((x) => x.type === "release");
          if (latest) onChange({ ...value, mcVersion: latest.id });
        }
      })
      .catch((e) => setError(errMsg(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    setLoaderVersions([]);
    if (value.loader === "vanilla" || !value.mcVersion) return;
    setLoadingLoader(true);
    setError("");
    api
      .loaderVersions(value.loader, value.mcVersion)
      .then((lv) => {
        setLoaderVersions(lv);
        const pick = lv.find((x) => x.stable) ?? lv[0];
        onChange({ ...value, loaderVersion: pick ? pick.version : "" });
      })
      .catch((e) => setError(errMsg(e)))
      .finally(() => setLoadingLoader(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value.loader, value.mcVersion]);

  const shown = useMemo(
    () =>
      versions.filter(
        (v) =>
          (v.type === "release" || (showSnapshots && v.type === "snapshot") || (showOld && v.type.startsWith("old"))) &&
          v.id.toLowerCase().includes(filter.toLowerCase()),
      ),
    [versions, showSnapshots, showOld, filter],
  );

  return (
    <div className="version-picker">
      <div className="vp-col">
        <div className="vp-head">
          <input placeholder="Buscar versión…" value={filter} onChange={(e) => setFilter(e.target.value)} />
          <label className="check">
            <input type="checkbox" checked={showSnapshots} onChange={(e) => setShowSnapshots(e.target.checked)} /> Snapshots
          </label>
          <label className="check">
            <input type="checkbox" checked={showOld} onChange={(e) => setShowOld(e.target.checked)} /> Beta/Alpha
          </label>
        </div>
        <div className="vp-list">
          {shown.map((v) => (
            <button
              key={v.id}
              className={v.id === value.mcVersion ? "vp-item active" : "vp-item"}
              onClick={() => onChange({ ...value, mcVersion: v.id, loaderVersion: "" })}
            >
              <span>{v.id}</span>
              <small>{v.type === "release" ? new Date(v.releaseTime).toLocaleDateString() : v.type}</small>
            </button>
          ))}
          {versions.length === 0 && !error && <div className="muted pad">Cargando versiones…</div>}
        </div>
      </div>
      <div className="vp-col">
        <div className="loader-tabs">
          {LOADERS.map((l) => (
            <button
              key={l}
              className={value.loader === l ? "pill active" : "pill"}
              onClick={() => onChange({ ...value, loader: l, loaderVersion: "" })}
            >
              {LOADER_LABEL[l]}
            </button>
          ))}
        </div>
        {value.loader === "vanilla" ? (
          <div className="muted pad">Minecraft sin modificar. Puedes añadir resource packs; los shaders requieren Iris (Fabric/Quilt) u OptiFine.</div>
        ) : (
          <div className="vp-list">
            {loadingLoader && <div className="muted pad">Buscando versiones de {LOADER_LABEL[value.loader]}…</div>}
            {!loadingLoader && loaderVersions.length === 0 && !error && (
              <div className="muted pad">
                {LOADER_LABEL[value.loader]} no tiene versiones para Minecraft {value.mcVersion}.
              </div>
            )}
            {loaderVersions.map((lv) => (
              <button
                key={lv.version}
                className={lv.version === value.loaderVersion ? "vp-item active" : "vp-item"}
                onClick={() => onChange({ ...value, loaderVersion: lv.version })}
              >
                <span>{lv.label}</span>
                {!lv.stable && <small>beta</small>}
              </button>
            ))}
          </div>
        )}
        {error && <div className="error-box">{error}</div>}
      </div>
    </div>
  );
}
