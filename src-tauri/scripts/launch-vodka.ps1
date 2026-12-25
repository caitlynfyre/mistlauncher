# Mist Launcher: native start for VODKA (github.com/skuza-oss/vodka). Does what vodka-launcher.exe's Play does,
# without its window (matched to VODKA 0.9.0: launcher/src-tauri/src/process/environment.rs, runtimes.rs, runner.rs):
#
#   1. reads the launch options from launcher-config.json beside vodka.exe when there is one (the file
#      vodka-launcher.exe keeps in portable mode), else uses VODKA's own defaults;
#   2. sets the same LARP_* variables Play sets (game, cache, data, shader-replace, DLSS/FSR/Streamline, MFG
#      Unlocker, bindings, owned add-ons, RT, workers, ...), none taken over from the calling shell;
#   3. checks the NVIDIA shader-heap profile (vodka.exe nvprofile; asks for admin once when it needs it);
#   2b. asks vodka-launcher.exe for its own Play plan (--playtest-plan, 0.9.0+) and uses that instead when it
#      answers, so options of later VODKA versions are passed too; 1-2 stay as the fallback;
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
    dlssPreset = 'default'; dlssInt8 = 'off'; rt = 'hardware'; mipBias = $null; subrenderWorkers = 0
    lazyPipelines = $false; perfOverlay = $false; ultrawide = $false; dsTriggers = $true
    dsTriggerStrength = 'strong'; dsLightbar = 'dynamic'; dsHaptics = $true; dstorageCacheGb = $null
    useMfgUnlocker = $true; mfgUnlocker = ''
    # VODKA 0.5.x options (older releases ignore their variables)
    keptMipsMb = $null; hidePipelineBanner = $false; gameLanguage = 'auto'; allowTearing = $true
    vsync = $false; asyncCompute = $true; weatherFix = $false
    # VODKA 0.7.x options
    dsInput = $null; dsPreferNative = $false; disableNativeMods = $false; gpuCrashDiagnostics = $false
    # VODKA 0.9.0 options
    noLetterbox = $false; rainFix = $true
}
$rainFixKept = $false
$paths = @{ gameDir = ''; dataDir = ''; cacheDir = ''; bindings = ''; shaderReplace = ''; modsDir = '' }
$theme = 'ember'
$cfgFile = Join-Path $here 'launcher-config.json'
if (Test-Path -LiteralPath $cfgFile) {
    $cfg = Get-Content -LiteralPath $cfgFile -Raw | ConvertFrom-Json
    if ($cfg.launch) { foreach ($p in $cfg.launch.PSObject.Properties) { $opt[$p.Name] = $p.Value } }
    $rainFixKept = $cfg.rainFixDefaultV090 -eq $true
    if ($cfg.paths) { foreach ($p in $cfg.paths.PSObject.Properties) { if ($p.Value) { $paths[$p.Name] = [string]$p.Value } } }
    if ($cfg.theme -and $cfg.theme.preset) {
        $theme = (@($cfg.theme.preset) + @($cfg.theme.colors.PSObject.Properties | ForEach-Object { "$($_.Name)=$($_.Value)" })) -join ';'
    }
    Write-Host 'options: launcher-config.json'
} else {
    Write-Host 'options: VODKA defaults (no launcher-config.json)'
}
# A config saved before 0.9.0 (no rainFixDefaultV090) gets Rain Fix on, as VODKA 0.9.0 migrates it once.
if (-not $rainFixKept) { $opt.rainFix = $true }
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

