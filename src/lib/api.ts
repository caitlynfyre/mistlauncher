import { convertFileSrc, invoke } from "@tauri-apps/api/core"

export type Mode = { id: string; label: string; script: string; hint: string }

export type Fork = {
  id: string
  name: string
  path: string
  family: "larp" | "dilih" | "vodka" | "gimzzy" | "darner" | "generic" | string
  version?: string | null
  modes: Mode[]
  defaultMode: string
  logPath?: string | null
  dataDir?: string | null
  gameDir?: string | null
  icon?: string | null
  background?: string | null
  playtimeSecs: number
  lastPlayed?: number | null
  added: number
  favorite: boolean
  intro: boolean
  placeholder?: string | null
  saveSeparate: boolean
  source?: Source | null
  /** Stays at its version: update checks skip it. */
  pinned?: boolean
}

export type Source = {
  repo: string
  remote: string
  /** `release`: installed from a release download; `repo` is then the project's link. */
  track: "branch" | "tag" | "release" | string
  branch: string
  build: string
  artifact: string
  dest: string
  lastCheck?: number | null
  available?: string | null
  previous?: string | null
  lastError?: string | null
}

export type Settings = { autoSync: boolean; trayWhilePlaying: boolean; updateCheckHours: number; backupsKeep: number; consoleWindow: boolean; buildsDir?: string | null }
export type Library = { version: number; forks: Fork[]; selected?: string | null; settings: Settings }
export type Conflict = { forkId: string; mine?: number | null; newest?: number | null; newestForks: string[] }
export type LaunchResult = { run?: RunInfo | null; conflict?: Conflict | null }
export type SaveLocation = {
  key: string
  dir: string
  forkIds: string[]
  newest?: number | null
  files: number
  bytes: number
  problems: string[]
  separate: boolean
}
export type SaveBackup = { id: string; path: string; locationDir: string; forkNames: string[]; newest?: number | null; created: number; reason: string }
export type SaveOverview = { locations: SaveLocation[]; backups: SaveBackup[] }
export type IniEntry = {
  section: string
  key: string
  value: string
  title: string
  desc: string
  choices: string[]
  exhaustive: boolean
  env?: string | null
  overriddenBy?: string | null
  line: number
}
export type IniFile = { id: string; label: string; path: string; exists: boolean; entries: IniEntry[]; note?: string }
export type IniSnapshot = { path: string; fileId: string; created: number }
export type UpdateEvent = { forkId: string; phase: "running" | "done" | "failed"; message: string }
export type PerfPoint = { t: number; fps: number; low: number; worst: number }
export type PerfRun = {
  file: string
  forkId?: string | null
  console?: string | null
  start: number
  end: number
  playSecs: number
  loadSecs?: number | null
  frames: number
  avgFps: number
  medianFps: number
  lowFps: number
  worstMs: number
  hitches: number
  points: PerfPoint[]
}
export type RunDetail = { group: string; key: string; value: string }
export type RunDetails = { file: string; items: RunDetail[]; notes: string[] }
/** Stutters per 10 minutes of play. */
export const stutterRate = (r: PerfRun) => (r.playSecs > 0 ? (r.hitches * 600) / r.playSecs : 0)
export type RepoLookup = {
  url: string
  name: string
  defaultBranch: string
  tags: string[]
  larpTemplates: string[]
  picked?: string | null
  /** Windows zips of the release, the one for this PC first. */
  downloads: string[]
  downloadTag?: string | null
}
export type RepoRequest = {
  url: string
  gitRef: string
  name: string
  root: string
  template?: string | null
  carryCache: boolean
  carrySave: boolean
  method: "source" | "release"
  asset?: string | null
}
export type AutobuildEvent = { phase: "running" | "done" | "failed"; message: string; forkId?: string | null }
export const AUTOBUILD = "autobuild"
export type Detected = { fork: Fork; found: string[]; warnings: string[] }
export type RunInfo = { forkId: string; mode: string; modeLabel: string; started: number }
export type Session = {
  forkId: string
  mode: string
  start: number
  end: number
  exitCode?: number | null
  stopped: boolean
  logCopy?: string | null
  /** Added afterwards from the fork's log: the launcher wasn't watching. */
  recovered?: boolean
}
export type Line = { src: "launcher" | "log" | "sys"; lvl: "info" | "warn" | "error"; text: string }
export type ConsoleEvent = { forkId: string; lines: Line[] }
export type RunStateEvent = {
  forkId: string
  running: boolean
  modeLabel: string
  started: number
  exitCode?: number | null
  durationSecs: number
  stopped: boolean
}

