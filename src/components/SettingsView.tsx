import { useEffect, useState } from "react"
import { open as pickDir } from "@tauri-apps/plugin-dialog"
import { Download, ExternalLink, FolderOpen, ImageIcon, Loader2, RefreshCw } from "lucide-react"
import { api, errText, type Library, type SelfStatus, type Settings } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { SwitchTrack } from "@/components/ui/switch-track"

/** Launcher-wide settings. Each change saves at once. */
export function SettingsView({
  lib,
  running,
  onLib,
  onImported,
  onOpen,
  notify,
}: {
  lib: Library
  running: boolean
  onLib: (l: Library) => void
  onImported: () => void
  onOpen: (p: string) => void
  notify: (t: string, bad?: boolean) => void
}) {
  const s = lib.settings
  const [checking, setChecking] = useState(false)
  const [dataDir, setDataDir] = useState<string>()
  const [heroes, setHeroes] = useState<string>()
  const [builds, setBuilds] = useState<string>()
  const [self, setSelf] = useState<SelfStatus | null>(null)
  const [selfBusy, setSelfBusy] = useState(false)
  useEffect(() => {
    api.buildsDir().then(setBuilds).catch(() => {})
  }, [s.buildsDir])

  const selfCheck = async () => {
    setSelfBusy(true)
    try {
      const r = await api.selfCheck()
      setSelf(r)
      if (!r.available) notify(r.message)
    } catch (e) {
      notify(errText(e), true)
    }
    setSelfBusy(false)
  }
  const [importing, setImporting] = useState(false)
  const importHistory = async () => {
    const p = await pickDir({ directory: true, title: "The other launcher's folder" })
    if (typeof p !== "string") return
    setImporting(true)
    try {
      const r = await api.importHistory(p)
      const n = r.sessions
      const done = n ? `${n} session${n === 1 ? "" : "s"} imported for ${r.builds} build${r.builds === 1 ? "" : "s"}` : "Nothing new to import"
      notify(r.missing.length ? `${done}. Not in this library: ${r.missing.join(", ")}` : done)
      onImported()
    } catch (e) {
      notify(errText(e), true)
    }
    setImporting(false)
  }
  const selfUpdate = async () => {
    setSelfBusy(true)
    try {
      await api.selfUpdate() // the launcher restarts itself
    } catch (e) {
      notify(errText(e), true)
      setSelfBusy(false)
    }
  }
  useEffect(() => {
    api.dataDir().then(setDataDir).catch(() => {})
    api.placeholdersDir().then(setHeroes).catch(() => {})
  }, [])

  const set = async (patch: Partial<Settings>) => {
    try {
      onLib(await api.setSettings({ ...s, ...patch }))
    } catch (e) {
      notify(errText(e), true)
    }
  }
  const linked = lib.forks.filter((f) => f.source).length

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div className="mx-auto w-full max-w-3xl space-y-6 p-8">
        <h1 className="font-heading text-2xl font-semibold tracking-tight">Settings</h1>

        <Group title="Mist Launcher">
          <Row
            label={self?.available ? `Version ${self.available} is out` : "Launcher update"}
            text={self?.available ? `You have ${self.current}. It downloads, checks the file and restarts; your library stays.` : "Checked and installed only when you press the button."}
          >
            <div className="flex gap-2">
              {self && (
                <Button size="sm" variant="ghost" onClick={() => api.openLink(self.page).catch((e) => notify(errText(e), true))}>
                  <ExternalLink /> Releases
                </Button>
              )}
              {self?.available ? (
                <Button size="sm" disabled={selfBusy || running} onClick={selfUpdate} className="bg-play text-white hover:bg-play-strong">
                  {selfBusy ? <Loader2 className="animate-spin" /> : <Download />} Update and restart
                </Button>
              ) : (
                <Button size="sm" variant="secondary" disabled={selfBusy} onClick={selfCheck}>
                  {selfBusy ? <Loader2 className="animate-spin" /> : <RefreshCw />} Check
                </Button>
              )}
            </div>
          </Row>
          {self?.available && self.notes && (
            <p className="selectable max-h-48 overflow-y-auto px-5 py-3.5 text-xs whitespace-pre-wrap text-muted-foreground">{self.notes}</p>
          )}
        </Group>

        <Group title="Saves">
          <Switch
            label="Auto-sync saves"
            text="Before a build starts, it takes the newest save from any other build. If two builds were both played since the last sync, you're asked which to keep."
            on={s.autoSync}
            onChange={(v) => set({ autoSync: v })}
          />
          <Row label="Backups to keep" text="Per save location. One is made before every overwrite.">
            <Stepper value={s.backupsKeep} min={3} max={100} step={5} onChange={(v) => set({ backupsKeep: v })} />
          </Row>
        </Group>

        <Group title="While playing">
          <Switch
            label="Go to the tray"
            text="The window closes while a game runs, freeing its memory, and comes back when the game ends. The tray icon can stop the game."
            on={s.trayWhilePlaying}
            onChange={(v) => set({ trayWhilePlaying: v })}
          />
          <Switch
            label="Console window"
            text="The game runs in its own cmd window, like the build's .cmd files. If it crashes, the window stays open until you press Enter. The log still shows in the launcher's console."
            on={s.consoleWindow}
            onChange={(v) => set({ consoleWindow: v })}
          />
        </Group>

        <Group title="Build updates">
          <Row
            label="Check for updates"
            text={`${linked} build${linked === 1 ? "" : "s"} linked to a git repo. Checks only read the remote; nothing builds until you press Update.`}
          >
            <select
              value={s.updateCheckHours}
              onChange={(e) => set({ updateCheckHours: Number(e.target.value) })}
              className="h-8 rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
            >
              <option value={0}>Never</option>
              <option value={1}>Every hour</option>
              <option value={6}>Every 6 hours</option>
              <option value={24}>Once a day</option>
            </select>
          </Row>
          <Row label="Check now" text="Every linked build.">
            <Button
              size="sm"
              variant="secondary"
              disabled={checking || linked === 0}
              onClick={async () => {
                setChecking(true)
                try {
                  const l = await api.checkUpdates()
                  onLib(l)
                  const n = l.forks.filter((f) => f.source?.available).length
                  notify(n ? `${n} update${n > 1 ? "s" : ""} available` : "Everything is up to date")
                } catch (e) {
                  notify(errText(e), true)
                }
                setChecking(false)
              }}
            >
              {checking ? <Loader2 className="animate-spin" /> : <RefreshCw />} Check
            </Button>
          </Row>
        </Group>

        <Group title="Game">
          <Row label="Game folder for every build" text="Points each build's options.ini (and game-dir.txt) at one install. Use it after moving the game.">
            <Button
              size="sm"
              variant="secondary"
              disabled={running}
              onClick={async () => {
                const p = await pickDir({ directory: true, title: "The folder with game_scarlett_master.exe" })
                if (typeof p !== "string") return
                try {
                  const report = await api.setGameDirAll(p)
                  notify(report.join("\n") || "Nothing to change")
                  onLib(await api.library())
                } catch (e) {
                  notify(errText(e), true)
                }
              }}
            >
              <FolderOpen /> Choose…
            </Button>
          </Row>
        </Group>

        <Group title="Library">
          <Row label="Folder for new builds" text={builds ?? ""}>
            <Button
              size="sm"
              variant="secondary"
              onClick={async () => {
                const p = await pickDir({ directory: true, title: "Where should new builds go?", defaultPath: builds })
                if (typeof p === "string") set({ buildsDir: p })
              }}
            >
              <FolderOpen /> Choose…
            </Button>
          </Row>
          <Row
            label="Import play history"
            text="Brings play time and sessions from another copy of the launcher. Builds are matched by their folder; the other copy is only read."
          >
            <Button size="sm" variant="secondary" disabled={importing || lib.forks.length === 0} onClick={importHistory}>
              {importing ? <Loader2 className="animate-spin" /> : <FolderOpen />} Choose…
            </Button>
          </Row>
          <Row label="Placeholder heroes" text="Every build without its own background gets one of these, once. Drop more images in this folder.">
            <Button size="sm" variant="secondary" disabled={!heroes} onClick={() => heroes && onOpen(heroes)}>
              <ImageIcon /> Open folder
            </Button>
          </Row>
          <Row label="Launcher data" text={dataDir ?? ""}>
            <Button size="sm" variant="secondary" disabled={!dataDir} onClick={() => dataDir && onOpen(dataDir)}>
              <FolderOpen /> Open
            </Button>
          </Row>
        </Group>

        <p className="text-xs text-muted-foreground">
          Keys: Enter plays the selected build · Ctrl+K jumps to a build · double-click a build to play it.
        </p>
      </div>
    </div>
  )
}

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="rise rounded-xl border border-border bg-card/60">
      <h2 className="border-b border-border px-5 py-2.5 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">{title}</h2>
      <div className="divide-y divide-border/70">{children}</div>
    </section>
  )
}

