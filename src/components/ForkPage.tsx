import { useEffect, useMemo, useState } from "react"
import {
  AlertTriangle,
  ChevronDown,
  Clock,
  FileText,
  FolderOpen,
  Gauge,
  History,
  ImageIcon,
  Infinity as Total,
  Loader2,
  MoreHorizontal,
  Pencil,
  Play,
  RefreshCw,
  Save,
  Shuffle,
  Square,
  Star,
  Stethoscope,
  Trash2,
} from "lucide-react"
import { cn } from "@/lib/utils"
import { familyLabel, fmtAgo, fmtClock, fmtDuration, type Fork, type Library, type PerfRun, type RunInfo, type Session } from "@/lib/api"
import { IniEditor } from "@/components/IniEditor"
import { SourcePanel } from "@/components/SourcePanel"
import { PerfPanel } from "@/components/PerfPanel"
import { ModsPanel } from "@/components/ModsPanel"
import { TunePanel } from "@/components/TunePanel"
import { TroubleshootDialog, UpdateDialog } from "@/components/BuildDialogs"
import { ForkBackdrop } from "@/components/Art"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"

type Props = {
  fork: Fork
  all: Fork[]
  run: RunInfo | null
  busy: boolean
  sessions: Session[]
  onPlay: (mode: string) => void
  onStop: () => void
  onMode: (mode: string) => void
  onEdit: () => void
  onArt: (kind: "icon" | "background") => void
  onFavorite: () => void
  onOpen: (path: string) => void
  onRemove: () => void
  updating: string | null
  onUpdate: (asNew: { name: string; carryCache: boolean } | null) => void
  onShuffle: () => void
  onLib: (l: Library) => void
  notify: (text: string, bad?: boolean) => void
  perf: PerfRun[]
}

function useNow(active: boolean) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!active) return
    const t = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(t)
  }, [active])
  return now
}