# 2. Variables: only the ones Play sets. The frame-generation picks set by hand are read first (F10's start).
$userEnv = @{}
foreach ($k in 'LARP_FRAME_GENERATOR', 'LARP_FRAME_GENERATION', 'LARP_XESS_FG') { $v = [Environment]::GetEnvironmentVariable($k); if ($null -ne $v) { $userEnv[$k] = $v } }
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
# Frame generation (0.9.0, process/runtimes.rs): what F10 starts with, from settings.ini (or LARP_* set by hand).
$ini = Join-Path $paths.dataDir '7952987A\settings.ini'
$iniText = if (Test-Path -LiteralPath $ini) { Get-Content -LiteralPath $ini -Raw } else { '' }
function Get-IniValue([string]$key) { if ($iniText -match "(?m)^\s*$key\s*=\s*([^\r\n;]*?)\s*$") { $Matches[1].ToLower() } }
$gen = switch -Regex ("$($userEnv['LARP_FRAME_GENERATOR'])".Trim().ToLower()) { '^(1|dlss)$' { 'dlss' } '^(2|fsr)$' { 'fsr' } '^xess$' { 'xess' } default { $null } }
if (-not $gen) { $gen = Get-IniValue 'frame_generator' }; if (-not $gen) { $gen = 'default' }
$mul = switch -Regex ("$($userEnv['LARP_FRAME_GENERATION'])".Trim().ToLower()) { '^(0|off)$' { 'off' } '^(1|2|2x)$' { '2x' } '^(3|3x)$' { '3x' } '^(4|4x)$' { '4x' } default { $null } }
if (-not $mul) { $mul = Get-IniValue 'frame_generation' }; if (-not $mul) { $mul = 'off' }
function Get-Rate([string]$t) { $n = 0; if ([int]::TryParse($t.Trim().TrimEnd('x'), [ref]$n) -and $n -ge 2 -and $n -le 4) { $n } }
$xefg = if ($null -ne $userEnv['LARP_XESS_FG']) { Get-Rate "$($userEnv['LARP_XESS_FG'])" } elseif ($gen -eq 'xess') { Get-Rate $mul } else { $null }
$startsDlss = (-not $xefg) -and ($mul -in '2x', '3x', '4x') -and ($gen -in 'default', 'dlss')
$neural = (Get-IniValue 'neural_rendering') -eq 'on'
if ($xefg) { $env:LARP_XESS_FG = [string]$xefg }
# The card's generation, as VODKA's hardware.rs names it from the adapter's name.
$gpu = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object Name) -join ' '
$name = ($gpu.ToLower() -replace ' ', '')
$arch = if ($gpu -notmatch 'NVIDIA') { 'other' } elseif ($name -match 'titanrtx|rtx20|gtx16') { 'turing' } elseif ($name -match 'rtxa|rtx2050|rtx30') { 'ampere' } elseif ($name -match 'rtx40') { 'ada' } elseif ($name -match 'rtx50') { 'blackwell' } else { 'other' }
$int8 = $opt.dlssInt8 -and $opt.dlssInt8 -ne 'off'
# Which plugin DLSS frame generation needs before the device is made (dlss_fg_runtime).
$runtime = 'none'
if ($sl -and -not $xefg -and ($int8 -or $opt.useMfgUnlocker)) {
    if ($arch -in 'turing', 'ampere' -and $int8) { $runtime = 'int8' }
    elseif ($arch -in 'turing', 'ampere' -and $opt.useMfgUnlocker -and ($startsDlss -or -not $neural)) { $runtime = 'unlocker' }
    elseif ($arch -eq 'ada' -and $opt.useMfgUnlocker -and $startsDlss -and $mul -ne '2x') { $runtime = 'unlocker' }
}
$mfg = $null
if ($runtime -eq 'unlocker') {
    $mfg = if ($opt.mfgUnlocker) { [string]$opt.mfgUnlocker } else {
        @((Join-Path $here 'mfg\MFGUnlocker.dll'), (Join-Path $paths.gameDir 'bin\mfg\MFGUnlocker.dll')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    }
    if (-not $mfg -and $startsDlss) { throw 'DLSS frame generation is picked but mfg\MFGUnlocker.dll is missing beside vodka.exe: extract the whole VODKA zip, or turn frame generation off in settings.ini' }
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
} elseif ($runtime -eq 'int8') { $env:LARP_DLSS_INT8_FG = '1' }
# The mode picks the console (series-s.cmd passes -SeriesS, series-x.cmd nothing).
$cons = if ($SeriesS) { 'series-s' } else { 'series-x' }
# Resolution (0.9.0): a picked size; with default and Ultrawide the game fills the display itself; with default
# alone, the largest size of the display's shape the console allows (hardware.rs default_resolution).
$ultrawide = $opt.ultrawide -and (-not $opt.resolution -or $opt.resolution -eq 'default')
if ($opt.resolution -and $opt.resolution -ne 'default') { $env:LARP_RESOLUTION = $opt.resolution }
elseif (-not $ultrawide) {
    # The primary display in physical pixels (VODKA's primary_display): read as a DPI-aware process.
    Add-Type -Namespace MistVodka -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
    $null = [MistVodka.Dpi]::SetProcessDPIAware()
    Add-Type -AssemblyName System.Windows.Forms
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $dispW = $b.Width; $dispH = $b.Height
    $x = $cons -eq 'series-x'
    $cap = if ($x) { 3840 * 2400 } else { 2560 * 1440 }
    $sizes = '3840x2400', '3840x2160', '3440x1440', '2560x1600', '2560x1440', '1920x1200', '1920x1080', '1680x1050', '1664x936', '1280x800', '1280x720'
    $best = $sizes | ForEach-Object { $sw, $sh = $_ -split 'x' | ForEach-Object { [long]$_ }
        if ($sw -le $dispW -and $sh -le $dispH -and $sw * $sh -le $cap) { [pscustomobject]@{ s = $_; same = [int]($sw * $dispH -eq $sh * $dispW); area = $sw * $sh } } } |
        Sort-Object same, area -Descending | Select-Object -First 1
    $auto = if ($dispW -le 0 -or $dispH -le 0) { if ($x) { '3840x2160' } else { '1920x1080' } } elseif ($best) { $best.s } else { '1280x720' }
    if ($auto -ne $(if ($x) { '3840x2160' } else { '1920x1080' })) { $env:LARP_RESOLUTION = $auto }
}
if ($opt.dlssPreset -and $opt.dlssPreset -ne 'default') { $env:LARP_DLSS_PRESET = $opt.dlssPreset }
if ($int8 -and -not $mfg) {
    $env:LARP_DLSS_INT8 = $opt.dlssInt8
    $i8 = Find-Runtime 'dlss-int8' 'dlssg_sm86.dll'; if (-not $i8) { $i8 = Join-Path $here 'dlss-int8' }
    $env:LARP_DLSS_INT8_DIR = $i8
}
$owned = @(); if ($opt.ultimateEdition) { $owned += '9PN4LLBR8RCH' }; if ($opt.viceCityPack) { $owned += '9PLVSSH8849X' }
if ($owned.Count) { $env:LARP_OWNED = $owned -join ',' }
$env:LARP_RT = 'hardware'   # 0.9.0's Play passes hardware whatever rt says
if ([int]$opt.subrenderWorkers -ne 0) { $env:LARP_SUBRENDER_WORKERS = [string]$opt.subrenderWorkers }
$env:LARP_LAZY_PIPELINES = if ($opt.lazyPipelines) { '1' } else { '0' }
$env:LARP_PERF_OVERLAY = if ($opt.perfOverlay) { '1' } else { '0' }
$env:LARP_ULTRAWIDE = if ($ultrawide) { '1' } else { '0' }
if ($opt.hidePipelineBanner) { $env:LARP_HIDE_PIPELINE_BANNER = '1' }
if ($opt.gameLanguage -and $opt.gameLanguage -ne 'auto') { $env:LARP_GAME_LANGUAGE = [string]$opt.gameLanguage }
if ($opt.noLetterbox) { $env:LARP_NO_LETTERBOX = '1' }
if (-not $opt.allowTearing) { $env:LARP_NO_TEARING = '1' }
if ($opt.vsync) { $env:LARP_VSYNC = '1' }
if (-not $opt.asyncCompute) { $env:LARP_ASYNC_COMPUTE = '0' }
if ($opt.weatherFix) { $env:LARP_WEATHER_FIX = '1' }
$env:LARP_RAIN_FIX = if ($opt.rainFix) { '1' } else { '0' }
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
if ("$($opt.dsTriggerStrength)" -in 'strong', 'medium', 'weak', 'off') { $env:LARP_DS_TRIGGER_STRENGTH = $opt.dsTriggerStrength }
if ($opt.dsLightbar -and $opt.dsLightbar -ne 'dynamic') { $env:LARP_DS_LIGHTBAR = $opt.dsLightbar }
if ($null -ne $opt.mipBias) { $env:LARP_MIP_BIAS = [string]$opt.mipBias }
if ($null -ne $opt.dstorageCacheGb) { $env:LARP_DSTORAGE_CACHE_GB = [string]$opt.dstorageCacheGb }

# -Intro keeps the intro.
$a = @('run', "`"$title`"", '--execute', '--console', $cons)
if ($opt.streamBudget) { $a += '--stream-budget', [string]$opt.streamBudget }
if ($opt.cardBudget) { $a += '--card-budget', [string]$opt.cardBudget }
$a += '--'
if ($opt.skipIntro -and -not $Intro) { $a += '-skipToIIS' }
$argStr = $a -join ' '

# 2b. VODKA's own Play plan, when its launcher can give it (0.9.0+: vodka-launcher.exe --playtest-plan <folder>
# prints the program, arguments and variables its Play would use, writing nothing). It replaces the rules above,
# so options VODKA adds later reach the game too; the rules above stay for builds without it, or when it fails.
# MIST_VODKA_OWN_RULES=1 skips it.
$planUsed = $false
$launcherExe = Join-Path $here 'vodka-launcher.exe'
if ((Test-Path -LiteralPath $launcherExe) -and -not $env:MIST_VODKA_OWN_RULES) {
    $own = @{}; Get-ChildItem env:LARP_* | ForEach-Object { $own[$_.Name] = $_.Value; Remove-Item "env:$($_.Name)" }
    foreach ($k in $userEnv.Keys) { [Environment]::SetEnvironmentVariable($k, [string]$userEnv[$k]) }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("mist-vodka-plan-" + [guid]::NewGuid().ToString('N'))
    try {
        New-Item -ItemType Directory -Force $tmp | Out-Null
        $c = if (Test-Path -LiteralPath $cfgFile) { Get-Content -LiteralPath $cfgFile -Raw -Encoding UTF8 | ConvertFrom-Json } else { [pscustomobject]@{} }
        if (-not $c.launch) { $c | Add-Member -NotePropertyName launch -NotePropertyValue ([pscustomobject]@{}) -Force }
        $c.launch | Add-Member -NotePropertyName console -NotePropertyValue $cons -Force
        $c.launch | Add-Member -NotePropertyName skipIntro -NotePropertyValue ([bool]($opt.skipIntro -and -not $Intro)) -Force
        $p0 = [ordered]@{ gameDir = $paths.gameDir; larpExe = $vodka; dataDir = $paths.dataDir; cacheDir = $paths.cacheDir
            bindings = $paths.bindings; shaderReplace = $paths.shaderReplace; modsDir = $paths.modsDir }
        if ($c.paths) { foreach ($q in $c.paths.PSObject.Properties) { if (-not $p0.Contains($q.Name)) { $p0[$q.Name] = $q.Value } } }
        $c | Add-Member -NotePropertyName paths -NotePropertyValue ([pscustomobject]$p0) -Force
        [IO.File]::WriteAllText((Join-Path $tmp 'launcher-config.json'), ($c | ConvertTo-Json -Depth 20), (New-Object Text.UTF8Encoding $false))
        $out = Join-Path $tmp 'plan.json'; $err = Join-Path $tmp 'plan.err'
        $pp = Start-Process -FilePath $launcherExe -ArgumentList '--playtest-plan', "`"$tmp`"" -WorkingDirectory $here -NoNewWindow -PassThru `
            -RedirectStandardOutput $out -RedirectStandardError $err
        $null = $pp.Handle
        if (-not $pp.WaitForExit(30000)) { $pp.Kill(); throw 'no answer in 30 s' }
        if ($pp.ExitCode -ne 0) { throw ((Get-Content -LiteralPath $err -Raw) + " (exit $($pp.ExitCode))").Trim() }
        $plan = (Get-Content -LiteralPath $out -Raw -Encoding UTF8 | ConvertFrom-Json).localWarm
        if (-not $plan -or -not $plan.args -or $plan.args[0] -ne 'run') { throw 'unexpected plan' }
        Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
        foreach ($q in $plan.env.PSObject.Properties) { [Environment]::SetEnvironmentVariable($q.Name, $(if ($null -eq $q.Value) { $null } else { [string]$q.Value })) }
        $argStr = (@($plan.args) | ForEach-Object { if ($_ -eq '' -or $_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ } }) -join ' '
        if ($plan.program -and (Test-Path -LiteralPath $plan.program)) { $vodka = [string]$plan.program }
        if ($env:LARP_MFG_UNLOCKER) {
            # VODKA marks the unlocker's first-launch menu as seen when it loads it.
            $ui = Join-Path $here 'RTX40MFG-UI.ini'
            $t = if (Test-Path $ui) { [IO.File]::ReadAllText($ui) } else { '' }
            if ($t -notmatch '(?mi)^\s*FirstLaunchMenuShown\s*=\s*1\s*$') {
                if ($t -match '(?mi)^\s*FirstLaunchMenuShown\s*=') { $t = $t -replace '(?mi)^\s*FirstLaunchMenuShown\s*=.*$', 'FirstLaunchMenuShown=1' }
                elseif ($t -match '(?mi)^\[Overlay\]\s*$') { $t = $t -replace '(?mi)^\[Overlay\]\s*$', "[Overlay]`r`nFirstLaunchMenuShown=1" }
                else { $t = $t.TrimEnd() + "`r`n[Overlay]`r`nFirstLaunchMenuShown=1`r`n" }
                [IO.File]::WriteAllText($ui, $t.TrimStart())
            }
        }
        $planUsed = $true
    } catch {
        Write-Host "VODKA's own Play plan was not available ($($_.Exception.Message)); using Mist Launcher's 0.9.0 rules"
        Get-ChildItem env:LARP_* | ForEach-Object { Remove-Item "env:$($_.Name)" }
        foreach ($k in $own.Keys) { [Environment]::SetEnvironmentVariable($k, $own[$k]) }
    } finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}
Write-Host $(if ($planUsed) { "start: VODKA's own Play plan (vodka-launcher.exe --playtest-plan)" } else { "start: Mist Launcher's rules (matched to VODKA 0.9.0)" })

if ($env:VODKA_DRYRUN) {
    Get-ChildItem env:LARP_* | Sort-Object Name | ForEach-Object { Write-Host "$($_.Name)=$($_.Value)" }
    Write-Host "dry run: vodka.exe $argStr"; exit 0
}

# 3. NVIDIA shader-heap profile: exit 2 = needs admin once (UAC), as Play does. Not on other GPUs.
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
