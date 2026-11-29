import { useState } from "react";
import { StoreProvider, useStore } from "./store";
import InstancesPage from "./pages/Instances";
import InstanceView from "./pages/InstanceView";
import BrowsePage from "./pages/Browse";
import AccountsPage from "./pages/Accounts";
import JavaPage from "./pages/Java";
import SettingsPage from "./pages/Settings";
import { Icon } from "./components/Icon";

export type Route =
  | { page: "instances" }
  | { page: "instance"; id: string }
  | { page: "browse" }
  | { page: "accounts" }
  | { page: "java" }
  | { page: "settings" };

function Shell() {
  const [route, setRoute] = useState<Route>({ page: "instances" });
  const { accounts, progress, toasts } = useStore();
  const active = accounts.find((a) => a.active);

  const nav: { key: Route["page"]; label: string; icon: string }[] = [
    { key: "instances", label: "Instancias", icon: "grid" },
    { key: "browse", label: "Explorar", icon: "search" },
    { key: "accounts", label: "Cuentas", icon: "user" },
    { key: "java", label: "Java", icon: "cup" },
    { key: "settings", label: "Ajustes", icon: "gear" },
  ];
  const current = route.page === "instance" ? "instances" : route.page;

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <img src="/logo.svg" alt="" />
          <div>
            <strong>NextGen</strong>
            <span>Launcher</span>
          </div>
        </div>
        <nav>
          {nav.map((n) => (
            <button
              key={n.key}
              className={current === n.key ? "nav active" : "nav"}
              onClick={() => setRoute({ page: n.key } as Route)}
            >
              <Icon name={n.icon} />
              {n.label}
            </button>
          ))}
        </nav>
        <button className="account-chip" onClick={() => setRoute({ page: "accounts" })}>
          {active ? (
            <>
              <span className="avatar">{active.username.slice(0, 1).toUpperCase()}</span>
              <div>
                <strong>{active.username}</strong>
                <span>{active.kind === "msa" ? "Microsoft" : "Offline"}</span>
              </div>
            </>
          ) : (
            <div>
              <strong>Sin cuenta</strong>
              <span>Inicia sesión</span>
            </div>
          )}
        </button>
      </aside>

      <main className="content">
        {route.page === "instances" && <InstancesPage open={(id) => setRoute({ page: "instance", id })} />}
        {route.page === "instance" && <InstanceView id={route.id} back={() => setRoute({ page: "instances" })} />}
        {route.page === "browse" && <BrowsePage />}
        {route.page === "accounts" && <AccountsPage />}
        {route.page === "java" && <JavaPage />}
        {route.page === "settings" && <SettingsPage />}
      </main>

      {progress && (
        <div className="progress-dock">
          <div className="progress-label">
            <span>{progress.task}</span>
            <span>
              {progress.total > 10_000
                ? `${(progress.current / 1048576).toFixed(1)} / ${(progress.total / 1048576).toFixed(1)} MB`
                : `${progress.current} / ${progress.total}`}
            </span>
          </div>
          <div className="bar">
            <div style={{ width: `${progress.total ? Math.min(100, (progress.current / progress.total) * 100) : 0}%` }} />
          </div>
        </div>
      )}

      <div className="toasts">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.kind}`}>
            {t.text}
          </div>
        ))}
      </div>
    </div>
  );
}

export default function App() {
  return (
    <StoreProvider>
      <Shell />
    </StoreProvider>
  );
}
