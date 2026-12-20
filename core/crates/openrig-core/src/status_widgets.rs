//! Status-bar widgets for the local clock, battery level and processor die temperature.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, RichText, Sense, Stroke};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryInfo {
    pub percent: u8,
    pub charging: bool,
}

static HOST_BATTERY_CACHE: Mutex<Option<(Instant, Option<BatteryInfo>)>> = Mutex::new(None);
const BATTERY_POLL_EVERY: Duration = Duration::from_secs(15);

/// Poll the host device's battery (cached every 15 s). Returns `None` on desktops with no battery.
pub fn host_battery() -> Option<BatteryInfo> {
    if let Ok(guard) = HOST_BATTERY_CACHE.lock() {
        if let Some((at, cached)) = *guard {
            if at.elapsed() < BATTERY_POLL_EVERY {
                return cached;
            }
        }
    }
    let fresh = query_host_battery();
    if let Ok(mut guard) = HOST_BATTERY_CACHE.lock() {
        *guard = Some((Instant::now(), fresh));
    }
    fresh
}

#[cfg(windows)]
fn query_host_battery() -> Option<BatteryInfo> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut st: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut st) };
    if ok == 0 {
        return None;
    }
    // 128 = No system battery; 255 = Unknown.
    if (st.BatteryFlag & 128) != 0 || st.BatteryLifePercent > 100 {
        return None;
    }
    let charging = st.ACLineStatus == 1 || (st.BatteryFlag & 8) != 0;
    Some(BatteryInfo {
        percent: st.BatteryLifePercent,
        charging,
    })
}

#[cfg(target_os = "android")]
fn query_host_battery() -> Option<BatteryInfo> {
    use jni::objects::{JClass, JValue};
    let jvm = crate::android::jvm::get().ok()?;
    let mut env = jvm.vm.attach_current_thread().ok()?;
    let cls: &JClass = jvm.platform.as_obj().into();
    let raw = env
        .call_static_method(
            cls,
            "batteryStatus",
            "(Landroid/content/Context;)I",
            &[JValue::Object(jvm.app_context.as_obj())],
        )
        .and_then(|v| v.i())
        .ok()?;
    if raw < 0 {
        return None;
    }
    Some(BatteryInfo {
        percent: (raw & 0xFF).min(100) as u8,
        charging: (raw & 0x100) != 0,
    })
}

#[cfg(all(unix, not(target_os = "android")))]
fn query_host_battery() -> Option<BatteryInfo> {
    let rd = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let cap: u8 = std::fs::read_to_string(p.join("capacity"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        let charging = matches!(status.trim(), "Charging" | "Full");
        return Some(BatteryInfo {
            percent: cap.min(100),
            charging,
        });
    }
    None
}

/// Local wall-clock time formatted as `HH:MM`.
pub fn local_clock_hhmm() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut st) };
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    }
    #[cfg(unix)]
    {
        let mut t: libc::time_t = 0;
        unsafe { libc::time(&mut t) };
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&t, &mut tm) };
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

/// Paint a compact, legible vector battery icon with fill level and charging lightning bolt.
pub fn paint_battery_icon(painter: &egui::Painter, rect: egui::Rect, info: BatteryInfo) {
    let color = if info.charging {
        theme::OK
    } else if info.percent <= 15 {
        theme::ERR
    } else if info.percent <= 28 {
        theme::WARN
    } else {
        theme::TEXT
    };

    let nub_w = 2.2;
    let body = egui::Rect::from_min_max(
        rect.min,
        pos2((rect.max.x - nub_w - 1.0).max(rect.min.x + 8.0), rect.max.y),
    );
    let nub = egui::Rect::from_center_size(
        pos2(body.max.x + 1.0 + nub_w * 0.5, body.center().y),
        vec2(nub_w, body.height() * 0.48),
    );

    // Outer shell + positive terminal nub.
    painter.rect_stroke(
        body,
        CornerRadius::same(2),
        Stroke::new(1.2_f32, color.gamma_multiply(0.9)),
        egui::StrokeKind::Inside,
    );
    painter.rect_filled(nub, CornerRadius::same(1), color.gamma_multiply(0.9));

    // Inner fill level bar.
    let inner = body.shrink(2.2);
    let frac = (info.percent as f32 / 100.0).clamp(0.0, 1.0);
    if frac > 0.02 {
        let fill_rect = egui::Rect::from_min_max(
            inner.min,
            pos2(inner.min.x + inner.width() * frac, inner.max.y),
        );
        let fill_col = if info.charging {
            color.gamma_multiply(0.55)
        } else {
            color
        };
        painter.rect_filled(fill_rect, CornerRadius::same(1), fill_col);
    }

    // Crisp lightning bolt centered over the battery body while charging.
    if info.charging {
        let c = body.center();
        let h = body.height() * 0.42;
        let w = body.width() * 0.22;
        let pts = [
            pos2(c.x + w * 0.35, c.y - h),
            pos2(c.x - w, c.y + h * 0.08),
            pos2(c.x + w * 0.1, c.y + h * 0.08),
            pos2(c.x - w * 0.35, c.y + h),
            pos2(c.x + w, c.y - h * 0.08),
            pos2(c.x - w * 0.1, c.y - h * 0.08),
        ];
        painter.add(egui::Shape::convex_polygon(
            pts[..3].to_vec(),
            Color32::WHITE,
            Stroke::NONE,
        ));
        painter.add(egui::Shape::convex_polygon(
            pts[3..].to_vec(),
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}

/// Render the local clock (`HH:MM`) and battery icon + percentage (if host or device has a battery).
/// Designed to be placed inside a `right_to_left` status bar row.
pub fn show_status_clock_and_battery(ui: &mut egui::Ui, device_battery_pct: Option<u8>) {
    show_status_clock_and_battery_sized(ui, device_battery_pct, 11.5);
}

/// Same as [`show_status_clock_and_battery`] with an explicit monospace font size so adjacent
/// status readouts (e.g. temperature) share an identical visual weight and text baseline.
pub fn show_status_clock_and_battery_sized(
    ui: &mut egui::Ui,
    device_battery_pct: Option<u8>,
    font_size: f32,
) {
    // 1. Local clock (HH:MM)
    let clock = local_clock_hhmm();
    ui.label(
        RichText::new(clock)
            .monospace()
            .size(font_size)
            .color(theme::MUTED),
    )
    .on_hover_text("Local time");

    // 2. Host device battery (tablet / phone / laptop; hidden on AC-only desktop)
    if let Some(bat) = host_battery() {
        ui.label(RichText::new("·").size(font_size).color(theme::MUTED));
        let tip = if bat.charging {
            format!("Device battery: {}% (Charging)", bat.percent)
        } else {
            format!("Device battery: {}%", bat.percent)
        };
        let txt_col = if bat.charging {
            theme::OK
        } else if bat.percent <= 15 {
            theme::ERR
        } else if bat.percent <= 28 {
            theme::WARN
        } else {
            theme::MUTED
        };
        ui.label(
            RichText::new(format!("{}%", bat.percent))
                .monospace()
                .size(font_size)
                .color(txt_col),
        )
        .on_hover_text(&tip);
        let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 11.0), Sense::hover());
        paint_battery_icon(ui.painter(), rect, bat);
        resp.on_hover_text(&tip);
    }

    // 3. Connected hardware pedal battery (when reported by the active device driver)
    if let Some(pct) = device_battery_pct {
        let info = BatteryInfo {
            percent: pct.min(100),
            charging: false,
        };
        ui.label(RichText::new("·").size(font_size).color(theme::MUTED));
        let tip = format!("Pedal battery: {}%", info.percent);
        ui.label(
            RichText::new(format!("Pedal {}%", info.percent))
                .monospace()
                .size(font_size)
                .color(if info.percent <= 15 {
                    theme::ERR
                } else {
                    theme::MUTED
                }),
        )
        .on_hover_text(&tip);
        let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 11.0), Sense::hover());
        paint_battery_icon(ui.painter(), rect, info);
        resp.on_hover_text(&tip);
    }
}

