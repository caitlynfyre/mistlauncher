import { useEffect, useMemo, useState } from "react"
import { AlertTriangle, FileText, FolderOpen, History, Info, Loader2, Lock, Search } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, errText, fmtWhen, type Fork, type IniEntry, type IniFile, type IniSnapshot } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { SwitchTrack } from "@/components/ui/switch-track"
import { Input } from "@/components/ui/input"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

const ON = ["on", "true", "yes", "1"]
const OFF = ["off", "false", "no", "0"]
const isBool = (c: string[]) =>
  c.length === 2 && c.some((x) => ON.includes(x.toLowerCase())) && c.some((x) => OFF.includes(x.toLowerCase()))

/** options.ini / settings.ini as a form. Values are written back in place: comments, order and spacing stay as they were. */
export function IniEditor({
  fork,
  running,
  onOpen,
  notify,
}: {
  fork: Fork
  running: boolean
  onOpen: (p: string) => void
  notify: (t: string, bad?: boolean) => void
}) {
  const [files, setFiles] = useState<IniFile[] | null>(null)
  const [fileId, setFileId] = useState<string>()
  const [draft, setDraft] = useState<Record<string, string>>({})
  const [q, setQ] = useState("")
  const [saving, setSaving] = useState(false)
  const [snaps, setSnaps] = useState<IniSnapshot[]>([])

  const load = async () => {
    try {
      const f = await api.iniRead(fork.id)
      setFiles(f)
      setFileId((cur) => cur ?? f.find((x) => x.exists)?.id ?? f[0]?.id)
      setSnaps(await api.iniSnapshots(fork.id))
    } catch (e) {
      setFiles([])
      notify(errText(e), true)
    }
  }
  useEffect(() => {
    load()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fork.id])

  const file = files?.find((f) => f.id === fileId)
  const key = (e: IniEntry) => `${fileId}:${e.line}`
  const changes = file ? file.entries.filter((e) => draft[key(e)] !== undefined && draft[key(e)] !== e.value) : []

  const groups = useMemo(() => {
    if (!file) return []
    const ql = q.trim().toLowerCase()
    const out = new Map<string, IniEntry[]>()
    for (const e of file.entries) {
      if (ql && !`${e.key} ${e.title} ${e.desc}`.toLowerCase().includes(ql)) continue
      const s = e.section || "General"
      out.set(s, [...(out.get(s) ?? []), e])
    }
    return [...out]
  }, [file, q])

  const save = async () => {
    if (!file) return
    setSaving(true)
    try {
      const f = await api.iniWrite(
        fork.id,
        file.id,
        changes.map((e) => ({ line: e.line, key: e.key, value: draft[key(e)] })),
      )
      setFiles(f)
      setDraft({})
      setSnaps(await api.iniSnapshots(fork.id))
      notify(`${file.label} saved · ${changes.length} change${changes.length > 1 ? "s" : ""}`)
    } catch (e) {
      notify(errText(e), true)
    }
    setSaving(false)
  }

  if (!files) {
    return (
      <div className="grid h-40 place-items-center px-8 py-6 text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    )
  }
  if (!files.length) {
    return <p className="mx-8 my-6 rounded-xl border border-border bg-card/60 p-5 text-sm text-muted-foreground">This build has no options.ini or settings.ini the launcher knows.</p>
  }

  return (
    <div className="rise flex flex-col gap-4 px-8 py-6">
      <div className="flex flex-wrap items-center gap-2">
        <div className="flex rounded-lg border border-border bg-card/60 p-0.5">
          {files.map((f) => (
            <button
              key={f.id}
              onClick={() => setFileId(f.id)}
              className={cn(
                "flex items-center gap-1.5 rounded-md px-3 py-1.5 text-sm transition-colors",
                f.id === fileId ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground",
              )}
            >
              <FileText className="size-3.5" /> {f.label}
              {!f.exists && <span className="text-xs opacity-60">(none yet)</span>}
            </button>
          ))}
        </div>
        <label className="flex h-8 min-w-48 flex-1 items-center gap-2 rounded-md border border-border bg-black/30 px-2.5 text-muted-foreground focus-within:border-ring">
          <Search className="size-3.5 shrink-0" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Find a setting"
            className="min-w-0 flex-1 bg-transparent text-[0.8125rem] text-foreground outline-none placeholder:text-muted-foreground/70"
          />
        </label>
        <DropdownMenu>
          <DropdownMenuTrigger render={<Button variant="ghost" size="sm" disabled={running} />}>
            <History /> History
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-64">
            <DropdownMenuGroup>
              <DropdownMenuLabel>Saved before each change</DropdownMenuLabel>
              {snaps.length === 0 && <DropdownMenuItem disabled>Nothing yet</DropdownMenuItem>}
              {snaps.slice(0, 12).map((s) => (
                <DropdownMenuItem
                  key={s.path}
                  onClick={async () => {
                    try {
                      setFiles(await api.iniRestore(fork.id, s.path))
                      setDraft({})
                      setSnaps(await api.iniSnapshots(fork.id))
                      notify(`Restored ${s.fileId} from ${fmtWhen(s.created)}`)
                    } catch (e) {
                      notify(errText(e), true)
                    }
                  }}
                >
                  <span className="flex-1">{s.fileId}</span>
                  <span className="text-xs text-muted-foreground">{fmtWhen(s.created)}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        {file?.exists && (
          <Button variant="ghost" size="sm" onClick={() => onOpen(file.path)}>
            <FolderOpen /> Open file
          </Button>
        )}
      </div>

      {running && (
        <div className="flex items-center gap-2 rounded-lg border border-border bg-card/60 px-4 py-2.5 text-sm text-muted-foreground">
          <Lock className="size-4" /> The game is running: settings are read-only until it closes.
        </div>
      )}

      {file?.note && (
        <div className="flex items-center gap-2 rounded-lg border border-border bg-card/60 px-4 py-2.5 text-sm text-muted-foreground">
          <Info className="size-4 shrink-0" /> {file.note}
        </div>
      )}

      {file && !file.exists ? (
        <p className="rounded-xl border border-border bg-card/60 p-5 text-sm text-muted-foreground">
          {file.label} doesn't exist yet. The game writes it the first time it runs.
        </p>
      ) : (
        groups.map(([section, entries]) => (
          <section key={section} className="rounded-xl border border-border bg-card/60">
            <h3 className="border-b border-border px-5 py-2.5 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
              {section}
            </h3>
            <div className="divide-y divide-border/70">
              {entries.map((e) => {
                const v = draft[key(e)] ?? e.value
                const changed = v !== e.value
                return (
                  <div key={e.line} className="grid gap-x-6 gap-y-2 px-5 py-3 md:grid-cols-[minmax(0,1fr)_minmax(14rem,22rem)]">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 text-sm font-medium">
                        {changed && <span className="size-1.5 rounded-full bg-warn" aria-label="changed" />}
                        {e.title || e.key}
                        <code className="text-[0.6875rem] font-normal text-muted-foreground/70">{e.key}</code>
                      </div>
                      {e.desc && <p className="mt-0.5 text-xs leading-relaxed whitespace-pre-line text-muted-foreground">{e.desc}</p>}
                      {e.overriddenBy && (
                        <p className="mt-1 flex items-center gap-1.5 text-xs text-warn">
                          <AlertTriangle className="size-3.5" /> {e.overriddenBy} is set, and wins over this value
                        </p>
                      )}
                    </div>
                    <Control entry={e} value={v} disabled={running} onChange={(nv) => setDraft((d) => ({ ...d, [key(e)]: nv }))} />
                  </div>
                )
              })}
            </div>
          </section>
        ))
      )}
      {file?.exists && groups.length === 0 && <p className="px-1 text-sm text-muted-foreground">No setting matches “{q}”.</p>}

      {changes.length > 0 && (
        <div className="rise sticky bottom-3 z-10 flex items-center gap-3 rounded-xl border border-warn/30 bg-popover/95 px-4 py-3 shadow-2xl backdrop-blur">
          <span className="flex-1 text-sm">
            {changes.length} unsaved change{changes.length > 1 ? "s" : ""} in {file?.label}
          </span>
          <Button variant="ghost" size="sm" onClick={() => setDraft({})}>
            Discard
          </Button>
          <Button size="sm" onClick={save} disabled={saving || running}>
            {saving && <Loader2 className="animate-spin" />} Save
          </Button>
        </div>
      )}
    </div>
  )
}

function Control({ entry, value, disabled, onChange }: { entry: IniEntry; value: string; disabled: boolean; onChange: (v: string) => void }) {
  const c = entry.choices
  if (entry.exhaustive && isBool(c)) {
    const on = ON.includes(value.toLowerCase())
    const onVal = c.find((x) => ON.includes(x.toLowerCase()))!
    const offVal = c.find((x) => OFF.includes(x.toLowerCase()))!
    return (
      <button
        role="switch"
        aria-checked={on}
        aria-label={entry.title || entry.key}
        disabled={disabled}
        onClick={() => onChange(on ? offVal : onVal)}
        className="flex items-center gap-3 self-start justify-self-start disabled:opacity-50 md:justify-self-end"
      >
        <span className="text-sm text-muted-foreground">{on ? "On" : "Off"}</span>
        <SwitchTrack on={on} />
      </button>
    )
  }
  if (entry.exhaustive && c.length > 0 && c.length <= 4 && c.every((x) => x.length <= 12)) {
    return (
      <div className="flex self-start rounded-md border border-border p-0.5 text-sm">
        {c.map((x) => (
          <button
            key={x}
            disabled={disabled}
            onClick={() => onChange(x)}
            className={cn(
              "flex-1 rounded px-2.5 py-1 transition-colors disabled:opacity-50",
              value.toLowerCase() === x.toLowerCase() ? "bg-secondary text-foreground" : "text-muted-foreground hover:text-foreground",
            )}
          >
            {x}
          </button>
        ))}
      </div>
    )
  }
  if (entry.exhaustive && c.length > 0) {
    const known = c.some((x) => x.toLowerCase() === value.toLowerCase())
    return (
      <select
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
        className="h-8 self-start rounded-md border border-input bg-black/30 px-2 text-sm outline-none focus:border-ring disabled:opacity-50"
      >
        {!known && <option value={value}>{value || "(empty)"}</option>}
        {c.map((x) => (
          <option key={x} value={x}>
            {x}
          </option>
        ))}
      </select>
    )
  }
  return (
    <div className="space-y-1.5 self-start">
      <Input value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)} className="h-8 font-mono text-xs" spellCheck={false} />
      {c.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {c.slice(0, 8).map((x) => (
            <button
              key={x}
              disabled={disabled}
              onClick={() => onChange(x)}
              className={cn(
                "rounded border px-1.5 py-0.5 text-[0.6875rem] transition-colors",
                value === x ? "border-ring text-foreground" : "border-border text-muted-foreground hover:text-foreground",
              )}
            >
              {x}
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
