import { useEffect, useState } from "react";
import { LOADER_LABEL } from "../api";
import { useStore } from "../store";
import { ContentBrowser } from "../components/ContentBrowser";

export default function BrowsePage() {
  const { instances } = useStore();
  const [target, setTarget] = useState("");

  useEffect(() => {
    if (!target && instances.length) setTarget(instances[0].id);
  }, [instances, target]);

  const inst = instances.find((i) => i.id === target);

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Explorar contenido</h1>
          <p className="muted">Mods, resource packs y shaders de Modrinth y CurseForge, filtrados para tu instancia.</p>
        </div>
        <label className="field inline">
          <span>Instalar en</span>
          <select value={target} onChange={(e) => setTarget(e.target.value)}>
            {instances.map((i) => (
              <option key={i.id} value={i.id}>
                {i.name} ({i.mcVersion} {LOADER_LABEL[i.loader]})
              </option>
            ))}
          </select>
        </label>
      </header>
      {inst ? <ContentBrowser instance={inst} /> : <div className="empty"><p className="muted">Crea una instancia primero.</p></div>}
    </div>
  );
}
