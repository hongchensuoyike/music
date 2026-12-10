#!/usr/bin/env pwsh
# help: start
#   android-emulator.cmd                    start (or reuse) the emulator, build, install, launch
#   android-emulator.cmd -Release           release build
#   android-emulator.cmd -Avd NAME          use or create this AVD (default music-avd)
#   android-emulator.cmd -Serial SERIAL     install on an already attached device
#   android-emulator.cmd -NoStart           do not start an emulator; require one on adb
#   android-emulator.cmd -NoBuild           install the APK that was built last and launch it
#   android-emulator.cmd --build-only       build the APK only (no emulator, no install)
#   android-emulator.cmd --abi arm64-v8a    build for a real arm64 device
# help: end
#
# Builds the APK with the SDK's own tools (aapt2, d8, zipalign, apksigner) and Rune's Kotlin
# host, without Gradle: cargo builds the cdylib, kotlinc compiles dev.rune's activity plus this
# app's MusicActivity, and the two are packed against android\AndroidManifest.xml. Needs the
# Android SDK (ANDROID_HOME, or %LOCALAPPDATA%\Android\Sdk) with platform-tools, emulator, a
# system image, the NDK, a platform and build-tools; JDK 21 (java, keytool) and kotlinc; and the
# rustup target for the ABI.
#
# Set MUSIC_ANDROID_DRY_RUN=1 to print the resolved plan and exit without starting or building
# anything.
Set-StrictMode -Version Latest
# Native tools report failure through their exit code, not a PowerShell exception. cargo writes
# progress to stderr, and PowerShell 5.1 turns redirected stderr into error records, so keep
# going and check $LASTEXITCODE instead of stopping on every line.
$ErrorActionPreference = 'Continue'

$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $repoRoot
$manifestPath = Join-Path $repoRoot 'android\AndroidManifest.xml'
$libStem = 'rune_music'
$pkg = 'rune-music'

function Say([string]$Text) { Write-Host $Text -ForegroundColor Cyan }
function Step([string]$Text) { Write-Host ''; Write-Host "==> $Text" -ForegroundColor Cyan }
function Note([string]$Text) { Write-Host $Text -ForegroundColor DarkGray }
function Die([string]$Text) { Write-Host "error: $Text" -ForegroundColor Red; exit 1 }

function Show-Help {
    $inside = $false
    foreach ($line in Get-Content -LiteralPath $PSCommandPath) {
        if ($line -match '^# help: start$') { $inside = $true; continue }
        if ($line -match '^# help: end$') { break }
        if ($inside) { Write-Host ($line -replace '^# ?', '') }
    }
}

function Find-First([string[]]$Candidates) {
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return (Resolve-Path -LiteralPath $candidate).Path }
    }
    return ''
}

$avdName = 'music-avd'
$serial = ''
$abi = 'x86_64'
$noStart = $false
$noBuild = $false
$buildOnly = $false
$release = $false

for ($i = 0; $i -lt $args.Count; $i++) {
    switch -Regex ([string]$args[$i]) {
        '^(-h|--help|-help)$' { Show-Help; exit 0 }
        '^(-avd|--avd)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Avd needs an AVD name' }
            $avdName = [string]$args[$i]
            break
        }
        '^(-serial|--serial)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Serial needs an adb serial (for example emulator-5554)' }
            $serial = [string]$args[$i]
            break
        }
        '^(-abi|--abi)$' {
            $i++
            if ($i -ge $args.Count) { Die '-Abi needs x86_64 or arm64-v8a' }
            $abi = [string]$args[$i]
            break
        }
        '^(-r|-release|--release)$' { $release = $true; break }
        '^(-nostart|--no-start|-no-start)$' { $noStart = $true; break }
        '^(-nobuild|--no-build|-no-build)$' { $noBuild = $true; break }
        '^(--build-only|-buildonly|--buildonly)$' { $buildOnly = $true; break }
        default { Die "unknown argument: $($args[$i]) (try --help)" }
    }
}

switch ($abi) {
    'x86_64' { $target = 'x86_64-linux-android' }
    'arm64-v8a' { $target = 'aarch64-linux-android' }
    default { Die "unsupported ABI: $abi (expected x86_64 or arm64-v8a)" }
}

$sdk = Find-First @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path $env:LOCALAPPDATA 'Android\Sdk'))
if (-not $sdk) {
    Die 'Android SDK not found - set ANDROID_HOME or install the command-line tools to %LOCALAPPDATA%\Android\Sdk'
}

