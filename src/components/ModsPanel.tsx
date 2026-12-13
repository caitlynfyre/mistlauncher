import { useCallback, useEffect, useState } from "react"
import { open as pickFile } from "@tauri-apps/plugin-dialog"
import { ArrowRightLeft, FileUp, FolderUp, Loader2, Lock, Puzzle } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, errText, fmtBytes, type Fork, type Mod, type ModFit, type ModList } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { SwitchTrack } from "@/components/ui/switch-track"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"

const kinds: Record<string, string> = {
  loader: "Mod loader",
  plugin: "VISE plugin",
  script: "VISE script",
  native: "Native mod",
  stream: "Asset pack",
}

/** Mods of one build: on/off, adding, and copying to another build. Locked while a game runs. */
export function ModsPanel({
  fork,
  all,
  busy,
  onOpen,
  notify,
}: {
  fork: Fork
  all: Fork[]
  /** Changes when a run or update starts or ends, so the lock is read again. */
  busy: boolean
  onOpen: (p: string) => void
  notify: (t: string, bad?: boolean) => void
}) {
  const [list, setList] = useState<ModList | null>(null)
  const [working, setWorking] = useState<string | null>(null)
  const [copying, setCopying] = useState(false)

  const load = useCallback(() => {
    api
      .modsList(fork.id)
      .then(setList)
      .catch((e) => notify(errText(e), true))
  }, [fork.id, notify])

  useEffect(() => {
    load()
    // A game started outside the launcher locks this too.
    const t = window.setInterval(load, 5000)
    return () => window.clearInterval(t)
  }, [load, busy])

  const toggle = async (m: Mod) => {
    setWorking(m.id)
    try {
      setList(await api.modsSet(fork.id, m.id, !m.enabled))
    } catch (e) {
      notify(errText(e), true)
      load()
    }
    setWorking(null)
  }

  const add = async (directory: boolean) => {
    const p = await pickFile({
      directory,
      multiple: !directory,
      title: directory ? "Choose an unpacked mod folder" : "Choose mod files",
      ...(directory ? {} : { filters: [{ name: "Mods", extensions: ["dll", "asi", "luau", "ini", "json"] }] }),
    })
    const paths = typeof p === "string" ? [p] : p ?? []
    if (!paths.length) return
    setWorking("add")
    try {
      notify((await api.modsInstall(fork.id, paths)).join("\n") || "Added")
    } catch (e) {
      notify(errText(e), true)
    }
    setWorking(null)
    load()
  }

  if (!list)
    return (
      <div className="grid h-40 place-items-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    )

  const locked = !!list.locked
  const on = list.mods.filter((m) => m.enabled).length
  const loaders = [list.nativeLoader && "the build's own mod loader", list.vise && `VISE ${list.vise}`].filter(Boolean).join(" and ")

  return (
    <div className="space-y-5 px-8 py-6">
      <header className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="text-base font-medium">Mods</h2>
          <p className="mt-0.5 text-xs text-muted-foreground">
            {loaders ? `Loaded by ${loaders}. ` : "This build has no mod loader yet: VISE adds one. "}
            {list.mods.length > 0 && `${on} of ${list.mods.length} on. Changes apply at the next start.`}
          </p>
        </div>
        <Button size="sm" variant="secondary" disabled={locked || !!working} onClick={() => add(false)}>
          <FileUp /> Add files…
        </Button>
        <Button size="sm" variant="secondary" disabled={locked || !!working} onClick={() => add(true)}>
          <FolderUp /> Add folder…
        </Button>
        <Button size="sm" variant="secondary" disabled={locked || !!working || list.mods.length === 0 || all.length < 2} onClick={() => setCopying(true)}>
          <ArrowRightLeft /> Copy to another build…
        </Button>
      </header>

      {locked && (
        <p role="status" className="flex items-center gap-2 rounded-lg border border-warn/30 bg-warn/10 px-4 py-2.5 text-sm text-warn">
          <Lock className="size-4 shrink-0" /> {list.locked}. Mods can't change mid-game: that crashes it or corrupts files.
        </p>
      )}

      {list.mods.length === 0 ? (
        <div className="rounded-xl border border-dashed border-border px-6 py-12 text-center">
          <Puzzle className="mx-auto mb-3 size-7 text-muted-foreground" />
          <p className="text-sm">No mods in this build</p>
          <p className="mx-auto mt-1 max-w-md text-xs text-muted-foreground">
            Add a mod's files or its unpacked folder, or copy mods over from another build.
          </p>
        </div>
      ) : (
        <ul className="divide-y divide-border/70 overflow-hidden rounded-xl border border-border bg-card/60">
          {list.mods.map((m) => (
            <li key={m.id}>
              <button
                role="switch"
                aria-checked={m.enabled}
                aria-label={m.name}
                disabled={locked || !!working}
                onClick={() => toggle(m)}
                className="flex w-full items-center gap-4 px-5 py-3.5 text-left transition-colors enabled:hover:bg-white/[0.02] disabled:opacity-60"
              >
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-2">
                    <span className={cn("truncate text-sm font-medium", !m.enabled && "text-muted-foreground")}>{m.name}</span>
                    <span className="shrink-0 rounded bg-secondary px-1.5 py-0.5 text-[0.6875rem] text-muted-foreground">{kinds[m.kind] ?? m.kind}</span>
                    {m.bundled && <span className="shrink-0 text-[0.6875rem] text-muted-foreground">comes with VISE</span>}
                  </span>
                  <span className="mt-0.5 block truncate font-mono text-[0.6875rem] text-muted-foreground">
                    {m.id} · {fmtBytes(m.bytes)}
                    {m.companions.length > 0 && ` · with ${m.companions.join(", ")}`}
                  </span>
                </span>
                {working === m.id ? <Loader2 className="size-4 animate-spin text-muted-foreground" /> : <SwitchTrack on={m.enabled} />}
              </button>
            </li>
          ))}
        </ul>
      )}

      <p className="text-xs text-muted-foreground">
        A mod that is off waits in <span className="font-mono">mods-disabled</span>; files replaced by a copy are kept in{" "}
        <span className="font-mono">mods-backup</span>.{" "}
        <button onClick={() => onOpen(fork.path)} className="underline underline-offset-2 hover:text-foreground">
          Open the build's folder
        </button>
      </p>

      {copying && <CopyDialog fork={fork} all={all} mods={list.mods} onClose={() => setCopying(false)} notify={notify} />}
    </div>
  )
}

function CopyDialog({ fork, all, mods, onClose, notify }: { fork: Fork; all: Fork[]; mods: Mod[]; onClose: () => void; notify: (t: string, bad?: boolean) => void }) {
  const others = all.filter((f) => f.id !== fork.id)
  const [to, setTo] = useState(others[0]?.id ?? "")
  const [fits, setFits] = useState<ModFit[] | null>(null)
  const [picked, setPicked] = useState<string[]>([])
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let live = true
    setFits(null)
    api
      .modsFit(fork.id, to)
      .then((f) => {
        if (!live) return
        setFits(f)
        const on = new Set(mods.filter((m) => m.enabled && m.kind !== "loader" && !m.bundled).map((m) => m.id))
        setPicked(f.filter((x) => x.status !== "blocked" && on.has(x.id)).map((x) => x.id))
      })
      .catch((e) => live && notify(errText(e), true))
    return () => {
      live = false
    }
  }, [fork.id, to, mods, notify])

  const go = async () => {
    setBusy(true)
    try {
      notify((await api.modsTransfer(fork.id, to, picked)).join("\n") || "Copied")
      onClose()
    } catch (e) {
      notify(errText(e), true)
    }
    setBusy(false)
  }

  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <DialogContent className="gap-4 p-6 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle className="text-lg">Copy mods to another build</DialogTitle>
          <DialogDescription>
            Each mod goes where that build's loader looks for it. The mods stay here too, and that build's own mod settings are kept.
          </DialogDescription>
        </DialogHeader>
        <label className="space-y-1.5">
          <span className="text-xs text-muted-foreground">To</span>
          <select
            value={to}
            onChange={(e) => setTo(e.target.value)}
            className="h-9 w-full rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
          >
            {others.map((f) => (
              <option key={f.id} value={f.id}>
                {f.name}
              </option>
            ))}
          </select>
        </label>
        <ul className="max-h-[40vh] divide-y divide-border/70 overflow-y-auto rounded-lg border border-border">
          {mods.map((m) => {
            const fit = fits?.find((f) => f.id === m.id)
            const blocked = !fit || fit.status === "blocked"
            const on = picked.includes(m.id)
            return (
              <li key={m.id}>
                <label className={cn("flex items-center gap-3 px-4 py-2.5 text-sm", blocked && "opacity-55")}>
                  <input
                    type="checkbox"
                    checked={on}
                    disabled={blocked || busy}
                    onChange={() => setPicked((p) => (on ? p.filter((x) => x !== m.id) : [...p, m.id]))}
                    className="size-4 accent-[var(--play)]"
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{m.name}</span>
                    <span className={cn("block text-xs", fit?.status === "blocked" ? "text-warn" : "text-muted-foreground")}>{fit?.text ?? "Checking…"}</span>
                  </span>
                </label>
              </li>
            )
          })}
        </ul>
        <p className="text-xs text-muted-foreground">
          "Ready" means that build can load it. Whether a mod supports that build's version is up to its author: if the game crashes, switch it off.
        </p>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button onClick={go} disabled={busy || !picked.length} className="bg-play text-white hover:bg-play-strong">
            {busy && <Loader2 className="animate-spin" />} Copy {picked.length || ""}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
