import { useState } from "react"
import { cn } from "@/lib/utils"
import { artUrl, heroPath, hue, initials, type Fork } from "@/lib/api"

/** The fork's icon; else a crop of its hero; else a generated tile in the fork's own hue. */
export function ForkIcon({ fork, className }: { fork: Fork; className?: string }) {
  const [broken, setBroken] = useState<string | null>(null)
  const icon = artUrl(fork.icon)
  const hero = artUrl(heroPath(fork))
  const src = icon && broken !== icon ? icon : hero && broken !== hero ? hero : undefined
  if (src) {
    return (
      <img
        src={src}
        onError={() => setBroken(src)}
        alt=""
        draggable={false}
        className={cn("shrink-0 rounded-md object-cover ring-1 ring-white/10", src === hero && "object-[50%_30%]", className)}
      />
    )
  }
  const h = hue(fork.id)
  return (
    <div
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center rounded-md text-[0.62rem] font-semibold tracking-wide text-white/90 ring-1 ring-white/10",
        className,
      )}
      style={{ background: `linear-gradient(135deg, oklch(0.55 0.16 ${h}), oklch(0.32 0.12 ${(h + 50) % 360}))` }}
    >
      {initials(fork.name)}
    </div>
  )
}

/** Full-bleed hero art: the fork's background or placeholder, or a generated one. */
export function ForkBackdrop({ fork }: { fork: Fork }) {
  const [broken, setBroken] = useState<string | null>(null)
  const src = artUrl(heroPath(fork))
  const h = hue(fork.id)
  return (
    <div key={fork.id + (src ?? "")} className="hero-in absolute inset-0 overflow-hidden">
      {src && broken !== src ? (
        <img src={src} onError={() => setBroken(src)} alt="" draggable={false} className="size-full object-cover object-[50%_28%]" />
      ) : (
        <div
          className="size-full"
          style={{
            background: [
              `radial-gradient(60% 80% at 78% 20%, oklch(0.5 0.17 ${h} / 0.55), transparent 70%)`,
              `radial-gradient(50% 70% at 18% 80%, oklch(0.42 0.14 ${(h + 70) % 360} / 0.45), transparent 70%)`,
              `linear-gradient(160deg, oklch(0.2 0.04 ${h}), #07080a 70%)`,
            ].join(","),
          }}
        />
      )}
      {/* Fade into the page, Steam-style, so the title and controls sit on the art. */}
      <div className="absolute inset-0 bg-gradient-to-t from-background via-background/40 to-transparent" />
      <div className="absolute inset-y-0 left-0 w-2/3 bg-gradient-to-r from-background/75 via-background/25 to-transparent" />
    </div>
  )
}