export function ForkPage(p: Props) {
  const { fork } = p
  const mine = p.run?.forkId === fork.id
  const other = p.run && !mine ? p.all.find((f) => f.id === p.run!.forkId) : null
  const now = useNow(mine)
  const elapsed = mine && p.run ? Math.max(0, Math.floor(now / 1000 - p.run.started)) : 0
  const totalAll = p.all.reduce((s, f) => s + f.playtimeSecs, 0) + elapsed
  const mySessions = useMemo(
    () => p.sessions.filter((s) => s.forkId === fork.id).sort((a, b) => b.start - a.start).slice(0, 8),
    [p.sessions, fork.id],
  )
  const mode = fork.modes.find((m) => m.id === fork.defaultMode) ?? fork.modes[0]
  const [tab, setTab] = useState<"overview" | "settings" | "mods" | "tune">("overview")
  const [asking, setAsking] = useState(false)
  const [trouble, setTrouble] = useState(false)
  const updatingMe = p.updating === fork.id
  const update = fork.source?.available

  return (
    <div className="relative flex min-h-0 flex-1 flex-col overflow-y-auto">
      {/* Hero */}
      <section className="relative h-[clamp(260px,44vh,420px)] shrink-0">
        <ForkBackdrop fork={fork} />
        <div className="relative flex h-full flex-col justify-end gap-2 px-8 pb-5">
          <div className="flex items-center gap-2">
            <Badge variant="outline" className="border-white/15 bg-black/30 text-white/80 backdrop-blur">
              {familyLabel[fork.family] ?? fork.family}
            </Badge>
            {fork.favorite && <Star className="size-3.5 fill-warn text-warn" aria-label="favourite" />}
          </div>
          <h1 className="font-heading text-4xl font-semibold tracking-tight text-white drop-shadow-[0_2px_12px_rgba(0,0,0,.6)]">
            {fork.name}
          </h1>
          {fork.version && (
            <p className="selectable max-w-3xl truncate text-sm text-white/65" title={fork.version}>
              {fork.version}
            </p>
          )}
        </div>
      </section>

      {/* Action bar */}
      <section className="sticky top-0 z-10 flex flex-wrap items-center gap-3 border-y border-border bg-background/85 px-8 py-3 backdrop-blur-md">
        {mine ? (
          <Button
            onClick={p.onStop}
            disabled={p.busy}
            className="h-12 min-w-44 gap-2.5 rounded-lg bg-destructive px-6 text-base font-semibold text-white hover:bg-destructive/85"
          >
            {p.busy ? <Loader2 className="size-5 animate-spin" /> : <Square className="size-4 fill-current" />}
            Stop
            <span className="ml-1 font-mono text-sm font-normal tabular-nums opacity-80">{fmtClock(elapsed)}</span>
          </Button>
        ) : (
          <PlayButton fork={fork} disabled={!!p.run || p.busy || !!p.updating} busy={p.busy} blockedBy={other?.name} onPlay={p.onPlay} />
        )}

        {(update || updatingMe) && !mine && (
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="outline"
                  onClick={() => setAsking(true)}
                  disabled={updatingMe || !!p.run || !!p.updating}
                  className="h-12 gap-2 rounded-lg border-[#56c2ff]/40 bg-[#56c2ff]/10 px-4 text-[0.9375rem] font-medium text-[#8fd6ff] hover:bg-[#56c2ff]/20"
                />
              }
            >
              <RefreshCw className={cn("size-4", updatingMe && "animate-spin")} />
              {updatingMe ? "Updating" : "Update"}
            </TooltipTrigger>
            <TooltipContent>{updatingMe ? "Building: see the console" : update}</TooltipContent>
          </Tooltip>
        )}

        {fork.modes.length > 1 && fork.modes.length <= 3 ? (
          <ModeSwitch fork={fork} disabled={mine} onMode={p.onMode} />
        ) : fork.modes.length > 3 ? (
          <ModeMenu fork={fork} disabled={mine} onMode={p.onMode} />
        ) : null}

        <div className="ml-auto flex items-center gap-1">
          <IconAction label="Properties" onClick={p.onEdit}>
            <Pencil />
          </IconAction>
          <IconAction label="Open build folder" onClick={() => p.onOpen(fork.path)}>
            <FolderOpen />
          </IconAction>
          <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="ghost" size="icon-lg" aria-label="More" />}>
              <MoreHorizontal />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-56">
              <DropdownMenuItem onClick={() => p.onArt("background")}>
                <ImageIcon /> Change background…
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => p.onArt("icon")}>
                <ImageIcon /> Change icon…
              </DropdownMenuItem>
              {!fork.background && (
                <DropdownMenuItem onClick={p.onShuffle}>
                  <Shuffle /> Shuffle hero image
                </DropdownMenuItem>
              )}
              <DropdownMenuItem onClick={p.onFavorite}>
                <Star /> {fork.favorite ? "Remove from favourites" : "Add to favourites"}
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={() => setTrouble(true)}>
                <Stethoscope /> Troubleshoot…
              </DropdownMenuItem>
              {fork.logPath && (
                <DropdownMenuItem onClick={() => p.onOpen(fork.logPath!)}>
                  <FileText /> Open log location
                </DropdownMenuItem>
              )}
              {fork.dataDir && (
                <DropdownMenuItem onClick={() => p.onOpen(fork.dataDir!)}>
                  <Save /> Open saves & settings folder
                </DropdownMenuItem>
              )}
              <DropdownMenuSeparator />
              <DropdownMenuItem variant="destructive" onClick={p.onRemove} disabled={mine}>
                <Trash2 /> Remove from library
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </section>

      {/* Stats */}
      <section className="grid grid-cols-2 gap-px border-b border-border bg-border lg:grid-cols-4">
        <Stat icon={<History />} label="Last played" value={mine ? "Now" : fmtAgo(fork.lastPlayed)} />
        <Stat icon={<Clock />} label="Played on this build" value={fmtDuration(fork.playtimeSecs + elapsed)} />
        <Stat icon={<Total />} label="Played across all builds" value={fmtDuration(totalAll)} />
        <Stat icon={<Gauge />} label="Launch mode" value={mode?.label ?? "—"} sub={mode?.hint} />
      </section>

      <nav className="flex gap-6 border-b border-border px-8" role="tablist">
        {(
          [
            ["overview", "Overview"],
            ["settings", "Game settings"],
            ["mods", "Mods"],
            ["tune", "Tune"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            role="tab"
            aria-selected={tab === id}
            onClick={() => setTab(id)}
            className={cn(
              "-mb-px border-b-2 py-3 text-sm transition-colors",
              tab === id ? "border-foreground text-foreground" : "border-transparent text-muted-foreground hover:text-foreground",
            )}
          >
            {label}
          </button>
        ))}
      </nav>

      {tab === "settings" ? (
        <IniEditor key={fork.id} fork={fork} running={mine} onOpen={p.onOpen} notify={p.notify} />
      ) : tab === "mods" ? (
        <ModsPanel key={fork.id} fork={fork} all={p.all} busy={!!p.run || !!p.updating} onOpen={p.onOpen} notify={p.notify} />
      ) : tab === "tune" ? (
        <TunePanel key={fork.id} fork={fork} busy={!!p.run || !!p.updating} onMode={p.onMode} onTroubleshoot={() => setTrouble(true)} notify={p.notify} />
      ) : (
      <div className="grid gap-6 px-8 py-6 xl:grid-cols-[minmax(0,1fr)_360px]">
        <div className="xl:col-span-2">
          <PerfPanel key={fork.id} runs={p.perf} onOpen={p.onOpen} />
        </div>
        <Panel title="Recent sessions">
          {mySessions.length === 0 ? (
            <p className="py-6 text-center text-sm text-muted-foreground">
              No sessions yet. Play once and each run shows here, with its length and how it ended.
            </p>
          ) : (
            <ul className="divide-y divide-border">
              {mySessions.map((s) => {
                const secs = s.end - s.start
                const bad = !s.stopped && (s.exitCode ?? 0) !== 0
                return (
                  <li key={s.start} className="flex items-center gap-4 py-2.5 text-sm">
                    <span className="w-40 shrink-0 text-muted-foreground tabular-nums">
                      {new Date(s.start * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}
                    </span>
                    <span className="w-24 shrink-0">{s.mode}</span>
                    <span className="w-20 shrink-0 tabular-nums">{fmtClock(secs)}</span>
                    <span className={cn("flex items-center gap-1.5", bad ? "text-destructive" : "text-muted-foreground")}>
                      {bad && <AlertTriangle className="size-3.5" />}
                      {s.recovered ? "Recovered from the log" : s.stopped ? "Stopped" : bad ? exitText(s.exitCode!) : "Closed normally"}
                    </span>
                    {s.logCopy && (
                      <button onClick={() => p.onOpen(s.logCopy!)} className="ml-auto text-xs text-muted-foreground hover:text-foreground">
                        log
                      </button>
                    )}
                  </li>
                )
              })}
            </ul>
          )}
        </Panel>

        <Panel title="Build details">
          <dl className="space-y-3 text-sm">
            <Detail label="Folder" value={fork.path} onOpen={() => p.onOpen(fork.path)} />
            {fork.gameDir && <Detail label="Game folder" value={fork.gameDir} onOpen={() => p.onOpen(fork.gameDir!)} />}
            {fork.dataDir && <Detail label="Saves & settings" value={fork.dataDir} onOpen={() => p.onOpen(fork.dataDir!)} />}
            {fork.logPath && <Detail label="Log" value={fork.logPath} onOpen={() => p.onOpen(fork.logPath!)} />}
            <Detail label="Modes" value={fork.modes.map((m) => `${m.label} → ${m.script}`).join("\n")} />
          </dl>
        </Panel>
        <div className="xl:col-span-2">
          <SourcePanel fork={fork} busy={!!p.run || !!p.updating} onLib={p.onLib} notify={p.notify} onOpen={p.onOpen} />
        </div>
      </div>
      )}
      {asking && (
        <UpdateDialog
          fork={fork}
          onClose={() => setAsking(false)}
          onGo={(asNew) => {
            setAsking(false)
            p.onUpdate(asNew)
          }}
        />
      )}
      {trouble && <TroubleshootDialog fork={fork} onClose={() => setTrouble(false)} notify={p.notify} />}
    </div>
  )
}

