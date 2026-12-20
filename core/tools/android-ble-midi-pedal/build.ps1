# Builds the OpenRig test pedal APK: a phone that acts as a 4-switch Bluetooth LE MIDI footswitch,
# for developing and testing an app's Bluetooth MIDI side without a hardware footswitch.
# Java only (no Rust, no Gradle): javac, d8, aapt2, zipalign, apksigner from the Android SDK.
#
#   powershell -ExecutionPolicy Bypass -File tools\android-ble-midi-pedal\build.ps1 [-Install] [-Device <serial>]
#
# Output: dist\android-ble-midi-pedal\openrig-test-pedal.apk (a dev tool: rebuilt in place, not
# versioned). Signed with the SDK's debug key.
param(
    [switch]$Install,
    [string]$Device = ""
)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$core = (Resolve-Path (Join-Path $here "..\..")).Path
$onWindows = $env:OS -eq "Windows_NT"
$exe = if ($onWindows) { ".exe" } else { "" }
$bat = if ($onWindows) { ".bat" } else { "" }
$minSdk = 26
$targetSdk = 34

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
$androidJar = Join-Path (Newest (Join-Path $sdk "platforms") "android-*").FullName "android.jar"
$aapt2 = Join-Path $buildTools "aapt2$exe"
$d8 = Join-Path $buildTools "d8$bat"
$zipalign = Join-Path $buildTools "zipalign$exe"
$apksigner = Join-Path $buildTools "apksigner$bat"
foreach ($t in @($aapt2, $d8, $zipalign, $apksigner, $androidJar)) { if (-not (Test-Path $t)) { throw "Missing $t" } }

$stage = Join-Path $core "target\android-ble-midi-pedal"
$out = Join-Path $core "dist\android-ble-midi-pedal"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, $out | Out-Null
$classes = Join-Path $stage "classes"
New-Item -ItemType Directory -Force $classes | Out-Null

$javaSrc = @(Get-ChildItem (Join-Path $here "src") -Recurse -Filter *.java | ForEach-Object { $_.FullName })
& javac --release 11 -encoding UTF-8 '-implicit:none' -nowarn -classpath $androidJar -d $classes @javaSrc
if ($LASTEXITCODE -ne 0) { throw "javac failed" }
$classFiles = @(Get-ChildItem $classes -Recurse -Filter *.class | ForEach-Object { $_.FullName })
& $d8 --release --min-api $minSdk --lib $androidJar --output $stage @classFiles
if ($LASTEXITCODE -ne 0) { throw "d8 failed" }

$resZip = Join-Path $stage "res.zip"
& $aapt2 compile --dir (Join-Path $here "res") -o $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 compile failed" }
$unsigned = Join-Path $stage "unsigned.apk"
& $aapt2 link -o $unsigned -I $androidJar --manifest (Join-Path $here "AndroidManifest.xml") `
    --min-sdk-version $minSdk --target-sdk-version $targetSdk --version-code 1 --version-name "1.0" $resZip
if ($LASTEXITCODE -ne 0) { throw "aapt2 link failed" }

Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($unsigned, [System.IO.Compression.ZipArchiveMode]::Update)
try {
    $entry = [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $stage "classes.dex"), "classes.dex", [System.IO.Compression.CompressionLevel]::Optimal)
    $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
} finally { $zip.Dispose() }

$aligned = Join-Path $stage "aligned.apk"
& $zipalign -f -p 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { throw "zipalign failed" }
$ks = Join-Path $HOME ".android/debug.keystore"
if (-not (Test-Path $ks)) {
    New-Item -ItemType Directory -Force (Split-Path $ks) | Out-Null
    & keytool -genkeypair -keystore $ks -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
}
$apk = Join-Path $out "openrig-test-pedal.apk"
& $apksigner sign --ks $ks --ks-pass "pass:android" --key-pass "pass:android" --ks-key-alias androiddebugkey --out $apk $aligned
if ($LASTEXITCODE -ne 0) { throw "apksigner failed" }
& $apksigner verify $apk
if ($LASTEXITCODE -ne 0) { throw "apksigner verify failed" }
Write-Host ("Built {0} ({1:N0} KB)" -f $apk, ((Get-Item $apk).Length / 1KB))

if ($Install) {
    $adb = Join-Path $sdk "platform-tools\adb$exe"
    $sel = if ($Device) { @("-s", $Device) } else { @() }
    & $adb @sel install -r $apk
    if ($LASTEXITCODE -ne 0) { throw "adb install failed" }
    & $adb @sel shell am start -n fun.askit.openrig.blepedal/.PedalActivity | Out-Null
    Write-Host "Installed and started on the device"
}
