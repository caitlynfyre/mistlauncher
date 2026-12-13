import { useMemo, useState } from "react"
import { Loader2, RefreshCw } from "lucide-react"
import { cn } from "@/lib/utils"
import type { Fork, PerfRun } from "@/lib/api"
import { ForkIcon } from "@/components/Art"
import { Button } from "@/components/ui/button"
import { CompareBars, FPS, LOW, Legend, type CompareRow } from "@/components/charts"

type Basis = "last" | "recent"
const MODES = ["Series S", "Series X"] as const
type ModeName = (typeof MODES)[number]
type PerfRow = CompareRow & { fork: Fork; stutter: number; load: number | null; played: number }

function rowsFor(forks: Fork[], runs: PerfRun[], mode: ModeName, basis: Basis): PerfRow[] {
  const out: PerfRow[] = []
  for (const f of forks) {
    const mine = runs.filter((r) => r.forkId === f.id && r.playSecs >= 120 && r.console === mode).sort((a, b) => b.start - a.start)
    const use = mine.slice(0, basis === "last" ? 1 : 5)
    if (!use.length) continue
    // Weighted by time played, so a 5-minute test doesn't count like an evening.
    const w = use.reduce((s, r) => s + r.playSecs, 0)
    const avg = (k: (r: PerfRun) => number) => use.reduce((s, r) => s + k(r) * r.playSecs, 0) / w
    const loads = use.filter((r) => r.loadSecs != null)
    out.push({
      id: f.id,
      name: f.name,
      fork: f,
      avg: avg((r) => r.avgFps),
      low: avg((r) => r.lowFps),
      stutter: (use.reduce((s, r) => s + r.hitches, 0) * 600) / w,
      load: loads.length ? loads.reduce((s, r) => s + r.loadSecs!, 0) / loads.length : null,
      played: w,
      runs: use.length,
      note: "",
    })
  }
  return out.sort((a, b) => b.avg - a.avg)
}

/** All builds side by side, from their logs. Series S and Series X are never averaged together. */
export function PerfView({
  forks,
  runs,
  loading,
  onRefresh,
  onPick,
}: {
  forks: Fork[]
  runs: PerfRun[] | null
  loading: boolean
  onRefresh: () => void
  onPick: (id: string) => void
}) {
  const [show, setShow] = useState<"both" | ModeName>("both")
  const [basis, setBasis] = useState<Basis>("recent")
  const cols = useMemo(
    () => (show === "both" ? MODES : [show]).map((mode) => ({ mode, rows: rowsFor(forks, runs ?? [], mode, basis) })),
    [forks, runs, show, basis],
  )
  // One scale for both columns, so bars can be compared across them.
  const max = Math.max(10, ...cols.flatMap((c) => c.rows.map((r) => r.avg)))
  const missing = forks.filter((f) => !cols.some((c) => c.rows.some((r) => r.id === f.id)))

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div className={cn("mx-auto w-full space-y-6 p-8", show === "both" ? "max-w-7xl" : "max-w-5xl")}>
        <header className="flex items-end gap-4">
          <div className="flex-1">
            <h1 className="font-heading text-2xl font-semibold tracking-tight">Performance</h1>
            <p className="mt-1 text-sm text-muted-foreground">
              Read from each build's own logs. Only time in play counts: menus, loading and pipeline building are left out.
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={onRefresh} disabled={loading}>
            {loading ? <Loader2 className="animate-spin" /> : <RefreshCw />} Refresh
          </Button>
        </header>

        <div className="flex flex-wrap items-center gap-3">
          <Seg value={show} onChange={(v) => setShow(v as typeof show)} options={[["both", "Both modes"], ["Series S", "Series S"], ["Series X", "Series X"]] as const} />
          <Seg value={basis} onChange={(v) => setBasis(v as Basis)} options={[["recent", "Last 5 runs"], ["last", "Last run"]] as const} />
          <div className="ml-auto">
            <Legend items={[{ color: FPS, label: "average fps" }, { color: LOW, label: "1% low" }]} />
          </div>
        </div>

        {!runs ? (
          <div className="grid h-40 place-items-center text-muted-foreground">
            <Loader2 className="size-5 animate-spin" />
          </div>
        ) : (
          <div className={cn("grid items-start gap-6", show === "both" && "lg:grid-cols-2")}>
            {cols.map((c) => (
              <ModeColumn key={c.mode} mode={c.mode} rows={c.rows} max={max} onPick={onPick} />
            ))}
          </div>
        )}
        {runs && missing.length > 0 && <p className="text-xs text-muted-foreground">No play logged yet for {missing.map((f) => f.name).join(", ")}.</p>}
      </div>
    </div>
  )
}

function ModeColumn({ mode, rows, max, onPick }: { mode: ModeName; rows: PerfRow[]; max: number; onPick: (id: string) => void }) {
  return (
    <section aria-label={mode} className="rise min-w-0 overflow-hidden rounded-xl border border-border bg-card/60">
      <h2 className="border-b border-border px-5 py-3 text-sm font-medium">{mode}</h2>
      {rows.length === 0 ? (
        <p className="p-6 text-center text-sm text-muted-foreground">No {mode} run with at least 2 minutes of play yet.</p>
      ) : (
        <>
          <div className="p-5">
            <CompareBars rows={rows} max={max} onPick={onPick} />
          </div>
          <div className="overflow-x-auto border-t border-border">
            <table className="w-full text-sm">
              <thead className="text-left text-xs whitespace-nowrap text-muted-foreground">
                <tr>
                  <th className="px-5 py-2.5 font-normal">Build</th>
                  <th className="pl-3 text-right font-normal">Avg fps</th>
                  <th className="pl-3 text-right font-normal">1% low</th>
                  <th className="pl-3 text-right font-normal" title="Stutters per 10 minutes of play">
                    Stutters
                  </th>
                  <th className="pl-3 text-right font-normal">Loading</th>
                  <th className="pr-5 pl-3 text-right font-normal">Played</th>
                </tr>
              </thead>
              <tbody className="tabular-nums">
                {rows.map((r) => (
                  <tr key={r.id} onClick={() => onPick(r.id)} className="cursor-pointer border-t border-border/60 hover:bg-white/[0.03]">
                    <td className="max-w-44 px-5 py-2.5">
                      <span className="flex items-center gap-2.5">
                        <ForkIcon fork={r.fork} className="size-6" />
                        <span className="truncate">{r.name}</span>
                      </span>
                    </td>
                    <td className="text-right">{r.avg.toFixed(1)}</td>
                    <td className="text-right">{r.low.toFixed(1)}</td>
                    <td className="text-right">{r.stutter.toFixed(1)}</td>
                    <td className="text-right whitespace-nowrap">{r.load != null ? `${Math.round(r.load / 60)} min` : "—"}</td>
                    <td className="pr-5 text-right whitespace-nowrap" title={`${r.runs} run${r.runs === 1 ? "" : "s"}`}>
                      {Math.round(r.played / 60)} min
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}
    </section>
  )
}

function Seg<T extends string>({ value, onChange, options }: { value: T; onChange: (v: T) => void; options: readonly (readonly [T, string])[] }) {
  return (
    <div className="flex rounded-md border border-border p-0.5 text-sm">
      {options.map(([v, l]) => (
        <button
          key={v}
          onClick={() => onChange(v)}
          aria-pressed={value === v}
          className={cn("rounded px-2.5 py-1 transition-colors", value === v ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground")}
        >
          {l}
        </button>
      ))}
    </div>
  )
}
