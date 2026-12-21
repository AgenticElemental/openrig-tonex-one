//! Desktop panic log writer so silent GUI exits (such as `windows_subsystem = "windows"`
//! GPU device-lost panics) leave a clear diagnostic trace in `<data_dir>/last-crash.log`.

use std::backtrace::Backtrace;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::meta::AppMeta;

struct CrashContext {
    log_path: PathBuf,
    product: String,
    version: String,
    started_at: Instant,
}

static CONTEXT: OnceLock<CrashContext> = OnceLock::new();
static RENDERER: Mutex<String> = Mutex::new(String::new());
static INSTALLED: Once = Once::new();

pub(crate) fn install(meta: &AppMeta) {
    let _ = CONTEXT.set(CrashContext {
        log_path: meta.data_dir().join("last-crash.log"),
        product: meta.product_name.clone(),
        version: meta.version.clone(),
        started_at: Instant::now(),
    });
    INSTALLED.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            write_crash_report(info);
            prev(info);
        }));
    });
}

pub(crate) fn set_renderer(label: &str) {
    if let Ok(mut guard) = RENDERER.lock() {
        guard.clear();
        guard.push_str(label);
    }
}

fn format_payload(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

fn write_crash_report(info: &std::panic::PanicHookInfo<'_>) {
    let Some(ctx) = CONTEXT.get() else {
        return;
    };
    if let Some(parent) = ctx.log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let uptime_s = ctx.started_at.elapsed().as_secs_f64();
    let renderer = RENDERER
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "<unknown>".to_string());
    let thread = std::thread::current();
    let thread_name = thread.name().unwrap_or("<unnamed>");
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<unknown>".to_string());
    let payload = format_payload(info);
    let display_off = crate::display_power::is_display_off();
    let bt = Backtrace::force_capture();

    let report = format!(
        "=== OpenRig Crash Report ===\n\
         unix_secs: {unix_secs}\n\
         uptime_s:  {uptime_s:.2}\n\
         product:   {} v{}\n\
         renderer:  {renderer}\n\
         display_off: {display_off}\n\
         thread:    {thread_name}\n\
         location:  {location}\n\
         panic:     {payload}\n\
         \nbacktrace:\n{bt}\n",
        ctx.product, ctx.version,
    );

    if let Ok(mut file) = std::fs::File::create(&ctx.log_path) {
        let _ = file.write_all(report.as_bytes());
        let _ = file.flush();
    }
}
