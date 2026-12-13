import { useEffect, useMemo, useState } from "react"
import { AlertTriangle, ArrowDownToLine, Check, CheckCircle2, FolderOpen, History, Loader2, MoreHorizontal, RefreshCw, RotateCcw } from "lucide-react"
import { cn } from "@/lib/utils"
import {
  api,
  errText,
  fmtAgo,
  fmtBytes,
  fmtDuration,
  fmtWhen,
  type Fork,
  type Library,
  type SaveBackup,
  type SaveLocation,
  type SaveOverview,
} from "@/lib/api"
import { ForkIcon } from "@/components/Art"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

/** A save counts as "up to date" when it is within this many seconds of the newest. */
const SAME = 60

type Plan =
  | { kind: "copy"; from: SaveLocation; to: SaveLocation[] }
  | { kind: "restore"; backup: SaveBackup; loc?: SaveLocation }

const REASONS: Record<string, string> = {
  "before-sync": "Before auto-sync at Play",
  "before-transfer": "Before a copy",
  "before-restore": "Before a restore",
}

const clock = (t: number) => new Date(t * 1000).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })
function dayLabel(t: number) {
  const d = new Date(t * 1000)
  const today = new Date()
  const y = new Date()
  y.setDate(today.getDate() - 1)
  if (d.toDateString() === today.toDateString()) return "Today"
  if (d.toDateString() === y.toDateString()) return "Yesterday"
  return d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" })
}

