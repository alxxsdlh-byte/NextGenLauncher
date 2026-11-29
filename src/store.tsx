import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errMsg, type Account, type GameState, type Instance, type LogLine, type Progress } from "./api";

export interface Toast {
  id: number;
  kind: "ok" | "error" | "info";
  text: string;
}

interface Store {
  instances: Instance[];
  accounts: Account[];
  running: Set<string>;
  busy: Set<string>;
  progress: Progress | null;
  toasts: Toast[];
  logs: (id: string) => LogLine[];
  logVersion: number;
  clearLogs: (id: string) => void;
  refreshInstances: () => Promise<void>;
  refreshAccounts: () => Promise<void>;
  toast: (kind: Toast["kind"], text: string) => void;
  play: (inst: Instance) => Promise<void>;
  stop: (id: string) => Promise<void>;
  install: (inst: Instance) => Promise<void>;
}

const Ctx = createContext<Store | null>(null);
const MAX_LOG = 5000;

export function StoreProvider({ children }: { children: ReactNode }) {
  const [instances, setInstances] = useState<Instance[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState<Set<string>>(new Set());
  const [progress, setProgress] = useState<Progress | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [logVersion, setLogVersion] = useState(0);
  const logsRef = useRef<Map<string, LogLine[]>>(new Map());
  const progressTimer = useRef<number>();
  const flushTimer = useRef<number>();

  const toast = useCallback((kind: Toast["kind"], text: string) => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t, { id, kind, text }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), kind === "error" ? 9000 : 4500);
  }, []);

  const refreshInstances = useCallback(async () => {
    try {
      setInstances(await api.instances());
    } catch (e) {
      toast("error", errMsg(e));
    }
  }, [toast]);

  const refreshAccounts = useCallback(async () => {
    try {
      setAccounts(await api.accounts());
    } catch (e) {
      toast("error", errMsg(e));
    }
  }, [toast]);

  useEffect(() => {
    refreshInstances();
    refreshAccounts();
    api.running().then((r) => setRunning(new Set(r))).catch(() => {});
    const unsubs: Promise<() => void>[] = [];
    unsubs.push(
      listen<Progress>("progress", (e) => {
        setProgress(e.payload);
        window.clearTimeout(progressTimer.current);
        if (e.payload.total > 0 && e.payload.current >= e.payload.total) {
          progressTimer.current = window.setTimeout(() => setProgress(null), 1200);
        }
      }),
    );
    unsubs.push(
      listen<LogLine>("game-log", (e) => {
        const m = logsRef.current;
        const arr = m.get(e.payload.instanceId) ?? [];
        arr.push(e.payload);
        if (arr.length > MAX_LOG) arr.splice(0, arr.length - MAX_LOG);
        m.set(e.payload.instanceId, arr);
        if (!flushTimer.current) {
          flushTimer.current = window.setTimeout(() => {
            flushTimer.current = undefined;
            setLogVersion((v) => v + 1);
          }, 120);
        }
      }),
    );
    unsubs.push(
      listen<GameState>("game-state", (e) => {
        setRunning((prev) => {
          const n = new Set(prev);
          if (e.payload.running) n.add(e.payload.instanceId);
          else n.delete(e.payload.instanceId);
          return n;
        });
        if (!e.payload.running) {
          refreshInstances();
          if (e.payload.exitCode !== null && e.payload.exitCode !== 0 && e.payload.exitCode !== -1) {
            toast("error", `El juego se cerró con código ${e.payload.exitCode}. Revisa la consola.`);
          }
        }
      }),
    );
    return () => {
      unsubs.forEach((u) => u.then((f) => f()));
    };
  }, [refreshInstances, refreshAccounts, toast]);

  const setBusyFlag = (id: string, on: boolean) =>
    setBusy((prev) => {
      const n = new Set(prev);
      if (on) n.add(id);
      else n.delete(id);
      return n;
    });

  const play = useCallback(
    async (inst: Instance) => {
      setBusyFlag(inst.id, true);
      try {
        await api.launch(inst.id);
        toast("ok", `Iniciando ${inst.name}…`);
      } catch (e) {
        toast("error", errMsg(e));
      } finally {
        setBusyFlag(inst.id, false);
        setProgress(null);
        refreshInstances();
      }
    },
    [toast, refreshInstances],
  );

  const install = useCallback(
    async (inst: Instance) => {
      setBusyFlag(inst.id, true);
      try {
        await api.installInstance(inst.id);
        toast("ok", `${inst.name} instalada`);
      } catch (e) {
        toast("error", errMsg(e));
      } finally {
        setBusyFlag(inst.id, false);
        setProgress(null);
        refreshInstances();
      }
    },
    [toast, refreshInstances],
  );

  const stop = useCallback(async (id: string) => {
    await api.kill(id).catch(() => {});
  }, []);

  const value: Store = {
    instances,
    accounts,
    running,
    busy,
    progress,
    toasts,
    logs: (id) => logsRef.current.get(id) ?? [],
    logVersion,
    clearLogs: (id) => {
      logsRef.current.set(id, []);
      setLogVersion((v) => v + 1);
    },
    refreshInstances,
    refreshAccounts,
    toast,
    play,
    stop,
    install,
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useStore(): Store {
  const s = useContext(Ctx);
  if (!s) throw new Error("StoreProvider ausente");
  return s;
}
