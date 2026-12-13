import { useCallback, useEffect, useRef, useState } from "react"
import { listen } from "@tauri-apps/api/event"
import { getCurrentWebview } from "@tauri-apps/api/webview"
import { open as pickFile } from "@tauri-apps/plugin-dialog"
import { FolderInput, FolderSearch, Search, X } from "lucide-react"
import {
  api,
  errText,
  fmtAgo,
  fmtWhen,
  type Conflict,
  type ConsoleEvent,
  type Fork,
  type Library,
  type Line,
  type RunInfo,
  type RunStateEvent,
  type PerfRun,
  type Session,
  type UpdateEvent,
  type AutobuildEvent,
  AUTOBUILD,
} from "@/lib/api"
import { ForkIcon } from "@/components/Art"
import { SavesView } from "@/components/SavesView"
import { SettingsView } from "@/components/SettingsView"
import { PerfView } from "@/components/PerfView"
import type { View } from "@/components/Sidebar"
import { TitleBar } from "@/components/TitleBar"
import { Sidebar } from "@/components/Sidebar"
import { ForkPage } from "@/components/ForkPage"
import { ConsolePanel } from "@/components/ConsolePanel"
import { AddForkDialog } from "@/components/AddForkDialog"
import { EditForkDialog } from "@/components/EditForkDialog"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"

const MAX_LINES = 5000

