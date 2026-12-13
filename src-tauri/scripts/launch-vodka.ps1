# Mist Launcher: native start for VODKA (github.com/skuza-oss/vodka). Does what vodka-launcher.exe's Play does,
# without its window (launcher/src-tauri/src/process.rs, prepare_command + ensure_nvprofile):
#
#   1. reads the launch options from launcher-config.json beside vodka.exe when there is one (the file
#      vodka-launcher.exe keeps in portable mode), else uses VODKA's own defaults;
#   2. sets the same LARP_* variables Play sets (game, cache, data, shader-replace, DLSS/FSR/Streamline, MFG
#      Unlocker, bindings, owned add-ons, RT, workers, ...), none taken over from the calling shell;
#   3. checks the NVIDIA shader-heap profile (vodka.exe nvprofile; asks for admin once when it needs it);
#   4. starts vodka.exe run <game> --execute --console <series-s|x> -- [-skipToIIS] and waits.
#      Output goes to logs\play.log (a copy kept as logs\play-<stamp>.log).
#
# settings.ini (data\7952987A\settings.ini) is not written here: vodka.exe reads it itself, so VODKA's defaults
# and anything set in its launcher or the F10 menu stay. -SeriesS / -Intro are Mist Launcher's per-build picks.
param([switch]$Intro, [switch]$SeriesS)
$ErrorActionPreference = 'Stop'
trap { Write-Host "launch-vodka.ps1 failed: $($_.Exception.Message)`n$($_.ScriptStackTrace)" -ForegroundColor Red; exit 1 }
$here = $PSScriptRoot
$vodka = Join-Path $here 'vodka.exe'
if (-not (Test-Path -LiteralPath $vodka)) { throw 'vodka.exe is missing beside launch-vodka.ps1' }

# 1. Launch options: VODKA's defaults (config.rs LaunchOptions::default), overridden by launcher-config.json.
$opt = [ordered]@{
    console = 'series-s'; resolution = 'default'; skipIntro = $true; streamBudget = $null; cardBudget = $null
    ultimateEdition = $false; viceCityPack = $false   # owned add-ons: only what launcher-config.json says
    dlssPreset = 'default'; dlssInt8 = 'off'; rt = 'hardware'; mipBias = $null; subrenderWorkers = 8
    lazyPipelines = $false; perfOverlay = $false; ultrawide = $false; dsTriggers = $true
    dsTriggerStrength = 'strong'; dsLightbar = 'dynamic'; dsHaptics = $true; dstorageCacheGb = $null
    useMfgUnlocker = $true; mfgUnlocker = ''
    # VODKA 0.5.x options (older releases ignore their variables)
    keptMipsMb = $null; hidePipelineBanner = $false; gameLanguage = 'auto'; allowTearing = $true
    vsync = $false; asyncCompute = $true; weatherFix = $false
    # VODKA 0.7.x options
    dsInput = $null; dsPreferNative = $false; disableNativeMods = $false; gpuCrashDiagnostics = $false
}
$paths = @{ gameDir = ''; dataDir = ''; cacheDir = ''; bindings = ''; shaderReplace = ''; modsDir = '' }
$theme = 'ember'
$cfgFile = Join-Path $here 'launcher-config.json'
if (Test-Path -LiteralPath $cfgFile) {
    $cfg = Get-Content -LiteralPath $cfgFile -Raw | ConvertFrom-Json
    if ($cfg.launch) { foreach ($p in $cfg.launch.PSObject.Properties) { $opt[$p.Name] = $p.Value } }
    if ($cfg.paths) { foreach ($p in $cfg.paths.PSObject.Properties) { if ($p.Value) { $paths[$p.Name] = [string]$p.Value } } }
    if ($cfg.theme -and $cfg.theme.preset) {
        $theme = (@($cfg.theme.preset) + @($cfg.theme.colors.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" })) -join ';'
    }
    Write-Host 'options: launcher-config.json'
} else {
    Write-Host 'options: VODKA defaults (no launcher-config.json)'
}
# The game's folder: launcher-config.json, else game-dir.txt.
if (-not $paths.gameDir) {
    $gf = Join-Path $here 'game-dir.txt'
    if (Test-Path $gf) { $paths.gameDir = (Get-Content $gf -TotalCount 1).Trim() }
}
if (-not $paths.gameDir) { throw 'no game folder: put it in game-dir.txt (or set it in vodka-launcher.exe)' }
$title = Join-Path $paths.gameDir 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $title)) { throw "no game at $title" }
if (-not $paths.dataDir) { $paths.dataDir = Join-Path $here 'data' }
if (-not $paths.cacheDir) { $paths.cacheDir = Join-Path $here 'cache' }
if (-not $paths.shaderReplace) { $paths.shaderReplace = Join-Path $here 'shader-replace' }
if (-not (Test-Path -LiteralPath $paths.shaderReplace)) { throw "shader-replace folder missing: $($paths.shaderReplace)" }
$logs = Join-Path $here 'logs'
New-Item -ItemType Directory -Force $logs, $paths.cacheDir, (Join-Path $paths.dataDir '7952987A') | Out-Null

