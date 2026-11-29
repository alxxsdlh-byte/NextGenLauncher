import { invoke } from "@tauri-apps/api/core";

export type Loader = "vanilla" | "fabric" | "quilt" | "forge" | "neoforge";
export type ContentKind = "mod" | "resourcepack" | "shader";
export type Source = "modrinth" | "curseforge";

export interface Instance {
  id: string;
  name: string;
  mcVersion: string;
  loader: Loader;
  loaderVersion: string;
  versionId: string;
  installed: boolean;
  javaPath: string;
  minRam: number;
  maxRam: number;
  jvmArgs: string;
  width: number;
  height: number;
  createdAt: number;
  lastPlayed: number;
  playtime: number;
}

export interface McVersion {
  id: string;
  type: "release" | "snapshot" | "old_beta" | "old_alpha";
  url: string;
  releaseTime: string;
}

export interface LoaderVersion {
  version: string;
  label: string;
  stable: boolean;
}

export interface Account {
  id: string;
  kind: "msa" | "offline";
  username: string;
  uuid: string;
  ownsGame: boolean;
  active: boolean;
}

export interface DeviceCode {
  userCode: string;
  deviceCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
  message: string;
}

export interface JavaInstall {
  path: string;
  major: number;
  version: string;
  arch: string;
  managed: boolean;
}

export interface LocalContent {
  fileName: string;
  displayName: string;
  enabled: boolean;
  size: number;
  isDir: boolean;
  title?: string;
  source?: string;
  projectId?: string;
}

export interface SearchHit {
  id: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl: string;
  downloads: number;
  source: Source;
  url: string;
}

export interface SystemInfo {
  totalRamMb: number;
  availableRamMb: number;
  cpus: number;
  os: string;
  arch: string;
  dataDir: string;
  version: string;
}

export interface Progress {
  task: string;
  current: number;
  total: number;
}

export interface LogLine {
  instanceId: string;
  line: string;
  stream: "stdout" | "stderr" | "launcher" | "installer";
}

export interface GameState {
  instanceId: string;
  running: boolean;
  exitCode: number | null;
}

export const api = {
  systemInfo: () => invoke<SystemInfo>("system_info"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),

  getSettings: () => invoke<Record<string, string>>("get_settings"),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),

  mcVersions: () => invoke<McVersion[]>("list_mc_versions"),
  loaderVersions: (loader: Loader, mcVersion: string) =>
    invoke<LoaderVersion[]>("list_loader_versions", { loader, mcVersion }),

  instances: () => invoke<Instance[]>("list_instances"),
  instance: (id: string) => invoke<Instance>("get_instance", { id }),
  createInstance: (payload: { name: string; mcVersion: string; loader: Loader; loaderVersion: string }) =>
    invoke<Instance>("create_instance", { payload }),
  updateInstance: (instance: Instance) => invoke<Instance>("update_instance", { instance }),
  changeVersion: (id: string, mcVersion: string, loader: Loader, loaderVersion: string) =>
    invoke<Instance>("change_instance_version", { id, mcVersion, loader, loaderVersion }),
  deleteInstance: (id: string) => invoke<void>("delete_instance", { id }),
  instancePath: (id: string) => invoke<string>("instance_path", { id }),
  installInstance: (id: string) => invoke<Instance>("install_instance", { id }),
  launch: (id: string) => invoke<void>("launch_instance", { id }),
  kill: (id: string) => invoke<void>("kill_instance", { id }),
  running: () => invoke<string[]>("running_instances"),

  accounts: () => invoke<Account[]>("list_accounts"),
  addOffline: (username: string) => invoke<Account>("add_offline_account", { username }),
  msaConfigured: () => invoke<boolean>("msa_configured"),
  msaStart: () => invoke<DeviceCode>("msa_start"),
  msaFinish: (code: DeviceCode) => invoke<Account>("msa_finish", { code }),
  setActiveAccount: (id: string) => invoke<void>("set_active_account", { id }),
  removeAccount: (id: string) => invoke<void>("remove_account", { id }),

  javaList: () => invoke<JavaInstall[]>("list_java"),
  downloadJava: (major: number) => invoke<JavaInstall>("download_java", { major }),

  content: (instanceId: string, kind: ContentKind) =>
    invoke<LocalContent[]>("list_content", { instanceId, kind }),
  toggleContent: (instanceId: string, kind: ContentKind, fileName: string) =>
    invoke<string>("toggle_content", { instanceId, kind, fileName }),
  deleteContent: (instanceId: string, kind: ContentKind, fileName: string) =>
    invoke<void>("delete_content", { instanceId, kind, fileName }),
  addLocalContent: (instanceId: string, kind: ContentKind, paths: string[]) =>
    invoke<number>("add_local_content", { instanceId, kind, paths }),
  contentPath: (instanceId: string, kind: ContentKind) =>
    invoke<string>("content_path", { instanceId, kind }),
  search: (p: { source: Source; query: string; kind: ContentKind; mcVersion?: string; loader?: string; offset: number }) =>
    invoke<{ hits: SearchHit[]; total: number }>("search_content", p),
  installContent: (instanceId: string, source: Source, projectId: string, kind: ContentKind) =>
    invoke<string[]>("install_content", { instanceId, source, projectId, kind }),
};

export const LOADER_LABEL: Record<Loader, string> = {
  vanilla: "Vanilla",
  fabric: "Fabric",
  quilt: "Quilt",
  forge: "Forge",
  neoforge: "NeoForge",
};

export const KIND_LABEL: Record<ContentKind, string> = {
  mod: "Mods",
  resourcepack: "Resource packs",
  shader: "Shaders",
};

export function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return JSON.stringify(e);
}

export function formatPlaytime(seconds: number): string {
  if (seconds < 60) return seconds > 0 ? "< 1 min" : "Nunca";
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  return h > 0 ? `${h} h ${m} min` : `${m} min`;
}

export function formatNumber(n: number): string {
  if (n >= 1_000_000) return (n / 1_000_000).toFixed(1) + " M";
  if (n >= 1_000) return (n / 1_000).toFixed(1) + " k";
  return String(n);
}

export function formatBytes(n: number): string {
  if (n >= 1 << 20) return (n / (1 << 20)).toFixed(1) + " MB";
  if (n >= 1 << 10) return (n / (1 << 10)).toFixed(0) + " KB";
  return n + " B";
}