export default function App() {
  const [lib, setLib] = useState<Library>({
    version: 1,
    forks: [],
    settings: { autoSync: true, trayWhilePlaying: true, updateCheckHours: 6, backupsKeep: 20, consoleWindow: true },
  })
  const [view, setView] = useState<View>("library")
  const [updating, setUpdating] = useState<string | null>(null)
  const [conflict, setConflict] = useState<{ fork: Fork; mode: string; c: Conflict } | null>(null)
  const [switcher, setSwitcher] = useState(false)
  const [perf, setPerf] = useState<PerfRun[] | null>(null)
  const [perfLoading, setPerfLoading] = useState(false)
  const loadPerf = useCallback(async () => {
    setPerfLoading(true)
    try {
      setPerf(await api.perfRuns())
    } catch {
      setPerf((p) => p ?? [])
    }
    setPerfLoading(false)
  }, [])
  const [loaded, setLoaded] = useState(false)
  const [run, setRun] = useState<RunInfo | null>(null)
  const [busy, setBusy] = useState(false)
  const [sessions, setSessions] = useState<Session[]>([])
  const [consoleOpen, setConsoleOpen] = useState(false)
  const [addOpen, setAddOpen] = useState(false)
  const [dropped, setDropped] = useState<string[]>([])
  const [dragging, setDragging] = useState(false)
  const [editing, setEditing] = useState<Fork | null>(null)
  const [removing, setRemoving] = useState<Fork | null>(null)
  const [toast, setToast] = useState<{ text: string; bad?: boolean } | null>(null)
  const [scanRoot, setScanRoot] = useState<string>()

  // Console lines per fork, kept outside React state so a burst of log lines costs one render.
  const buffers = useRef(new Map<string, Line[]>())
  const [, setTick] = useState(0)

  const notify = useCallback((text: string, bad = false) => {
    setToast({ text, bad })
    window.setTimeout(() => setToast((t) => (t?.text === text ? null : t)), bad ? 7000 : 3500)
  }, [])

  const refresh = useCallback(async () => {
    const [l, s] = await Promise.all([api.library(), api.sessions()])
    setLib(l)
    setSessions(s)
  }, [])

  useEffect(() => {
    ;(async () => {
      try {
        await refresh()
        loadPerf()
        setRun(await api.runState())
        const u = await api.updating()
        setUpdating(u)
        if (u?.startsWith("new:")) {
          buffers.current.set(AUTOBUILD, await api.history(AUTOBUILD))
          setTick((t) => t + 1)
        }
        setScanRoot(await api.buildsDir())
      } catch (e) {
        notify(errText(e), true)
      }
      setLoaded(true)
    })()

    const offs = [
      listen<ConsoleEvent>("console", ({ payload }) => {
        // A new array per batch (a few a second), so the console's memoised filter sees the change.
        const buf = (buffers.current.get(payload.forkId) ?? []).concat(payload.lines)
        buffers.current.set(payload.forkId, buf.length > MAX_LINES ? buf.slice(-MAX_LINES) : buf)
        setTick((t) => t + 1)
      }),
      listen<RunStateEvent>("run-state", async ({ payload }) => {
        if (payload.running) {
          setRun({ forkId: payload.forkId, mode: "", modeLabel: payload.modeLabel, started: payload.started })
        } else {
          setRun(null)
          setBusy(false)
          if (!payload.stopped && payload.exitCode && payload.exitCode !== 0) {
            setConsoleOpen(true)
            notify(`The game ended with exit code ${payload.exitCode}: see the console for the likely cause`, true)
          }
          await refresh()
          loadPerf()
        }
      }),
      listen<UpdateEvent>("update", ({ payload }) => {
        if (payload.phase === "running") {
          setUpdating(payload.forkId)
          setConsoleOpen(true)
        } else {
          setUpdating(null)
          notify(payload.message, payload.phase === "failed")
        }
      }),
      listen<AutobuildEvent>("autobuild", ({ payload }) => {
        if (payload.phase === "running") {
          setUpdating(`new: ${payload.message.replace(/^Building /, "")}`)
          return
        }
        setUpdating(null)
        notify(payload.message, payload.phase === "failed")
        if (payload.forkId) {
          const id = payload.forkId
          setAddOpen(false)
          api.library().then((l) => {
            setLib({ ...l, selected: id })
            setView("library")
          })
        }
      }),
      listen("library-changed", () => {
        refresh().catch(() => {})
        loadPerf()
      }),
      getCurrentWebview().onDragDropEvent((e) => {
        const t = e.payload.type
        if (t === "enter" || t === "over") setDragging(true)
        else if (t === "leave") setDragging(false)
        else if (t === "drop") {
          setDragging(false)
          if (e.payload.paths.length) {
            setDropped(e.payload.paths)
            setAddOpen(true)
          }
        }
      }),
    ]
    return () => {
      offs.forEach((p) => p.then((off) => off()))
    }
  }, [refresh, notify, loadPerf])

  const selected = lib.forks.find((f) => f.id === lib.selected) ?? lib.forks[0]
  const runningFork = run ? lib.forks.find((f) => f.id === run.forkId) : undefined

  // The console's history lives in the launcher's backend, so it survives the window closing to the tray.
  const selId = selected?.id
  useEffect(() => {
    if (!selId || buffers.current.has(selId)) return
    api
      .history(selId)
      .then((h) => {
        if (buffers.current.has(selId)) return
        buffers.current.set(selId, h)
        setTick((t) => t + 1)
      })
      .catch(() => {})
  }, [selId])

  const select = (id: string) => {
    setView("library")
    setLib((l) => ({ ...l, selected: id }))
    api.select(id).catch(() => {})
  }

  const play = async (fork: Fork, mode: string, sync?: "take" | "keep") => {
    if (run) return notify(`${runningFork?.name ?? "A build"} is running: stop it first`, true)
    if (updating) return notify("An update is building: wait for it to finish", true)
    setBusy(true)
    buffers.current.set(fork.id, [])
    setConsoleOpen(true)
    select(fork.id)
    try {
      const r = await api.launch(fork.id, mode, sync)
      if (r.conflict) setConflict({ fork, mode, c: r.conflict })
      else if (r.run) setRun(r.run)
    } catch (e) {
      notify(errText(e), true)
    }
    setBusy(false)
  }

  const replaceLib = (l: Library) => {
    if (l.settings.buildsDir !== lib.settings.buildsDir) api.buildsDir().then(setScanRoot).catch(() => {})
    setLib(l)
    setEditing((e) => (e ? l.forks.find((x) => x.id === e.id) ?? null : e))
  }

  const shuffle = async (f: Fork) => {
    try {
      replaceLib(await api.shuffleHero(f.id))
    } catch (e) {
      notify(errText(e), true)
    }
  }

  const startUpdate = async (f: Fork, asNew: { name: string; carryCache: boolean } | null) => {
    buffers.current.set(f.id, [])
    setConsoleOpen(true)
    try {
      await api.startUpdate(f.id, asNew)
      setUpdating(f.id)
    } catch (e) {
      notify(errText(e), true)
    }
  }

  // Enter plays the selected fork; Ctrl+K jumps to one.
  const playRef = useRef<() => void>(() => {})
  playRef.current = () => {
    if (view === "library" && selected && !run && !busy && !updating && !conflict && !switcher && !addOpen && !editing && !removing)
      play(selected, selected.defaultMode)
  }
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault()
        setSwitcher((o) => !o)
        return
      }
      const t = document.activeElement
      const typing = t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.tagName === "BUTTON" || (t as HTMLElement).isContentEditable)
      if (e.key === "Enter" && !e.repeat && !typing && !document.querySelector("[role=dialog]")) {
        e.preventDefault()
        playRef.current()
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [])

  const stop = async () => {
    setBusy(true)
    try {
      await api.stop()
    } catch (e) {
      notify(errText(e), true)
      setBusy(false)
    }
  }

  const save = async (f: Fork) => {
    try {
      replaceLib(await api.updateFork(f))
    } catch (e) {
      notify(errText(e), true)
    }
  }

  const pickArt = async (f: Fork, kind: "icon" | "background") => {
    const p = await pickFile({
      title: kind === "icon" ? "Choose an icon" : "Choose a background",
      filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp", "avif"] }],
    })
    if (typeof p !== "string") return
    try {
      const l = await api.setArt(f.id, kind, p)
      setLib(l)
      setEditing((e) => (e && e.id === f.id ? l.forks.find((x) => x.id === f.id) ?? null : e))
    } catch (e) {
      notify(errText(e), true)
    }
  }

  const resetArt = async (f: Fork, kind: "icon" | "background") => {
    const l = await api.setArt(f.id, kind, null)
    setLib(l)
    setEditing((e) => (e && e.id === f.id ? l.forks.find((x) => x.id === f.id) ?? null : e))
  }

  const open = (p: string) => api.openPath(p).catch((e) => notify(errText(e), true))
  const consoleLines = selected ? buffers.current.get(selected.id) ?? [] : []

  return (
    <div className="flex h-full flex-col">
      <TitleBar running={runningFork ? `${runningFork.name} · ${run?.modeLabel}` : null} />
      <div className="flex min-h-0 flex-1">
        <Sidebar
          forks={lib.forks}
          selected={selected?.id}
          runningId={run?.forkId}
          onSelect={select}
          onAdd={() => {
            setDropped([])
            setAddOpen(true)
          }}
          onPlay={(f) => play(f, f.defaultMode)}
          onEdit={setEditing}
          onArt={pickArt}
          onFavorite={(f) => save({ ...f, favorite: !f.favorite })}
          onOpen={(f) => open(f.path)}
          onRemove={setRemoving}
          view={view}
          onView={setView}
        />
        <main className="flex min-w-0 flex-1 flex-col">
          {view === "saves" ? (
            <SavesView lib={lib} running={!!run} onOpen={open} notify={notify} />
          ) : view === "performance" ? (
            <PerfView forks={lib.forks} runs={perf} loading={perfLoading} onRefresh={loadPerf} onPick={select} />
          ) : view === "settings" ? (
            <SettingsView lib={lib} running={!!run} onLib={replaceLib} onImported={() => { refresh().catch(() => {}); loadPerf() }} onOpen={open} notify={notify} />
          ) : selected ? (
            <ForkPage
              key={selected.id}
              fork={selected}
              all={lib.forks}
              run={run}
              busy={busy}
              sessions={sessions}
              onPlay={(m) => play(selected, m)}
              onStop={stop}
              onMode={(m) => save({ ...selected, defaultMode: m })}
              onEdit={() => setEditing(selected)}
              onArt={(k) => pickArt(selected, k)}
              onFavorite={() => save({ ...selected, favorite: !selected.favorite })}
              onOpen={open}
              onRemove={() => setRemoving(selected)}
              updating={updating}
              onUpdate={(asNew) => startUpdate(selected, asNew)}
              onShuffle={() => shuffle(selected)}
              onLib={replaceLib}
              notify={notify}
              perf={(perf ?? []).filter((r) => r.forkId === selected.id)}
            />
          ) : loaded ? (
            <EmptyLibrary onAdd={() => setAddOpen(true)} />
          ) : (
            <div className="flex-1" />
          )}
          {selected && view === "library" && (
            <ConsolePanel
              lines={consoleLines}
              open={consoleOpen}
              onToggle={() => setConsoleOpen((o) => !o)}
              onClear={() => {
                buffers.current.set(selected.id, [])
                setTick((t) => t + 1)
                api.clearConsole(selected.id).catch(() => {})
              }}
              title={selected.name}
              running={run?.forkId === selected.id || updating === selected.id}
            />
          )}
        </main>
      </div>

      <AddForkDialog
        open={addOpen}
        onOpenChange={setAddOpen}
        existing={lib.forks}
        dropped={dropped}
        scanRoot={scanRoot}
        building={updating}
        buildLines={buffers.current.get(AUTOBUILD) ?? []}
        onAdded={async (forks) => {
          setLib(await api.addForks(forks))
          loadPerf()
          notify(forks.length > 1 ? `${forks.length} builds added` : `${forks[0]?.name} added`)
        }}
      />
      <EditForkDialog
        fork={editing}
        onOpenChange={(o) => !o && setEditing(null)}
        onSave={save}
        onArt={pickArt}
        onResetArt={resetArt}
        onShuffle={shuffle}
      />

      <Dialog open={!!conflict} onOpenChange={(o) => !o && setConflict(null)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Two saves moved on</DialogTitle>
            <DialogDescription>
              {conflict &&
                `${conflict.fork.name} was played (save ${fmtAgo(conflict.c.mine).toLowerCase()}) after ${conflict.c.newestForks.join(", ")} wrote a newer save (${fmtWhen(conflict.c.newest)}). Which one should ${conflict.fork.name} start with? Either way the other is backed up.`}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="sm:flex-col sm:items-stretch">
            <Button
              onClick={() => {
                const c = conflict!
                setConflict(null)
                play(c.fork, c.mode, "take")
              }}
            >
              Use the newest, from {conflict?.c.newestForks[0]}
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                const c = conflict!
                setConflict(null)
                play(c.fork, c.mode, "keep")
              }}
            >
              Keep {conflict?.fork.name}'s own save this time
            </Button>
            <Button variant="ghost" onClick={() => setConflict(null)}>
              Cancel
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <QuickSwitcher
        open={switcher}
        forks={lib.forks}
        onClose={() => setSwitcher(false)}
        onPick={(f) => {
          setSwitcher(false)
          select(f.id)
        }}
      />

      <Dialog open={!!removing} onOpenChange={(o) => !o && setRemoving(null)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Remove {removing?.name}?</DialogTitle>
            <DialogDescription>
              It leaves the library with its playtime and art. Nothing in its folder is touched: saves, settings and the build stay
              on disk, and adding the folder again brings it back.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="ghost" onClick={() => setRemoving(null)}>
              Cancel
            </Button>
            <Button
              variant="destructive"
              onClick={async () => {
                try {
                  replaceLib(await api.removeFork(removing!.id))
                } catch (e) {
                  notify(errText(e), true)
                }
                setRemoving(null)
              }}
            >
              Remove
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-50 grid place-items-center bg-background/80 backdrop-blur-sm">
          <div className="rounded-2xl border-2 border-dashed border-play/60 px-16 py-12 text-center">
            <FolderInput className="mx-auto mb-3 size-10 text-play" />
            <p className="text-lg font-medium">Drop build folders to add them</p>
          </div>
        </div>
      )}

      {toast && (
        <div
          role="status"
          className={`rise fixed right-5 bottom-14 z-50 flex max-w-md items-start gap-3 rounded-lg border px-4 py-3 text-sm shadow-2xl ${
            toast.bad ? "border-destructive/40 bg-[#1a0f10] text-destructive" : "border-border bg-popover"
          }`}
        >
          <span className="selectable flex-1 whitespace-pre-line">{toast.text}</span>
          <button aria-label="Dismiss" onClick={() => setToast(null)} className="opacity-60 hover:opacity-100">
            <X className="size-4" />
          </button>
        </div>
      )}
    </div>
  )
}

