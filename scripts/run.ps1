#requires -Version 5.1
<#
    Rune Music launcher (Windows)

    Opens the app window for this checkout. Cargo does the incremental build, so the
    first run pays for the whole Rune stack and later runs start in a second or two.

        .\run.ps1                                        # debug build, open the window
        .\run.ps1 -Release                               # release build (slow first time)
        .\run.ps1 --snap snapshots\shot.png --scene music --settle   # args go to the binary

    Everything that is not -Release / --release is passed straight to rune-music.
    There is deliberately no param() block: PowerShell would turn --snap into a
    named parameter and refuse it.
#>
$ErrorActionPreference = 'Stop'

$release = $false
$pass = New-Object System.Collections.Generic.List[string]
foreach ($arg in $args) {
    if ($arg -in @('-Release', '--release', '-r')) {
        $release = $true
    } else {
        $pass.Add([string]$arg)
    }
}

# The repo root is the parent of the folder holding this script.
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$profileName = if ($release) { 'release' } else { 'debug' }
$exe = Join-Path $root "target\$profileName\rune-music.exe"

# rustup installs to %USERPROFILE%\.cargo\bin, which a fresh shell or a desktop
# shortcut does not always have on PATH.
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path (Join-Path $cargoBin 'cargo.exe')) {
        $env:Path = "$cargoBin;$env:Path"
    }
}

$cargo = Get-Command cargo -ErrorAction SilentlyContinue

# No toolchain but a built binary: launch what is there instead of failing.
if (-not $cargo -and (Test-Path $exe)) {
    Write-Host "cargo not found - starting the existing $profileName build." -ForegroundColor Yellow
    & $exe @pass
    exit $LASTEXITCODE
}
if (-not $cargo) {
    Write-Host 'Rust toolchain not found. Install it from https://rustup.rs and re-run.' -ForegroundColor Red
    exit 1
}

$cargoArgs = @('run', '--bin', 'rune-music')
if ($release) { $cargoArgs += '--release' }
if ($pass.Count -gt 0) {
    $cargoArgs += '--'
    $cargoArgs += $pass
}

Write-Host "Rune Music  ($profileName)" -ForegroundColor Cyan
Write-Host "  dir: $root"
Write-Host "  cmd: cargo $($cargoArgs -join ' ')" -ForegroundColor DarkGray
if (-not (Test-Path $exe)) {
    Write-Host '  first build downloads and compiles the Rune stack; this takes a few minutes.' -ForegroundColor DarkGray
}

& cargo @cargoArgs
$code = $LASTEXITCODE
if ($code -ne 0) {
    Write-Host "Rune Music exited with code $code." -ForegroundColor Red
}
exit $code