/** Windows crash codes come back as negative numbers: show the NTSTATUS hex and its usual meaning. */
function exitText(code: number) {
  if (code >= 0 && code < 256) return `Exit code ${code}`
  const hex = "0x" + (code >>> 0).toString(16).toUpperCase().padStart(8, "0")
  const known: Record<string, string> = {
    "0xC0000005": "access violation",
    "0xC0000409": "stack buffer overrun",
    "0xC00000FD": "stack overflow",
    "0xC0000374": "heap corruption",
    "0xC0000017": "out of memory",
    "0xC000001D": "illegal instruction",
    "0x887A0006": "GPU device hung",
    "0x887A0005": "GPU device removed",
  }
  return `Crashed ${hex}${known[hex] ? ` (${known[hex]})` : ""}`
}

function PlayButton({
  fork,
  disabled,
  busy,
  blockedBy,
  onPlay,
}: {
  fork: Fork
  disabled: boolean
  busy: boolean
  blockedBy?: string
  onPlay: (mode: string) => void
}) {
  const mode = fork.modes.find((m) => m.id === fork.defaultMode) ?? fork.modes[0]
  const btn = (
    <Button
      onClick={() => onPlay(mode.id)}
      disabled={disabled}
      className="h-12 min-w-44 justify-center gap-3 rounded-lg bg-play px-8 text-white shadow-[0_8px_30px_-8px_var(--play)] hover:bg-play-strong"
    >
      {busy ? <Loader2 className="size-5 animate-spin" /> : <Play className="size-5 fill-current" />}
      <span className="text-[1.0625rem] leading-none font-semibold tracking-[0.08em]">PLAY</span>
    </Button>
  )
  if (!blockedBy) return btn
  return (
    <Tooltip>
      <TooltipTrigger render={<span />}>{btn}</TooltipTrigger>
      <TooltipContent>{blockedBy} is running: stop it first</TooltipContent>
    </Tooltip>
  )
}

