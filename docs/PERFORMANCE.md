# Performance

## Where the numbers come from

The builds write frame times to their logs. Mist Launcher reads those logs after each run. It adds nothing to the game, so there is nothing to slow it down. Runs from before you added a build count too, as long as their logs are still there.

| Number | Meaning |
|---|---|
| Average fps | Frames divided by seconds, in play only |
| 1% low | The frame rate of the slowest 1% of frames: how the bad moments feel |
| Stutters | Long frames per 10 minutes of play |
| Loading | From start to the first scene |

Menus, loading and shader building are left out. A build whose log has no frame times shows no data. With frame generation on, check what the build's log counts before comparing it with a run without.

## Comparing builds

**Performance** in the sidebar. "Both modes" shows Series S on the left and Series X on the right. They are never averaged together, because the two modes draw different pictures. Both charts use the same scale.

Runs shorter than two minutes are ignored. "Last 5 runs" gives longer runs more weight.

For a fair comparison, play the same place for at least ten minutes and skip the first run after an update, which builds shaders.

## One build

The Overview tab compares a run with the one before it in the same mode. **Info** shows the resolution, upscaler, memory use, settings and mods of that run, and what changed.

## Getting more out of your PC

The **Tune** tab reads your graphics card, memory, page file and free disk space, on your PC only, and shows:

- **Suggested settings** from that build's own project for a card like yours, each with its reason and a link. You choose which to apply, and Game settings > History has the old ones.
- **This PC**: things the projects' guides say to fix first, such as a page file that is too small.
- **Use the fast graphics card**: Windows' own per-app choice, for laptops with two.

No suggestion is shown when a project's docs don't give one. They are a starting point, not a promise: compare your runs before and after.

General advice, in order of effect: play in Series S, use an upscaler (DLSS or FSR) in a faster mode, lower the resolution, then lower shadows.
