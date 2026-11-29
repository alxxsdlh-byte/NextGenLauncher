import { useEffect, useState } from "react";
import { api, errMsg, type DeviceCode } from "../api";
import { useStore } from "../store";
import { Icon } from "../components/Icon";

export default function AccountsPage() {
  const { accounts, refreshAccounts, toast } = useStore();
  const [code, setCode] = useState<DeviceCode | null>(null);
  const [loggingIn, setLoggingIn] = useState(false);
  const [offlineName, setOfflineName] = useState("");
  const hasOwnedMsa = accounts.some((a) => a.kind === "msa" && a.ownsGame);
  const [configured, setConfigured] = useState<boolean | null>(null);
  useEffect(() => {
    api.msaConfigured().then(setConfigured).catch(() => setConfigured(false));
  }, []);

  const loginMicrosoft = async () => {
    setLoggingIn(true);
    try {
      const dc = await api.msaStart();
      setCode(dc);
      api.openUrl(dc.verificationUri).catch(() => {});
      const acc = await api.msaFinish(dc);
      toast("ok", `Sesión iniciada como ${acc.username}`);
      await refreshAccounts();
    } catch (e) {
      toast("error", errMsg(e));
    } finally {
      setCode(null);
      setLoggingIn(false);
    }
  };

  const addOffline = async () => {
    try {
      await api.addOffline(offlineName);
      setOfflineName("");
      await refreshAccounts();
      toast("ok", "Cuenta offline añadida");
    } catch (e) {
      toast("error", errMsg(e));
    }
  };

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Cuentas</h1>
          <p className="muted">Inicia sesión con Microsoft para jugar online. El modo offline está disponible tras verificar que posees el juego.</p>
        </div>
      </header>

      <div className="settings-grid">
        <section className="card pad">
          <h3>Cuenta Microsoft</h3>
          <p className="muted small">Se usa el flujo oficial de código de dispositivo de Microsoft. NextGen nunca ve tu contraseña.</p>
          {code ? (
            <div className="device-code">
              <p>
                Abre <a onClick={() => api.openUrl(code.verificationUri)}>{code.verificationUri}</a> e introduce el código:
              </p>
              <div className="code" onClick={() => navigator.clipboard.writeText(code.userCode)} title="Copiar">
                {code.userCode}
              </div>
              <p className="muted small">Esperando confirmación… (haz clic en el código para copiarlo)</p>
            </div>
          ) : configured === false ? (
            <div className="warn-box">
              <strong>Inicio de sesión no configurado todavía.</strong>
              <p className="small" style={{ margin: "6px 0" }}>
                Microsoft exige que cada launcher tenga su propio <em>Client ID</em> de Azure, aprobado por Mojang. Necesitas:
              </p>
              <ol className="small" style={{ margin: "0 0 8px", paddingLeft: 18 }}>
                <li>Un directorio de Azure (alta gratuita en Azure; pide tarjeta solo para verificar).</li>
                <li>Registrar una app con "Solo cuentas personales de Microsoft" y activar "Permitir flujos de clientes públicos".</li>
                <li>Pegar su Client ID en Ajustes → Microsoft.</li>
                <li>
                  Pedir la aprobación a Mojang en <a onClick={() => api.openUrl("https://aka.ms/mce-reviewappid")}>aka.ms/mce-reviewappid</a>.
                </li>
              </ol>
              <button className="btn ghost" onClick={() => api.openUrl("https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade")}>
                Abrir Azure
              </button>
            </div>
          ) : (
            <button className="btn primary" disabled={loggingIn || configured === null} onClick={loginMicrosoft}>
              Iniciar sesión con Microsoft
            </button>
          )}
        </section>

        <section className="card pad">
          <h3>Cuenta offline</h3>
          <p className="muted small">
            Para jugar sin conexión o en LAN. {hasOwnedMsa ? "Tu compra está verificada." : "Requiere haber iniciado sesión antes con una cuenta Microsoft que posea Minecraft: Java Edition."}
          </p>
          <div className="row">
            <input className="grow" placeholder="Nombre de jugador" maxLength={16} value={offlineName} disabled={!hasOwnedMsa} onChange={(e) => setOfflineName(e.target.value)} />
            <button className="btn ghost" disabled={!hasOwnedMsa || offlineName.length < 3} onClick={addOffline}>
              <Icon name="plus" /> Añadir
            </button>
          </div>
        </section>
      </div>

      <h3 className="section-title">Tus cuentas</h3>
      {accounts.length === 0 ? (
        <div className="empty small">
          <p className="muted">Todavía no hay cuentas.</p>
        </div>
      ) : (
        <div className="account-list">
          {accounts.map((a) => (
            <div key={a.id} className={a.active ? "card account active" : "card account"}>
              <span className="avatar big">{a.username.slice(0, 1).toUpperCase()}</span>
              <div className="grow">
                <strong>{a.username}</strong>
                <div className="muted small">
                  {a.kind === "msa" ? "Microsoft" : "Offline"} · {a.uuid}
                </div>
              </div>
              {a.active ? (
                <span className="badge">Activa</span>
              ) : (
                <button
                  className="btn ghost"
                  onClick={async () => {
                    await api.setActiveAccount(a.id);
                    refreshAccounts();
                  }}
                >
                  Usar
                </button>
              )}
              <button
                className="btn ghost icon"
                title="Quitar"
                onClick={async () => {
                  if (!confirm(`¿Quitar la cuenta ${a.username}?`)) return;
                  await api.removeAccount(a.id);
                  refreshAccounts();
                }}
              >
                <Icon name="trash" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
