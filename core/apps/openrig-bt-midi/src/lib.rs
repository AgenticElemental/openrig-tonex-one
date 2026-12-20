//! OpenRig BT Midi (by askit.fun): a phone or tablet as a Bluetooth LE MIDI controller you
//! design. Pads, faders, knobs, XY pads, text and tilt, each placed, sized, labelled and coloured
//! freely and sending what you choose, to any Bluetooth MIDI host.
//!
//! - [`model`]: layouts (pages of controls) and their file format.
//! - [`midi`]: what a control sends, and how host messages light it.
//! - [`engine`]: touches and tilt in, MIDI out, per-control state.
//! - [`link`]: the Bluetooth LE MIDI peripheral (`openrig_midi::android::peripheral`).
//! - [`store`]: settings and layouts on disk, written in the background.
//! - [`ui`]: the screens; the app is a `RigModule` in openrig-core's shell.
//!
//! Built into an APK by `core/packaging/android/build-apk.ps1 -App apps/openrig-bt-midi`. Every
//! module builds on the desktop too (tests, and the `bt-midi-preview` window); only
//! [`android_main`] is Android's.

pub mod engine;
pub mod link;
pub mod midi;
pub mod model;
pub mod store;
pub mod templates;
pub mod ui;

/// The GitHub repository releases (and updates) come from.
pub const UPDATE_REPO: &str = "askitcommv-bit/openrig-bt-midi";

/// The version name (`0.1.0-android.7`, set by the APK builder; the crate version otherwise).
pub fn version() -> &'static str {
    option_env!("OPENRIG_ANDROID_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The APK's build number (its versionCode), or `None` outside a packaged build.
pub fn build_number() -> Option<&'static str> {
    option_env!("OPENRIG_ANDROID_BUILD")
}

/// The commit the build came from (short hash, `+` when the tree had changes).
pub fn commit() -> Option<&'static str> {
    option_env!("OPENRIG_ANDROID_COMMIT")
}

/// `v0.1.0 · build 12 · 1a2b3c4`, for About.
pub fn build_label() -> String {
    let mut s = format!("v{}", version());
    if let Some(b) = build_number() {
        s.push_str(&format!(" · build {b}"));
    }
    if let Some(c) = commit() {
        s.push_str(&format!(" · {c}"));
    }
    s
}

/// NativeActivity's entry point: openrig-core's Android runner (storage, logcat and crash log,
/// insets, Back, the updater) around the app.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: openrig_core::android::AndroidApp) {
    let _ = openrig_core::run_app_android::<ui::App>(app);
}
