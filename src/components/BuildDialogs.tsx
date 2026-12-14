import { useEffect, useState } from "react"
import { Check, Copy, CopyPlus, ExternalLink, Loader2, RefreshCw } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, errText, type Diagnosis, type Fork } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"

/** Update over this build, or install the new version beside it. */
export function UpdateDialog({ fork, onClose, onGo }: { fork: Fork; onClose: () => void; onGo: (asNew: { name: string; carryCache: boolean } | null) => void }) {
  const [beside, setBeside] = useState(false)
  const label = fork.source?.available ?? ""
  const [name, setName] = useState(() => {
    const tag = label.match(/v?\d+\.[\w.-]+/)?.[0]
    const base = fork.name.replace(/\s+v?\d+(\.\d+)+\S*$/, "")
    return `${base} ${tag ?? "new"}`
  })
  const [cache, setCache] = useState(true)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="gap-4 p-6 sm:max-w-lg">
        <DialogHeader>
          <DialogTitle className="text-lg">Update {fork.name}</DialogTitle>
          <DialogDescription>{label ? `New: ${label}` : "Get the newest version."}</DialogDescription>
        </DialogHeader>
        <div role="radiogroup" aria-label="How to update" className="space-y-2">
          <Choice
            on={!beside}
            onClick={() => setBeside(false)}
            icon={<RefreshCw />}
            title="Update this build"
            text="Your saves, settings and mods stay, and the save is backed up first. The old version is kept, so Roll back can undo it."
          />
          <Choice
            on={beside}
            onClick={() => setBeside(true)}
            icon={<CopyPlus />}
            title="Install as a new build"
            text="This one stays in the library at its version. The new one starts with a copy of its saves, settings and mods, and needs that much disk space."
          />
        </div>
        {beside && (
          <div className="space-y-3">
            <label className="block space-y-1.5">
              <span className="text-xs text-muted-foreground">Name of the new build</span>
              <Input value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <label className="flex items-start gap-2.5 text-sm">
              <input type="checkbox" checked={cache} onChange={(e) => setCache(e.target.checked)} className="mt-0.5 size-4 accent-[var(--play)]" />
              <span>
                Copy the shader cache
                <span className="block text-xs text-muted-foreground">Saves a long first start. Several GB.</span>
              </span>
            </label>
          </div>
        )}
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button onClick={() => onGo(beside ? { name: name.trim(), carryCache: cache } : null)} disabled={beside && !name.trim()} className="bg-play text-white hover:bg-play-strong">
            {beside ? "Install beside it" : "Update"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Choice({ on, onClick, icon, title, text }: { on: boolean; onClick: () => void; icon: React.ReactNode; title: string; text: string }) {
  return (
    <button
      role="radio"
      aria-checked={on}
      onClick={onClick}
      className={cn("flex w-full items-start gap-3 rounded-lg border p-4 text-left transition-colors", on ? "border-play/60 bg-play/[0.06]" : "border-border bg-card hover:border-ring")}
    >
      <span className="mt-0.5 text-muted-foreground [&_svg]:size-4">{icon}</span>
      <span>
        <span className="block text-sm font-medium">{title}</span>
        <span className="mt-0.5 block text-xs text-muted-foreground">{text}</span>
      </span>
    </button>
  )
}

/** Known causes for the last run's failure, and a report for an agent. */
export function TroubleshootDialog({ fork, onClose, notify }: { fork: Fork; onClose: () => void; notify: (t: string, bad?: boolean) => void }) {
  const [d, setD] = useState<Diagnosis | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    api
      .diagnose(fork.id)
      .then(setD)
      .catch((e) => setErr(errText(e)))
  }, [fork.id])

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[85vh] gap-4 overflow-y-auto p-6 sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="text-lg">Troubleshoot {fork.name}</DialogTitle>
          <DialogDescription>
            {!d
              ? "Reading the last run's log…"
              : d.findings.length
                ? `${d.findings.length} known ${d.findings.length === 1 ? "cause matches" : "causes match"}, the likeliest first.`
                : d.exitCode
                  ? `The last run ended with code ${d.exitCode}. No known cause matches its log.`
                  : "The last run ended normally and nothing blocks a start."}
          </DialogDescription>
        </DialogHeader>
        {err && <p className="text-sm text-destructive">{err}</p>}
        {!d && !err && <Loader2 className="mx-auto size-5 animate-spin text-muted-foreground" />}
        {d?.findings.map((f) => (
          <section key={f.id} className="rounded-lg border border-border bg-card/60 p-4">
            <h3 className="text-sm font-medium">
              {f.title} <span className="ml-1 font-mono text-xs font-normal text-muted-foreground">{f.id}</span>
            </h3>
            <p className="mt-1 text-sm text-muted-foreground">{f.meaning}</p>
            <ol className="mt-3 list-decimal space-y-1 pl-5 text-sm">
              {f.fixes.map((x) => (
                <li key={x}>{x}</li>
              ))}
            </ol>
            <p className="selectable mt-3 truncate font-mono text-[0.6875rem] text-muted-foreground" title={f.evidence}>
              seen: {f.evidence}
            </p>
            {f.source.startsWith("http") && (
              <button
                onClick={() => api.openLink(f.source).catch((e) => notify(errText(e), true))}
                className="mt-1 inline-flex items-center gap-1 text-xs text-muted-foreground underline underline-offset-2 hover:text-foreground"
              >
                Source <ExternalLink className="size-3" />
              </button>
            )}
          </section>
        ))}
        {d && (
          <div className="rounded-lg border border-border bg-black/30 p-4 text-sm">
            <p>
              Hand it to your agent: the report has the build, PC, mods, known causes and the end of the log, with your Windows user name masked.
            </p>
            <Button
              className="mt-3"
              size="sm"
              onClick={() =>
                navigator.clipboard
                  .writeText(d.report)
                  .then(() => setCopied(true))
                  .catch((e) => notify(errText(e), true))
              }
            >
              {copied ? <Check /> : <Copy />} {copied ? "Copied" : "Copy report for agent"}
            </Button>
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
