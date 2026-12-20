//! The Bluetooth side, as the UI sees it: one state to show, `send`, and the host's messages.
//!
//! On Android this drives `openrig_midi::android::peripheral` (the phone advertises as a BLE MIDI
//! device; hosts connect to it). It asks for the "Nearby devices" permission once, waits for
//! Bluetooth to be on, starts, and restarts when Bluetooth comes back. In the desktop preview
//! there's no Bluetooth: messages go to the log.
//!
//! Round-trip tests (see `tools/ble-midi-probe/`), both answered on the Bluetooth thread:
//! - the probe: a host that sends SysEx `F0 7D 4F 52 50 <data> F7` ("ORP", non-commercial id
//!   7D) gets `F0 7D 4F 52 51 <data> F7` back at once, always;
//! - Echo ([`Link::set_echo`], off at every start): every packet comes back unchanged, for hosts
//!   that time any message (the desktop OpenRig's Bluetooth test).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most host messages kept while the UI isn't drawing (the app in the background).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
const INBOX_MAX: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// The desktop preview: no Bluetooth.
    Desktop,
    NeedsPermission,
    BluetoothOff,
    NoBluetooth,
    /// Bluetooth LE without peripheral mode.
    CantAdvertise,
    Starting,
    /// Visible to hosts, none connected.
    Waiting,
    /// Hosts connected (names); `listening` of them subscribed.
    Connected { hosts: Vec<String>, listening: usize },
    Failed(String),
}

impl State {
    pub fn connected(&self) -> bool {
        matches!(self, State::Connected { listening, .. } if *listening > 0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub packets: u64,
    pub last_notify_us: u64,
    pub max_queue_wait_us: u64,
    pub queued: usize,
}

/// A host's details, for the Bluetooth sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostInfo {
    pub name: String,
    pub address: String,
    pub subscribed: bool,
    pub mtu: u16,
    pub connected_for: Duration,
}

type Waker = Arc<dyn Fn() + Send + Sync>;

/// The longest Bluetooth name hosts see (UTF-8 bytes; a scan reply holds 31).
pub const NAME_MAX_BYTES: usize = 29;

pub struct Link {
    inbox: Arc<Mutex<VecDeque<Vec<u8>>>>,
    state: State,
    last_refresh: Option<Instant>,
    asked_permission: bool,
    #[allow(dead_code)]
    waker: Waker,
    wanted: bool,
    /// Log every send's timing (the send-time readout is on).
    trace: bool,
}

#[cfg(target_os = "android")]
use openrig_midi::android::peripheral as ble;

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn is_probe(msg: &[u8]) -> bool {
    msg.len() >= 6 && msg[..5] == [0xF0, 0x7D, 0x4F, 0x52, 0x50] && msg.last() == Some(&0xF7)
}

impl Link {
    pub fn start(waker: impl Fn() + Send + Sync + 'static, low_latency: bool) -> Self {
        let waker: Waker = Arc::new(waker);
        let inbox: Arc<Mutex<VecDeque<Vec<u8>>>> = Arc::default();
        #[cfg(target_os = "android")]
        {
            let (inbox2, w1, w2) = (Arc::clone(&inbox), Arc::clone(&waker), Arc::clone(&waker));
            ble::set_listener(
                move |msg, _nanos| {
                    if is_probe(msg) && !ble::echo() {
                        let mut echo = msg.to_vec();
                        echo[4] = 0x51;
                        ble::send(&echo, false);
                        return;
                    }
                    if let Ok(mut q) = inbox2.lock() {
                        if q.len() >= INBOX_MAX {
                            q.pop_front();
                        }
                        q.push_back(msg.to_vec());
                    }
                    w1();
                },
                move || w2(),
            );
            ble::set_low_latency(low_latency);
        }
        #[cfg(not(target_os = "android"))]
        let _ = low_latency;
        let mut l = Link { inbox, state: State::Starting, last_refresh: None, asked_permission: false, waker, wanted: true, trace: false };
        l.tick(true);
        l
    }

