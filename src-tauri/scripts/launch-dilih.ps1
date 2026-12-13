# Mist Launcher: native start for larp-dilih. Does what larp-launcher.exe's Play does, without its window.
#
#   1. asks larp-launcher.exe what Play would start (--print-env: the arguments, the LARP_* variables, the
#      settings.ini values), so DILIH's own defaults, and anything set in its launcher (launcher.ini), apply;
#   2. writes those settings.ini values like Play does (a value already there is the same value: no change);
#   3. prepares the shaders (larp precompile --if-needed --progress): about 3 s when nothing changed;
#   4. starts bin\larp.exe with them, at the launcher's priority, and waits. Output goes to logs\play.log
#      (a copy kept as logs\play-<stamp>.log).
#
# Nothing here changes a DILIH default. -SeriesS / -Intro are Mist Launcher's per-build picks.
param([switch]$Intro, [switch]$SeriesS)
$ErrorActionPreference = 'Stop'
trap { Write-Host "launch-dilih.ps1 failed: $($_.Exception.Message)`n$($_.ScriptStackTrace)" -ForegroundColor Red; exit 1 }
$bin = $PSScriptRoot
$here = Split-Path -Parent $bin
$larp = Join-Path $bin 'larp.exe'
$launcher = Join-Path $here 'larp-launcher.exe'
if (-not (Test-Path -LiteralPath $larp)) { throw 'bin\larp.exe is missing' }

# The game's folder: game-dir.txt (configure.cmd) or options.ini's game_dir.
$gameDir = $null
$gf = Join-Path $here 'game-dir.txt'
if (Test-Path $gf) { $gameDir = (Get-Content $gf -TotalCount 1).Trim() }
$oi = Join-Path $here 'options.ini'
if (-not $gameDir -and (Test-Path $oi)) {
    foreach ($l in Get-Content $oi) { if ($l -match '^\s*game_dir\s*=\s*(.+?)\s*$') { $gameDir = $Matches[1] } }
}
if (-not $gameDir) { throw 'no game folder: run configure.cmd (game-dir.txt)' }
$title = Join-Path $gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title)) { throw "no game at ${title}: run configure.cmd again" }

$logs = Join-Path $here 'logs'
$dataDir = Join-Path $here 'data'
New-Item -ItemType Directory -Force $logs, (Join-Path $here 'cache'), $dataDir | Out-Null

