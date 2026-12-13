import { useMemo, useState } from "react"
import { Activity, FolderOpen, HardDriveDownload, ImageIcon, Pencil, Play, Plus, Search, Settings2, Star, StarOff, Trash2 } from "lucide-react"
import { cn } from "@/lib/utils"
import { type Fork } from "@/lib/api"
import { ForkIcon } from "@/components/Art"
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu"

type Props = {
  forks: Fork[]
  selected?: string | null
  runningId?: string | null
  onSelect: (id: string) => void
  onAdd: () => void
  onPlay: (f: Fork) => void
  onEdit: (f: Fork) => void
  onArt: (f: Fork, kind: "icon" | "background") => void
  onFavorite: (f: Fork) => void
  onOpen: (f: Fork) => void
  onRemove: (f: Fork) => void
  view: View
  onView: (v: View) => void
}

export type View = "library" | "saves" | "performance" | "settings"

export function Sidebar(p: Props) {
  const [q, setQ] = useState("")
  const { favs, rest } = useMemo(() => {
    const ql = q.trim().toLowerCase()
    const list = p.forks
      .filter((f) => !ql || f.name.toLowerCase().includes(ql) || (f.version ?? "").toLowerCase().includes(ql))
      .sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0) || a.name.localeCompare(b.name))
    return { favs: list.filter((f) => f.favorite), rest: list.filter((f) => !f.favorite) }
  }, [p.forks, q])

  const row = (f: Fork) => {
    const active = p.view === "library" && f.id === p.selected
    const running = f.id === p.runningId
    return (
      <ContextMenu key={f.id}>
        <ContextMenuTrigger
          render={
            <button
              onClick={() => p.onSelect(f.id)}
              onDoubleClick={() => p.onPlay(f)}
              className={cn(
                "group flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left text-[0.8125rem] transition-colors",
                active ? "bg-sidebar-accent text-foreground" : "text-sidebar-foreground hover:bg-white/[0.035] hover:text-foreground",
              )}
            />
          }
        >
          <ForkIcon fork={f} className="size-6" />
          <span className="min-w-0 flex-1 truncate">{f.name}</span>
          {running ? (
            <span className="pulse-dot size-1.5 shrink-0 rounded-full bg-play" aria-label="running" />
          ) : (
            f.source?.available && <span className="size-1.5 shrink-0 rounded-full bg-[#8fd6ff]" aria-label="update available" />
          )}
        </ContextMenuTrigger>
        <ContextMenuContent className="w-52">
          <ContextMenuItem onClick={() => p.onPlay(f)} disabled={!!p.runningId}>
            <Play /> Play {f.modes.find((m) => m.id === f.defaultMode)?.label}
          </ContextMenuItem>
          <ContextMenuSeparator />
          <ContextMenuItem onClick={() => p.onEdit(f)}>
            <Pencil /> Rename & properties
          </ContextMenuItem>
          <ContextMenuItem onClick={() => p.onArt(f, "icon")}>
            <ImageIcon /> Change icon…
          </ContextMenuItem>
          <ContextMenuItem onClick={() => p.onArt(f, "background")}>
            <ImageIcon /> Change background…
          </ContextMenuItem>
          <ContextMenuItem onClick={() => p.onFavorite(f)}>
            {f.favorite ? <StarOff /> : <Star />} {f.favorite ? "Remove from favourites" : "Add to favourites"}
          </ContextMenuItem>
          <ContextMenuItem onClick={() => p.onOpen(f)}>
            <FolderOpen /> Open folder
          </ContextMenuItem>
          <ContextMenuSeparator />
          <ContextMenuItem variant="destructive" onClick={() => p.onRemove(f)} disabled={f.id === p.runningId}>
            <Trash2 /> Remove from library
          </ContextMenuItem>
        </ContextMenuContent>
      </ContextMenu>
    )
  }

  return (
    <aside className="flex w-64 shrink-0 flex-col border-r border-sidebar-border bg-sidebar">
      <div className="p-2.5 pb-1.5">
        <label className="flex h-8 items-center gap-2 rounded-md border border-sidebar-border bg-black/30 px-2.5 text-muted-foreground focus-within:border-ring">
          <Search className="size-3.5 shrink-0" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Search builds"
            className="min-w-0 flex-1 bg-transparent text-[0.8125rem] text-foreground outline-none placeholder:text-muted-foreground/70"
          />
        </label>
      </div>
      <nav className="min-h-0 flex-1 overflow-y-auto px-2.5 pb-2">
        {favs.length > 0 && (
          <>
            <Heading>Favourites</Heading>
            {favs.map(row)}
          </>
        )}
        <Heading>
          {favs.length ? "All builds" : "Library"} <span className="text-muted-foreground/60">({rest.length + favs.length})</span>
        </Heading>
        {rest.map(row)}
        {p.forks.length > 0 && favs.length + rest.length === 0 && (
          <p className="px-2 py-3 text-xs text-muted-foreground">No build matches “{q}”.</p>
        )}
      </nav>
      <div className="space-y-0.5 border-t border-sidebar-border p-2.5">
        <NavButton onClick={p.onAdd}>
          <Plus className="size-4" /> Add a build
        </NavButton>
        <NavButton active={p.view === "saves"} onClick={() => p.onView("saves")}>
          <HardDriveDownload className="size-4" /> Saves
        </NavButton>
        <NavButton active={p.view === "performance"} onClick={() => p.onView("performance")}>
          <Activity className="size-4" /> Performance
        </NavButton>
        <NavButton active={p.view === "settings"} onClick={() => p.onView("settings")}>
          <Settings2 className="size-4" /> Settings
        </NavButton>
      </div>
    </aside>
  )
}

function NavButton({ active, onClick, children }: { active?: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-8 w-full items-center gap-2 rounded-md px-2 text-[0.8125rem] transition-colors",
        active ? "bg-sidebar-accent text-foreground" : "text-sidebar-foreground hover:bg-white/[0.04] hover:text-foreground",
      )}
    >
      {children}
    </button>
  )
}

function Heading({ children }: { children: React.ReactNode }) {
  return (
    <div className="px-2 pt-3 pb-1 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
      {children}
    </div>
  )
}