$adb = Join-Path $sdk 'platform-tools\adb.exe'
$emulator = Join-Path $sdk 'emulator\emulator.exe'
$ndk = Get-ChildItem (Join-Path $sdk 'ndk') -Directory -ErrorAction SilentlyContinue |
    Sort-Object { try { [version]$_.Name } catch { [version]'0.0.0' } } | Select-Object -Last 1
$platform = Get-ChildItem (Join-Path $sdk 'platforms') -Directory -Filter 'android-*' -ErrorAction SilentlyContinue |
    Sort-Object { try { [version]($_.Name -replace '^android-', '') } catch { [version]'0.0.0' } } | Select-Object -Last 1
$buildTools = Get-ChildItem (Join-Path $sdk 'build-tools') -Directory -ErrorAction SilentlyContinue |
    Sort-Object { try { [version]$_.Name } catch { [version]'0.0.0' } } | Select-Object -Last 1
$avdManager = Get-ChildItem (Join-Path $sdk 'cmdline-tools') -Directory -ErrorAction SilentlyContinue |
    ForEach-Object { Join-Path $_.FullName 'bin\avdmanager.bat' } |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -Last 1

if (-not $ndk) { Die "Android NDK not found under $sdk\ndk (install ndk;27.2.12479018)" }
if (-not $platform) { Die "Android platform not found under $sdk\platforms (install platforms;android-35)" }
if (-not $buildTools) { Die "Android build-tools not found under $sdk\build-tools (install build-tools;35.0.0)" }
$androidJar = Join-Path $platform.FullName 'android.jar'
$aapt2 = Join-Path $buildTools.FullName 'aapt2.exe'
$d8 = Join-Path $buildTools.FullName 'd8.bat'
$zipalign = Join-Path $buildTools.FullName 'zipalign.exe'
$apksigner = Join-Path $buildTools.FullName 'apksigner.bat'
foreach ($tool in @($androidJar, $aapt2, $d8, $zipalign, $apksigner)) {
    if (-not (Test-Path -LiteralPath $tool)) { Die "missing SDK tool: $tool" }
}
if (-not (Test-Path -LiteralPath $adb)) { Die "adb not found under $sdk (install platform-tools)" }

# JDK: java and keytool drive d8 and apksigner, and create the debug keystore.
$java = (Get-Command java.exe -ErrorAction SilentlyContinue).Source
$keytool = (Get-Command keytool.exe -ErrorAction SilentlyContinue).Source
if (-not $java -or -not $keytool) {
    $jdk = Find-First @(
        (Join-Path $env:LOCALAPPDATA 'Android\jdk-21'),
        (Join-Path $env:LOCALAPPDATA 'Android\jdk-17'),
        $env:JAVA_HOME
    )
    if ($jdk) {
        $java = Join-Path $jdk 'bin\java.exe'
        $keytool = Join-Path $jdk 'bin\keytool.exe'
    }
}
if (-not $java -or -not (Test-Path -LiteralPath $java)) { Die 'java not found - install JDK 21, set JAVA_HOME, or drop a JDK in %LOCALAPPDATA%\Android\jdk-21' }
if (-not $keytool -or -not (Test-Path -LiteralPath $keytool)) { Die 'keytool not found - install JDK 21 or set JAVA_HOME' }
$env:JAVA_HOME = Split-Path -Parent (Split-Path -Parent $java)
$env:PATH = "$env:JAVA_HOME\bin;$env:PATH"

# Kotlin compiler for Rune's Android host (dev.rune.RuneActivity and its views).
$kotlinc = (Get-Command kotlinc.bat -ErrorAction SilentlyContinue).Source
if (-not $kotlinc) {
    $kotlinc = Find-First @(
        (Join-Path $env:LOCALAPPDATA 'Android\kotlinc\bin\kotlinc.bat'),
        $env:KOTLINC
    )
}
if (-not $kotlinc -or -not (Test-Path -LiteralPath $kotlinc)) {
    Die 'kotlinc not found - install the Kotlin compiler, set KOTLINC, or drop it in %LOCALAPPDATA%\Android\kotlinc'
}
$kotlinLib = Join-Path (Split-Path -Parent (Split-Path -Parent $kotlinc)) 'lib\kotlin-stdlib.jar'

if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) { Die 'cargo is not on PATH - install Rust from https://rustup.rs' }
$rustTargets = @(& rustup target list --installed 2>$null)
if ($rustTargets -notcontains $target) { Die "rustup target $target is not installed - run: rustup target add $target" }

# The NDK's clang is the C compiler, archiver and linker for every native crate.
$prebuilt = Join-Path $ndk.FullName 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$cc = (Get-ChildItem $prebuilt -Filter "$target*-clang.cmd" -ErrorAction SilentlyContinue |
    Sort-Object Name | Select-Object -Last 1).FullName
