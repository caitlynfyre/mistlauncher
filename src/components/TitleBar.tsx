import { getCurrentWindow } from "@tauri-apps/api/window"
import { Minus, Square, X } from "lucide-react"

const win = () => getCurrentWindow()

export function TitleBar({ running }: { running?: string | null }) {
  return (
    <header
      data-tauri-drag-region
      onDoubleClick={() => win().toggleMaximize()}
      className="relative z-30 flex h-9 shrink-0 items-center border-b border-sidebar-border bg-sidebar pl-3 text-xs text-muted-foreground"
    >
      <img src="/icon.png" alt="" className="pointer-events-none mr-2 size-4" draggable={false} />
      <span data-tauri-drag-region className="font-medium tracking-wide text-foreground/80">
        Mist Launcher
      </span>
      {running && (
        <span data-tauri-drag-region className="ml-3 flex items-center gap-1.5 text-play">
          <span className="pulse-dot size-1.5 rounded-full bg-play" />
          Playing {running}
        </span>
      )}
      <div className="ml-auto flex h-full">
        <button aria-label="Minimize" onClick={() => win().minimize()} className="grid w-11 place-items-center hover:bg-white/5">
          <Minus className="size-3.5" />
        </button>
        <button aria-label="Maximize" onClick={() => win().toggleMaximize()} className="grid w-11 place-items-center hover:bg-white/5">
          <Square className="size-3" />
        </button>
        <button aria-label="Close" onClick={() => win().close()} className="grid w-11 place-items-center hover:bg-[#e81123] hover:text-white">
          <X className="size-4" />
        </button>
      </div>
    </header>
  )
}
