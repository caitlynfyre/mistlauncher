# Mist Launcher Clancy adapter. Exports upstream settings without opening its GUI, then runs bin\clancy.exe.
param([switch]$SeriesS, [switch]$SeriesX, [switch]$Intro, [switch]$DryRun)
$ErrorActionPreference = 'Stop'
trap { Write-Error "Clancy direct launch failed: $($_.Exception.Message)" -ErrorAction Continue; exit 1 }
if ($SeriesS -and $SeriesX) { throw 'Choose only one console profile.' }
$here = $PSScriptRoot
$runtime = Join-Path $here 'bin\clancy.exe'
$exporter = Join-Path $here 'Clancy Launcher.exe'
$config = Join-Path $here 'launcher.ini'
$options = @{}
foreach ($line in [IO.File]::ReadAllLines($config)) {
    if ($line -match '^\s*([a-z_]+)\s*=\s*(.*?)\s*$') { $options[$Matches[1]] = $Matches[2] }
}
$game = $options['game_dir']
$title = Join-Path $game 'game_scarlett_master.exe'
foreach ($file in @($title, $runtime, $exporter, (Join-Path $here 'bin\D3D12\D3D12Core.dll'))) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing required file: $file" }
}
if (-not $DryRun -and $options['memory_check'] -ne 'off') {
    if (-not ('ClancyMemory' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public class ClancyMemory {
 [StructLayout(LayoutKind.Sequential)] public struct Status { public uint length,load; public ulong physical,availablePhysical,commitLimit,availableCommit,virtualTotal,availableVirtual,extended; }
 [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GlobalMemoryStatusEx(ref Status s);
 public static ulong Limit() { var s=new Status(); s.length=(uint)Marshal.SizeOf(s); if(!GlobalMemoryStatusEx(ref s)) throw new System.ComponentModel.Win32Exception(); return s.commitLimit; }
}
'@
    }
    if ([ClancyMemory]::Limit() -lt 40GB) { throw 'Clancy needs at least 40 GiB combined RAM and page file. Increase the page file or turn off memory_check in Clancy launch settings.' }
}
# Clear inherited build-specific variables before asking upstream for this configuration.
Get-ChildItem Env: | Where-Object { $_.Name -match '^(CLANCY_|LARP_)' } | ForEach-Object { [Environment]::SetEnvironmentVariable($_.Name, $null, 'Process') }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('clancy-export-' + [guid]::NewGuid().ToString('N'))
try {
    $p = Start-Process -FilePath $exporter -ArgumentList '--dry-run' -WindowStyle Hidden -PassThru -RedirectStandardOutput $tmp -RedirectStandardError "$tmp.err"
    $null=$p.Handle
    if (-not $p.WaitForExit(30000)) { $p.Kill(); throw 'Clancy settings export timed out.' }
    $p.WaitForExit()
    $printed = @([IO.File]::ReadAllLines($tmp))
    if ($p.ExitCode -ne 0) { throw "Clancy settings export failed: $($printed -join ' ')" }
} finally { Remove-Item -LiteralPath $tmp, "$tmp.err" -Force -ErrorAction SilentlyContinue }
$files = @{}
$envs = [ordered]@{}
$command = $null
foreach ($line in $printed) {
    if ($line -match '^(CLANCY_[A-Z0-9_]+)=(.*)$') { $envs[$Matches[1]]=$Matches[2] }
    elseif ($line -match '^(.+\\(?:settings|menu_style)\.ini): ([a-z_]+) = (.*)$') {
        $file=$Matches[1]; $key=$Matches[2]; $value=$Matches[3]
        # The exporter is trusted, but limit writes to this installation's title data folder.
        $full=[IO.Path]::GetFullPath($file)
        $allowed=[IO.Path]::GetFullPath((Join-Path $here 'data')) + '\'
        if (-not $full.StartsWith($allowed,[StringComparison]::OrdinalIgnoreCase)) { throw "Unexpected settings path: $full" }
        if (-not $files.ContainsKey($full)) { $files[$full]=[ordered]@{} }
        $files[$full][$key]=$value
    } elseif ($line.StartsWith($runtime + ' run ',[StringComparison]::OrdinalIgnoreCase)) { $command=$line }
}
if (-not $command -or -not $envs.Contains('CLANCY_DATA_DIR') -or $files.Count -lt 2) { throw 'Incomplete Clancy export; no game started. Check MicrosoftGame.config in the game folder.' }
$console = $options['console']
if ($SeriesS) { $console='series-s' }; if ($SeriesX) { $console='series-x' }
if ($console -notin @('series-s','series-x')) { throw 'console must be series-s or series-x' }
# Series S cannot allocate native-mode upscaler render targets. Match upstream's console conversion.
if ($options['upscaler'] -like '* native') {
    foreach ($f in @($files.Keys)) {
        if ($files[$f].Contains('upscaler_mode')) { $files[$f]['upscaler_mode']=$(if ($console -eq 'series-s') { 'quality' } else { 'native' }) }
    }
}
if ($Intro) { $envs.Remove('CLANCY_SKIP_INTRO') }
# Do not silently claim a selected optional backend works when its runtime is missing.
$fg=$options['frame_generation']
if ($fg -like 'xess *' -and (-not (Test-Path (Join-Path $here 'bin\xess\libxess_fg.dll')) -or -not (Test-Path (Join-Path $here 'bin\xess\libxell.dll')))) { throw 'XeSS frame generation libraries are missing in bin\xess.' }
if ($fg -like 'dlss *' -and -not (Test-Path (Join-Path $here 'bin\dlss\nvngx_dlssg.dll'))) { throw 'DLSS frame generation library is missing in bin\dlss.' }
if ($fg -like 'fsr *' -and -not (Test-Path (Join-Path $here 'bin\fsr\amd_fidelityfx_loader_dx12.dll'))) { throw 'FSR libraries are missing in bin\fsr.' }
if ($options['fg_backend'] -eq 'streamline' -and $fg -like 'dlss *' -and -not (Test-Path (Join-Path $here 'bin\streamline\sl.interposer.dll'))) { throw 'Streamline libraries are missing in bin\streamline.' }
if ($options['sdl_pads'] -eq 'on' -and -not (Test-Path (Join-Path $here 'bin\sdl\SDL3.dll'))) { throw 'SDL3.dll is missing in bin\sdl.' }
$argsList=@('run', ('"' + $title + '"'), '--execute', '--console', $console)
$budget=0
if ([int]::TryParse($options['stream_budget'],[ref]$budget) -and $budget -ge 2000 -and $budget -le 16000) { $argsList+=@('--stream-budget',"$budget") }
# Never execute the text emitted by upstream as a shell command.
if ($DryRun) {
    foreach ($file in @($files.Keys | Sort-Object)) { foreach ($key in $files[$file].Keys) { Write-Output "${file}: $key = $($files[$file][$key])" } }
    foreach ($key in $envs.Keys) { Write-Output "$key=$($envs[$key])" }
    Write-Output "DIRECT: $runtime $($argsList -join ' ')"
    exit 0
}
foreach ($dir in @('data','cache','logs')) { New-Item -ItemType Directory -Path (Join-Path $here $dir) -Force | Out-Null }
$stamp=Get-Date -Format 'yyyyMMdd-HHmmss-fff'
if ($options['save_backup'] -ne 'off') {
    foreach ($file in @($files.Keys)) {
        if ($file -notlike '*\settings.ini') { continue }
        foreach ($part in @('saves','storage')) {
            $source=Join-Path (Split-Path $file) $part
            if (Test-Path -LiteralPath $source) {
                $to=Join-Path $here "backups\$stamp\$part"
                New-Item -ItemType Directory -Path (Split-Path $to) -Force | Out-Null
                Copy-Item -LiteralPath $source -Destination $to -Recurse
            }
        }
    }
}
$ultraKeys = Get-Content -LiteralPath (Join-Path $here 'clancy-ultra-keys.json') -Raw | ConvertFrom-Json
foreach ($file in @($files.Keys)) {
    New-Item -ItemType Directory -Path (Split-Path $file) -Force | Out-Null
    $lines = New-Object 'System.Collections.Generic.List[string]'
    if (Test-Path -LiteralPath $file) {
        $lines.AddRange([string[]][IO.File]::ReadAllLines($file))
        $backup=Join-Path $here "backups\$stamp\settings"
        New-Item -ItemType Directory -Path $backup -Force | Out-Null
        Copy-Item -LiteralPath $file -Destination (Join-Path $backup (Split-Path $file -Leaf))
    }
    if ($file -like '*\settings.ini') {
        foreach ($key in $ultraKeys) {
            $at=-1
            for ($i=0;$i -lt $lines.Count;$i++) { if ($lines[$i] -match ('^\s*'+[regex]::Escape($key)+'\s*=\s*ultra\s*$')) { $at=$i } }
            if ($options['quality_ultra'] -eq 'on') { $files[$file][$key]='ultra' }
            elseif ($at -ge 0) { $files[$file][$key]='default' }
        }
    }
    foreach ($key in $files[$file].Keys) {
        $at=-1
        for ($i=0;$i -lt $lines.Count;$i++) { if ($lines[$i] -match ('^\s*'+[regex]::Escape($key)+'\s*=')) { $at=$i } }
        $value="$key = $($files[$file][$key])"
        if ($at -ge 0) { $lines[$at]=$value } else { $lines.Add($value) }
    }
    [IO.File]::WriteAllLines($file,$lines,(New-Object Text.UTF8Encoding $false))
}
foreach ($key in $envs.Keys) { [Environment]::SetEnvironmentVariable($key,$envs[$key],'Process') }
$log=Join-Path $here 'logs\play.log'
Write-Host "Clancy direct launch: $console, $($options['upscaler']), frame generation $fg"
Write-Host "log: $log"
$p=Start-Process -FilePath $runtime -ArgumentList $argsList -WorkingDirectory $here -NoNewWindow -PassThru -RedirectStandardError $log -RedirectStandardOutput (Join-Path $here 'logs\play-out.log')
$null=$p.Handle
$p.WaitForExit()
$exitCode=$p.ExitCode
Copy-Item -LiteralPath $log -Destination (Join-Path $here "logs\play-$stamp.log")
Write-Host "Clancy exited: $exitCode"
exit $exitCode