$ar = Join-Path $prebuilt 'llvm-ar.exe'
$ranlib = Join-Path $prebuilt 'llvm-ranlib.exe'
if (-not $cc -or -not (Test-Path -LiteralPath $cc)) { Die "Android NDK clang not found for $target in $prebuilt" }
$targetEnv = $target.Replace('-', '_')
Set-Item -Path "env:CC_$targetEnv" -Value $cc
Set-Item -Path "env:AR_$targetEnv" -Value $ar
Set-Item -Path "env:RANLIB_$targetEnv" -Value $ranlib
Set-Item -Path ("env:CARGO_TARGET_" + $targetEnv.ToUpperInvariant() + "_LINKER") -Value $cc

$profile = if ($release) { 'release' } else { 'debug' }
$targetDir = if ($env:CARGO_TARGET_DIR) { (Resolve-Path -LiteralPath $env:CARGO_TARGET_DIR).Path } else { Join-Path $repoRoot 'target' }

if ($env:MUSIC_ANDROID_DRY_RUN -eq '1') {
    Say ("mode={0} profile={1} abi={2} avd={3} serial={4} noStart={5} noBuild={6}" -f
        $(if ($buildOnly) { 'build-only' } else { 'emulator' }), $profile, $abi, $avdName, $serial,
        $noStart, $noBuild)
    Say "sdk=$sdk"
    Say "ndk=$($ndk.FullName)"
    Say "platform=$($platform.Name) build-tools=$($buildTools.Name)"
    Say "java=$java"
    Say "kotlinc=$kotlinc"
    Say "target=$target cc=$cc"
    exit 0
}

function Get-AppId {
    $text = Get-Content -LiteralPath $manifestPath -Raw
    if ($text -match 'package="([^"]+)"') { return $Matches[1] }
    Die "could not read the app id from $manifestPath"
}

function Get-LaunchActivity {
    $text = Get-Content -LiteralPath $manifestPath -Raw
    if ($text -match '<activity\s+android:name="([^"]+)"') { return $Matches[1] }
    Die "could not read the launcher activity from $manifestPath"
}

function Get-ApkPath([string]$Abi) {
    Join-Path $targetDir "android\$pkg\$Abi\$pkg-$Abi.apk"
}

