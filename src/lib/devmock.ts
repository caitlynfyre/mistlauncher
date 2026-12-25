// Dev-only stand-in for the Rust backend, so the UI can be previewed in a plain browser
// (`npm run dev`, then open http://localhost:1420). Never bundled into the app: main.tsx only
// imports it when import.meta.env.DEV is set and no Tauri runtime is present.
import { emit } from "@tauri-apps/api/event"
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks"
import type { Fork, IniFile, Library, Mod, ModList, PerfRun, Session, Source, Tune } from "@/lib/api"

const now = Math.floor(Date.now() / 1000)
const ROOT = String.raw`D:\Games\Builds`
const GAME = String.raw`D:\Games\GTA VI\game`
const larpModes = [
  { id: "series-s", label: "Series S", script: "series-s.cmd", hint: "Lower fidelity · lighter on the GPU" },
  { id: "series-x", label: "Series X", script: "series-x.cmd", hint: "Full fidelity" },
]
const src = (repo: string, extra: Partial<Source> = {}): Source => ({
  repo,
  remote: "origin",
  track: "branch",
  branch: "",
  build: "cargo build --release -p larp",
  artifact: String.raw`target\release\larp.exe`,
  dest: String.raw`bin\larp.exe`,
  lastCheck: now - 1800,
  ...extra,
})
const build = (id: string, name: string, family: string, extra: Partial<Fork>): Fork => {
  const path = `${ROOT}\\${name.replace(/ /g, "-")}`
  return {
    id, name, family, path, modes: larpModes, defaultMode: "series-s", logPath: `${path}\\logs\\play.log`, dataDir: `${path}\\data`, gameDir: GAME,
    icon: null, background: null, placeholder: null, favorite: false, intro: false, saveSeparate: false, source: null, pinned: false,
    added: now - 86400 * 3, playtimeSecs: 0, lastPlayed: null, version: null, ...extra,
  }
}
const forks: Fork[] = [
  build("larp-1-3-0", "Larp 1.3.0", "larp", { version: "larp v1.3.0", playtimeSecs: 51200, lastPlayed: now - 7200, favorite: true, source: src("https://github.com/larpcity/larp", { track: "release", branch: "v1.3.0", artifact: "larp-v1.3.0-windows-FULL.zip", dest: "", build: "", available: "v1.3.1" }) }),
  build("vodka", "VODKA", "vodka", { version: "VODKA 0.7.0", defaultMode: "series-x", playtimeSecs: 30500, lastPlayed: now - 3600 * 9, source: src(`${ROOT}\\vodka-src`, { track: "tag" }) }),
  build("dilih", "DILIH", "dilih", { playtimeSecs: 14000, lastPlayed: now - 86400 * 2 }),
  build("gimzzy", "Gimzzy", "gimzzy", { playtimeSecs: 9300, lastPlayed: now - 86400 * 3 }),
  build("darner", "Darner", "darner", { modes: [{ id: "darner", label: "Darner", script: "Play-Darner.cmd", hint: "Series S" }], defaultMode: "darner", playtimeSecs: 7200, lastPlayed: now - 86400 * 4, saveSeparate: true }),
]
let lib: Library = {
  version: 1,
  forks,
  selected: forks[0].id,
  settings: { autoSync: true, trayWhilePlaying: true, updateCheckHours: 6, backupsKeep: 20, consoleWindow: true, buildsDir: null },
}
const ini: IniFile[] = [
  {
    id: "options",
    label: "options.ini",
    path: `${forks[0].path}\\options.ini`,
    exists: true,
    entries: [
      { section: "", key: "game_dir", value: GAME, title: "Game folder", desc: "The folder with game_scarlett_master.exe.", choices: [], exhaustive: false, line: 3 },
      { section: "graphics", key: "upscaler", value: "fsr", title: "Upscaler", desc: "Values: fsr, dlss, xess, off.", choices: ["fsr", "dlss", "xess", "off"], exhaustive: true, line: 7 },
      { section: "graphics", key: "frame_cap", value: "60", title: "Frame cap", desc: "0 to 240. Common: 30, 60, 120.", choices: ["30", "60", "120"], exhaustive: false, env: "LARP_FPS", overriddenBy: null, line: 10 },
      { section: "graphics", key: "vsync", value: "on", title: "VSync", desc: "on or off.", choices: ["on", "off"], exhaustive: true, line: 13 },
      { section: "graphics", key: "sun_shadows", value: "medium", title: "Sun shadows", desc: "Values: off, low, medium, high, ultra.", choices: ["off", "low", "medium", "high", "ultra"], exhaustive: true, line: 16 },
    ],
  },
  { id: "settings", label: "settings.ini", path: "", exists: false, entries: [] },
]
let mods: Mod[] = [
  { id: "bin/xinput1_4.dll", name: "VISE", kind: "loader", enabled: true, bytes: 5_300_000, companions: [], bundled: false },
  { id: "bin/plugins/example-menu.dll", name: "Example menu", kind: "plugin", enabled: true, bytes: 2_400_000, companions: ["example-menu.ini"], bundled: false },
  { id: "bin/scripts/example-weather.luau", name: "Example weather", kind: "script", enabled: true, bytes: 18_000, companions: [], bundled: false },
  { id: "bin/mods/example-skate.dll", name: "Example skate", kind: "native", enabled: false, bytes: 1_900_000, companions: ["example-skate.json"], bundled: false },
]
const modList = (): ModList => ({ mods, nativeLoader: true, vise: "0.3.2", locked: running ? "Locked while the game is running" : null })
// Made-up frame rates, the same on every load.
const perf: PerfRun[] = forks.slice(0, 4).flatMap((f, i) =>
  ["Series S", "Series X"].flatMap((console, c) =>
    [0, 1, 2].map((n) => {
      const avg = 58 - i * 4 - c * 14 + n
      const points = Array.from({ length: 60 }, (_, t) => {
        const fps = avg + Math.sin(t / 4 + i) * 4 + Math.sin(t * 1.7) * 1.5
        return { t: t * 30, fps, low: fps * 0.74, worst: 1000 / (fps * 0.5) }
      })
      const start = now - 86400 * (n + 1) - c * 5000 - i * 900
      return { file: `${f.path}\\logs\\play-${n}${c}.log`, forkId: f.id, console, start, end: start + 1980, playSecs: 1800, loadSecs: 140, frames: Math.round(avg * 1800), avgFps: avg, medianFps: avg + 1, lowFps: avg * 0.74, worstMs: 92, hitches: 9 + i * 4 + c * 5, points }
    }),
  ),
)
const tune = (): Tune => ({
  missing: [],
  advice: {
    hardware: { gpus: [{ name: "Example GPU", vendor: "nvidia", vramGb: 12, driver: "600.00" }], cpu: "Example CPU", threads: 16, ramGb: 32, pagefileGb: 16, windows: "Windows 11", gpuScheduling: true },
    label: "larp", repo: "https://github.com/larpcity/larp", note: "12 GB cards: Series S.", source: "https://github.com/larpcity/larp", mode: null,
    settings: [{ file: "options", line: 7, key: "upscaler", title: "Upscaler", current: "fsr", value: "dlss", why: "Sharper on this vendor's cards." }],
    checks: [
      { id: "ram", title: "Memory", status: "ok", text: "32 GB RAM and a 16 GB page file." },
      { id: "disk", title: "Free disk space", status: "warn", text: "18 GB free on the build's drive: shader caches need room." },
    ],
    exe: `${forks[0].path}\\bin\\larp.exe`, fastGpu: false,
  },
})
const sessions: Session[] = [
  { forkId: "larp-1-3-0", mode: "Series S", start: now - 7200 - 5400, end: now - 7200, exitCode: 0, stopped: false },
  { forkId: "larp-1-3-0", mode: "Series S", start: now - 86400 - 3000, end: now - 86400, exitCode: null, stopped: true, logCopy: "x" },
  { forkId: "larp-1-3-0", mode: "Series X", start: now - 86400 * 2, end: now - 86400 * 2 + 640, exitCode: -1073741819, stopped: false },
]
let running: { forkId: string; mode: string; modeLabel: string; started: number } | null = null
let timer: number | undefined

