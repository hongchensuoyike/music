#requires -Version 5.1
<#
    Music: build the Windows app and stage a copy you can move elsewhere.

        scripts\build-windows.ps1              # release build -> dist\Music\
        scripts\build-windows.ps1 -Debug       # unoptimized build instead
        scripts\build-windows.ps1 -Zip         # also dist\Music-<version>-win-x64.zip
        scripts\build-windows.ps1 -Quick       # no build, stage whatever binary exists
        scripts\build-windows.ps1 -Help        # show this text

    scripts\build-windows.cmd is the same thing for a double click.

    The result is one self-contained file: the fonts, the CJK font and the window icon go in
    with include_bytes!, and build.rs compiles assets\app-icon.ico into the exe's resource
    table, so Explorer shows the app's mark on the staged copy itself.

    A running window locks target\<profile>\rune-music.exe, so this script closes the app
    before it builds; nothing else is touched.
#>
$ErrorActionPreference = 'Stop'

$debug = $false
$quick = $false
$zip = $false
$help = $false
foreach ($arg in $args) {
    switch -Regex ([string]$arg) {
        '^-(Debug|debug|d)$'  { $debug = $true }
        '^-(Quick|quick|q)$'  { $quick = $true }
        '^-(Zip|zip|z)$'      { $zip = $true }
        '^-(Help|help|h|\?)$' { $help = $true }
        default {
            Write-Host "unknown argument: $arg (-Debug, -Quick, -Zip, -Help)" -ForegroundColor Red
            exit 1
        }
    }
}

if ($help) {
    $lines = @(Get-Content -LiteralPath $PSCommandPath)
    $end = [Array]::IndexOf($lines, '#>')
    if ($end -lt 0) { $end = $lines.Count - 1 }
    $lines[0..$end] | Write-Host
    exit 0
}

# The repo root is the parent of the folder holding this script.
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$profileName = if ($debug) { 'debug' } else { 'release' }
$exe = Join-Path $root "target\$profileName\rune-music.exe"
$stage = Join-Path $root 'dist\Music'

# The package version names the zip: the first version = "..." line in Cargo.toml is the
# package's own.
$version = '0.0.0'
$line = Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"([^"]+)"' |
    Select-Object -First 1
if ($line) { $version = $line.Matches[0].Groups[1].Value }

# rustup installs to %USERPROFILE%\.cargo\bin, which a shell opened from Explorer does not
# always have on PATH.
if (-not $quick -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path (Join-Path $cargoBin 'cargo.exe')) { $env:Path = "$cargoBin;$env:Path" }
}

if (-not $quick) {
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargo) {
        Write-Host 'Rust toolchain not found. Install it from https://rustup.rs and re-run.' -ForegroundColor Red
        exit 1
    }

    # The app links the sibling Rune checkout, not a crates.io release.
    $runeRoot = Join-Path (Split-Path -Parent $root) 'rune'
    if (-not (Test-Path (Join-Path $runeRoot 'Cargo.toml'))) {
        Write-Host "no Rune checkout at $runeRoot - Music builds against that sibling tree." -ForegroundColor Red
        exit 1
    }

    # Windows keeps a running exe locked, so a build cannot replace it.
    $running = Get-Process -Name rune-music -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host 'closing the running Music window so the exe can be replaced.' -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 400
    }

    $cargoArgs = @('build', '--bin', 'rune-music')
    if (-not $debug) { $cargoArgs += '--release' }

    Write-Host "Music  build ($profileName)" -ForegroundColor Cyan
    Write-Host "  dir: $root"
    Write-Host "  cmd: cargo $($cargoArgs -join ' ')" -ForegroundColor DarkGray
    if (-not (Test-Path $exe)) {
        Write-Host '  first build compiles the whole Rune stack; this takes a few minutes.' -ForegroundColor DarkGray
    }

    $started = Get-Date
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host "build failed (cargo exit $LASTEXITCODE); nothing was staged." -ForegroundColor Red
        exit $LASTEXITCODE
    }
    Write-Host ("  built in {0:n0}s" -f ((Get-Date) - $started).TotalSeconds) -ForegroundColor DarkGray
}

if (-not (Test-Path $exe)) {
    Write-Host "no binary at $exe; run scripts\build-windows.ps1 without -Quick once." -ForegroundColor Red
    exit 1
}

# Stage a clean folder: a stale file next to the new exe would be a lie about what shipped.
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'rune-music.exe')

$mb = [math]::Round((Get-Item (Join-Path $stage 'rune-music.exe')).Length / 1MB, 1)
Write-Host "staged $stage ($mb MB, $profileName)" -ForegroundColor Cyan

if ($zip) {
    $zipPath = Join-Path $root "dist\Music-$version-win-x64.zip"
    if (Test-Path $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zipPath
    $zipMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 1)
    Write-Host "wrote   $zipPath ($zipMb MB)" -ForegroundColor Cyan
}

exit 0