export type Mod = { id: string; name: string; kind: string; enabled: boolean; bytes: number; companions: string[]; bundled: boolean }
export type ModList = { mods: Mod[]; nativeLoader: boolean; vise?: string | null; locked?: string | null }
export type ModFit = { id: string; status: "ready" | "adds-vise" | "blocked"; text: string }
export type Hardware = {
  gpus: { name: string; vendor: string; vramGb: number; driver: string }[]
  cpu: string
  threads: number
  ramGb: number
  pagefileGb: number
  windows: string
  gpuScheduling?: boolean | null
}
export type Advice = {
  hardware: Hardware
  label?: string | null
  repo?: string | null
  note?: string | null
  source?: string | null
  mode?: string | null
  settings: { file: string; line: number; key: string; title: string; current: string; value: string; why: string }[]
  checks: { id: string; title: string; status: "ok" | "warn" | "info"; text: string; command?: string | null; source?: string | null }[]
  exe?: string | null
  fastGpu: boolean
}
export type Tune = { advice: Advice; missing: string[] }
export type Finding = { id: string; title: string; meaning: string; fixes: string[]; source: string; evidence: string }
export type Diagnosis = { exitCode?: number | null; findings: Finding[]; report: string }
export type SelfStatus = { current: string; available?: string | null; notes: string; page: string; message: string }

