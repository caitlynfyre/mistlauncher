import { useEffect, useMemo, useState } from "react"
import { ArrowRight, FileText, Minus, Plus } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, stutterRate, type PerfRun, type RunDetail, type RunDetails } from "@/lib/api"
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog"

const when = (s: number) => new Date(s * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
const mins = (s: number) => (s >= 3600 ? `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min` : `${Math.round(s / 60)} min`)

type Status = "same" | "changed" | "added" | "removed"
type Row = { group: string; key: string; value: string; before?: string; status: Status }

/** Every fact of `now`, marked against `before` by (group, key); facts only `before` had come last. */
function compare(now: RunDetail[], before: RunDetail[] | null): Row[] {
  const id = (d: RunDetail) => `${d.group}\u0000${d.key}`
  const old = new Map((before ?? []).map((d) => [id(d), d.value]))
  const rows: Row[] = now.map((d) => {
    if (!before) return { ...d, status: "same" }
    const b = old.get(id(d))
    if (b === undefined) return { ...d, status: "added" }
    return b === d.value ? { ...d, status: "same" } : { ...d, before: b, status: "changed" }
  })
  if (before) {
    const seen = new Set(now.map(id))
    for (const d of before) if (!seen.has(id(d))) rows.push({ ...d, value: "", before: d.value, status: "removed" })
  }
  return rows
}

/** What a run ran with (resolution, upscaler, settings, memory, warnings, mods) and what changed since the run before. */
export function RunInfoDialog({
  run,
  prev,
  open,
  onOpenChange,
  onOpen,
}: {
  run: PerfRun
  prev?: PerfRun
  open: boolean
  onOpenChange: (o: boolean) => void
  onOpen: (p: string) => void
}) {
  const [now, setNow] = useState<RunDetails | null>(null)
  const [before, setBefore] = useState<RunDetails | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [onlyChanges, setOnlyChanges] = useState(true)

  useEffect(() => {
    if (!open) return
    let live = true
    setNow(null)
    setBefore(null)
    setError(null)
    Promise.all([api.runDetails(run.file), prev ? api.runDetails(prev.file) : Promise.resolve(null)])
      .then(([a, b]) => {
        if (!live) return
        setNow(a)
        setBefore(b)
      })
      .catch((e) => live && setError(String(e)))
    return () => {
      live = false
    }
  }, [open, run.file, prev?.file])

  const rows = useMemo(() => (now ? compare(now.items, before?.items ?? null) : []), [now, before])
  const changed = rows.filter((r) => r.status !== "same").length
  const showAll = !prev || !onlyChanges || changed === 0
  const shown = showAll ? rows : rows.filter((r) => r.status !== "same")
  const groups = useMemo(() => {
    const out: [string, Row[]][] = []
    for (const r of shown) {
      const g = out.find(([name]) => name === r.group)
      if (g) g[1].push(r)
      else out.push([r.group, [r]])
    }
    return out
  }, [shown])

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>Run info · {when(run.start)}</DialogTitle>
          <p className="text-sm text-muted-foreground">
            {prev ? <>Compared with the run before, {when(prev.start)}.</> : "The first run with frame data: nothing to compare with yet."}
          </p>
        </DialogHeader>

        <div className="grid grid-cols-2 gap-2 sm:grid-cols-5">
          <Stat label="Average fps" now={run.avgFps} before={prev?.avgFps} digits={1} />
          <Stat label="1% low" now={run.lowFps} before={prev?.lowFps} digits={1} />
          <Stat label="Stutters /10 min" now={stutterRate(run)} before={prev && stutterRate(prev)} digits={1} lowerIsBetter />
          <Stat
            label="Loading"
            now={run.loadSecs != null ? run.loadSecs / 60 : undefined}
            before={prev?.loadSecs != null ? prev.loadSecs / 60 : undefined}
            digits={1}
            suffix=" min"
            lowerIsBetter
          />
          <Stat label="Played" now={run.playSecs / 60} before={undefined} digits={0} text={mins(run.playSecs)} />
        </div>

        <div className="flex flex-wrap items-center gap-3 text-sm">
          {prev && now && (
            <span className="text-muted-foreground">
              {changed === 0 ? "Nothing changed since the run before." : `${changed} change${changed === 1 ? "" : "s"} since the run before.`}
            </span>
          )}
          {prev && changed > 0 && (
            <label className="ml-auto flex cursor-pointer items-center gap-2 text-muted-foreground select-none">
              <input type="checkbox" checked={onlyChanges} onChange={(e) => setOnlyChanges(e.target.checked)} className="accent-current" />
              Only what changed
            </label>
          )}
          <button
            onClick={() => onOpen(run.file)}
            className={cn("flex items-center gap-1 text-muted-foreground hover:text-foreground", !(prev && changed > 0) && "ml-auto")}
          >
            <FileText className="size-4" /> Open the log
          </button>
        </div>

        {error && <p className="text-sm text-destructive">Could not read this run: {error}</p>}
        {!now && !error && <p className="py-6 text-center text-sm text-muted-foreground">Reading the run's log…</p>}

        {groups.map(([group, items]) => (
          <section key={group}>
            <h3 className="mb-1 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">{group}</h3>
            <div className="overflow-hidden rounded-lg border border-border">
              {items.map((r) => (
                <div
                  key={`${r.group}-${r.key}-${r.status}`}
                  className={cn(
                    "grid grid-cols-[minmax(8rem,14rem)_1fr] gap-3 border-t border-border/60 px-3 py-1.5 text-sm first:border-t-0",
                    r.status === "changed" && "bg-amber-400/[0.06]",
                    r.status === "added" && "bg-emerald-400/[0.06]",
                    r.status === "removed" && "bg-rose-400/[0.06]"
                  )}
                >
                  <span className="flex items-start gap-1.5 break-words text-muted-foreground">
                    {r.status === "added" && <Plus className="mt-0.5 size-3.5 shrink-0 text-emerald-400" aria-label="new" />}
                    {r.status === "removed" && <Minus className="mt-0.5 size-3.5 shrink-0 text-rose-400" aria-label="gone" />}
                    {r.status === "changed" && <span className="mt-1.5 size-2 shrink-0 rounded-full bg-amber-400" aria-label="changed" />}
                    {r.key}
                  </span>
                  <span className="min-w-0 break-words">
                    {r.status === "changed" ? (
                      <>
                        <span className="text-muted-foreground line-through">{r.before}</span>
                        <ArrowRight className="mx-1.5 inline size-3.5 text-muted-foreground" />
                        <span>{r.value}</span>
                      </>
                    ) : r.status === "removed" ? (
                      <span className="text-muted-foreground line-through">{r.before}</span>
                    ) : (
                      r.value
                    )}
                  </span>
                </div>
              ))}
            </div>
          </section>
        ))}

        {now && now.notes.length > 0 && (
          <ul className="space-y-1 text-xs text-muted-foreground">
            {now.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        )}
      </DialogContent>
    </Dialog>
  )
}

function Stat({
  label,
  now,
  before,
  digits,
  suffix = "",
  lowerIsBetter,
  text,
}: {
  label: string
  now?: number
  before?: number | false
  digits: number
  suffix?: string
  lowerIsBetter?: boolean
  text?: string
}) {
  const d = typeof now === "number" && typeof before === "number" ? now - before : null
  const shown = d != null && Math.abs(d) >= 10 ** -digits / 2 ? d : null
  const better = shown != null && (lowerIsBetter ? shown < 0 : shown > 0)
  return (
    <div className="rounded-lg border border-border bg-black/20 px-3 py-2">
      <div className="text-xs text-muted-foreground">{label}</div>
      <div className="text-lg font-semibold tabular-nums">{text ?? (now != null ? `${now.toFixed(digits)}${suffix}` : "—")}</div>
      <div className={cn("h-4 text-xs tabular-nums", better ? "text-play" : "text-muted-foreground")}>
        {shown != null && `${shown > 0 ? "+" : "−"}${Math.abs(shown).toFixed(digits)}${suffix}`}
      </div>
    </div>
  )
}
