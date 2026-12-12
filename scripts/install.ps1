#requires -Version 5.1
<#
    Music: put the app on the Windows Desktop and in the Start menu.

        scripts\install.cmd              # release build (if needed) + both shortcuts
        scripts\install.cmd -Remove      # delete both shortcuts
        scripts\install.cmd -Debug       # shortcut to the debug build instead
        scripts\install.cmd -Quick       # no build, use whatever binary exists

    The .exe carries the app icon in its own resource table (build.rs compiles
    assets\app-icon.ico into it), so Explorer shows the mark without help. The shortcuts still
    name assets\app-icon.ico in IconLocation, which keeps their icon right for a -Quick install
    of an older binary. The window, taskbar and Alt+Tab icon comes from the app itself:
    rune::set_app_icon decodes assets\app-icon-512.png at startup. All three files are rendered
    from assets\app-icon.svg, the source of truth.

    Shortcuts point at the built binary, not at run.cmd, so a double click opens the player
    without a console window (release builds carry windows_subsystem = "windows").
#>
$ErrorActionPreference = 'Stop'

$remove = $false
$quick = $false
$help = $false
$profileName = 'release'
foreach ($arg in $args) {
    switch -Regex ([string]$arg) {
        '^-(Remove|remove|r)$' { $remove = $true }
        '^-(Quick|quick|q)$'   { $quick = $true }
        '^-(Debug|debug|d)$'   { $profileName = 'debug' }
        '^-(Help|help|h|\?)$'  { $help = $true }
        default {
            Write-Host "unknown argument: $arg (-Remove, -Quick, -Debug)" -ForegroundColor Red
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

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target\$profileName\rune-music.exe"
$icon = Join-Path $root 'assets\app-icon.ico'

$desktop = [Environment]::GetFolderPath('Desktop')
$programs = [Environment]::GetFolderPath('Programs')
$links = @(
    (Join-Path $desktop 'Music.lnk'),
    (Join-Path $programs 'Music.lnk')
)

# Shortcuts written by older builds, removed alongside the current ones.
$legacyLinks = @(
    (Join-Path $desktop 'Rune Music.lnk'),
    (Join-Path $programs 'Rune Music.lnk')
)

if ($remove) {
    foreach ($link in ($links + $legacyLinks)) {
        if (Test-Path -LiteralPath $link) {
            Remove-Item -LiteralPath $link -Force
            Write-Host "removed $link" -ForegroundColor DarkGray
        }
    }
    Write-Host 'Music shortcuts removed.' -ForegroundColor Cyan
    exit 0
}

# rustup installs to %USERPROFILE%\.cargo\bin, which a fresh shell or a shortcut does not always
# have on PATH.
if (-not $quick -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path (Join-Path $cargoBin 'cargo.exe')) { $env:Path = "$cargoBin;$env:Path" }
}

if (-not $quick -and -not (Test-Path $exe)) {
    Write-Host "building ($profileName): the first release build compiles the whole Rune stack." -ForegroundColor Cyan
    $cargoArgs = @('build', '--bin', 'rune-music')
    if ($profileName -eq 'release') { $cargoArgs += '--release' }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host 'build failed, no shortcuts written.' -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

if (-not (Test-Path $exe)) {
    Write-Host "no binary at $exe; run scripts\run.cmd once, then re-run this." -ForegroundColor Red
    exit 1
}

$shell = New-Object -ComObject WScript.Shell
foreach ($link in $links) {
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $root
    $shortcut.IconLocation = "$icon,0"
    $shortcut.Description = 'Music: personal music library on Cloudflare R2'
    $shortcut.Save()
    Write-Host "created $link" -ForegroundColor DarkGray
}

Write-Host "Music is on the Desktop and in the Start menu ($profileName)." -ForegroundColor Cyan