function Build-Apk {
    $profileArgs = if ($release) { @('--release') } else { @() }

    Step "building $pkg for $target ($profile)"
    & cargo build --manifest-path (Join-Path $repoRoot 'Cargo.toml') --target $target --lib @profileArgs
    if ($LASTEXITCODE -ne 0) { Die 'cargo build failed (see the errors above)' }

    $soPath = Join-Path $targetDir "$target\$profile\lib$libStem.so"
    if (-not (Test-Path -LiteralPath $soPath)) { Die "expected shared library not found: $soPath" }

    $metadata = & cargo metadata --format-version 1 --manifest-path (Join-Path $repoRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { Die 'cargo metadata failed' }
    $runeCrate = ($metadata | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'rune' } | Select-Object -First 1
    if (-not $runeCrate) { Die 'the rune package is missing from cargo metadata' }
    $runeKotlin = Join-Path (Split-Path -Parent ([string]$runeCrate.manifest_path)) 'android\src\main\java\dev\rune'
    $hostFiles = @(Get-ChildItem (Join-Path $runeKotlin '*.kt') -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
    if ($hostFiles.Count -eq 0) { Die "Rune's Android Kotlin host not found under $runeKotlin (is ../rune checked out?)" }
    # This app's own activity (system bar icons) compiles against Rune's host in the same pass.
    $appFiles = @(Get-ChildItem (Join-Path $repoRoot 'android\src') -Recurse -Filter '*.kt' -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
    if ($appFiles.Count -eq 0) { Die "no Kotlin activity found under $repoRoot\android\src" }
    $ktFiles = $hostFiles + $appFiles

    $out = Join-Path $targetDir "android\$pkg\$abi"
    if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
    New-Item -ItemType Directory -Force -Path (Join-Path $out 'dex') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $out "apk\lib\$abi") | Out-Null

    Step 'compiling the Rune Android host (kotlinc)'
    & $kotlinc -cp $androidJar -jvm-target 11 -d (Join-Path $out 'classes.jar') $ktFiles
    if ($LASTEXITCODE -ne 0) { Die 'kotlinc failed' }

    $d8Inputs = @((Join-Path $out 'classes.jar'))
    if (Test-Path -LiteralPath $kotlinLib) { $d8Inputs += $kotlinLib }
    Step 'dexing (d8)'
    & $d8 --lib $androidJar --min-api 26 --output (Join-Path $out 'dex') $d8Inputs
    if ($LASTEXITCODE -ne 0) { Die 'd8 failed' }

    Step 'packaging the APK (aapt2)'
    & $aapt2 compile --dir (Join-Path $repoRoot 'android\res') -o (Join-Path $out 'res.zip')
    if ($LASTEXITCODE -ne 0) { Die 'aapt2 compile failed' }
    & $aapt2 link -I $androidJar --manifest $manifestPath -o (Join-Path $out 'unaligned.apk') (Join-Path $out 'res.zip')
    if ($LASTEXITCODE -ne 0) { Die 'aapt2 link failed' }

    Copy-Item -LiteralPath (Join-Path $out 'dex\classes.dex') -Destination (Join-Path $out 'apk\classes.dex') -Force
    Copy-Item -LiteralPath $soPath -Destination (Join-Path $out "apk\lib\$abi\lib$libStem.so") -Force

    # Appending through ZipArchive leaves aapt2's entries (resources.arsc above all) untouched;
    # rewriting the archive would recompress resources.arsc and break the install. .NET throws
    # type-not-found errors non-terminating under 'Continue', so this block runs strict.
    $apkStage = Join-Path $out 'unaligned.apk'
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Stop'
    try {
        Add-Type -AssemblyName System.IO.Compression
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [System.IO.Compression.ZipFile]::Open($apkStage, [System.IO.Compression.ZipArchiveMode]::Update)
        try {
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, (Join-Path $out 'apk\classes.dex'), 'classes.dex',
                [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $soPath, "lib/$abi/lib$libStem.so",
                [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
            $entries = @($archive.Entries | ForEach-Object { $_.FullName })
        }
        finally { $archive.Dispose() }
        if ($entries -notcontains 'classes.dex' -or $entries -notcontains "lib/$abi/lib$libStem.so") {
            throw "the APK is missing classes.dex or lib/$abi/lib$libStem.so"
        }
    }
    catch { Die "could not add the dex and native library to the APK: $($_.Exception.Message)" }
    finally { $ErrorActionPreference = $previous }

    Step 'aligning and signing'
    & $zipalign -f -p 4 (Join-Path $out 'unaligned.apk') (Join-Path $out 'aligned.apk')
    if ($LASTEXITCODE -ne 0) { Die 'zipalign failed' }

    $keystore = Join-Path $targetDir 'android\debug.keystore'
    if (-not (Test-Path -LiteralPath $keystore)) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $keystore) | Out-Null
        & $keytool -genkeypair -noprompt -keystore $keystore -storepass android -keypass android `
            -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 `
            -dname 'CN=Rune Music Debug,O=Rune Music,C=CN'
        if ($LASTEXITCODE -ne 0) { Die 'keytool could not create the debug keystore' }
    }

    $apk = Get-ApkPath $abi
    & $apksigner sign --ks $keystore --ks-pass pass:android --key-pass pass:android `
        --ks-key-alias androiddebugkey --out $apk (Join-Path $out 'aligned.apk')
    if ($LASTEXITCODE -ne 0) { Die 'apksigner failed' }

    return $apk
}

function Get-OnlineDevices {
    # adb writes CRLF; trim each line before matching so a trailing \r never hides a device.
    $devices = @()
    $raw = (& $adb devices 2>$null) -join "`n"
    foreach ($line in ($raw -split "`r?`n")) {
        $line = $line.Trim()
        if ($line -match '^(\S+)\s+device$') { $devices += $Matches[1] }
    }
    return $devices
}

function Ensure-Avd([string]$Name) {
    $ini = Join-Path $env:USERPROFILE ".android\avd\$Name.ini"
    if (Test-Path -LiteralPath $ini) { return }
    if (-not $avdManager -or -not (Test-Path -LiteralPath $avdManager)) {
        Die "AVD $Name does not exist and avdmanager.bat was not found under $sdk\cmdline-tools"
    }
    $images = @(Get-ChildItem (Join-Path $sdk 'system-images') -Recurse -Filter 'system.img' -ErrorAction SilentlyContinue |
        Where-Object { $_.Directory.Name -eq 'x86_64' })
    $best = $null
    foreach ($image in $images) {
        $abiDir = $image.Directory
        $tagDir = $abiDir.Parent
        $apiDir = $tagDir.Parent
        if ($apiDir.Name -match '^android-(\d+)$') {
            $api = [int]$Matches[1]
            if (-not $best -or $api -gt $best.Api) {
                $best = [pscustomobject]@{ Api = $api; Package = "system-images;$($apiDir.Name);$($tagDir.Name);x86_64" }
            }
        }
    }
    if (-not $best) {
        Die "no x86_64 system image under $sdk\system-images (install system-images;android-35;google_apis;x86_64)"
    }
    Step "creating AVD $Name from $($best.Package)"
    'no' | & $avdManager create avd -n $Name -k $best.Package -d pixel_6 --force
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $ini)) {
        Note 'retrying without the pixel_6 device profile'
        'no' | & $avdManager create avd -n $Name -k $best.Package --force
    }
    if (-not (Test-Path -LiteralPath $ini)) { Die "could not create AVD $Name" }
}

