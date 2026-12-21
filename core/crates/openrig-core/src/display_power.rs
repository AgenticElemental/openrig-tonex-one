//! Tracks monitor power and system sleep state so OpenRig stops submitting GPU frames
//! while the display is turned off or resuming from sleep.
//!
//! On Windows, submitting DX12 `Present` calls continuously while the display is off and
//! during the immediate post-wake modeset window can collide with GPU driver resume paths.
//! A hidden, never-shown top-level message window listens for `GUID_CONSOLE_DISPLAY_STATE`
//! (`PBT_POWERSETTINGCHANGE`) and system suspend/resume broadcasts (`PBT_APMSUSPEND`,
//! `PBT_APMRESUMEAUTOMATIC`), pauses UI repaints while the display is off, and wakes the
//! UI once after a brief post-wake grace period.

use std::sync::atomic::{AtomicBool, Ordering};

static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);

/// Delay after monitor power-on or system resume before resuming GPU presentation,
/// giving DWM and the GPU driver time to complete display modeset cleanly.
#[cfg(target_os = "windows")]
const WAKE_GRACE_MS: u32 = 1500;

/// Returns `true` while the display is powered off, the system is suspending, or the
/// brief post-wake modeset grace window is still active.
pub fn is_display_off() -> bool {
    DISPLAY_OFF.load(Ordering::Acquire)
}

/// Starts the platform display-power monitor once per process.
pub fn start() {
    #[cfg(target_os = "windows")]
    win::start_once();
}

/// Pure transition logic for `GUID_CONSOLE_DISPLAY_STATE` (`0 = Off`, `1 = On`, `2 = Dimmed`).
/// Returns `true` if the caller should arm the delayed post-wake timer to clear `DISPLAY_OFF`.
#[cfg(any(target_os = "windows", test))]
fn on_console_display_state(state: u32) -> bool {
    match state {
        0 => {
            DISPLAY_OFF.store(true, Ordering::Release);
            false
        }
        _ => DISPLAY_OFF.load(Ordering::Acquire),
    }
}

#[cfg(target_os = "windows")]
mod win {
    use std::ptr;
    use std::sync::Once;

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Power::{
        RegisterPowerSettingNotification, POWERBROADCAST_SETTING,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer,
        RegisterClassW, SetTimer, DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMRESUMEAUTOMATIC,
        PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST,
        WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    use super::{on_console_display_state, DISPLAY_OFF, WAKE_GRACE_MS};
    use std::sync::atomic::Ordering;

    const GUID_CONSOLE_DISPLAY_STATE: GUID =
        GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
    const WAKE_TIMER_ID: usize = 1;

    fn guid_eq(a: &GUID, b: &GUID) -> bool {
        a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
    }

    static STARTED: Once = Once::new();

    pub fn start_once() {
        STARTED.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("openrig-display-power".into())
                .spawn(run_loop);
        });
    }

    fn run_loop() {
        let class_name: Vec<u16> = "OpenRigDisplayPowerMonitor\0".encode_utf16().collect();
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: ptr::null_mut(),
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };

        unsafe {
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }
            let _notify = RegisterPowerSettingNotification(
                hwnd,
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            );
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_POWERBROADCAST => {
                let event = wparam as u32;
                match event {
                    PBT_APMSUSPEND => {
                        KillTimer(hwnd, WAKE_TIMER_ID);
                        DISPLAY_OFF.store(true, Ordering::Release);
                    }
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                        if DISPLAY_OFF.load(Ordering::Acquire) {
                            SetTimer(hwnd, WAKE_TIMER_ID, WAKE_GRACE_MS, None);
                        }
                    }
                    PBT_POWERSETTINGCHANGE if lparam != 0 => {
                        let pbs = lparam as *const POWERBROADCAST_SETTING;
                        if guid_eq(&(*pbs).PowerSetting, &GUID_CONSOLE_DISPLAY_STATE)
                            && (*pbs).DataLength >= 4
                        {
                            let state = ptr::read_unaligned(
                                ptr::addr_of!((*pbs).Data) as *const u32,
                            );
                            if state == 0 {
                                KillTimer(hwnd, WAKE_TIMER_ID);
                                on_console_display_state(0);
                            } else if on_console_display_state(state) {
                                SetTimer(hwnd, WAKE_TIMER_ID, WAKE_GRACE_MS, None);
                            }
                        }
                    }
                    _ => {}
                }
                1
            }
            WM_TIMER if wparam == WAKE_TIMER_ID => {
                KillTimer(hwnd, WAKE_TIMER_ID);
                DISPLAY_OFF.store(false, Ordering::Release);
                crate::wake::wake();
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_state_transitions_track_off_and_wake() {
        DISPLAY_OFF.store(false, Ordering::Release);
        assert!(!on_console_display_state(1));
        assert!(!is_display_off());

        assert!(!on_console_display_state(0));
        assert!(is_display_off());

        assert!(on_console_display_state(1));
        assert!(is_display_off());

        DISPLAY_OFF.store(false, Ordering::Release);
        assert!(!on_console_display_state(2));
        assert!(!is_display_off());
    }
}
