# Builds Mist Launcher and zips it for a release: .\scripts\release.ps1
# The paths of the PC it was built on are replaced, so none end up inside the exe.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root

$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$conf = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$cargo = [regex]::Match((Get-Content src-tauri\Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
if ($version -ne $conf -or $version -ne $cargo) { throw "versions differ: package.json $version, tauri.conf.json $conf, Cargo.toml $cargo" }

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$sep = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$rustup=rustup", "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$root=mist") -join $sep

if (-not (Test-Path node_modules)) { npm ci; if ($LASTEXITCODE) { throw 'npm ci failed' } }
npm run tauri -- build --no-bundle
if ($LASTEXITCODE) { throw 'the build failed' }

$exe = Join-Path $root 'src-tauri\target\release\mistlauncher.exe'
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($exe))
foreach ($p in @($env:USERPROFILE, $root, $env:USERPROFILE.Replace('\', '/'), $root.Replace('\', '/'))) {
    if ($text.IndexOf($p, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "the exe contains $p" }
}

$out = Join-Path $root 'release'
# Its own folder, emptied each time: release\MistLauncher may be a copy someone unpacked and uses.
$stage = Join-Path $out '.stage\MistLauncher'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe (Join-Path $stage 'MistLauncher.exe')
Copy-Item README.md, LICENSE, AGENTS.md $stage
Copy-Item docs, skills $stage -Recurse
$zip = Join-Path $out "MistLauncher-$version-win64.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive $stage $zip
Remove-Item (Split-Path $stage) -Recurse -Force
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
Set-Content "$zip.sha256" "$hash  MistLauncher-$version-win64.zip" -Encoding ascii
Write-Host "$zip`n$hash"