function Wait-For-Boot($Process) {
    $deadline = (Get-Date).AddMinutes(6)
    $lastNote = Get-Date
    while ((Get-Date) -lt $deadline) {
        if ($Process -and $Process.HasExited) {
            Die "the emulator exited (code $($Process.ExitCode)) before it finished booting"
        }
        $online = @(Get-OnlineDevices)
        $current = @($online | Where-Object { $_ -like 'emulator-*' } | Select-Object -First 1)
        if ($current.Count -eq 0) { $current = @($online | Select-Object -First 1) }
        if ($current.Count -gt 0) {
            $boot = & $adb -s $current[0] shell getprop sys.boot_completed 2>$null
            if ((($boot -join '').Trim()) -eq '1') { return $current[0] }
        }
        if (((Get-Date) - $lastNote).TotalSeconds -ge 10) {
            Note '   still booting...'
            $lastNote = Get-Date
        }
        Start-Sleep -Seconds 2
    }
    Die 'the emulator did not finish booting within 6 minutes'
}

if ($buildOnly) {
    $apk = Build-Apk
    Say "APK: $apk"
    exit 0
}

# Pick the target: the named device, the one that is already attached, or a fresh emulator.
if ($abi -eq 'x86_64') {
    $online = @(Get-OnlineDevices)
    if ($serial) {
        if ($online -notcontains $serial) { Die "device $serial is not attached (adb devices: $($online -join ', '))" }
    }
    elseif ($online.Count -gt 0) {
        $pick = @($online | Where-Object { $_ -like 'emulator-*' })
        $serial = if ($pick.Count -gt 0) { $pick[0] } else { $online[0] }
        Say "reusing the attached device $serial"
    }
    elseif ($noStart) {
        Die '-NoStart was given but adb reports no device; start the emulator first or drop -NoStart'
    }
    else {
        Ensure-Avd $avdName
        Step "starting emulator $avdName"
        $emuProc = Start-Process -FilePath $emulator -ArgumentList @('-avd', $avdName, '-gpu', 'auto', '-no-boot-anim') -PassThru
        Say "emulator pid $($emuProc.Id); the first boot can take a few minutes"
        $serial = Wait-For-Boot $emuProc
        & $adb -s $serial shell input keyevent 82 2>$null | Out-Null
        & $adb -s $serial shell wm dismiss-keyguard 2>$null | Out-Null
        Say "emulator ready: $serial"
    }
}
else {
    $online = @(Get-OnlineDevices)
    if ($serial) {
        if ($online -notcontains $serial) { Die "device $serial is not attached (adb devices: $($online -join ', '))" }
    }
    elseif ($online.Count -gt 0) {
        $serial = $online[0]
        Say "reusing the attached device $serial"
    }
    else {
        Note "ABI $abi is for a real device: no emulator is started"
    }
}

if ($serial) { $env:ANDROID_SERIAL = $serial }

$apk = if ($noBuild) {
    $candidate = Get-ApkPath $abi
    if (-not (Test-Path -LiteralPath $candidate)) { Die "no APK at $candidate - run once without -NoBuild" }
    $candidate
}
else {
    Build-Apk
}

if (-not $serial) {
    Say "APK: $apk"
    Note "  install it on a connected device with: adb install -r `"$apk`""
    exit 0
}

$appId = Get-AppId
$activity = Get-LaunchActivity
Step "installing $apk"
& $adb -s $serial install -r $apk
if ($LASTEXITCODE -ne 0) { Die "adb install failed (exit $LASTEXITCODE)" }

Step "launching $appId/$activity"
& $adb -s $serial shell am start -n "$appId/$activity"
if ($LASTEXITCODE -ne 0) { Die "am start failed (exit $LASTEXITCODE)" }

Say "Music is running on $serial"
Note "  logs: adb -s $serial logcat -s Rune"
exit 0