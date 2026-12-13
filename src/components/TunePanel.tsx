import { useCallback, useEffect, useState } from "react"
import { Check, CircleAlert, Copy, Cpu, Download, ExternalLink, Info, Loader2, Stethoscope } from "lucide-react"
import { cn } from "@/lib/utils"
import { api, errText, type Fork, type Tune } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { SwitchTrack } from "@/components/ui/switch-track"

/** What this PC has, what the build's own project suggests for it, and what the build still needs. */
export function TunePanel({
  fork,
  busy,
  onMode,
  onTroubleshoot,
  notify,
}: {
  fork: Fork
  busy: boolean
  onMode: (m: string) => void
  onTroubleshoot: () => void
  notify: (t: string, bad?: boolean) => void
}) {
  const [t, setT] = useState<Tune | null>(null)
  const [skip, setSkip] = useState<string[]>([])
  const [working, setWorking] = useState(false)

  const load = useCallback(() => {
    api
      .tune(fork.id)
      .then(setT)
      .catch((e) => notify(errText(e), true))
  }, [fork.id, notify])
  // Read again after a run, an update or a mode change.
  useEffect(load, [load, busy, fork.defaultMode])

  if (!t)
    return (
      <div className="grid h-40 place-items-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    )

  const a = t.advice
  const hw = a.hardware
  const key = (s: { file: string; key: string }) => `${s.file}:${s.key}`
  const chosen = a.settings.filter((s) => !skip.includes(key(s)))
  const mode = a.mode ? fork.modes.find((m) => m.id === a.mode) : undefined

  const apply = async () => {
    setWorking(true)
    try {
      for (const file of new Set(chosen.map((s) => s.file)))
        await api.iniWrite(
          fork.id,
          file,
          chosen.filter((s) => s.file === file).map((s) => ({ line: s.line, key: s.key, value: s.value })),
        )
      if (mode) onMode(mode.id)
      notify("Settings applied. The old ones are under Game settings, History.")
    } catch (e) {
      notify(errText(e), true)
    }
    setWorking(false)
    load()
  }

  const link = (url: string) => api.openLink(url).catch((e) => notify(errText(e), true))

  return (
    <div className="grid gap-6 px-8 py-6 xl:grid-cols-2">
      <Card title="Suggested settings">
        {a.label && a.source ? (
          <>
            <p className="text-sm text-muted-foreground">
              {a.note ?? "The project's docs have no settings for this card."}{" "}
              <button onClick={() => link(a.source!)} className="inline-flex items-center gap-1 text-foreground/80 underline underline-offset-2 hover:text-foreground">
                From {a.label}'s docs <ExternalLink className="size-3" />
              </button>
            </p>
            {mode && (
              <p className="mt-3 text-sm">
                Play in <b className="font-medium">{mode.label}</b> on this card.
              </p>
            )}
            {a.settings.length > 0 && (
              <ul className="mt-3 divide-y divide-border/70 rounded-lg border border-border">
                {a.settings.map((s) => {
                  const on = !skip.includes(key(s))
                  return (
                    <li key={key(s)}>
                      <label className="flex items-start gap-3 px-4 py-2.5 text-sm">
                        <input
                          type="checkbox"
                          checked={on}
                          onChange={() => setSkip((p) => (on ? [...p, key(s)] : p.filter((x) => x !== key(s))))}
                          className="mt-0.5 size-4 accent-[var(--play)]"
                        />
                        <span className="min-w-0 flex-1">
                          <span className="block">
                            {s.title}: <span className="font-mono text-xs text-muted-foreground">{s.current || "not set"}</span> →{" "}
                            <span className="font-mono text-xs">{s.value}</span>
                          </span>
                          <span className="block text-xs text-muted-foreground">{s.why}</span>
                        </span>
                      </label>
                    </li>
                  )
                })}
              </ul>
            )}
            {mode || a.settings.length > 0 ? (
              <Button className="mt-4" size="sm" onClick={apply} disabled={busy || working || (!mode && !chosen.length)}>
                {working ? <Loader2 className="animate-spin" /> : <Check />} Apply
              </Button>
            ) : (
              <p className="mt-3 flex items-center gap-2 text-sm">
                <Check className="size-4 text-play" /> This build already uses them.
              </p>
            )}
          </>
        ) : (
          <p className="text-sm text-muted-foreground">The launcher has no settings from this build's project. Its own README is the place to look.</p>
        )}
      </Card>

      <Card title="Runtime files">
        {t.missing.length === 0 ? (
          <p className="flex items-center gap-2 text-sm">
            <Check className="size-4 text-play" /> Nothing the launcher checks for is missing.
          </p>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">Missing. Without them the game may not start, or frame generation and upscaling stay off:</p>
            <ul className="mt-2 space-y-0.5 font-mono text-xs text-warn">
              {t.missing.map((m) => (
                <li key={m}>{m}</li>
              ))}
            </ul>
          </>
        )}
        <Button
          className="mt-4"
          size="sm"
          variant={t.missing.length ? "default" : "secondary"}
          disabled={busy}
          onClick={() => api.getRuntimes(fork.id).catch((e) => notify(errText(e), true))}
        >
          <Download /> Get runtime files
        </Button>
        <p className="mt-2 text-xs text-muted-foreground">From the build's own project: its download script, or its latest release.</p>
      </Card>

      <Card title="This PC">
        <p className="flex items-start gap-2.5 text-sm">
          <Cpu className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
          <span>
            {hw.gpus.map((g) => `${g.name} (${g.vramGb.toFixed(0)} GB)`).join(", ") || "No graphics card found"}
            <span className="block text-xs text-muted-foreground">
              {hw.cpu}, {hw.threads} threads · {hw.ramGb.toFixed(0)} GB RAM + {hw.pagefileGb.toFixed(0)} GB page file · {hw.windows}
            </span>
          </span>
        </p>
        <ul className="mt-4 space-y-3">
          {a.checks.map((c) => (
            <li key={c.id} className="flex items-start gap-2.5 text-sm">
              {c.status === "ok" ? (
                <Check className="mt-0.5 size-4 shrink-0 text-play" />
              ) : c.status === "warn" ? (
                <CircleAlert className="mt-0.5 size-4 shrink-0 text-warn" />
              ) : (
                <Info className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
              )}
              <div className="min-w-0 flex-1">
                {c.title}
                <span className="block text-xs text-muted-foreground">{c.text}</span>
                {c.command && (
                  <span className="mt-1 flex items-center gap-2">
                    <code className="selectable min-w-0 flex-1 truncate rounded bg-black/40 px-2 py-1 text-[0.6875rem]">{c.command}</code>
                    <button aria-label="Copy command" onClick={() => navigator.clipboard.writeText(c.command!)} className="text-muted-foreground hover:text-foreground">
                      <Copy className="size-3.5" />
                    </button>
                  </span>
                )}
                {c.source && (
                  <button onClick={() => link(c.source!)} className="text-xs text-muted-foreground underline underline-offset-2 hover:text-foreground">
                    Source
                  </button>
                )}
              </div>
            </li>
          ))}
        </ul>
        {a.exe && (
          <button
            role="switch"
            aria-checked={a.fastGpu}
            onClick={() =>
              api
                .setFastGpu(fork.id, !a.fastGpu)
                .then(load)
                .catch((e) => notify(errText(e), true))
            }
            className={cn("mt-4 flex w-full items-center gap-4 border-t border-border pt-4 text-left")}
          >
            <span className="flex-1">
              <span className="block text-sm font-medium">Use the fast graphics card</span>
              <span className="block text-xs text-muted-foreground">Windows' own per-app choice, for this build only. Matters on laptops with two.</span>
            </span>
            <SwitchTrack on={a.fastGpu} />
          </button>
        )}
      </Card>

      <Card title="Something wrong?">
        <p className="text-sm text-muted-foreground">
          The launcher reads the last run's log and crash list, names the known cause and its fix, and writes a report your agent can work from.
        </p>
        <Button className="mt-4" size="sm" variant="secondary" onClick={onTroubleshoot}>
          <Stethoscope /> Troubleshoot
        </Button>
      </Card>
    </div>
  )
}

function Card({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="rise min-w-0 rounded-xl border border-border bg-card/60 p-5">
      <h2 className="mb-3 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">{title}</h2>
      {children}
    </section>
  )
}