export function installDevMock() {
  mockWindows("main")
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>
      switch (cmd) {
        case "get_library":
        case "check_updates":
          return lib
        case "updating":
          return null
        case "perf_runs":
          return perf
        case "run_details": {
          // Two runs that differ, to show the comparison in the browser preview.
          const f = String(a.file)
          const odd = f.length % 2 === 1
          return {
            file: f,
            notes: [],
            items: [
              { group: "Run", key: "console", value: "Xbox Series S" },
              { group: "Run", key: "resolution", value: odd ? "the title's output size this run: 1280x720 from DOOMSDAY_RESOLUTION" : "the title's output size this run: 1920x1080 from DOOMSDAY_RESOLUTION" },
              { group: "Picture", key: "upscaling", value: odd ? "DLSS 432x240 → 1280x720, preset M" : "DLSS 960x544 → 1920x1080, preset M" },
              { group: "Memory (peak)", key: "graphics card", value: odd ? "6276 MB (86% of 7256 MB)" : "6774 MB (93% of 7256 MB)" },
              { group: "Settings · picture", key: "frame_rate", value: odd ? "30" : "60" },
              { group: "Settings · picture", key: "upscaler_mode", value: odd ? "ultra performance" : "default" },
              { group: "Settings · picture", key: "frame_generation", value: odd ? "2x" : "default" },
              { group: "Settings · picture", key: "reflex", value: "default" },
              ...(odd ? [] : [{ group: "Warnings", key: "ERROR: memory the GPU owns: a window of title memory outside buffers…", value: "1×" }]),
              { group: "Mods", key: "persistent-vehicles.dll", value: "loaded" },
            ],
          }
        }
        case "inspect_repo":
          return {
            url: "https://github.com/larpcity/larp",
            name: "Larp 1.2.3",
            defaultBranch: "main",
            tags: ["v1.2.3", "v1.2.2", "v1.2.1", "v1.1.12", "v1.2.3-amd"],
            larpTemplates: ["vodka", "dilih"],
            picked: "v1.2.3",
            downloads: ["larp-v1.2.3-windows-FULL.zip", "larp-v1.2.3-amd-FULL.zip"],
            downloadTag: "v1.2.3",
          }
        case "add_from_repo": {
          const say = (text: string, lvl = "info") => emit("console", { forkId: "autobuild", lines: [{ src: "launcher", lvl, text }] })
          setTimeout(() => emit("autobuild", { phase: "running", message: "", forkId: null }), 20)
          const steps = [
            "cloning https://github.com/larpcity/larp at v1.2.3 into the source folder…",
            "building v1.2.3 @ eb85fe3 at low priority: cargo build --release -p larp",
            "    Finished `release` profile [optimized + debuginfo] target(s) in 3m 36s",
            "packaging with VODKA's runtime files…",
            "replacement shaders: 243 files from target\\shader-replace",
            "cache: 93971 files, 5.3 GB",
            "save: copied from VODKA, newest file 2026-12-07 07:31:08",
          ]
          steps.forEach((t, i) => setTimeout(() => say(t), 300 + i * 400))
          setTimeout(() => emit("autobuild", { phase: "done", message: "Larp 1.2.3 built and added", forkId: null }), 300 + steps.length * 400)
          return null
        }
        case "console_history":
          return []
        case "import_history":
          return { sessions: 12, builds: 3, missing: ["Larp 1.1.0"] }
        case "clear_console":
          return null
        case "placeholders_dir":
          return String.raw`C:\Apps\MistLauncher\placeholders`
        case "set_settings":
          lib = { ...lib, settings: a.settings as Library["settings"] }
          return lib
        case "shuffle_hero":
          return lib
        case "ini_read":
        case "ini_write":
        case "ini_restore":
          return ini
        case "ini_snapshots":
          return [{ path: "x", fileId: "options", created: now - 3600 }]
        case "save_overview":
          return {
            locations: [
              { key: "a", dir: "A", forkIds: ["larp-1-3-0"], newest: now - 7300, files: 14, bytes: 3_400_000, problems: [], separate: false },
              { key: "b", dir: "B", forkIds: ["dilih"], newest: now - 86400, files: 12, bytes: 3_100_000, problems: [], separate: false },
              { key: "c", dir: "C", forkIds: ["vodka"], newest: now - 3600 * 9, files: 13, bytes: 3_200_000, problems: ["saves/v3 has no manifest"], separate: false },
              { key: "d", dir: "D", forkIds: ["gimzzy"], newest: now - 7290, files: 14, bytes: 3_400_000, problems: [], separate: false },
              { key: "e", dir: "E", forkIds: ["darner"], newest: now - 86400 * 3, files: 9, bytes: 2_100_000, problems: [], separate: true },
            ],
            backups: [
              { id: "1", path: "x1", locationDir: "B", forkNames: ["DILIH"], newest: now - 86400 * 2, created: now - 86400, reason: "before-sync" },
              { id: "2", path: "x2", locationDir: "C", forkNames: ["VODKA"], newest: now - 3600 * 30, created: now - 3600 * 9, reason: "before-transfer" },
              { id: "3", path: "x3", locationDir: "A", forkNames: ["Larp 1.3.0", "VODKA"], newest: now - 3600 * 5, created: now - 7400, reason: "before-sync" },
              { id: "4", path: "x4", locationDir: "D", forkNames: ["Larp 1.2.3"], newest: now - 3600 * 50, created: now - 86400 * 3, reason: "before-restore" },
            ].sort((x, y) => y.created - x.created),
          }
        case "start_update": {
          const id = a.id as string
          setTimeout(() => emit("update", { forkId: id, phase: "running", message: "Updating…" }), 30)
          setTimeout(() => {
            lib = { ...lib, forks: lib.forks.map((f) => (f.id === id && f.source ? { ...f, source: { ...f.source, available: null, previous: "larp-old.exe" } } : f)) }
            emit("update", { forkId: id, phase: "done", message: "Updated to v2026.12.05-enhanced-v5" })
            emit("library-changed", null)
          }, 2500)
          return null
        }
        case "sessions":
          return sessions
        case "run_state":
          return running
        case "get_data_dir":
          return String.raw`C:\Apps\MistLauncher\data`
        case "select_fork":
          lib = { ...lib, selected: a.id as string }
          return null
        case "update_fork": {
          const f = a.fork as Fork
          lib = { ...lib, forks: lib.forks.map((x) => (x.id === f.id ? { ...x, name: f.name, defaultMode: f.defaultMode, intro: f.intro, favorite: f.favorite } : x)) }
          return lib
        }
        case "set_address": {
          const fresh: Source = { repo: a.url as string, remote: "", track: "release", branch: "v1.0.0", build: "", artifact: "game-win64.zip", dest: "", available: null, lastError: null, lastCheck: Math.floor(Date.now() / 1000) }
          lib = { ...lib, forks: lib.forks.map((x) => (x.id === a.id ? { ...x, source: x.source ? { ...x.source, repo: a.url as string, lastError: null } : fresh } : x)) }
          return lib
        }
        case "remove_address": {
          lib = { ...lib, forks: lib.forks.map((x) => (x.id === a.id ? { ...x, source: null } : x)) }
          return lib
        }
        case "launch": {
          const f = lib.forks.find((x) => x.id === a.id)!
          if (f.id === "dilih" && !a.sync)
            return { run: null, conflict: { forkId: f.id, mine: now - 86400, newest: now - 7300, newestForks: ["Larp 1.3.0", "VODKA"] } }
          const m = f.modes.find((x) => x.id === a.mode)!
          running = { forkId: f.id, mode: m.id, modeLabel: m.label, started: Math.floor(Date.now() / 1000) }
          setTimeout(() => emit("run-state", { ...running, running: true, exitCode: null, durationSecs: 0, stopped: false }), 50)
          let n = 0
          timer = window.setInterval(() => {
            n++
            emit("console", {
              forkId: f.id,
              lines: [
                n === 1
                  ? { src: "launcher", lvl: "info", text: `game: ${GAME}, as an Xbox ${m.label}` }
                  : n % 9 === 0
                    ? { src: "log", lvl: "warn", text: `2026-12-07T10:27:${n}Z  WARN larp_gpu::memory: card budget reached, dropping cached textures` }
                    : { src: "log", lvl: "info", text: `2026-12-07T10:27:${n}Z  INFO larp_gpu::host: times between presents over 236 frames: shortest 4.7 ms, median 16.6, 95th percentile 18.0, 99th 41.7` },
              ],
            })
          }, 400)
          return { run: running, conflict: null }
        }
        case "stop": {
          clearInterval(timer)
          const r = running!
          running = null
          setTimeout(() => emit("run-state", { ...r, running: false, exitCode: 1, durationSecs: 12, stopped: true }), 50)
          return null
        }
        case "builds_dir":
          return lib.settings.buildsDir ?? ROOT
        case "mods_list":
          return modList()
        case "mods_set":
          mods = mods.map((m) => (m.id === a.modId ? { ...m, enabled: !!a.on } : m))
          return modList()
        case "mods_fit":
          return mods.map((m) => (m.kind === "native" ? { id: m.id, status: "blocked", text: "That build has no mod loader for .dll files" } : { id: m.id, status: "ready", text: "Ready" }))
        case "mods_transfer":
          return (a.ids as string[]).map((x) => `copied ${x}`)
        case "mods_install":
          return ["added"]
        case "tune":
          return tune()
        case "diagnose":
          return {
            exitCode: -2005270523,
            report: "# Sample report",
            findings: [{ id: "MIST-E001", title: "The graphics card was lost", meaning: "Windows reset or removed the graphics card while the game was using it.", fixes: ["Turn off overclocks and undervolts", "Install the newest graphics driver"], source: "https://github.com/larpcity/larp", evidence: "exit code 0x887A0005" }],
          }
        case "self_check":
          return { current: "0.1.6", available: null, notes: "", page: "", message: "You have the newest version" }
        case "set_fast_gpu":
        case "get_runtimes":
        case "open_link":
          return null
        case "open_path":
          console.info("open", a.path)
          return null
        default:
          console.warn("devmock: unhandled", cmd, a)
          return null
      }
    },
    { shouldMockEvents: true },
  )
  // Art paths in the mock are Vite /@fs/ URLs already.
  ;(window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (p: string) => string } }).__TAURI_INTERNALS__.convertFileSrc = (p) => p
}
