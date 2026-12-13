import { useLayoutEffect, useMemo, useRef, useState } from "react"
import type { PerfPoint, PerfRun } from "@/lib/api"

// Validated (dataviz validator, dark, on #07080a): categorical slots 1 and 2.
export const FPS = "#338ced"
export const LOW = "#e76624"
const GRID = "#1e2122"
const SURFACE = "#0c0d0e"

function useWidth<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const [w, setW] = useState(600)
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    const ro = new ResizeObserver(([e]) => setW(Math.max(200, Math.floor(e.contentRect.width))))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  return [ref, w] as const
}

/** Clean ticks from 0 to just above max. */
function ticks(max: number, count = 4) {
  const raw = max / count
  const mag = 10 ** Math.floor(Math.log10(raw || 1))
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? raw
  const top = Math.ceil(max / step) * step || step
  const out = []
  for (let v = 0; v <= top + 1e-9; v += step) out.push(+v.toFixed(6))
  return { top, ticks: out }
}

export function Legend({ items }: { items: { color: string; label: string }[] }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
      {items.map((i) => (
        <span key={i.label} className="flex items-center gap-1.5">
          <span className="h-0.5 w-3.5 rounded-full" style={{ background: i.color }} />
          {i.label}
        </span>
      ))}
    </div>
  )
}

function Tip({ x, y, w, children }: { x: number; y: number; w: number; children: React.ReactNode }) {
  const left = Math.min(Math.max(x + 12, 0), w - 180)
  return (
    <div
      className="pointer-events-none absolute z-10 w-44 rounded-md border border-border bg-popover/95 px-2.5 py-2 text-xs shadow-xl backdrop-blur"
      style={{ left: x + 192 > w ? x - 188 : left, top: Math.max(0, y - 10) }}
    >
      {children}
    </div>
  )
}

function Row({ color, label, value }: { color?: string; label: string; value: string }) {
  return (
    <div className="flex items-center gap-2">
      {color ? <span className="size-2 rounded-full" style={{ background: color }} /> : <span className="size-2" />}
      <span className="flex-1 text-muted-foreground">{label}</span>
      <span className="tabular-nums">{value}</span>
    </div>
  )
}

const PAD = { l: 34, r: 12, t: 10, b: 28 }

/** One run over time: fps (median frame) and 1% low per window, stutters as ticks on the baseline. */
export function TimelineChart({ points, height = 200 }: { points: PerfPoint[]; height?: number }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const [hover, setHover] = useState<number | null>(null)
  const maxT = Math.max(1, ...points.map((p) => p.t))
  const { top, ticks: yt } = ticks(Math.max(10, ...points.map((p) => p.fps)))
  const iw = w - PAD.l - PAD.r
  const ih = height - PAD.t - PAD.b
  const x = (t: number) => PAD.l + (t / maxT) * iw
  const y = (v: number) => PAD.t + ih - (Math.min(v, top) / top) * ih
  const path = (key: "fps" | "low") => points.map((p, i) => `${i ? "L" : "M"}${x(p.t).toFixed(1)},${y(p[key]).toFixed(1)}`).join("")
  const xt = ticks(maxT, Math.max(2, Math.floor(iw / 90))).ticks.filter((t) => t <= maxT)
  const stutters = points.filter((p) => p.worst >= Math.max(100, 3000 / Math.max(p.fps, 1)))
  const hp = hover != null ? points[hover] : null

  const onMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect()
    const t = ((e.clientX - r.left - PAD.l) / iw) * maxT
    let best = 0
    for (let i = 1; i < points.length; i++) if (Math.abs(points[i].t - t) < Math.abs(points[best].t - t)) best = i
    setHover(points.length ? best : null)
  }

  return (
    <div ref={ref} className="relative">
      <svg width={w} height={height} onMouseMove={onMove} onMouseLeave={() => setHover(null)} role="img" aria-label="Frame rate over the run">
        {yt.map((v) => (
          <g key={v}>
            <line x1={PAD.l} x2={w - PAD.r} y1={y(v)} y2={y(v)} stroke={GRID} strokeWidth={1} />
            <text x={PAD.l - 6} y={y(v)} dy="0.32em" textAnchor="end" className="fill-muted-foreground text-[10px] tabular-nums">
              {v}
            </text>
          </g>
        ))}
        {xt.map((t) => (
          <text key={t} x={x(t)} y={height - 6} textAnchor="middle" className="fill-muted-foreground text-[10px] tabular-nums">
            {t} min
          </text>
        ))}
        <path d={`${path("fps")}L${x(points.at(-1)?.t ?? 0)},${y(0)}L${x(points[0]?.t ?? 0)},${y(0)}Z`} fill={FPS} opacity={0.1} />
        <path d={path("low")} fill="none" stroke={LOW} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
        <path d={path("fps")} fill="none" stroke={FPS} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
        {stutters.map((p) => (
          <line key={p.t} x1={x(p.t)} x2={x(p.t)} y1={y(0) + 2} y2={y(0) + 9} stroke="#c8c8c9" strokeWidth={2} strokeLinecap="round" />
        ))}
        {hp && (
          <g>
            <line x1={x(hp.t)} x2={x(hp.t)} y1={PAD.t} y2={y(0)} stroke="#5a5e61" strokeWidth={1} />
            <circle cx={x(hp.t)} cy={y(hp.low)} r={4} fill={LOW} stroke={SURFACE} strokeWidth={2} />
            <circle cx={x(hp.t)} cy={y(hp.fps)} r={4} fill={FPS} stroke={SURFACE} strokeWidth={2} />
          </g>
        )}
      </svg>
      {hp && (
        <Tip x={x(hp.t)} y={y(hp.fps)} w={w}>
          <div className="mb-1 font-medium">{hp.t.toFixed(1)} min in</div>
          <Row color={FPS} label="fps" value={hp.fps.toFixed(1)} />
          <Row color={LOW} label="1% low" value={hp.low.toFixed(1)} />
          <Row label="longest frame" value={`${Math.round(hp.worst)} ms`} />
          {hp.worst >= Math.max(100, 3000 / Math.max(hp.fps, 1)) && <div className="mt-1 text-muted-foreground">a stutter in this stretch</div>}
        </Tip>
      )}
    </div>
  )
}

