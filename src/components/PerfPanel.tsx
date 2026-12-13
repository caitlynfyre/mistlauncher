import { useEffect, useMemo, useState } from "react"
import { ArrowDown, ArrowUp, FileText, Info, Table2 } from "lucide-react"
import { cn } from "@/lib/utils"
import { stutterRate, type PerfRun } from "@/lib/api"
import { FPS, LOW, Legend, TimelineChart, TrendChart } from "@/components/charts"
import { RunInfoDialog } from "@/components/RunInfoDialog"

const when = (s: number) => new Date(s * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })
const mins = (s: number) => (s >= 3600 ? `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min` : `${Math.round(s / 60)} min`)

/** The fork's frame rate from its own logs: one run in detail, and every run over time. */
export function PerfPanel({ runs, onOpen }: { runs: PerfRun[]; onOpen: (p: string) => void }) {
  const sorted = useMemo(() => [...runs].sort((a, b) => b.start - a.start), [runs])
  const [file, setFile] = useState<string | undefined>(sorted[0]?.file)
  const [table, setTable] = useState(false)
  const [info, setInfo] = useState(false)
  useEffect(() => {
    if (!sorted.some((r) => r.file === file)) setFile(sorted[0]?.file)
  }, [sorted, file])
  const i = Math.max(0, sorted.findIndex((r) => r.file === file))
  const run = sorted[i]
  // Series S and Series X are different workloads: only compare like with like.
  const same = sorted.filter((r) => r.console === run?.console)
  const prev = sorted.slice(i + 1).find((r) => r.console === run?.console)

  if (!run) {
    return (
      <section className="rise rounded-xl border border-border bg-card/60 p-5">
        <h2 className="mb-2 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">Performance</h2>
        <p className="py-4 text-center text-sm text-muted-foreground">
          No frame data yet. Play once: the run's frame rate, 1% lows and stutters are read from the build's log.
        </p>
      </section>
    )
  }

  return (
    <section className="rise space-y-5 rounded-xl border border-border bg-card/60 p-5">
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">Performance</h2>
        <select
          value={run.file}
          onChange={(e) => setFile(e.target.value)}
          aria-label="Run"
          className="ml-auto h-8 max-w-full rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring"
        >
          {sorted.map((r, n) => (
            <option key={r.file} value={r.file}>
              {n === 0 ? "Last run · " : ""}
              {when(r.start)} · {r.console ?? "?"} · {mins(r.playSecs)} · {r.avgFps.toFixed(1)} fps
            </option>
          ))}
        </select>
        <button
          aria-label="Run info: settings and what changed"
          title="Run info: resolution, upscaler, settings, memory, and what changed since the last run in this mode"
          onClick={() => setInfo(true)}
          className="flex items-center gap-1 rounded px-1.5 py-0.5 text-xs text-muted-foreground hover:bg-secondary hover:text-foreground"
        >
          <Info className="size-4" /> Info
        </button>
        <button aria-label="Open this run's log" title="Open the log" onClick={() => onOpen(run.file)} className="text-muted-foreground hover:text-foreground">
          <FileText className="size-4" />
        </button>
      </div>
      <RunInfoDialog run={run} prev={prev} open={info} onOpenChange={setInfo} onOpen={onOpen} />

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Tile label="Average fps" value={run.avgFps.toFixed(1)} delta={prev && run.avgFps - prev.avgFps} digits={1} />
        <Tile label="1% low" value={run.lowFps.toFixed(1)} unit="fps" delta={prev && run.lowFps - prev.lowFps} digits={1} />
        <Tile label="Stutters" value={stutterRate(run).toFixed(1)} unit="per 10 min" delta={prev && stutterRate(run) - stutterRate(prev)} digits={1} lowerIsBetter />
        <Tile
          label="Loading"
          value={run.loadSecs != null ? mins(run.loadSecs) : "—"}
          unit="to first scene"
          delta={prev && run.loadSecs != null && prev.loadSecs != null ? (run.loadSecs - prev.loadSecs) / 60 : undefined}
          digits={0}
          suffix=" min"
          lowerIsBetter
        />
      </div>

      <div>
        <div className="mb-2 flex flex-wrap items-center gap-3">
          <h3 className="text-sm font-medium">This run</h3>
          <span className="text-xs text-muted-foreground">
            {mins(run.playSecs)} played · median {run.medianFps.toFixed(1)} fps · longest frame {run.worstMs >= 1000 ? `${(run.worstMs / 1000).toFixed(1)} s` : `${Math.round(run.worstMs)} ms`}
          </span>
          <div className="ml-auto">
            <Legend
              items={[
                { color: FPS, label: "fps (median frame)" },
                { color: LOW, label: "1% low" },
                { color: "#c8c8c9", label: "stutter (tick under the axis)" },
              ]}
            />
          </div>
        </div>
        {run.points.length > 1 ? (
          <TimelineChart points={run.points} />
        ) : (
          <p className="py-6 text-center text-sm text-muted-foreground">This run never got past menus or loading.</p>
        )}
      </div>

      {same.length > 1 && (
        <div>
          <div className="mb-2 flex items-center gap-3">
            <h3 className="text-sm font-medium">Every {run.console ?? ""} run</h3>
            <span className="text-xs text-muted-foreground">click one to open it</span>
            <div className="ml-auto flex items-center gap-3">
              <Legend items={[{ color: FPS, label: "average fps" }, { color: LOW, label: "1% low" }]} />
              <button
                onClick={() => setTable((t) => !t)}
                aria-pressed={table}
                className={cn("flex items-center gap-1 rounded px-1.5 py-0.5 text-xs", table ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground")}
              >
                <Table2 className="size-3.5" /> Table
              </button>
            </div>
          </div>
          {table ? (
            <RunTable runs={same} selected={run.file} onPick={(r) => setFile(r.file)} />
          ) : (
            <TrendChart runs={same} selected={run.file} onPick={(r) => setFile(r.file)} />
          )}
        </div>
      )}
    </section>
  )
}

function Tile({
  label,
  value,
  unit,
  delta,
  digits,
  suffix = "",
  lowerIsBetter,
}: {
  label: string
  value: string
  unit?: string
  delta?: number | false
  digits: number
  suffix?: string
  lowerIsBetter?: boolean
}) {
  const d = typeof delta === "number" && Math.abs(delta) >= 10 ** -digits / 2 ? delta : null
  const better = d != null && (lowerIsBetter ? d < 0 : d > 0)
  return (
    <div className="rounded-lg border border-border bg-black/20 px-4 py-3">
      <div className="text-xs text-muted-foreground">{label}</div>
      <div className="mt-1 flex items-baseline gap-1.5">
        <span className="text-2xl font-semibold tracking-tight tabular-nums">{value}</span>
        {unit && <span className="text-xs text-muted-foreground">{unit}</span>}
      </div>
      <div className="mt-1 h-4 text-xs">
        {d != null && (
          <span className={cn("inline-flex items-center gap-0.5", better ? "text-play" : "text-muted-foreground")}>
            {d > 0 ? <ArrowUp className="size-3" /> : <ArrowDown className="size-3" />}
            {Math.abs(d).toFixed(digits)}
            {suffix} {better ? "better" : "worse"} than the run before
          </span>
        )}
      </div>
    </div>
  )
}

function RunTable({ runs, selected, onPick }: { runs: PerfRun[]; selected: string; onPick: (r: PerfRun) => void }) {
  return (
    <div className="max-h-64 overflow-y-auto">
      <table className="w-full text-sm">
        <thead className="sticky top-0 bg-card text-left text-xs text-muted-foreground">
          <tr>
            <th className="py-1.5 font-normal">Run</th>
            <th className="font-normal">Mode</th>
            <th className="text-right font-normal">Played</th>
            <th className="text-right font-normal">Avg fps</th>
            <th className="text-right font-normal">1% low</th>
            <th className="text-right font-normal">Stutters /10 min</th>
            <th className="text-right font-normal">Loading</th>
          </tr>
        </thead>
        <tbody className="tabular-nums">
          {runs.map((r) => (
            <tr
              key={r.file}
              onClick={() => onPick(r)}
              className={cn("cursor-pointer border-t border-border/60 hover:bg-white/[0.03]", r.file === selected && "bg-white/[0.05]")}
            >
              <td className="py-1.5">{when(r.start)}</td>
              <td>{r.console ?? "—"}</td>
              <td className="text-right">{mins(r.playSecs)}</td>
              <td className="text-right">{r.avgFps.toFixed(1)}</td>
              <td className="text-right">{r.lowFps.toFixed(1)}</td>
              <td className="text-right">{stutterRate(r).toFixed(1)}</td>
              <td className="text-right">{r.loadSecs != null ? mins(r.loadSecs) : "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}
