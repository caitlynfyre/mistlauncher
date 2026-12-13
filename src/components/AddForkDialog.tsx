import { useEffect, useRef, useState } from "react"
import { open as pickDir } from "@tauri-apps/plugin-dialog"
import { AlertTriangle, Check, FolderInput, FolderSearch, GitBranch, Loader2 } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, errText, familyLabel, type Detected, type Fork, type Line, type RepoLookup } from "@/lib/api"
import { ForkIcon } from "@/components/Art"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"

type Row = Detected & { pick: boolean; dup: boolean }

export function AddForkDialog({
  open,
  onOpenChange,
  existing,
  dropped,
  scanRoot,
  onAdded,
  building,
  buildLines,
}: {
  open: boolean
  onOpenChange: (o: boolean) => void
  existing: Fork[]
  /** Folders dropped on the window: detected at once. */
  dropped: string[]
  scanRoot?: string
  onAdded: (forks: Fork[]) => Promise<void>
  /** "new: <name>" while the autobuilder runs. */
  building: string | null
  buildLines: Line[]
}) {
  const [fromRepo, setFromRepo] = useState(false)
  const [rows, setRows] = useState<Row[]>([])
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const toRows = (ds: Detected[]) =>
    ds.map((d) => {
      const dup = existing.some((f) => f.path.toLowerCase() === d.fork.path.toLowerCase())
      return { ...d, dup, pick: !dup }
    })

  const detectPaths = async (paths: string[]) => {
    setBusy(true)
    setError(null)
    const out: Detected[] = []
    const errs: string[] = []
    for (const p of paths) {
      try {
        out.push(await api.detect(p))
      } catch (e) {
        errs.push(`${p}: ${errText(e)}`)
      }
    }
    setRows(toRows(out))
    if (errs.length) setError(errs.join("\n"))
    setBusy(false)
  }

  useEffect(() => {
    if (open && dropped.length) detectPaths(dropped)
    if (!open) {
      setRows([])
      setError(null)
    }
    if (open && building?.startsWith("new:")) setFromRepo(true)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, dropped])

  const chooseOne = async () => {
    const p = await pickDir({ directory: true, title: "Choose the build's folder", defaultPath: scanRoot })
    if (typeof p === "string") detectPaths([p])
  }

  const scan = async () => {
    const p = await pickDir({ directory: true, title: "Choose a folder that holds several builds", defaultPath: scanRoot })
    if (typeof p !== "string") return
    setBusy(true)
    setError(null)
    try {
      const found = await api.scan(p)
      setRows(toRows(found))
      if (!found.length) setError(`No build found in the folders of ${p}`)
    } catch (e) {
      setError(errText(e))
    }
    setBusy(false)
  }

  const add = async () => {
    setBusy(true)
    try {
      await onAdded(rows.filter((r) => r.pick).map((r) => r.fork))
      onOpenChange(false)
    } catch (e) {
      setError(errText(e))
    }
    setBusy(false)
  }

  const picked = rows.filter((r) => r.pick).length

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="gap-5 p-6 sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="text-lg">Add a build</DialogTitle>
          <DialogDescription>
            Point at a build's folder: the launcher finds its Series S / X scripts, log, saves and game folder by itself. You can
            also drop folders onto the window.
          </DialogDescription>
        </DialogHeader>

        <div className="grid grid-cols-3 gap-3">
          <BigChoice icon={<FolderInput />} title="Choose a build folder" text="One build you already have on this PC" onClick={() => { setFromRepo(false); chooseOne() }} disabled={busy} />
          <BigChoice icon={<FolderSearch />} title="Scan a folder" text="Finds every build inside a folder" onClick={() => { setFromRepo(false); scan() }} disabled={busy} />
          <BigChoice icon={<GitBranch />} title="From a git link" text="Download a release, or build the source" onClick={() => { setRows([]); setError(null); setFromRepo(true) }} disabled={busy} active={fromRepo} />
        </div>

        {fromRepo && <RepoForm existing={existing} root={scanRoot} building={building} lines={buildLines} />}

        {busy && (
          <div className="flex items-center justify-center gap-2 py-4 text-sm text-muted-foreground">
            <Loader2 className="size-4 animate-spin" /> Looking…
          </div>
        )}

        {error && <p className="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs whitespace-pre-line text-destructive">{error}</p>}

        {rows.length > 0 && (
          <ul className="max-h-[42vh] space-y-2 overflow-y-auto pr-1">
            {rows.map((r, i) => (
              <li
                key={r.fork.path}
                className={cn("rounded-lg border p-3 transition-colors", r.pick ? "border-play/40 bg-play/[0.04]" : "border-border bg-card/50", r.dup && "opacity-60")}
              >
                <div className="flex items-start gap-3">
                  <button
                    role="checkbox"
                    aria-checked={r.pick}
                    aria-label={`Add ${r.fork.name}`}
                    disabled={r.dup}
                    onClick={() => setRows((rs) => rs.map((x, j) => (j === i ? { ...x, pick: !x.pick } : x)))}
                    className={cn(
                      "mt-1 grid size-4.5 shrink-0 place-items-center rounded border",
                      r.pick ? "border-play bg-play text-white" : "border-input",
                    )}
                  >
                    {r.pick && <Check className="size-3" strokeWidth={3} />}
                  </button>
                  <ForkIcon fork={r.fork} className="size-9" />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <input
                        value={r.fork.name}
                        onChange={(e) => setRows((rs) => rs.map((x, j) => (j === i ? { ...x, fork: { ...x.fork, name: e.target.value } } : x)))}
                        className="min-w-0 flex-1 rounded bg-transparent text-sm font-medium outline-none focus:bg-black/30 focus:px-1"
                        aria-label="Name"
                      />
                      <span className="rounded bg-secondary px-1.5 py-0.5 text-[0.6875rem] text-muted-foreground">{familyLabel[r.fork.family] ?? r.fork.family}</span>
                      {r.dup && <span className="text-[0.6875rem] text-muted-foreground">already in library</span>}
                    </div>
                    <p className="truncate font-mono text-[0.6875rem] text-muted-foreground">{r.fork.path}</p>
                    <div className="mt-1.5 flex flex-wrap gap-1">
                      {r.fork.modes.map((m) => (
                        <span key={m.id} className="rounded border border-border px-1.5 py-px text-[0.6875rem]">
                          {m.label}
                        </span>
                      ))}
                    </div>
                    <ul className="mt-1.5 space-y-0.5 text-[0.6875rem] text-muted-foreground">
                      {r.found.map((f) => (
                        <li key={f} className="flex items-center gap-1.5">
                          <Check className="size-3 text-play" /> {f}
                        </li>
                      ))}
                      {r.warnings.map((w) => (
                        <li key={w} className="flex items-center gap-1.5 text-warn">
                          <AlertTriangle className="size-3" /> {w}
                        </li>
                      ))}
                    </ul>
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}

        {!fromRepo && (
          <DialogFooter className="-mx-6 -mb-6 rounded-b-xl border-t border-border bg-black/20 px-6 py-4">
            <Button variant="ghost" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button onClick={add} disabled={!picked || busy} className="bg-play text-white hover:bg-play-strong">
              Add {picked > 1 ? `${picked} builds` : "build"}
            </Button>
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  )
}

function RepoForm({ existing, root, building, lines }: { existing: Fork[]; root?: string; building: string | null; lines: Line[] }) {
  const [link, setLink] = useState("")
  const [info, setInfo] = useState<RepoLookup | null>(null)
  const [ref, setRef] = useState("")
  const [name, setName] = useState("")
  const [template, setTemplate] = useState("")
  const [method, setMethod] = useState<"source" | "release">("release")
  const [asset, setAsset] = useState("")
  const [cache, setCache] = useState(true)
  const [save, setSave] = useState(true)
  const [looking, setLooking] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const logRef = useRef<HTMLDivElement>(null)
  const running = !!building?.startsWith("new:")
  const tail = lines.slice(-200)

  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight })
  }, [lines.length])

  const lookUp = async () => {
    setLooking(true)
    setErr(null)
    setInfo(null)
    try {
      const r = await api.inspectRepo(link)
      setInfo(r)
      const down = r.downloads.length > 0 && !!r.downloadTag
      setMethod(down ? "release" : "source")
      setAsset(r.downloads[0] ?? "")
      setRef(r.picked ?? (down ? r.downloadTag! : r.tags[0] ?? r.defaultBranch))
      setName(r.name)
      setTemplate(r.larpTemplates[0] ?? "release")
    } catch (e) {
      setErr(errText(e))
    }
    setLooking(false)
  }

  const build = async () => {
    if (!info || !root) return
    setErr(null)
    try {
      await api.addFromRepo({ url: info.url, method, asset: method === "release" ? asset || null : null, gitRef: method === "release" ? info.downloadTag! : ref, name: name.trim(), root, template: template || null, carryCache: cache, carrySave: save })
    } catch (e) {
      setErr(errText(e))
    }
  }

  const folder = name.trim().replace(/ /g, "-")
  const taken = existing.some((f) => f.path.toLowerCase().endsWith(`\\${folder.toLowerCase()}`))
  const nameById = (id: string) => existing.find((f) => f.id === id)?.name ?? id

  return (
    <div className="space-y-3">
      {!running && (
        <>
          <div className="flex gap-2">
            <Input
              autoFocus
              value={link}
              onChange={(e) => setLink(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && link.trim() && lookUp()}
              placeholder="https://github.com/owner/repo, or a release page link"
              className="font-mono text-xs"
              spellCheck={false}
            />
            <Button variant="secondary" onClick={lookUp} disabled={!link.trim() || looking}>
              {looking && <Loader2 className="animate-spin" />} Look up
            </Button>
          </div>
          {info && (
            <div className="grid grid-cols-2 gap-3 rounded-lg border border-border bg-card/60 p-4">
              <div className="col-span-2 grid grid-cols-2 gap-2" role="radiogroup" aria-label="How to install">
                {(
                  [
                    ["release", "Download the release", info.downloads.length ? `${info.downloadTag}, checked against GitHub's checksum. No tools needed.` : "This project has no release for Windows to download."],
                    ["source", "Build from source", "Needs git, Rust and the Visual Studio C++ tools. Takes minutes."],
                  ] as const
                ).map(([id, title, text]) => (
                  <button
                    key={id}
                    role="radio"
                    aria-checked={method === id}
                    disabled={id === "release" && !info.downloads.length}
                    onClick={() => setMethod(id)}
                    className={cn("rounded-md border px-3 py-2 text-left disabled:opacity-50", method === id ? "border-play/60 bg-play/[0.06]" : "border-border hover:border-ring")}
                  >
                    <span className="block text-sm">{title}</span>
                    <span className="block text-xs text-muted-foreground">{text}</span>
                  </button>
                ))}
              </div>
              {method === "release" ? (
                <label className="space-y-1.5">
                  <span className="text-xs text-muted-foreground">File</span>
                  <select
                    value={asset}
                    onChange={(e) => setAsset(e.target.value)}
                    className="h-8 w-full rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
                  >
                    {info.downloads.map((d, i) => (
                      <option key={d} value={d}>
                        {d}
                        {i === 0 ? " (for this PC)" : ""}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
              <label className="space-y-1.5">
                <span className="text-xs text-muted-foreground">Version</span>
                <select
                  value={ref}
                  onChange={(e) => setRef(e.target.value)}
                  className="h-8 w-full rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
                >
                  {info.picked && !info.tags.includes(info.picked) && <option value={info.picked}>{info.picked}</option>}
                  <option value={info.defaultBranch}>{info.defaultBranch} (latest code)</option>
                  {info.tags.map((t) => (
                    <option key={t} value={t}>
                      {t}
                    </option>
                  ))}
                </select>
              </label>
              )}
              <label className="space-y-1.5">
                <span className="text-xs text-muted-foreground">Name in the library</span>
                <Input value={name} onChange={(e) => setName(e.target.value)} className="h-8" />
              </label>
              {method === "source" && (
                <label className="col-span-2 space-y-1.5">
                  <span className="text-xs text-muted-foreground">For larp builds: runtime files, shader cache and settings.ini from</span>
                  <select
                    value={template}
                    onChange={(e) => setTemplate(e.target.value)}
                    className="h-8 w-full rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
                  >
                    <option value="release">The project's own release (download)</option>
                    {info.larpTemplates.map((t) => (
                      <option key={t} value={t}>
                        {nameById(t)}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {method === "source" && template !== "release" && (
                <Check2 on={cache} onChange={setCache} label="Carry the shader / pipeline cache" text="Saves a long first start. Several GB." />
              )}
              <Check2 on={save} onChange={setSave} label="Bring the newest save" text="From whichever build has it." />
              <p className="col-span-2 font-mono text-[0.6875rem] text-muted-foreground">
                {root}\{folder || "…"}
                {method === "source" && ` · source in ${root}\\${folder.toLowerCase() || "…"}-src`}
              </p>
            </div>
          )}
        </>
      )}

      {(running || lines.length > 0) && (
        <div className="overflow-hidden rounded-lg border border-border bg-black/40">
          <div className="flex items-center gap-2 border-b border-border px-3 py-1.5 text-xs text-muted-foreground">
            {running && <Loader2 className="size-3.5 animate-spin" />}
            {running ? `Adding ${building!.slice(4).trim()}: the window can be closed, it carries on` : "Last build"}
          </div>
          <div ref={logRef} className="selectable h-56 overflow-y-auto px-3 py-2 font-mono text-[0.6875rem] leading-relaxed">
            {tail.map((l, i) => (
              <div key={i} className={l.lvl === "error" ? "text-destructive" : l.lvl === "warn" ? "text-warn" : "text-muted-foreground"}>
                {l.text}
              </div>
            ))}
          </div>
        </div>
      )}

      {err && <p className="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs whitespace-pre-line text-destructive">{err}</p>}

      {info && !running && (
        <div className="flex items-center justify-end gap-3">
          {taken && <span className="text-xs text-warn">A build with that folder is already in the library</span>}
          <Button onClick={build} disabled={!ref || !name.trim() || taken || !root || !!building} className="bg-play text-white hover:bg-play-strong">
            {method === "release" ? "Download and add" : "Build and add"}
          </Button>
        </div>
      )}
    </div>
  )
}

function Check2({ on, onChange, label, text }: { on: boolean; onChange: (v: boolean) => void; label: string; text: string }) {
  return (
    <button role="checkbox" aria-checked={on} onClick={() => onChange(!on)} className="flex items-start gap-2.5 text-left">
      <span className={cn("mt-0.5 grid size-4.5 shrink-0 place-items-center rounded border", on ? "border-play bg-play text-white" : "border-input")}>
        {on && <Check className="size-3" strokeWidth={3} />}
      </span>
      <span>
        <span className="block text-sm">{label}</span>
        <span className="block text-xs text-muted-foreground">{text}</span>
      </span>
    </button>
  )
}

function BigChoice({ icon, title, text, onClick, disabled, active }: { icon: React.ReactNode; title: string; text: string; onClick: () => void; disabled?: boolean; active?: boolean }) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      className={cn(
        "flex items-center gap-3 rounded-lg border bg-card p-4 text-left transition-colors hover:border-ring hover:bg-accent disabled:opacity-50",
        active ? "border-ring" : "border-border",
      )}
    >
      <span className="grid size-10 shrink-0 place-items-center rounded-md bg-secondary text-foreground [&_svg]:size-5">{icon}</span>
      <span>
        <span className="block text-sm font-medium">{title}</span>
        <span className="block text-xs text-muted-foreground">{text}</span>
      </span>
    </button>
  )
}