# 1. What Play would start.
$printed = @()
if (Test-Path -LiteralPath $launcher) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("dilih-env-{0}.txt" -f $PID)
    $pe = Start-Process -FilePath $launcher -ArgumentList '--print-env' -RedirectStandardOutput $tmp `
        -RedirectStandardError "$tmp.err" -PassThru -WindowStyle Hidden
    if (-not $pe.WaitForExit(30000)) { try { $pe.Kill() } catch {} }
    if (Test-Path $tmp) { $printed = @(Get-Content $tmp -Encoding UTF8) }
    Remove-Item $tmp, "$tmp.err" -ErrorAction SilentlyContinue
}
$argLine = $printed | Where-Object { $_ -like '> *' } | Select-Object -First 1
$cons = if ($SeriesS) { 'series-s' } else { 'series-x' }
if ($argLine) {
    $argStr = ($argLine -replace '^>\s*"[^"]*larp\.exe"\s*', '').Trim()
    $argStr = $argStr.Replace('run ""', "run `"$title`"")
    $argStr = $argStr -replace '--console\s+\S+', "--console $cons"
    if ($Intro) { $argStr = $argStr.Replace(' -skipToIIS', '') }
    Write-Host "settings: DILIH launcher defaults (larp-launcher.exe --print-env)"
} else {
    Write-Warning 'larp-launcher.exe --print-env gave nothing: starting with the plain defaults'
    $argStr = "run `"$title`" --console $cons --execute --"
    if (-not $Intro) { $argStr += ' -skipToIIS' }
}

# Variables: only the ones Play sets, none taken over from the shell this is started in.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$section = ''
$settings = [ordered]@{}
$own = @{}
foreach ($l in $printed) {
    if ($l -like '> *') { continue }
    if ($l -match '^#\s*(.+settings\.ini)\s*$') { $section = 'settings'; continue }
    if ($l -match "^#\s*the launcher's own") { $section = 'own'; continue }
    if ($l -match '^#') { $section = 'other'; continue }
    if ($section -eq '' -and $l -match '^(LARP_[A-Z0-9_]+)=(.*)$') {
        Set-Item "env:$($Matches[1])" $Matches[2]
    } elseif ($section -eq 'settings' -and $l -match '^([a-z0-9_]+)\s*=\s*(.*?)\s*$') {
        $settings[$Matches[1]] = $Matches[2]   # (the multi-key "a, b, c = default, ..." line has commas in the key: skipped)
    } elseif ($section -eq 'own' -and $l -match '^([a-z0-9_]+)\s*=\s*(.*?)\s*$') {
        $own[$Matches[1]] = $Matches[2]
    }
}
if (-not $env:LARP_CACHE_DIR) { $env:LARP_CACHE_DIR = Join-Path $here 'cache' }
if (-not $env:LARP_DATA_DIR) { $env:LARP_DATA_DIR = $dataDir }
if (-not $env:LARP_DLSS_PATH) { $env:LARP_DLSS_PATH = Join-Path $bin 'dlss' }
if (-not $env:LARP_FSR_PATH) { $env:LARP_FSR_PATH = Join-Path $bin 'fsr' }
# larp's own extra logs next to the package's, where Mist Launcher reads them (the launcher keeps them in AppData).
$env:LARP_LOG_DIR = $logs
# The launcher's "Window: borderless" moves and strips the game's window; larp can start borderless itself.
if ($own['window'] -eq 'borderless' -and -not $env:LARP_DISPLAY_MODE) { $env:LARP_DISPLAY_MODE = 'borderless' }

# 2. settings.ini: what Play writes. Existing keys are rewritten in place (comments stay).
$si = Join-Path $env:LARP_DATA_DIR '7952987A\settings.ini'
if ($settings.Count) {
    New-Item -ItemType Directory -Force (Split-Path $si) | Out-Null
    $text = if (Test-Path $si) { [IO.File]::ReadAllText($si) } else { "[picture]`r`n" }
    $changed = 0
    foreach ($k in $settings.Keys) {
        $re = [regex]('(?m)^(' + [regex]::Escape($k) + '\s*=\s*)(.*?)\s*$')
        $m = $re.Match($text)
        if ($m.Success) {
            if ($m.Groups[2].Value -ne $settings[$k]) {
                $text = $re.Replace($text, { param($x) $x.Groups[1].Value + $settings[$k] }, 1); $changed++
            }
        } else {
            $text = $text.TrimEnd() + "`r`n$k = $($settings[$k])`r`n"; $changed++
        }
    }
    if ($changed -or -not (Test-Path $si)) {
        [IO.File]::WriteAllText($si, $text, (New-Object Text.UTF8Encoding $false))
        Write-Host "settings.ini: $changed value(s) set from the launcher's defaults"
    }
}

if ($env:DILIH_DRYRUN) { Write-Host "dry run: larp.exe $argStr"; exit 0 }

# 3. Shaders, before the game: nothing to do answers in a few seconds.
$prep = if ($settings.Contains('prepare_shaders')) { $settings['prepare_shaders'] } else { 'auto' }
if ($prep -ne 'off') {
    $files = @($title)
    foreach ($n in 'shaders.rpf', 'XboxBvhBuilder.dll', 'amd_fidelityfx_upscaler_xbox.dll') {
        $f = Join-Path $gameDir $n
        if (Test-Path -LiteralPath $f) { $files += $f }
    }
    $pa = @('precompile', '--progress')
    if ($prep -ne 'on') { $pa += '--if-needed' }
    $pa += ($files | ForEach-Object { "`"$_`"" })
    Write-Host "preparing shaders ($prep)..."
    $plog = Join-Path $logs 'precompile.log'
    $pp = Start-Process -FilePath $larp -ArgumentList $pa -NoNewWindow -PassThru -RedirectStandardOutput $plog -RedirectStandardError "$plog.err"
    $null = $pp.Handle
    $shown = ''
    while (-not $pp.HasExited) {
        Start-Sleep -Seconds 5
        # The log is being written: read it with sharing, and never let a read error end the start.
        try {
            $fs = [IO.File]::Open($plog, 'Open', 'Read', 'ReadWrite, Delete')
            try {
                $sr = New-Object IO.StreamReader($fs)
                $last = ($sr.ReadToEnd() -split "`r?`n" | Where-Object { $_ } | Select-Object -Last 1)
            } finally { $fs.Dispose() }
            if ($last -and $last -ne $shown) { Write-Host $last; $shown = $last }
        } catch {}
    }
    $pp.WaitForExit()   # flushes and closes the redirected output; Add-Content below needs the file free
    try {
        if (Test-Path "$plog.err") { Get-Content "$plog.err" | Add-Content $plog; Remove-Item "$plog.err" -ErrorAction SilentlyContinue }
    } catch { Write-Warning "precompile.log: $($_.Exception.Message)" }
    Write-Host "shaders ready (precompile exit $($pp.ExitCode); precompile.log)"
}

if ($env:DILIH_NOGAME) { Write-Host 'no game (test): stopping after the shader step'; exit 0 }

# 4. The game.
$log = Join-Path $logs 'play.log'
Set-Location $here
Write-Host "game: $title, as an Xbox Series $(if ($SeriesS) { 'S' } else { 'X' })"
Write-Host "log:  $log"
$p = Start-Process -FilePath $larp -ArgumentList $argStr -NoNewWindow -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
$prio = $own['priority']
if ($prio -and $prio -ne 'normal') {
    $map = @{ 'idle' = 'Idle'; 'below normal' = 'BelowNormal'; 'above normal' = 'AboveNormal'; 'high' = 'High' }
    if ($map.ContainsKey($prio)) { try { $p.PriorityClass = $map[$prio] } catch {} }
}
$p.WaitForExit()
if (Test-Path "$log.err") { Get-Content "$log.err" | Add-Content $log; Remove-Item -LiteralPath "$log.err" }
# One log per run, kept: play.log is rewritten at the next start.
Copy-Item -LiteralPath $log -Destination (Join-Path $logs ("play-{0}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))) -ErrorAction SilentlyContinue
Write-Host "exit $($p.ExitCode)"
exit $p.ExitCode
