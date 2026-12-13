import { cn } from "@/lib/utils"

/** The visual part of an on/off switch. The parent button carries role="switch" and aria-checked.
 *  The knob is laid out by flex inside the padded track, so inherited text alignment can't move it. */
export function SwitchTrack({ on }: { on: boolean }) {
  return (
    <span
      aria-hidden
      className={cn("flex h-5 w-9 shrink-0 items-center justify-start rounded-full p-0.5 transition-colors", on ? "bg-play" : "bg-input")}
    >
      <span className={cn("block size-4 shrink-0 rounded-full bg-white shadow transition-transform", on ? "translate-x-4" : "translate-x-0")} />
    </span>
  )
}
