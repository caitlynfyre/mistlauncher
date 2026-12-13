# How saves work

Every build keeps its own save folder. Mist Launcher keeps them in step, so you can switch builds and carry on.

## Auto-sync

When you press Play, the launcher looks for the newest save in your library. If another build has a newer one, it is copied in before the game starts. Only the save is copied; each build keeps its own graphics and game settings.

If two builds were both played since they last matched, there is no safe guess, so you are asked which one to use. The other is backed up.

Switch it off in Settings > **Auto-sync saves**.

## Keeping one build out

Pencil button > Properties > **Keep this build's save separate**. It then neither gives nor takes saves. Useful when testing a new version whose saves an older build might not read.

## The Saves tab

- **Newest save**: which build has it, with a button to give it to all the others.
- **Every save folder**: how far behind each one is. **Get newest** updates one; the **…** menu copies between two builds you pick.
- **Backups**: made before anything is replaced. **Restore** puts one back, and backs up what it replaces first.

20 backups are kept for each save folder; change that in Settings.

## Where they are

| What | Where |
|---|---|
| A build's saves | Overview > Build details > Saves & settings |
| Backups | `data\save-backups` beside `MistLauncher.exe` |

Close the game before you touch these folders yourself, and copy them first.

## Good to know

- "Newest" goes by the time the files were written. Editing or copying save files by hand can make an old save look new.
- A warning such as "has no manifest" means a save slot looks incomplete. Restore a backup if the game won't load it.
- Moving to an older version can fail if the newer one changed the save format. Restore the backup from before, and keep that build separate.
