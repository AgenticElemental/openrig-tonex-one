# Builds the OpenRig audio probe APK (a dev tool: measures openrig-audio on Android, see README.md)
# and copies it, versioned, to core's dist\android-audio-probe\ (the main checkout's, also when run
# from a worktree). An existing build is never overwritten.
#
#   powershell -ExecutionPolicy Bypass -File tools\android-audio-probe\build.ps1 [-Install] [-Device <serial>] [-Config <probe.json>]
#
# No Gradle: a NativeActivity (Rust, eframe) plus openrig-midi's small Java MIDI helper (for the
# optional setup messages), put together with the SDK's own tools (aapt2, javac, d8, zipalign,
# apksigner). Needs the Android SDK (build-tools, a platform), NDK r26+, a JDK 17+,
# `cargo install cargo-ndk` and `rustup target add aarch64-linux-android`.

param(
    # Build number (the N in 0.1.0.N, and the APK's versionCode). Default: the next one free.
    [int]$Build = 0,
    # Install on the connected device (adb) after building, and start it.
    [switch]$Install,
    # adb serial, when several devices are connected.
    [string]$Device = "",
    # With -Install: push this probe.json into the app's files folder before starting it.
    [string]$Config = ""
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$core = (Resolve-Path (Join-Path $here "..\..")).Path
Set-Location $core
. (Join-Path $core "packaging\release-hygiene.ps1")
$onWindows = ($PSVersionTable.PSVersion.Major -lt 6) -or $IsWindows
$exe = if ($onWindows) { ".exe" } else { "" }
$bat = if ($onWindows) { ".bat" } else { "" }

$minSdk = 29      # Android 10: AAudio complete, VOICE_PERFORMANCE input preset, android.media.midi.
$targetSdk = 34
$abi = "arm64-v8a"
$package = "fun.askit.openrig.audioprobe"

# --- Tools --------------------------------------------------------------------------------------
function Find-Sdk {
    foreach ($c in @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, (Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "Android\Sdk"), (Join-Path $HOME "Android/Sdk"), (Join-Path $HOME "Library/Android/sdk"))) {
        if ($c -and (Test-Path (Join-Path $c "platforms"))) { return (Resolve-Path $c).Path }
    }
    throw "Android SDK not found: set ANDROID_HOME"
}
function Newest([string]$dir, [string]$filter = "*") {
    Get-ChildItem $dir -Directory -Filter $filter | Where-Object { $_.Name -match '^\d+(\.\d+)*$' -or $_.Name -match '^android-\d+$' } |
        Sort-Object { [version](($_.Name -replace '^android-', '') + $(if ($_.Name -match '^android-') { '.0' } else { '' })) } |
        Select-Object -Last 1
}
$sdk = Find-Sdk
$buildTools = (Newest (Join-Path $sdk "build-tools")).FullName
$platform = (Newest (Join-Path $sdk "platforms") "android-*").FullName
$androidJar = Join-Path $platform "android.jar"
if (-not $env:ANDROID_NDK_HOME) {
    $ndk = Get-ChildItem (Join-Path $sdk "ndk") -Directory | Where-Object { $_.Name -match '^(\d+)\.' -and [int]$Matches[1] -ge 26 } |
        Sort-Object { [version]$_.Name } | Select-Object -Last 1
    if (-not $ndk) { throw "No NDK r26+ under $sdk\ndk: install one (sdkmanager 'ndk;27.0.12077973') or set ANDROID_NDK_HOME" }
    $env:ANDROID_NDK_HOME = $ndk.FullName
}
$aapt2 = Join-Path $buildTools "aapt2$exe"
$d8 = Join-Path $buildTools "d8$bat"
$zipalign = Join-Path $buildTools "zipalign$exe"
$apksigner = Join-Path $buildTools "apksigner$bat"
foreach ($t in @($aapt2, $d8, $zipalign, $apksigner, $androidJar)) { if (-not (Test-Path $t)) { throw "Missing $t" } }

