import { useEffect, useMemo, useRef, useState } from "react"
import { ArrowDownToLine, ChevronDown, ChevronUp, Copy, Eraser, Search, TerminalSquare } from "lucide-react"
import { cn } from "@/lib/utils"
import type { Line } from "@/lib/api"

type Filter = "all" | "warn" | "error"
const SHOWN = 1500

export function ConsolePanel({
  lines,
  open,
  onToggle,
  onClear,
  title,
  running,
}: {
  lines: Line[]
  open: boolean
  onToggle: () => void
  onClear: () => void
  title: string
  running: boolean
}) {
  const [filter, setFilter] = useState<Filter>("all")
  const [q, setQ] = useState("")
  const [follow, setFollow] = useState(true)
  const box = useRef<HTMLDivElement>(null)

  const shown = useMemo(() => {
    const ql = q.trim().toLowerCase()
    const out = lines.filter(
      (l) =>
        (filter === "all" || (filter === "warn" ? l.lvl !== "info" : l.lvl === "error")) &&
        (!ql || l.text.toLowerCase().includes(ql)),
    )
    return out.length > SHOWN ? out.slice(-SHOWN) : out
  }, [lines, filter, q])

  const counts = useMemo(() => {
    let w = 0
    let e = 0
    for (const l of lines) l.lvl === "warn" ? w++ : l.lvl === "error" && e++
    return { w, e }
  }, [lines])

  useEffect(() => {
    if (open && follow && box.current) box.current.scrollTop = box.current.scrollHeight
  }, [shown, open, follow])

  return (
    <section
      className={cn(
        "flex shrink-0 flex-col border-t border-border bg-[#0a0b0c] transition-[height] duration-200 ease-out",
        open ? "h-[min(42vh,380px)]" : "h-10",
      )}
    >
      <div className="flex h-10 shrink-0 items-center gap-2 px-3 text-xs">
        <button onClick={onToggle} className="flex items-center gap-2 font-medium text-foreground/85 hover:text-foreground">
          <TerminalSquare className="size-4 text-muted-foreground" />
          Console
          <span className="font-normal text-muted-foreground">· {title}</span>
          {running && <span className="pulse-dot size-1.5 rounded-full bg-play" />}
          {open ? <ChevronDown className="size-3.5" /> : <ChevronUp className="size-3.5" />}
        </button>
        {counts.e > 0 && <span className="rounded bg-destructive/15 px-1.5 py-0.5 text-destructive">{counts.e} errors</span>}
        {counts.w > 0 && <span className="rounded bg-warn/10 px-1.5 py-0.5 text-warn">{counts.w} warnings</span>}
        {open && (
          <div className="ml-auto flex items-center gap-1">
            <div className="flex rounded-md border border-border p-0.5">
              {(["all", "warn", "error"] as Filter[]).map((f) => (
                <button
                  key={f}
                  onClick={() => setFilter(f)}
                  className={cn("rounded px-2 py-0.5 capitalize", filter === f ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground")}
                >
                  {f === "warn" ? "Warnings+" : f === "error" ? "Errors" : "All"}
                </button>
              ))}
            </div>
            <label className="flex h-7 items-center gap-1.5 rounded-md border border-border px-2 text-muted-foreground focus-within:border-ring">
              <Search className="size-3" />
              <input value={q} onChange={(e) => setQ(e.target.value)} placeholder="Filter" className="w-36 bg-transparent text-foreground outline-none" />
            </label>
            <ToolButton label={follow ? "Following new lines" : "Follow new lines"} active={follow} onClick={() => setFollow((v) => !v)}>
              <ArrowDownToLine />
            </ToolButton>
            <ToolButton label="Copy shown lines" onClick={() => navigator.clipboard.writeText(shown.map((l) => l.text).join("\n"))}>
              <Copy />
            </ToolButton>
            <ToolButton label="Clear" onClick={onClear}>
              <Eraser />
            </ToolButton>
          </div>
        )}
      </div>
      {open && (
        <div
          ref={box}
          onWheel={(e) => e.deltaY < 0 && setFollow(false)}
          className="selectable min-h-0 flex-1 overflow-y-auto px-3 pb-3 font-mono text-[0.72rem] leading-[1.55]"
        >
          {shown.length === 0 ? (
            <p className="py-6 text-center font-sans text-muted-foreground">
              {lines.length ? "No line matches the filter." : "Output from the build and its log shows here while it runs. After a crash, the likely cause is named here too."}
            </p>
          ) : (
            shown.map((l, i) => (
              <div
                key={i}
                className={cn(
                  "break-all whitespace-pre-wrap",
                  l.lvl === "error" ? "text-destructive" : l.lvl === "warn" ? "text-warn" : l.src === "sys" ? "text-play" : l.src === "launcher" ? "text-[#56c2ff]" : "text-foreground/75",
                )}
              >
                {l.text}
              </div>
            ))
          )}
        </div>
      )}
    </section>
  )
}

function ToolButton({ label, onClick, active, children }: { label: string; onClick: () => void; active?: boolean; children: React.ReactNode }) {
  return (
    <button
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cn("grid size-7 place-items-center rounded-md hover:bg-white/5 [&_svg]:size-3.5", active ? "text-play" : "text-muted-foreground")}
    >
      {children}
    </button>
  )
}