export const api = {
  buildsDir: () => invoke<string>("builds_dir"),
  modsList: (id: string) => invoke<ModList>("mods_list", { id }),
  modsSet: (id: string, modId: string, on: boolean) => invoke<ModList>("mods_set", { id, modId, on }),
  modsFit: (from: string, to: string) => invoke<ModFit[]>("mods_fit", { from, to }),
  modsTransfer: (from: string, to: string, ids: string[]) => invoke<string[]>("mods_transfer", { from, to, ids }),
  modsInstall: (id: string, paths: string[]) => invoke<string[]>("mods_install", { id, paths }),
  tune: (id: string) => invoke<Tune>("tune", { id }),
  setFastGpu: (id: string, on: boolean) => invoke<void>("set_fast_gpu", { id, on }),
  getRuntimes: (id: string) => invoke<void>("get_runtimes", { id }),
  diagnose: (id: string) => invoke<Diagnosis>("diagnose", { id }),
  openLink: (url: string) => invoke<void>("open_link", { url }),
  selfCheck: () => invoke<SelfStatus>("self_check"),
  selfUpdate: () => invoke<string>("self_update"),
  library: () => invoke<Library>("get_library"),
  detect: (path: string) => invoke<Detected>("detect_folder", { path }),
  scan: (path: string) => invoke<Detected[]>("scan_folder", { path }),
  perfRuns: () => invoke<PerfRun[]>("perf_runs"),
  runDetails: (file: string) => invoke<RunDetails>("run_details", { file }),
  inspectRepo: (link: string) => invoke<RepoLookup>("inspect_repo", { link }),
  addFromRepo: (request: RepoRequest) => invoke<void>("add_from_repo", { request }),
  addForks: (forks: Fork[]) => invoke<Library>("add_forks", { forks }),
  updateFork: (fork: Fork) => invoke<Library>("update_fork", { fork }),
  removeFork: (id: string) => invoke<Library>("remove_fork", { id }),
  select: (id: string) => invoke<void>("select_fork", { id }),
  setArt: (id: string, kind: "icon" | "background", source: string | null) =>
    invoke<Library>("set_art", { id, kind, source }),
  launch: (id: string, mode: string, sync?: "take" | "keep") => invoke<LaunchResult>("launch", { id, mode, sync: sync ?? null }),
  shuffleHero: (id: string) => invoke<Library>("shuffle_hero", { id }),
  setSettings: (settings: Settings) => invoke<Library>("set_settings", { settings }),
  updating: () => invoke<string | null>("updating"),
  history: (id: string) => invoke<Line[]>("console_history", { id }),
  importHistory: (path: string) => invoke<{ sessions: number; builds: number; missing: string[] }>("import_history", { path }),
  clearConsole: (id: string) => invoke<void>("clear_console", { id }),
  placeholdersDir: () => invoke<string>("placeholders_dir"),
  saveOverview: () => invoke<SaveOverview>("save_overview"),
  transferSave: (from: string, to: string) => invoke<void>("transfer_save", { from, to }),
  restoreSave: (path: string) => invoke<void>("restore_save", { path }),
  iniRead: (id: string) => invoke<IniFile[]>("ini_read", { id }),
  iniWrite: (id: string, file: string, changes: { line: number; key: string; value: string }[]) =>
    invoke<IniFile[]>("ini_write", { id, file, changes }),
  iniSnapshots: (id: string) => invoke<IniSnapshot[]>("ini_snapshots", { id }),
  iniRestore: (id: string, path: string) => invoke<IniFile[]>("ini_restore", { id, path }),
  setGameDirAll: (path: string) => invoke<string[]>("set_game_dir_all", { path }),
  checkUpdates: () => invoke<Library>("check_updates"),
  startUpdate: (id: string, asNew: { name: string; carryCache: boolean } | null) => invoke<void>("start_update", { id, asNew }),
  rollback: (id: string) => invoke<string>("rollback", { id }),
  setAddress: (id: string, url: string) => invoke<Library>("set_address", { id, url }),
  removeAddress: (id: string) => invoke<Library>("remove_address", { id }),
  setSource: (id: string, source: Source | null) => invoke<Library>("set_source", { id, source }),
  detectSource: (id: string) => invoke<Source | null>("detect_source", { id }),
  stop: () => invoke<void>("stop"),
  runState: () => invoke<RunInfo | null>("run_state"),
  sessions: () => invoke<Session[]>("sessions"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  dataDir: () => invoke<string>("get_data_dir"),
}

export const artUrl = (p?: string | null) => (p ? convertFileSrc(p) : undefined)
/** The hero: the user's background, else the fork's placeholder. */
export const heroPath = (f: Fork) => f.background || f.placeholder || null

export function fmtBytes(b: number) {
  if (b < 1024) return `${b} B`
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(0)} KB`
  return `${(b / 1024 / 1024).toFixed(1)} MB`
}

export function fmtWhen(unix?: number | null) {
  if (!unix) return "—"
  return new Date(unix * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
}

export function errText(e: unknown) {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e)
}

/** Stable hue from a string, for generated art. */
export function hue(s: string) {
  let h = 2166136261
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619)
  return Math.abs(h) % 360
}

export function initials(name: string) {
  const words = name.replace(/[^A-Za-z0-9 .]/g, " ").split(/\s+/).filter(Boolean)
  if (!words.length) return "?"
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase()
  return (words[0][0] + (words.find((w, i) => i > 0 && /[A-Za-z0-9]/.test(w[0])) ?? words[1])[0]).toUpperCase()
}

export function fmtDuration(secs: number) {
  if (secs < 60) return secs > 0 ? `${secs}s` : "0 h"
  const h = Math.floor(secs / 3600)
  const m = Math.floor((secs % 3600) / 60)
  if (h === 0) return `${m} min`
  return h < 10 ? `${h}.${Math.floor((m / 60) * 10)} h` : `${h} h`
}

export function fmtClock(secs: number) {
  const h = Math.floor(secs / 3600)
  const m = Math.floor((secs % 3600) / 60)
  const s = secs % 60
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`
}

export function fmtAgo(unix?: number | null) {
  if (!unix) return "Never"
  const d = Date.now() / 1000 - unix
  if (d < 60) return "Just now"
  if (d < 3600) return `${Math.floor(d / 60)} min ago`
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`
  if (d < 86400 * 2) return "Yesterday"
  if (d < 86400 * 14) return `${Math.floor(d / 86400)} days ago`
  return new Date(unix * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })
}

export const familyLabel: Record<string, string> = {
  larp: "larp · CNF",
  dilih: "larp · DILIH",
  vodka: "VODKA",
  clancy: "Clancy",
  gimzzy: "Gimzzy",
  darner: "Darner",
  generic: "Custom",
}
