//! OpenRig audio probe: measures openrig-audio on an Android device with a USB audio interface
//! whose output loops back into its input (a pedal's USB re-amp, or a loop cable): round-trip
//! latency per latency mode, each leg's latency, callback sizes, a long glitch run, and the
//! monitor route. A dev tool (not shipped), generic: device-specific setup (MIDI messages that
//! make the loop) comes from `probe.json`. See README.md.
//!
//! The modules build on every OS so the workspace checks and tests them; only [`android_main`]
//! is Android's.

pub mod config;
pub mod signal;
pub mod suite;
pub mod ui;

/// The APK's version name (set by build.ps1), or the crate version.
pub fn version() -> &'static str {
    option_env!("OPENRIG_PROBE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// Keeps the UI out from under Android's status and navigation bars.
pub fn system_bar_insets(ctx: &eframe::egui::Context) {
    #[cfg(target_os = "android")]
    {
        use eframe::egui;
        let Some(app) = ANDROID_APP.get() else { return };
        let r = app.content_rect();
        if r.bottom <= r.top {
            return;
        }
        let ppp = ctx.pixels_per_point();
        let screen = ctx.screen_rect().height() * ppp;
        let (top, bottom) = (r.top as f32 / ppp, (screen - r.bottom as f32).max(0.0) / ppp);
        let fill = egui::Frame::new().fill(openrig_core::theme::BG);
        if top > 0.5 {
            egui::TopBottomPanel::top("inset_top").exact_height(top).show_separator_line(false).frame(fill).show(ctx, |_| {});
        }
        if bottom > 0.5 {
            egui::TopBottomPanel::bottom("inset_bottom").exact_height(bottom).show_separator_line(false).frame(fill).show(ctx, |_| {});
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = ctx;
}

pub fn permission_granted() -> bool {
    #[cfg(target_os = "android")]
    return openrig_audio::android::record_permission_granted();
    #[cfg(not(target_os = "android"))]
    true
}

pub fn request_permission() {
    #[cfg(target_os = "android")]
    if let Err(e) = openrig_audio::android::request_record_permission() {
        log::warn!("microphone permission: {e}");
    }
}

/// NativeActivity's entry point (android-activity calls it on the app's main thread).
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::activity::WindowManagerFlags;
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("OpenRigProbe"));
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    log::info!("OpenRig audio probe v{} starting", version());
    // A run lasts a quarter of an hour without a touch; a sleeping screen also lets some Android
    // skins freeze the app.
    app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
    let _ = ANDROID_APP.set(app.clone());
    // SAFETY: android-activity keeps the activity's JNI reference valid while the app runs.
    unsafe {
        if let Err(e) = openrig_audio::android::set_activity(app.activity_as_ptr()) {
            log::warn!("no activity for the permission prompt: {e}");
        }
    }
    let dir = app.external_data_path();
    let options = eframe::NativeOptions { android_app: Some(app), renderer: eframe::Renderer::Glow, ..Default::default() };
    if let Err(e) = eframe::run_native("OpenRig audio probe", options, Box::new(move |cc| Ok(Box::new(ui::ProbeApp::new(cc, dir))))) {
        log::error!("eframe: {e}");
    }
}