/** Segmented Series S / Series X picker: the choice is remembered per fork. */
function ModeSwitch({ fork, disabled, onMode }: { fork: Fork; disabled: boolean; onMode: (m: string) => void }) {
  return (
    <div role="radiogroup" aria-label="Launch mode" className="flex h-12 rounded-lg border border-border bg-card p-1">
      {fork.modes.map((m) => {
        const on = m.id === fork.defaultMode
        return (
          <button
            key={m.id}
            role="radio"
            aria-checked={on}
            disabled={disabled}
            onClick={() => onMode(m.id)}
            title={m.hint || m.script}
            className={cn(
              "flex flex-col justify-center rounded-md px-4 text-left leading-tight transition-colors disabled:opacity-50",
              on ? "bg-secondary text-foreground shadow-sm ring-1 ring-white/10" : "text-muted-foreground hover:text-foreground",
            )}
          >
            <span className="text-sm font-medium">{m.label}</span>
            {m.hint && <span className="text-[0.6875rem] opacity-70">{m.hint.split(" · ")[0]}</span>}
          </button>
        )
      })}
    </div>
  )
}

function ModeMenu({ fork, disabled, onMode }: { fork: Fork; disabled: boolean; onMode: (m: string) => void }) {
  const mode = fork.modes.find((m) => m.id === fork.defaultMode) ?? fork.modes[0]
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        disabled={disabled}
        render={<Button variant="outline" className="h-12 gap-3 rounded-lg px-4 text-left" />}
      >
        <span className="flex flex-col leading-tight">
          <span className="text-[0.6875rem] text-muted-foreground">Launch with</span>
          <span className="text-sm font-medium">{mode.label}</span>
        </span>
        <ChevronDown className="text-muted-foreground" />
      </DropdownMenuTrigger>
      <DropdownMenuContent className="w-64">
        <DropdownMenuRadioGroup value={fork.defaultMode} onValueChange={(v) => onMode(String(v))}>
          <DropdownMenuLabel>Launch script</DropdownMenuLabel>
          {fork.modes.map((m) => (
            <DropdownMenuRadioItem key={m.id} value={m.id}>
              <span className="flex flex-col">
                <span>{m.label}</span>
                <span className="text-xs text-muted-foreground">{m.script}</span>
              </span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function IconAction({ label, onClick, children }: { label: string; onClick: () => void; children: React.ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger render={<Button variant="ghost" size="icon-lg" aria-label={label} onClick={onClick} />}>{children}</TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

function Stat({ icon, label, value, sub }: { icon: React.ReactNode; label: string; value: string; sub?: string }) {
  return (
    <div className="flex items-center gap-3 bg-background px-8 py-4">
      <span className="grid size-9 place-items-center rounded-md bg-card text-muted-foreground ring-1 ring-border [&_svg]:size-4">{icon}</span>
      <div className="min-w-0">
        <div className="text-[0.6875rem] tracking-[0.06em] text-muted-foreground uppercase">{label}</div>
        <div className="truncate text-[0.9375rem] font-medium" title={sub}>
          {value}
        </div>
      </div>
    </div>
  )
}

function Panel({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="rise min-w-0 rounded-xl border border-border bg-card/60 p-5">
      <h2 className="mb-3 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">{title}</h2>
      {children}
    </section>
  )
}

function Detail({ label, value, onOpen }: { label: string; value: string; onOpen?: () => void }) {
  return (
    <div>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="flex items-start gap-2">
        <span className="selectable min-w-0 flex-1 font-mono text-[0.75rem] break-all whitespace-pre-line text-foreground/85">{value}</span>
        {onOpen && (
          <button onClick={onOpen} aria-label={`Open ${label}`} className="mt-0.5 text-muted-foreground hover:text-foreground">
            <FolderOpen className="size-3.5" />
          </button>
        )}
      </dd>
    </div>
  )
}