# 2. Variables: only the ones Play sets.
Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
$env:LARP_LOG = 'info'; $env:NO_COLOR = '1'
$env:LARP_GAME_DIR = $paths.gameDir
$env:LARP_CACHE_DIR = $paths.cacheDir
$env:LARP_SHADER_REPLACE = $paths.shaderReplace
$env:LARP_DATA_DIR = $paths.dataDir
function Find-Runtime([string]$sub, [string]$marker) {
    foreach ($d in (Join-Path $here $sub), (Join-Path $paths.gameDir "bin\$sub")) {
        if (Test-Path -LiteralPath (Join-Path $d $marker)) { return $d }
    }
    return $null
}
$dlss = Find-Runtime 'dlss' 'nvngx_dlss.dll'; if (-not $dlss) { $dlss = Join-Path $here 'dlss' }
$fsr = Find-Runtime 'fsr' 'amd_fidelityfx_loader_dx12.dll'; if (-not $fsr) { $fsr = Join-Path $here 'fsr' }
$sl = Find-Runtime 'streamline' 'sl.interposer.dll'
$env:LARP_DLSS_PATH = $dlss; $env:LARP_FSR_PATH = $fsr
$xess = Find-Runtime 'xess' 'libxess.dll'; if (-not $xess) { $xess = Find-Runtime 'xess' 'libxess_fg.dll' }
if (-not $xess) { $xess = Join-Path $here 'xess' }
$env:LARP_XESS_PATH = $xess
if ($sl) { $env:LARP_STREAMLINE_DIR = $sl }
# Bindings: the configured file, else the game folder's bindings.ini, else data\bindings.ini (only if present:
# vodka.exe has its own defaults; the launcher would write a default file here).
$bind = if ($paths.bindings) { $paths.bindings } else {
    @((Join-Path $paths.gameDir 'bindings.ini'), (Join-Path $paths.dataDir 'bindings.ini')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if ($bind) { $env:LARP_MNK_BINDINGS = $bind }
$env:LARP_OVERLAY_THEME = $theme
# XeSS frame generation picked in settings.ini replaces the MFG Unlocker (0.5.x).
$ini = Join-Path $paths.dataDir '7952987A\settings.ini'
$iniText = if (Test-Path -LiteralPath $ini) { Get-Content -LiteralPath $ini -Raw } else { '' }
$xefg = if ($iniText -match '(?m)^\s*frame_generator\s*=\s*xess\s*$' -and $iniText -match '(?m)^\s*frame_generation\s*=\s*([234])x\s*$') { $Matches[1] }
if ($xefg) { $env:LARP_XESS_FG = $xefg } elseif ($opt.useMfgUnlocker -and $sl) {
    $mfg = if ($opt.mfgUnlocker) { [string]$opt.mfgUnlocker } else {
        @((Join-Path $here 'mfg\MFGUnlocker.dll'), (Join-Path $paths.gameDir 'bin\mfg\MFGUnlocker.dll')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    }
    if ($mfg) {
        $env:LARP_MFG_UNLOCKER = $mfg
        # VODKA configures the unlocker itself: keep its first-launch menu closed (as Play does).
        $ui = Join-Path $here 'RTX40MFG-UI.ini'
        $t = if (Test-Path $ui) { [IO.File]::ReadAllText($ui) } else { '' }
        if ($t -notmatch '(?mi)^\s*FirstLaunchMenuShown\s*=\s*1\s*$') {
            if ($t -match '(?mi)^\s*FirstLaunchMenuShown\s*=') { $t = $t -replace '(?mi)^\s*FirstLaunchMenuShown\s*=.*$', 'FirstLaunchMenuShown=1' }
            elseif ($t -match '(?mi)^\[Overlay\]\s*$') { $t = $t -replace '(?mi)^\[Overlay\]\s*$', "[Overlay]`r`nFirstLaunchMenuShown=1" }
            else { $t = $t.TrimEnd() + "`r`n[Overlay]`r`nFirstLaunchMenuShown=1`r`n" }
            [IO.File]::WriteAllText($ui, $t.TrimStart())
        }
    }
}
if ($opt.resolution -and $opt.resolution -ne 'default') { $env:LARP_RESOLUTION = $opt.resolution }
if ($opt.dlssPreset -and $opt.dlssPreset -ne 'default') { $env:LARP_DLSS_PRESET = $opt.dlssPreset }
if ($opt.dlssInt8 -and $opt.dlssInt8 -ne 'off') {
    $env:LARP_DLSS_INT8 = $opt.dlssInt8
    $i8 = Find-Runtime 'dlss-int8' 'dlssg_sm86.dll'; if (-not $i8) { $i8 = Join-Path $here 'dlss-int8' }
    $env:LARP_DLSS_INT8_DIR = $i8
}
$owned = @(); if ($opt.ultimateEdition) { $owned += '9PN4LLBR8RCH' }; if ($opt.viceCityPack) { $owned += '9PLVSSH8849X' }
if ($owned.Count) { $env:LARP_OWNED = $owned -join ',' }
$env:LARP_RT = $opt.rt
$env:LARP_SUBRENDER_WORKERS = [string]$opt.subrenderWorkers
$env:LARP_LAZY_PIPELINES = if ($opt.lazyPipelines) { '1' } else { '0' }
$env:LARP_PERF_OVERLAY = if ($opt.perfOverlay) { '1' } else { '0' }
$env:LARP_ULTRAWIDE = if ($opt.ultrawide) { '1' } else { '0' }
if ($opt.hidePipelineBanner) { $env:LARP_HIDE_PIPELINE_BANNER = '1' }
if ($opt.gameLanguage -and $opt.gameLanguage -ne 'auto') { $env:LARP_GAME_LANGUAGE = [string]$opt.gameLanguage }
if (-not $opt.allowTearing) { $env:LARP_NO_TEARING = '1' }
if ($opt.vsync) { $env:LARP_VSYNC = '1' }
if (-not $opt.asyncCompute) { $env:LARP_ASYNC_COMPUTE = '0' }
if ($opt.weatherFix) { $env:LARP_WEATHER_FIX = '1' }
if ($null -ne $opt.keptMipsMb) { $env:LARP_KEPT_MIPS_MB = [string]$opt.keptMipsMb }
if ($opt.gpuCrashDiagnostics) { $env:LARP_D3D12_DRED = '1' }
if ($opt.disableNativeMods) { $env:LARP_NO_MODS = '1' }
elseif ($paths.modsDir -and (Test-Path -LiteralPath $paths.modsDir -PathType Container)) { $env:LARP_MODS_DIR = $paths.modsDir }
$pad = if ($opt.dsInput) { $opt.dsInput } elseif ($opt.dsPreferNative) { 'native' } else { 'auto' }
if ($pad -eq 'native') { $env:LARP_DUALSENSE = 'native'; $env:LARP_DS_SDL = '0' }
elseif ($pad -eq 'sdl') { $env:LARP_DUALSENSE = 'auto'; $env:LARP_DS_SDL = '1' }
# The TrueKeys mod needs the game window's own mouse input (0.7.x): its ini, and the game's loader replaced by its own.
$tk = @('amd_fidelityfx_loader_xbox_original.dll', 'amd_fidelityfx_loader_xbox.dll') | ForEach-Object { Get-Item -LiteralPath (Join-Path $paths.gameDir $_) -ErrorAction SilentlyContinue } | Where-Object Length
if (@($tk).Count -eq 2 -and (Test-Path -LiteralPath (Join-Path $paths.gameDir 'truekeys.ini')) -and
    (Get-FileHash -LiteralPath $tk[0].FullName).Hash -ne (Get-FileHash -LiteralPath $tk[1].FullName).Hash) { $env:LARP_MOUSE_RAW_THREAD = '0' }
if (-not $opt.dsTriggers) { $env:LARP_DS_TRIGGERS = '0' }
if (-not $opt.dsHaptics) { $env:LARP_DS_HAPTICS = '0' }
if ($opt.dsTriggerStrength -in 'strong', 'medium', 'weak', 'off') { $env:LARP_DS_TRIGGER_STRENGTH = $opt.dsTriggerStrength }
if ($opt.dsLightbar -and $opt.dsLightbar -ne 'dynamic') { $env:LARP_DS_LIGHTBAR = $opt.dsLightbar }
if ($null -ne $opt.mipBias) { $env:LARP_MIP_BIAS = [string]$opt.mipBias }
if ($null -ne $opt.dstorageCacheGb) { $env:LARP_DSTORAGE_CACHE_GB = [string]$opt.dstorageCacheGb }

# The mode picks the console (series-s.cmd passes -SeriesS, series-x.cmd nothing); -Intro keeps the intro.
$cons = if ($SeriesS) { 'series-s' } else { 'series-x' }
$a = @('run', "`"$title`"", '--execute', '--console', $cons)
if ($opt.streamBudget) { $a += '--stream-budget', [string]$opt.streamBudget }
if ($opt.cardBudget) { $a += '--card-budget', [string]$opt.cardBudget }
$a += '--'
if ($opt.skipIntro -and -not $Intro) { $a += '-skipToIIS' }
$argStr = $a -join ' '

if ($env:VODKA_DRYRUN) {
    Get-ChildItem env:LARP_* | Sort-Object Name | ForEach-Object { Write-Host "$($_.Name)=$($_.Value)" }
    Write-Host "dry run: vodka.exe $argStr"; exit 0
}

# 3. NVIDIA shader-heap profile: exit 2 = needs admin once (UAC), as Play does. Not on other GPUs.
$gpu = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object Name) -join ' '
if ($gpu -match 'NVIDIA') {
    $np = Start-Process -FilePath $vodka -ArgumentList 'nvprofile' -WorkingDirectory $here -NoNewWindow -PassThru -Wait
    if ($np.ExitCode -eq 2) {
        Write-Host 'NVIDIA shader-heap profile needs one-time administrator approval (UAC)...'
        try {
            $e = Start-Process -FilePath $vodka -ArgumentList 'nvprofile' -WorkingDirectory $here -Verb RunAs -Wait -PassThru
            Write-Host "nvprofile (admin) exit $($e.ExitCode)"
        } catch { Write-Warning "skipped the NVIDIA profile: $($_.Exception.Message)" }
    }
}

# 4. The game.
$log = Join-Path $logs 'play.log'
Set-Location $here
Write-Host "game: $title, as an Xbox $cons"
Write-Host "log:  $log"
$p = Start-Process -FilePath $vodka -ArgumentList $argStr -NoNewWindow -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError "$log.err"
$null = $p.Handle
$p.WaitForExit()
if (Test-Path "$log.err") { Get-Content "$log.err" | Add-Content $log; Remove-Item -LiteralPath "$log.err" }
Copy-Item -LiteralPath $log -Destination (Join-Path $logs ("play-{0}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))) -ErrorAction SilentlyContinue
Write-Host "exit $($p.ExitCode)"
exit $p.ExitCode
