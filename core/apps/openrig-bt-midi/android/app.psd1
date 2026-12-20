# What core/packaging/android/build-apk.ps1 builds for OpenRig BT Midi. Paths are relative to
# apps/openrig-bt-midi.
@{
    Name           = "OpenRig BT Midi"
    # dist/<DistFolder>/<DistName>-v<version>-android.<N>.apk (core's updater looks for it on GitHub).
    DistName       = "OpenRig-BT-Midi"
    DistFolder     = "openrig-bt-midi"
    Package        = "fun.askit.openrig.btmidi"
    Crate          = "openrig-bt-midi"
    LibName        = "openrig_bt_midi"
    # Android 8.0: BLE advertising with scan replies and GATT server notifications behave.
    MinSdk         = 26
    TargetSdk      = 35
    Workspace      = "../.."
    Abis           = @("arm64-v8a")
    # OpenRig's Java helpers the Rust side drives over JNI: the BLE MIDI peripheral and its
    # foreground service (openrig-midi); the activity, window, prompt, tilt, files and updater
    # (openrig-core).
    Java           = @("../../crates/openrig-midi/android/java", "../../crates/openrig-core/android/java")
    Res            = "android/res"
    Manifest       = "android/AndroidManifest.xml"
    LaunchActivity = "fun.askit.openrig.core.OpenRigActivity"
}