function Row({ label, text, children }: { label: string; text: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center gap-6 px-5 py-3.5">
      <div className="min-w-0 flex-1">
        <div className="text-sm font-medium">{label}</div>
        <div className="selectable mt-0.5 text-xs break-words text-muted-foreground">{text}</div>
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  )
}

function Switch({ label, text, on, onChange }: { label: string; text: string; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button role="switch" aria-checked={on} onClick={() => onChange(!on)} className="flex w-full items-center gap-6 px-5 py-3.5 text-left">
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{label}</span>
        <span className="mt-0.5 block text-xs text-muted-foreground">{text}</span>
      </span>
      <SwitchTrack on={on} />
    </button>
  )
}

function Stepper({ value, min, max, step, onChange }: { value: number; min: number; max: number; step: number; onChange: (v: number) => void }) {
  return (
    <div className="flex items-center rounded-md border border-border">
      <button aria-label="Fewer" className="px-2.5 py-1 text-muted-foreground hover:text-foreground disabled:opacity-40" disabled={value <= min} onClick={() => onChange(Math.max(min, value - step))}>
        −
      </button>
      <span className="w-8 text-center text-sm tabular-nums">{value}</span>
      <button aria-label="More" className="px-2.5 py-1 text-muted-foreground hover:text-foreground disabled:opacity-40" disabled={value >= max} onClick={() => onChange(Math.min(max, value + step))}>
        +
      </button>
    </div>
  )
}
