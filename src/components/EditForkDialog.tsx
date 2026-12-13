import { useEffect, useState } from "react"
import { ImageIcon, RotateCcw, Shuffle } from "lucide-react"
import { artUrl, type Fork } from "@/lib/api"
import { ForkBackdrop, ForkIcon } from "@/components/Art"
import { Button } from "@/components/ui/button"
import { SwitchTrack } from "@/components/ui/switch-track"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

export function EditForkDialog({
  fork,
  onOpenChange,
  onSave,
  onArt,
  onResetArt,
  onShuffle,
}: {
  fork: Fork | null
  onOpenChange: (o: boolean) => void
  onSave: (f: Fork) => Promise<void>
  onArt: (f: Fork, kind: "icon" | "background") => void
  onResetArt: (f: Fork, kind: "icon" | "background") => void
  onShuffle: (f: Fork) => void
}) {
  const [draft, setDraft] = useState<Fork | null>(fork)
  useEffect(() => setDraft(fork), [fork])
  if (!draft || !fork) return null
  const larp = fork.family === "larp" || fork.family === "gimzzy" || fork.family === "dilih" || fork.family === "vodka"

  return (
    <Dialog open={!!fork} onOpenChange={onOpenChange}>
      <DialogContent className="gap-5 overflow-hidden p-0 sm:max-w-lg">
        <div className="relative h-36">
          {/* Live art preview (uses the stored art, which updates as soon as it is picked). */}
          <ForkBackdrop fork={fork} />
          <div className="absolute bottom-3 left-5 flex items-end gap-3">
            <ForkIcon fork={fork} className="size-14 text-base shadow-lg" />
          </div>
          {!fork.background && (
            <Button size="sm" variant="secondary" className="absolute right-4 bottom-3 bg-black/50 backdrop-blur" onClick={() => onShuffle(fork)}>
              <Shuffle /> Shuffle hero
            </Button>
          )}
        </div>
        <div className="space-y-5 px-6">
          <DialogHeader>
            <DialogTitle className="text-lg">Properties</DialogTitle>
          </DialogHeader>
          <div className="space-y-1.5">
            <Label htmlFor="fork-name">Name in the library</Label>
            <Input id="fork-name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} autoFocus />
          </div>
          <div className="grid grid-cols-2 gap-3">
            <ArtSlot label="Background" set={!!artUrl(fork.background)} onPick={() => onArt(fork, "background")} onReset={() => onResetArt(fork, "background")} hint="Wide image, 1920×620 or larger" />
            <ArtSlot label="Icon" set={!!artUrl(fork.icon)} onPick={() => onArt(fork, "icon")} onReset={() => onResetArt(fork, "icon")} hint="Square image" />
          </div>
          {larp && (
            <Toggle
              label="Play the intro video"
              text="Off skips straight to the game, as the scripts do by default."
              on={draft.intro}
              onChange={(v) => setDraft({ ...draft, intro: v })}
            />
          )}
          <Toggle
            label="Keep this build's save separate"
            text="Auto-sync leaves it alone: it neither gives nor takes saves."
            on={draft.saveSeparate}
            onChange={(v) => setDraft({ ...draft, saveSeparate: v })}
          />
          <Toggle
            label="Keep at this version"
            text="Update checks skip it. Set by itself when you install an update as a new build."
            on={!!draft.pinned}
            onChange={(v) => setDraft({ ...draft, pinned: v })}
          />
          <Toggle label="Favourite" text="Pinned at the top of the library." on={draft.favorite} onChange={(v) => setDraft({ ...draft, favorite: v })} />
        </div>
        <DialogFooter className="mt-1 border-t border-border bg-black/20 px-6 py-4">
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            onClick={async () => {
              await onSave(draft)
              onOpenChange(false)
            }}
          >
            Save
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function ArtSlot({ label, set, onPick, onReset, hint }: { label: string; set: boolean; onPick: () => void; onReset: () => void; hint: string }) {
  return (
    <div className="rounded-lg border border-border bg-card p-3">
      <div className="mb-2 text-sm font-medium">{label}</div>
      <div className="flex gap-1.5">
        <Button size="sm" variant="secondary" onClick={onPick}>
          <ImageIcon /> Choose…
        </Button>
        {set && (
          <Button size="sm" variant="ghost" onClick={onReset} aria-label={`Reset ${label}`}>
            <RotateCcw />
          </Button>
        )}
      </div>
      <p className="mt-2 text-[0.6875rem] text-muted-foreground">{hint}</p>
    </div>
  )
}

function Toggle({ label, text, on, onChange }: { label: string; text: string; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button role="switch" aria-checked={on} onClick={() => onChange(!on)} className="flex w-full items-center gap-4 text-left">
      <span className="flex-1">
        <span className="block text-sm font-medium">{label}</span>
        <span className="block text-xs text-muted-foreground">{text}</span>
      </span>
      <SwitchTrack on={on} />
    </button>
  )
}