function QuickSwitcher({ open, forks, onClose, onPick }: { open: boolean; forks: Fork[]; onClose: () => void; onPick: (f: Fork) => void }) {
  const [q, setQ] = useState("")
  const [i, setI] = useState(0)
  useEffect(() => {
    if (open) {
      setQ("")
      setI(0)
    }
  }, [open])
  const ql = q.trim().toLowerCase()
  const list = forks
    .filter((f) => !ql || f.name.toLowerCase().includes(ql))
    .sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0))
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent showCloseButton={false} className="top-[22%] translate-y-0 gap-0 overflow-hidden p-0 sm:max-w-md">
        <DialogTitle className="sr-only">Go to a build</DialogTitle>
        <label className="flex items-center gap-2 border-b border-border px-4">
          <Search className="size-4 text-muted-foreground" />
          <input
            autoFocus
            value={q}
            onChange={(e) => {
              setQ(e.target.value)
              setI(0)
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault()
                setI((x) => Math.min(list.length - 1, x + 1))
              } else if (e.key === "ArrowUp") {
                e.preventDefault()
                setI((x) => Math.max(0, x - 1))
              } else if (e.key === "Enter" && list[i]) {
                e.preventDefault()
                onPick(list[i])
              }
            }}
            placeholder="Go to a build"
            className="h-12 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground/70"
          />
        </label>
        <ul className="max-h-80 overflow-y-auto p-1.5">
          {list.map((f, n) => (
            <li key={f.id}>
              <button
                onMouseEnter={() => setI(n)}
                onClick={() => onPick(f)}
                className={`flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-left text-sm ${n === i ? "bg-secondary" : ""}`}
              >
                <ForkIcon fork={f} className="size-7" />
                <span className="flex-1 truncate">{f.name}</span>
                <span className="text-xs text-muted-foreground">{fmtAgo(f.lastPlayed)}</span>
              </button>
            </li>
          ))}
          {list.length === 0 && <li className="px-3 py-4 text-sm text-muted-foreground">No build matches.</li>}
        </ul>
      </DialogContent>
    </Dialog>
  )
}

function EmptyLibrary({ onAdd }: { onAdd: () => void }) {
  return (
    <div className="rise grid flex-1 place-items-center p-10">
      <div className="max-w-md text-center">
        <div className="mx-auto mb-5 grid size-16 place-items-center rounded-2xl bg-card ring-1 ring-border">
          <FolderSearch className="size-7 text-muted-foreground" />
        </div>
        <h1 className="font-heading text-2xl font-semibold tracking-tight">Your library is empty</h1>
        <p className="mt-2 text-sm text-muted-foreground">
          Add a build's folder, or scan the folder that holds all of them. Series S / X scripts, logs, saves and the game folder
          are found for you. Dropping folders onto this window works too.
        </p>
        <Button onClick={onAdd} className="mt-6 h-10 bg-play px-5 text-white hover:bg-play-strong">
          Add builds
        </Button>
      </div>
    </div>
  )
}