    /// Logs each send with when it reached Bluetooth (for latency measurements).
    pub fn set_trace(&mut self, on: bool) {
        self.trace = on;
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Keeps the state current and (re)starts Bluetooth when it can. Cheap: call each frame.
    pub fn tick(&mut self, force: bool) {
        #[cfg(target_os = "android")]
        {
            ble::tick();
            let due = force || self.last_refresh.is_none_or(|t| t.elapsed() >= Duration::from_millis(1000));
            if !due {
                // Between polls, connection changes still show at once (the listener's nudge
                // refreshes the peripheral's status).
                let st = ble::status();
                if st.started && st.error.is_empty() {
                    self.state = from_status(&st);
                }
                return;
            }
            self.last_refresh = Some(Instant::now());
            if !self.wanted {
                self.state = State::Failed("Bluetooth stopped".into());
                return;
            }
            if !ble::missing_permissions().is_empty() {
                if !self.asked_permission {
                    self.asked_permission = true;
                    let _ = ble::request_permissions();
                }
                self.state = State::NeedsPermission;
                return;
            }
            match ble::adapter() {
                ble::Adapter::Missing => self.state = State::NoBluetooth,
                ble::Adapter::Off => {
                    if ble::status().started {
                        ble::stop();
                    }
                    self.state = State::BluetoothOff;
                }
                ble::Adapter::NoPeripheral => self.state = State::CantAdvertise,
                ble::Adapter::On => {
                    let st = ble::status();
                    if !st.started {
                        self.state = match ble::start() {
                            Ok(()) => State::Starting,
                            Err(e) => State::Failed(e),
                        };
                    } else if !st.error.is_empty() && !st.advertising && st.hosts.is_empty() {
                        self.state = State::Failed(st.error);
                    } else {
                        self.state = from_status(&st);
                    }
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (force, &mut self.last_refresh, &mut self.asked_permission, self.wanted);
            self.state = State::Desktop;
        }
    }

    /// Sends one MIDI message to every listening host (returns at once).
    pub fn send(&self, msg: &[u8], coalesce: bool) {
        #[cfg(target_os = "android")]
        {
            let before = if self.trace { ble::stats().packets } else { 0 };
            ble::send(msg, coalesce);
            if self.trace {
                let s = ble::stats();
                if s.packets != before {
                    // One line per packet sent straight away, for touch-to-air timing against
                    // `getevent -lt` (see TESTING.md).
                    log::info!(
                        "notify {msg:02X?} mono_us={} wall_us={} took_us={}",
                        ble::last_notify_at_us(),
                        ble::last_notify_wall_us(),
                        s.last_notify_us
                    );
                } else {
                    log::info!("queued {msg:02X?} ({} waiting)", s.queued_now);
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        log::debug!("send {msg:02X?}{}", if coalesce { " (value)" } else { "" });
    }

    /// The host's messages since the last call.
    pub fn take_incoming(&self) -> Vec<Vec<u8>> {
        self.inbox.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default()
    }

    pub fn request_permissions(&mut self) {
        #[cfg(target_os = "android")]
        {
            let _ = ble::request_permissions();
        }
        self.last_refresh = None;
    }

    pub fn request_enable(&mut self) {
        #[cfg(target_os = "android")]
        {
            let _ = ble::request_enable();
        }
        self.last_refresh = None;
    }

    /// Stops and starts again (drops every host).
    pub fn restart(&mut self) {
        #[cfg(target_os = "android")]
        ble::stop();
        self.wanted = true;
        self.last_refresh = None;
        self.tick(true);
    }

    pub fn set_low_latency(&self, on: bool) {
        #[cfg(target_os = "android")]
        ble::set_low_latency(on);
        #[cfg(not(target_os = "android"))]
        let _ = on;
    }

    pub fn stats(&self) -> Stats {
        #[cfg(target_os = "android")]
        {
            let s = ble::stats();
            Stats { packets: s.packets, last_notify_us: s.last_notify_us, max_queue_wait_us: s.max_queue_wait_us, queued: s.queued_now }
        }
        #[cfg(not(target_os = "android"))]
        Stats::default()
    }

    pub fn hosts(&self) -> Vec<HostInfo> {
        #[cfg(target_os = "android")]
        {
            ble::status()
                .hosts
                .into_iter()
                .map(|h| HostInfo { name: h.name, address: h.address, subscribed: h.subscribed, mtu: h.mtu, connected_for: Duration::from_millis(h.connected_ms) })
                .collect()
        }
        #[cfg(not(target_os = "android"))]
        Vec::new()
    }

    /// Echo mode: every packet a host writes goes straight back to it (a latency test). Not
    /// saved: off at every start, since two devices that both echo would bounce forever.
    pub fn set_echo(&self, on: bool) {
        #[cfg(target_os = "android")]
        ble::set_echo(on);
        #[cfg(not(target_os = "android"))]
        let _ = on;
    }

    pub fn echo(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            ble::echo()
        }
        #[cfg(not(target_os = "android"))]
        false
    }

    /// Renames the device's Bluetooth name (the phone's, for every Bluetooth device).
    pub fn set_device_name(&self, name: &str) -> Result<(), String> {
        #[cfg(target_os = "android")]
        {
            ble::set_device_name(name)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = name;
            Err("The desktop preview has no Bluetooth".into())
        }
    }

    /// The Bluetooth name is over [`NAME_MAX_BYTES`]: hosts see this device without a name.
    pub fn name_hidden(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            ble::status().name_hidden
        }
        #[cfg(not(target_os = "android"))]
        false
    }

    /// The name hosts list this device under.
    pub fn device_name(&self) -> String {
        #[cfg(target_os = "android")]
        {
            ble::device_name()
        }
        #[cfg(not(target_os = "android"))]
        String::from("this computer")
    }
}

#[cfg(target_os = "android")]
fn from_status(st: &ble::Status) -> State {
    if st.hosts.is_empty() {
        if st.advertising {
            State::Waiting
        } else {
            State::Starting
        }
    } else {
        State::Connected { hosts: st.hosts.iter().map(|h| h.name.clone()).collect(), listening: st.listening().count() }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn probe_signature() {
        assert!(super::is_probe(&[0xF0, 0x7D, 0x4F, 0x52, 0x50, 1, 2, 0xF7]));
        assert!(!super::is_probe(&[0xF0, 0x7D, 0x4F, 0x52, 0x51, 1, 0xF7]));
        assert!(!super::is_probe(&[0xB0, 1, 2]));
    }
}