/** A fork's runs in order: average fps and 1% low each run. Click a run to open it. */
export function TrendChart({ runs, selected, onPick, height = 150 }: { runs: PerfRun[]; selected?: string; onPick: (r: PerfRun) => void; height?: number }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const [hover, setHover] = useState<number | null>(null)
  const list = useMemo(() => [...runs].sort((a, b) => a.start - b.start), [runs])
  const { top, ticks: yt } = ticks(Math.max(10, ...list.map((r) => r.avgFps)))
  const iw = w - PAD.l - PAD.r
  const ih = height - PAD.t - PAD.b
  const n = list.length
  const x = (i: number) => PAD.l + (n <= 1 ? iw / 2 : (i / (n - 1)) * iw)
  const y = (v: number) => PAD.t + ih - (Math.min(v, top) / top) * ih
  const line = (key: "avgFps" | "lowFps") => list.map((r, i) => `${i ? "L" : "M"}${x(i).toFixed(1)},${y(r[key]).toFixed(1)}`).join("")
  const hr = hover != null ? list[hover] : null
  const day = (s: number) => new Date(s * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" })

  return (
    <div ref={ref} className="relative">
      <svg width={w} height={height} role="img" aria-label="Frame rate per run" onMouseLeave={() => setHover(null)}>
        {yt.map((v) => (
          <g key={v}>
            <line x1={PAD.l} x2={w - PAD.r} y1={y(v)} y2={y(v)} stroke={GRID} strokeWidth={1} />
            <text x={PAD.l - 6} y={y(v)} dy="0.32em" textAnchor="end" className="fill-muted-foreground text-[10px] tabular-nums">
              {v}
            </text>
          </g>
        ))}
        {n > 0 && (
          <>
            <text x={x(0)} y={height - 6} textAnchor={n > 1 ? "start" : "middle"} className="fill-muted-foreground text-[10px]">
              {day(list[0].start)}
            </text>
            {n > 1 && (
              <text x={x(n - 1)} y={height - 6} textAnchor="end" className="fill-muted-foreground text-[10px]">
                {day(list[n - 1].start)}
              </text>
            )}
          </>
        )}
        <path d={line("lowFps")} fill="none" stroke={LOW} strokeWidth={2} strokeLinejoin="round" />
        <path d={line("avgFps")} fill="none" stroke={FPS} strokeWidth={2} strokeLinejoin="round" />
        {list.map((r, i) => {
          const on = r.file === selected
          return (
            <g key={r.file} className="cursor-pointer" onMouseEnter={() => setHover(i)} onClick={() => onPick(r)}>
              <rect x={x(i) - Math.max(8, iw / Math.max(n, 1) / 2)} y={PAD.t} width={Math.max(16, iw / Math.max(n, 1))} height={ih} fill="transparent" />
              {(on || hover === i) && <line x1={x(i)} x2={x(i)} y1={PAD.t} y2={y(0)} stroke={on ? "#5a5e61" : GRID} strokeWidth={1} />}
              <circle cx={x(i)} cy={y(r.lowFps)} r={on ? 5 : 4} fill={LOW} stroke={SURFACE} strokeWidth={2} />
              <circle cx={x(i)} cy={y(r.avgFps)} r={on ? 5 : 4} fill={FPS} stroke={SURFACE} strokeWidth={2} />
            </g>
          )
        })}
      </svg>
      {hr && hover != null && (
        <Tip x={x(hover)} y={y(hr.avgFps)} w={w}>
          <div className="mb-1 font-medium">
            {new Date(hr.start * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}
          </div>
          <Row color={FPS} label="average fps" value={hr.avgFps.toFixed(1)} />
          <Row color={LOW} label="1% low" value={hr.lowFps.toFixed(1)} />
          <Row label="played" value={`${Math.round(hr.playSecs / 60)} min`} />
        </Tip>
      )}
    </div>
  )
}

export type CompareRow = { id: string; name: string; avg: number; low: number; runs: number; note: string }

/** Forks side by side: average fps and 1% low as paired horizontal bars, values at the tips. */
export function CompareBars({ rows, max, onPick }: { rows: CompareRow[]; max?: number; onPick?: (id: string) => void }) {
  const [ref, w] = useWidth<HTMLDivElement>()
  const [hover, setHover] = useState<string | null>(null)
  const label = Math.min(180, Math.floor(w * 0.3))
  const { top, ticks: xt } = ticks(Math.max(10, max ?? 0, ...rows.map((r) => r.avg)), 5)
  const iw = w - label - 44
  const bar = 12
  const band = bar * 2 + 2 + 18
  const h = rows.length * band + 22
  const x = (v: number) => (Math.min(v, top) / top) * iw
  // A bar with a 4px rounded data end and a square end at the baseline.
  const shape = (x0: number, y0: number, len: number) => {
    const r = Math.min(4, len / 2, bar / 2)
    return `M${x0},${y0}H${x0 + len - r}A${r},${r} 0 0 1 ${x0 + len},${y0 + r}V${y0 + bar - r}A${r},${r} 0 0 1 ${x0 + len - r},${y0 + bar}H${x0}Z`
  }
  return (
    <div ref={ref} className="relative">
      <svg width={w} height={h} role="img" aria-label="Frame rate by build">
        {xt.map((v) => (
          <g key={v}>
            <line x1={label + x(v)} x2={label + x(v)} y1={0} y2={h - 20} stroke={GRID} strokeWidth={1} />
            <text x={label + x(v)} y={h - 6} textAnchor="middle" className="fill-muted-foreground text-[10px] tabular-nums">
              {v}
            </text>
          </g>
        ))}
        {rows.map((r, i) => {
          const y0 = i * band + 8
          return (
            <g key={r.id} onMouseEnter={() => setHover(r.id)} onMouseLeave={() => setHover(null)} onClick={() => onPick?.(r.id)} className={onPick ? "cursor-pointer" : ""}>
              <rect x={0} y={y0 - 6} width={w} height={band} fill={hover === r.id ? "#ffffff06" : "transparent"} />
              <text x={label - 10} y={y0 + bar} dy="0.32em" textAnchor="end" className="fill-foreground text-xs">
                {r.name.length > 24 ? r.name.slice(0, 23) + "…" : r.name}
              </text>
              <path d={shape(label, y0, Math.max(2, x(r.avg)))} fill={FPS} />
              <path d={shape(label, y0 + bar + 2, Math.max(2, x(r.low)))} fill={LOW} />
              <text x={label + x(r.avg) + 6} y={y0 + bar / 2} dy="0.32em" className="fill-foreground text-[11px] tabular-nums">
                {r.avg.toFixed(1)}
              </text>
              <text x={label + x(r.low) + 6} y={y0 + bar * 1.5 + 2} dy="0.32em" className="fill-muted-foreground text-[11px] tabular-nums">
                {r.low.toFixed(1)}
              </text>
            </g>
          )
        })}
      </svg>
    </div>
  )
}
