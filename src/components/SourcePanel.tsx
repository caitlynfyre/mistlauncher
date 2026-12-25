import { useEffect, useState } from "react"
import { open as pickDir } from "@tauri-apps/plugin-dialog"
import { FolderOpen, GitBranch, Loader2, RotateCcw, Search, Undo2 } from "lucide-react"
import { api, errText, fmtAgo, type Fork, type Library, type Source } from "@/lib/api"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

const empty: Source = { repo: "", remote: "origin", track: "branch", branch: "", build: "cargo build --release", artifact: "", dest: "" }

/** Update mode for one fork: where its exe comes from, its status, and editing it. */
export function SourcePanel({
  fork,
  busy,
  onLib,
  notify,
  onOpen,
}: {
  fork: Fork
  busy: boolean
  onLib: (l: Library) => void
  notify: (t: string, bad?: boolean) => void
  onOpen: (p: string) => void
}) {
  const src = fork.source
  const release = src?.track === "release"
  const [edit, setEdit] = useState<Source | null>(null)
  const [checking, setChecking] = useState(false)
  const [address, setAddress] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  useEffect(() => {
    setAddress(null)
    setEdit(null)
  }, [fork.id])

  const saveAddress = async () => {
    if (!address?.trim() || saving) return
    setSaving(true)
    try {
      const l = await api.setAddress(fork.id, address.trim())
      onLib(l)
      setAddress(null)
      const s = l.forks.find((f) => f.id === fork.id)?.source
      notify(s?.available ? `Address changed. Update available: ${s.available}` : "Address changed. Up to date")
    } catch (e) {
      notify(errText(e), true)
    }
    setSaving(false)
  }

  const check = async () => {
    setChecking(true)
    try {
      const l = await api.checkUpdates()
      onLib(l)
      const s = l.forks.find((f) => f.id === fork.id)?.source
      notify(s?.lastError ? s.lastError : s?.available ? `Update available: ${s.available}` : "Up to date", !!s?.lastError)
    } catch (e) {
      notify(errText(e), true)
    }
    setChecking(false)
  }

  const save = async () => {
    try {
      onLib(await api.setSource(fork.id, edit))
      setEdit(null)
    } catch (e) {
      notify(errText(e), true)
    }
  }

  const detect = async () => {
    const s = await api.detectSource(fork.id)
    if (s) setEdit(s)
    else notify("No git repo with a remote found for this build. Choose the source folder by hand.", true)
  }

  return (
    <section className="rise rounded-xl border border-border bg-card/60 p-5">
      <div className="mb-3 flex items-center gap-2">
        <h2 className="text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">Updates</h2>
        <div className="ml-auto flex gap-1">
          {src && !edit && (
            <Button size="sm" variant="ghost" onClick={check} disabled={checking}>
              {checking ? <Loader2 className="animate-spin" /> : <Search />} Check now
            </Button>
          )}
          {src?.previous && !edit && (
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={async () => {
                try {
                  notify(await api.rollback(fork.id))
                  onLib(await api.library())
                } catch (e) {
                  notify(errText(e), true)
                }
              }}
            >
              <Undo2 /> Roll back
            </Button>
          )}
          {release && address === null && (
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => setAddress(src!.repo)}>
              <GitBranch /> Edit address
            </Button>
          )}
          {!edit && src?.track !== "release" && (
            <Button size="sm" variant="ghost" onClick={() => setEdit(src ?? { ...empty })}>
              <GitBranch /> {src ? "Edit" : "Link a repo"}
            </Button>
          )}
        </div>
      </div>

      {release && address !== null ? (
        <form
          className="space-y-3"
          onSubmit={(e) => {
            e.preventDefault()
            void saveAddress()
          }}
        >
          <Field label="Project page to get updates from">
            <Input value={address} onChange={(e) => setAddress(e.target.value)} placeholder="https://github.com/owner/project" className="font-mono text-xs" autoFocus />
          </Field>
          <p className="text-xs text-muted-foreground">
            GitHub, or a site that runs Forgejo or Gitea. Updates are programs that run on your PC: only use an address you trust.
          </p>
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" size="sm" onClick={() => setAddress(null)}>
              Cancel
            </Button>
            <Button type="submit" size="sm" disabled={!address.trim() || saving || busy}>
              {saving && <Loader2 className="animate-spin" />} Save
            </Button>
          </div>
        </form>
      ) : edit ? (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Source folder (git clone)" wide>
            <div className="flex gap-1.5">
              <Input value={edit.repo} onChange={(e) => setEdit({ ...edit, repo: e.target.value })} className="font-mono text-xs" />
              <Button
                variant="outline"
                size="icon"
                aria-label="Choose folder"
                onClick={async () => {
                  const p = await pickDir({ directory: true, title: "The build's source repo" })
                  if (typeof p === "string") setEdit({ ...edit, repo: p })
                }}
              >
                <FolderOpen />
              </Button>
            </div>
          </Field>
          <Field label="Follow">
            <div className="flex rounded-md border border-border p-0.5 text-sm">
              {(["branch", "tag"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => setEdit({ ...edit, track: t })}
                  className={`flex-1 rounded px-2 py-1 ${edit.track === t ? "bg-secondary text-foreground" : "text-muted-foreground"}`}
                >
                  {t === "branch" ? "A branch (keeps my commits on top)" : "Newest release tag"}
                </button>
              ))}
            </div>
          </Field>
          <Field label={edit.track === "branch" ? "Remote branch (empty = default)" : "Remote"}>
            {edit.track === "branch" ? (
              <Input value={edit.branch} placeholder="main" onChange={(e) => setEdit({ ...edit, branch: e.target.value })} />
            ) : (
              <Input value={edit.remote} onChange={(e) => setEdit({ ...edit, remote: e.target.value })} />
            )}
          </Field>
          <Field label="Build command" wide>
            <Input value={edit.build} onChange={(e) => setEdit({ ...edit, build: e.target.value })} className="font-mono text-xs" />
          </Field>
          <Field label="Built file (in the repo)">
            <Input value={edit.artifact} onChange={(e) => setEdit({ ...edit, artifact: e.target.value })} className="font-mono text-xs" />
          </Field>
          <Field label="Goes to (in the build)">
            <Input value={edit.dest} onChange={(e) => setEdit({ ...edit, dest: e.target.value })} className="font-mono text-xs" />
          </Field>
          <div className="flex gap-2 sm:col-span-2">
            <Button variant="ghost" size="sm" onClick={detect}>
              <RotateCcw /> Detect
            </Button>
            {src && (
              <Button
                variant="ghost"
                size="sm"
                className="text-destructive"
                onClick={async () => {
                  onLib(await api.setSource(fork.id, null))
                  setEdit(null)
                }}
              >
                Unlink
              </Button>
            )}
            <div className="ml-auto flex gap-2">
              <Button variant="ghost" size="sm" onClick={() => setEdit(null)}>
                Cancel
              </Button>
              <Button size="sm" onClick={save} disabled={!edit.repo || !edit.build || !edit.artifact || !edit.dest}>
                Save
              </Button>
            </div>
          </div>
        </div>
      ) : src ? (
        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[auto_1fr]">
          <dt className="text-muted-foreground">{release ? "Project" : "Source"}</dt>
          <dd className="flex items-center gap-2">
            <span className="selectable font-mono text-xs">{src.repo}</span>
            {!release && (
              <button aria-label="Open source folder" onClick={() => onOpen(src.repo)} className="text-muted-foreground hover:text-foreground">
                <FolderOpen className="size-3.5" />
              </button>
            )}
          </dd>
          <dt className="text-muted-foreground">Follows</dt>
          <dd>{release ? `its release downloads; ${src.branch} installed` : src.track === "tag" ? "the newest release tag" : `${src.remote}/${src.branch || "default branch"}, your commits kept on top`}</dd>
          <dt className="text-muted-foreground">Status</dt>
          <dd className={src.lastError ? "text-destructive" : src.available ? "text-[#8fd6ff]" : ""}>
            {src.lastError ? src.lastError : fork.pinned ? "Kept at this version" : src.available ? `Update available: ${src.available}` : src.lastCheck ? "Up to date" : "Not checked yet"}
            <span className="ml-2 text-xs text-muted-foreground">checked {fmtAgo(src.lastCheck).toLowerCase()}</span>
          </dd>
          <dt className="text-muted-foreground">{release ? "File" : "Build"}</dt>
          <dd className="font-mono text-xs">
            {release ? src.artifact : `${src.build} → ${src.dest}`}
          </dd>
        </dl>
      ) : (
        <p className="text-sm text-muted-foreground">
          Not linked to a git repo{fork.family === "gimzzy" ? " (this build came from a zip)" : ""}. Link its source to get an Update button when there's new code.
        </p>
      )}
    </section>
  )
}

function Field({ label, wide, children }: { label: string; wide?: boolean; children: React.ReactNode }) {
  return (
    <div className={`space-y-1.5 ${wide ? "sm:col-span-2" : ""}`}>
      <Label className="text-xs text-muted-foreground">{label}</Label>
      {children}
    </div>
  )
}