# --- Version ------------------------------------------------------------------------------------
$version = (Select-String -Path (Join-Path $here "Cargo.toml") -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$dist = Join-Path (Get-ReleaseDistDir -Root $core) "android-audio-probe"
New-Item -ItemType Directory -Force $dist | Out-Null
if ($Build -le 0) {
    $Build = 1
    while (Test-Path (Join-Path $dist "openrig-audio-probe-v$version.$Build.apk")) { $Build++ }
}
$versionName = "$version.$Build"
$out = Join-Path $dist "openrig-audio-probe-v$versionName.apk"
if (Test-Path $out) { throw "Refusing to overwrite existing $out - pick another -Build or bump the version." }
Write-Host "Building OpenRig audio probe $versionName"

# --- Native library -----------------------------------------------------------------------------
$stage = Join-Path $core "target\android-audio-probe-stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Set-ReleasePathRemap -Workspace $core
$env:CARGO_ENCODED_RUSTFLAGS = $env:CARGO_ENCODED_RUSTFLAGS + [char]0x1F + "-Clink-arg=-Wl,-z,max-page-size=16384"
$env:CARGO_PROFILE_RELEASE_STRIP = "symbols"
$env:OPENRIG_PROBE_VERSION = $versionName
try {
    cargo ndk -t $abi --platform $minSdk -o (Join-Path $stage "lib") build --release --locked -p openrig-audio-probe
    if ($LASTEXITCODE -ne 0) { throw "cargo ndk build failed" }
} finally {
    Remove-Item Env:CARGO_PROFILE_RELEASE_STRIP, Env:OPENRIG_PROBE_VERSION, Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
}
$so = Join-Path $stage "lib\$abi\libopenrig_audio_probe.so"
if (-not (Test-Path $so)) { throw "Expected $so" }
Assert-NoLocalPaths -Binary $so -Workspace $core

# --- Java helper (openrig-midi) -----------------------------------------------------------------
$javaSrc = @(Get-ChildItem (Join-Path $core "crates\openrig-midi\android\java") -Recurse -Filter *.java | ForEach-Object { $_.FullName })
$classes = Join-Path $stage "classes"
New-Item -ItemType Directory -Force $classes | Out-Null
& javac --release 11 -encoding UTF-8 '-implicit:none' -nowarn -classpath $androidJar -d $classes @javaSrc
if ($LASTEXITCODE -ne 0) { throw "javac failed" }
$classFiles = @(Get-ChildItem $classes -Recurse -Filter *.class | ForEach-Object { $_.FullName })
& $d8 --release --min-api $minSdk --lib $androidJar --output $stage @classFiles
if ($LASTEXITCODE -ne 0) { throw "d8 failed" }
$dex = Join-Path $stage "classes.dex"
Assert-NoLocalPaths -Binary $dex -Workspace $core

# --- APK ----------------------------------------------------------------------------------------
$resZip = Join-Path $stage "res.zip"
& $aapt2 compile --dir (Join-Path $here "res") -o $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 compile failed" }
$unsigned = Join-Path $stage "unsigned.apk"
& $aapt2 link -o $unsigned -I $androidJar --manifest (Join-Path $here "AndroidManifest.xml") `
    --min-sdk-version $minSdk --target-sdk-version $targetSdk --version-code $Build --version-name $versionName `
    --auto-add-overlay $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 link failed" }

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($unsigned, [System.IO.Compression.ZipArchiveMode]::Update)
try {
    foreach ($e in @(@($dex, "classes.dex"), @($so, "lib/$abi/libopenrig_audio_probe.so"))) {
        $entry = [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $e[0], $e[1], [System.IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    }
} finally { $zip.Dispose() }

$aligned = Join-Path $stage "aligned.apk"
& $zipalign -f -p 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { throw "zipalign failed" }
# A dev tool: the SDK's debug key.
$ks = Join-Path $HOME ".android/debug.keystore"
if (-not (Test-Path $ks)) {
    New-Item -ItemType Directory -Force (Split-Path $ks) | Out-Null
    & keytool -genkeypair -keystore $ks -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
    if ($LASTEXITCODE -ne 0) { throw "keytool failed" }
}
$signed = Join-Path $stage "signed.apk"
& $apksigner sign --ks $ks --ks-pass "pass:android" --key-pass "pass:android" --ks-key-alias androiddebugkey --out $signed $aligned
if ($LASTEXITCODE -ne 0) { throw "apksigner failed" }

Copy-Item $signed $out
$hash = (Get-FileHash -Path $out -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$out.sha256" -Value "$hash  $(Split-Path -Leaf $out)" -Encoding Ascii
Write-Host "Built $out ($([Math]::Round((Get-Item $out).Length / 1MB, 1)) MB)"

if ($Install) {
    $adbArgs = @()
    if ($Device) { $adbArgs += @("-s", $Device) }
    & adb @adbArgs install -r $out
    if ($LASTEXITCODE -ne 0) { throw "adb install failed" }
    if ($Config) {
        & adb @adbArgs shell mkdir -p "/sdcard/Android/data/$package/files" | Out-Null
        & adb @adbArgs push $Config "/sdcard/Android/data/$package/files/probe.json" | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "adb push of $Config failed" }
        Write-Host "Pushed $Config as probe.json"
    }
    & adb @adbArgs shell am start -n "$package/android.app.NativeActivity" | Out-Null
    Write-Host "Installed and started"
}