/// Convert whole degrees Celsius to the nearest whole degree Fahrenheit.
pub fn celsius_to_fahrenheit(c: u8) -> i32 {
    ((c as i32) * 9 + 2) / 5 + 32
}

pub fn format_die_temp(temp_c: u8, fahrenheit: bool) -> String {
    if fahrenheit {
        format!("{}°F", celsius_to_fahrenheit(temp_c))
    } else {
        format!("{temp_c}°C")
    }
}

pub fn die_temp_color(temp_c: u8, normal: Color32) -> Color32 {
    if temp_c >= 85 {
        theme::ERR
    } else if temp_c >= 75 {
        theme::WARN
    } else {
        normal
    }
}

/// Show the processor die temperature with a persistent choice of display unit.
pub fn show_die_temp(
    ui: &mut egui::Ui,
    temp_c: u8,
    font_size: f32,
    normal_color: Color32,
) -> egui::Response {
    let is_f = crate::ui_prefs::temp_unit_fahrenheit(ui.ctx());
    let col = die_temp_color(temp_c, normal_color);
    let resp = ui
        .add(
            egui::Label::new(
                RichText::new(format_die_temp(temp_c, is_f))
                    .monospace()
                    .size(font_size)
                    .strong()
                    .color(col),
            )
            .sense(Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        crate::ui_prefs::set_temp_unit_fahrenheit(ui.ctx(), !is_f);
    }
    resp.context_menu(|ui| {
        for (fahrenheit, label) in [(false, "Celsius (°C)"), (true, "Fahrenheit (°F)")] {
            if ui.selectable_label(is_f == fahrenheit, label).clicked() {
                crate::ui_prefs::set_temp_unit_fahrenheit(ui.ctx(), fahrenheit);
                ui.close_menu();
            }
        }
    });
    resp.on_hover_text(format!(
        "{temp_c}°C / {}°F\n\
         Internal processor silicon die temperature, typically 15-25°C warmer than the outer chassis.\n\
         Warm at >= 75°C, hot at >= 85°C.\n\
         Click to toggle °C / °F, or right-click for units",
        celsius_to_fahrenheit(temp_c)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celsius_to_fahrenheit_rounds_to_nearest_degree() {
        assert_eq!(celsius_to_fahrenheit(0), 32);
        assert_eq!(celsius_to_fahrenheit(1), 34);
        assert_eq!(celsius_to_fahrenheit(48), 118);
        assert_eq!(celsius_to_fahrenheit(100), 212);
        assert_eq!(celsius_to_fahrenheit(u8::MAX), 491);
    }

    #[test]
    fn format_die_temp_uses_selected_unit() {
        assert_eq!(format_die_temp(48, false), "48°C");
        assert_eq!(format_die_temp(48, true), "118°F");
    }

    #[test]
    fn die_temp_color_uses_celsius_thresholds() {
        let normal = Color32::WHITE;
        assert_eq!(die_temp_color(74, normal), normal);
        assert_eq!(die_temp_color(75, normal), theme::WARN);
        assert_eq!(die_temp_color(84, normal), theme::WARN);
        assert_eq!(die_temp_color(85, normal), theme::ERR);
        assert_eq!(die_temp_color(100, normal), theme::ERR);
    }
}
