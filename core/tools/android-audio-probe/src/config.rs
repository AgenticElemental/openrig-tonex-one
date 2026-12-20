//! What the probe tests, from `probe.json` in the app's files folder (pushed with adb), else the
//! defaults. The probe is generic: anything device-specific, such as the MIDI messages that make
//! a pedal loop its USB playback back into its USB recording, comes from this file, kept with the
//! device's own app (e.g. the ToneX app's `packaging/android/audio-probe.json`).

use openrig_audio::LatencyMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Name (part) of the device whose output loops back into its input: round trip and glitch
    /// runs play on its output and record its input.
    pub loop_device: String,
    /// Name (part) of the MIDI port the messages below go to; empty = send none.
    pub midi_port: String,
    /// Hex SysEx / MIDI messages sent once before the tests (e.g. "make the loop").
    pub setup: Vec<String>,
    /// Sent before the glitch run only (e.g. "take effects out of the loop").
    pub glitch_setup: Vec<String>,
    /// Sent at the end, also after a failure or Stop (undo `setup` / `glitch_setup`).
    pub teardown: Vec<String>,
    /// Wait after the messages, for the device to apply them.
    pub settle_ms: u64,
    /// Latency modes to measure, each `latency_runs` times (streams reopened every run).
    pub modes: Vec<LatencyMode>,
    pub latency_runs: u32,
    pub clicks_per_run: u32,
    /// Glitch run: minutes of a looped 1 kHz tone, in this mode. 0 skips it.
    pub glitch_minutes: f64,
    pub glitch_mode: LatencyMode,
    /// Monitor route test (the loop device's input to another output, as the PC-outputs panel
    /// does): endpoint id or name part, empty skips; how long.
    pub monitor_output: String,
    pub monitor_seconds: u64,
    /// Start on its own once the loop device is plugged in (for a tablet adb can't reach while the
    /// device holds its only USB port).
    pub autostart: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            loop_device: String::new(),
            midi_port: String::new(),
            setup: Vec::new(),
            glitch_setup: Vec::new(),
            teardown: Vec::new(),
            settle_ms: 400,
            modes: vec![LatencyMode::SharedLowLatency, LatencyMode::Exclusive, LatencyMode::SharedStandard],
            latency_runs: 5,
            clicks_per_run: 6,
            glitch_minutes: 10.0,
            glitch_mode: LatencyMode::SharedLowLatency,
            monitor_output: "speaker".into(),
            monitor_seconds: 60,
            autostart: false,
        }
    }
}

impl Config {
    /// Reads `probe.json` from `dir`; the defaults (and why) when it's missing or broken.
    pub fn load(dir: Option<&std::path::Path>) -> (Config, String) {
        let Some(path) = dir.map(|d| d.join("probe.json")) else {
            return (Config::default(), "no files folder: defaults".into());
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Config>(&text) {
                Ok(c) => (c, "probe.json".into()),
                Err(e) => (Config::default(), format!("probe.json unreadable ({e}): defaults")),
            },
            Err(_) => (Config::default(), "no probe.json: defaults".into()),
        }
    }
}

/// Parses "F0 7D 4E 32 26 16 7F F7" (spaces optional) into bytes.
pub fn parse_hex(msg: &str) -> Result<Vec<u8>, String> {
    let digits: String = msg.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if digits.is_empty() || !digits.len().is_multiple_of(2) {
        return Err(format!("not hex bytes: {msg:?}"));
    }
    (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).map_err(|_| format!("not hex bytes: {msg:?}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_messages_parse_with_or_without_spaces() {
        assert_eq!(parse_hex("F0 7D 4E 32 26 16 7F F7").unwrap(), vec![0xF0, 0x7D, 0x4E, 0x32, 0x26, 0x16, 0x7F, 0xF7]);
        assert_eq!(parse_hex("c0 05").unwrap(), parse_hex("C005").unwrap());
        assert!(parse_hex("F0 7").is_err());
        assert!(parse_hex("zz").is_err());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let c: Config = serde_json::from_str(r#"{"loop_device":"ToneX One","modes":["Exclusive"],"autostart":true}"#).unwrap();
        assert_eq!(c.loop_device, "ToneX One");
        assert_eq!(c.modes, vec![LatencyMode::Exclusive]);
        assert_eq!(c.latency_runs, 5);
        assert!(c.autostart);
    }
}