/** Which fork holds the newest save, who is behind, one click to catch up; backups to go back to. */
export function SavesView({
  lib,
  running,
  onOpen,
  notify,
}: {
  lib: Library
  running: boolean
  onOpen: (p: string) => void
  notify: (t: string, bad?: boolean) => void
}) {
  const [ov, setOv] = useState<SaveOverview | null>(null)
  const [loading, setLoading] = useState(false)
  const [plan, setPlan] = useState<Plan | null>(null)
  const [working, setWorking] = useState(false)
  const [filter, setFilter] = useState<string>("all")

  const load = async () => {
    setLoading(true)
    try {
      setOv(await api.saveOverview())
    } catch (e) {
      notify(errText(e), true)
    }
    setLoading(false)
  }
  useEffect(() => {
    load()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const byId = useMemo(() => new Map(lib.forks.map((f) => [f.id, f])), [lib.forks])
  const names = (ids: string[]) => ids.map((i) => byId.get(i)?.name ?? i).join(", ")
  const locs = useMemo(() => [...(ov?.locations ?? [])].sort((a, b) => (b.newest ?? 0) - (a.newest ?? 0)), [ov])
  const shared = locs.filter((l) => !l.separate)
  const newest = shared.find((l) => l.newest) ?? null
  const behind = (l: SaveLocation) => !!newest && !l.separate && l.key !== newest.key && (newest.newest ?? 0) - (l.newest ?? 0) > SAME
  const behindAll = shared.filter(behind)
  const locOf = (b: SaveBackup) => locs.find((l) => l.dir.toLowerCase() === b.locationDir.toLowerCase())

  const backups = (ov?.backups ?? []).filter((b) => filter === "all" || locOf(b)?.key === filter)
  const days: [string, SaveBackup[]][] = []
  for (const b of backups.slice(0, 60)) {
    const d = dayLabel(b.created)
    const last = days[days.length - 1]
    if (last && last[0] === d) last[1].push(b)
    else days.push([d, [b]])
  }

  const doIt = async () => {
    if (!plan) return
    setWorking(true)
    try {
      if (plan.kind === "copy") {
        for (const to of plan.to) await api.transferSave(plan.from.forkIds[0], to.forkIds[0])
        notify(
          plan.to.length === 1
            ? `${names(plan.to[0].forkIds)} now has the save from ${names(plan.from.forkIds)}. What it had is in the backups.`
            : `${plan.to.length} save folders now have the save from ${names(plan.from.forkIds)}. What they had is in the backups.`,
        )
      } else {
        await api.restoreSave(plan.backup.path)
        notify(`Restored the ${fmtWhen(plan.backup.created)} backup. The save it replaced is backed up too.`)
      }
      await load()
    } catch (e) {
      notify(errText(e), true)
    }
    setWorking(false)
    setPlan(null)
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div className="mx-auto w-full max-w-5xl space-y-6 p-8">
        <header className="flex items-end gap-4">
          <div className="flex-1">
            <h1 className="font-heading text-2xl font-semibold tracking-tight">Saves</h1>
            <p className="mt-1 text-sm text-muted-foreground">
              {lib.settings.autoSync
                ? "Auto-sync is on: pressing Play brings the newest save into that build first."
                : "Auto-sync is off: saves only move when you copy them here."}{" "}
              Anything replaced is backed up first.
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={load} disabled={loading}>
            <RefreshCw className={cn(loading && "animate-spin")} /> Refresh
          </Button>
        </header>

        {running && (
          <div className="flex items-center gap-2 rounded-lg border border-border bg-card/60 px-4 py-2.5 text-sm text-muted-foreground">
            <AlertTriangle className="size-4 text-warn" /> A game is running: saves can't be moved until it closes.
          </div>
        )}

        {!ov ? (
          <div className="grid h-40 place-items-center text-muted-foreground">
            <Loader2 className="size-5 animate-spin" />
          </div>
        ) : (
          <>
            {/* The one thing most visits are for: where is my latest progress, and does every fork have it? */}
            {newest ? (
              <section className="rise flex flex-wrap items-center gap-5 rounded-xl border border-play/30 bg-play/[0.06] p-5">
                <Icons forks={newest.forkIds.map((i) => byId.get(i)).filter(Boolean) as Fork[]} size="size-12" />
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-medium tracking-[0.08em] text-play uppercase">Newest save</div>
                  <div className="mt-1 truncate text-lg font-semibold">{names(newest.forkIds)}</div>
                  <div className="mt-0.5 text-sm text-muted-foreground">
                    Written {fmtAgo(newest.newest).toLowerCase()} · {fmtWhen(newest.newest)}
                  </div>
                </div>
                {behindAll.length > 0 ? (
                  <div className="flex flex-col items-end gap-1.5">
                    <Button disabled={running} onClick={() => setPlan({ kind: "copy", from: newest, to: behindAll })}>
                      <ArrowDownToLine /> Give it to {behindAll.length === 1 ? names(behindAll[0].forkIds) : `all ${behindAll.length} that are behind`}
                    </Button>
                    <span className="text-xs text-muted-foreground">
                      {behindAll.length === 1 ? "1 save folder is" : `${behindAll.length} save folders are`} older
                      {lib.settings.autoSync ? " (Play would catch them up anyway)" : ""}
                    </span>
                  </div>
                ) : (
                  <div className="flex items-center gap-2 text-sm text-play">
                    <CheckCircle2 className="size-4" /> Every build has it
                  </div>
                )}
              </section>
            ) : (
              <p className="rounded-xl border border-border bg-card/60 p-5 text-sm text-muted-foreground">No save yet: play any build once and it shows here.</p>
            )}

            <section className="rounded-xl border border-border bg-card/60">
              <h2 className="border-b border-border px-5 py-2.5 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
                Every save folder · newest first
              </h2>
              <ul className="divide-y divide-border/70">
                {locs.map((l) => {
                  const forks = l.forkIds.map((i) => byId.get(i)).filter(Boolean) as Fork[]
                  const isNewest = newest?.key === l.key
                  const late = behind(l)
                  const others = locs.filter((o) => o.key !== l.key)
                  return (
                    <li key={l.key} className="flex items-center gap-4 px-5 py-3">
                      <Icons forks={forks} size="size-9" />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span className="truncate text-sm font-medium">{names(l.forkIds)}</span>
                          {l.forkIds.length > 1 && <Badge variant="secondary">Shared folder</Badge>}
                        </div>
                        <div className="mt-0.5 text-xs text-muted-foreground">
                          {l.newest ? `Written ${fmtAgo(l.newest).toLowerCase()} · ${fmtWhen(l.newest)}` : "No save"} · {l.files} files, {fmtBytes(l.bytes)}
                        </div>
                        {l.problems.map((p) => (
                          <div key={p} className="mt-1 flex items-center gap-1.5 text-xs text-warn">
                            <AlertTriangle className="size-3 shrink-0" /> {p}
                          </div>
                        ))}
                      </div>
                      <Status loc={l} isNewest={isNewest} late={late} gap={newest && l.newest ? (newest.newest ?? 0) - l.newest : null} />
                      <div className="flex w-36 justify-end">
                        {late && newest && (
                          <Button size="sm" variant="secondary" disabled={running} onClick={() => setPlan({ kind: "copy", from: newest, to: [l] })}>
                            <ArrowDownToLine /> Get newest
                          </Button>
                        )}
                      </div>
                      <DropdownMenu>
                        <DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${names(l.forkIds)}`} />}>
                          <MoreHorizontal />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end" className="w-64">
                          <DropdownMenuItem onClick={() => onOpen(l.dir)}>
                            <FolderOpen /> Open the save folder
                          </DropdownMenuItem>
                          {l.newest && others.length > 0 && (
                            <>
                              <DropdownMenuSeparator />
                              <DropdownMenuGroup>
                                <DropdownMenuLabel>Copy this save to…</DropdownMenuLabel>
                                {others.map((o) => (
                                  <DropdownMenuItem key={o.key} disabled={running} onClick={() => setPlan({ kind: "copy", from: l, to: [o] })}>
                                    <span className="truncate">{names(o.forkIds)}</span>
                                    <span className="ml-auto text-xs text-muted-foreground">{o.newest ? fmtAgo(o.newest) : "no save"}</span>
                                  </DropdownMenuItem>
                                ))}
                              </DropdownMenuGroup>
                            </>
                          )}
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </li>
                  )
                })}
                {locs.length === 0 && <li className="px-5 py-4 text-sm text-muted-foreground">No build has a save folder the launcher knows yet.</li>}
              </ul>
            </section>

            <section className="rounded-xl border border-border bg-card/60">
              <div className="flex flex-wrap items-center gap-2 border-b border-border px-5 py-2.5">
                <h2 className="flex items-center gap-2 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
                  <History className="size-3.5" /> Backups
                </h2>
                <span className="text-xs text-muted-foreground">made before anything is replaced · last {lib.settings.backupsKeep} per folder</span>
                {locs.length > 1 && (
                  <div className="ml-auto flex flex-wrap gap-1">
                    {[{ key: "all", label: "All" }, ...locs.map((l) => ({ key: l.key, label: names(l.forkIds) }))].map((c) => (
                      <button
                        key={c.key}
                        onClick={() => setFilter(c.key)}
                        aria-pressed={filter === c.key}
                        className={cn(
                          "max-w-44 truncate rounded px-2 py-0.5 text-xs",
                          filter === c.key ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground",
                        )}
                      >
                        {c.label}
                      </button>
                    ))}
                  </div>
                )}
              </div>
              {days.length === 0 ? (
                <p className="px-5 py-4 text-sm text-muted-foreground">None yet. One is made each time a save is about to be replaced.</p>
              ) : (
                days.map(([day, list]) => (
                  <div key={day}>
                    <div className="bg-black/20 px-5 py-1.5 text-xs font-medium text-muted-foreground">{day}</div>
                    <ul className="divide-y divide-border/60">
                      {list.map((b) => {
                        const loc = locOf(b)
                        return (
                          <li key={b.path} className="flex items-center gap-4 px-5 py-2.5 text-sm">
                            <span className="w-14 shrink-0 text-muted-foreground tabular-nums">{clock(b.created)}</span>
                            <div className="min-w-0 flex-1">
                              <div className="truncate">{b.forkNames.join(", ")}</div>
                              <div className="text-xs text-muted-foreground">
                                {REASONS[b.reason] ?? b.reason} · holds the save written {b.newest ? `${fmtAgo(b.newest).toLowerCase()} (${fmtWhen(b.newest)})` : "—"}
                              </div>
                            </div>
                            <Button size="sm" variant="ghost" disabled={running} onClick={() => setPlan({ kind: "restore", backup: b, loc })}>
                              <RotateCcw /> Restore
                            </Button>
                            <button aria-label="Open backup folder" onClick={() => onOpen(b.path)} className="text-muted-foreground hover:text-foreground">
                              <FolderOpen className="size-4" />
                            </button>
                          </li>
                        )
                      })}
                    </ul>
                  </div>
                ))
              )}
            </section>
          </>
        )}
      </div>

      <Dialog open={!!plan} onOpenChange={(o) => !o && !working && setPlan(null)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{plan?.kind === "restore" ? "Restore this backup?" : "Copy this save?"}</DialogTitle>
            <DialogDescription render={<div />}>
              {plan?.kind === "copy" && (
                <div className="space-y-2">
                  <p>
                    The save from <b className="text-foreground">{names(plan.from.forkIds)}</b>, written {fmtAgo(plan.from.newest).toLowerCase()}, goes to:
                  </p>
                  <ul className="space-y-1">
                    {plan.to.map((t) => (
                      <li key={t.key} className="flex items-center gap-2">
                        <Check className="size-3.5 text-play" />
                        <span className="text-foreground">{names(t.forkIds)}</span>
                        <span className="ml-auto text-xs">
                          replaces {t.newest ? `one from ${fmtAgo(t.newest).toLowerCase()}` : "nothing"}
                          {t.newest && plan.from.newest && t.newest > plan.from.newest ? " (newer!)" : ""}
                        </span>
                      </li>
                    ))}
                  </ul>
                  <p>What they have now is backed up first, so this can be undone from Backups.</p>
                </div>
              )}
              {plan?.kind === "restore" && (
                <p>
                  {plan.loc ? names(plan.loc.forkIds) : plan.backup.forkNames.join(", ")} goes back to the save written{" "}
                  {plan.backup.newest ? fmtWhen(plan.backup.newest) : "in this backup"}
                  {plan.loc?.newest ? `, replacing the one from ${fmtAgo(plan.loc.newest).toLowerCase()}` : ""}. That one is backed up first.
                </p>
              )}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="ghost" onClick={() => setPlan(null)} disabled={working}>
              Cancel
            </Button>
            <Button onClick={doIt} disabled={working}>
              {working && <Loader2 className="animate-spin" />} {plan?.kind === "restore" ? "Restore" : "Copy save"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}

function Icons({ forks, size }: { forks: Fork[]; size: string }) {
  return (
    <div className="flex shrink-0 -space-x-2">
      {forks.slice(0, 3).map((f) => (
        <ForkIcon key={f.id} fork={f} className={cn(size, "ring-2 ring-card")} />
      ))}
    </div>
  )
}

function Status({ loc, isNewest, late, gap }: { loc: SaveLocation; isNewest: boolean; late: boolean; gap: number | null }) {
  const base = "w-32 shrink-0 text-right text-xs"
  if (loc.separate) return <span className={cn(base, "text-muted-foreground")}>Kept separate</span>
  if (!loc.newest) return <span className={cn(base, "text-muted-foreground")}>No save</span>
  if (isNewest)
    return (
      <span className={cn(base, "flex items-center justify-end gap-1 text-play")}>
        <CheckCircle2 className="size-3.5" /> Newest
      </span>
    )
  if (late && gap) return <span className={cn(base, "text-warn")}>{fmtDuration(gap)} behind</span>
  return (
    <span className={cn(base, "flex items-center justify-end gap-1 text-muted-foreground")}>
      <Check className="size-3.5" /> Up to date
    </span>
  )
}
