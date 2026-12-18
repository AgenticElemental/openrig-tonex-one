//! Which MIDI inputs the controller service opens: one USB (or other wired) controller, picked as
//! OpenRig always has (the first APC, else the first other controller), plus every Bluetooth
//! controller. Every other input stays closed, free for other programs (on Windows a port opens
//! for one program at a time). Pure functions over the port list, tested without hardware.

use openrig_midi::PortFilter;
use pod_midi::tonex::{Board, MIDI_IN_CLIENT, MIDI_OUT_CLIENT};

/// The OS client name the service opens ports as (unchanged, so ALSA lists the same names).
pub const CLIENT: &str = "pod-hd-open";

/// Never a controller: the pedal (any [`Board`]: "ToneX One+" contains "ToneX One"), the Linux
/// "Midi Through" loopback (which the ALSA sequencer lists first) and this app's own ports, which
/// ALSA lists too ("pod-tonex-out" talks to the pedal).
pub fn base_filter() -> PortFilter {
    Board::KNOWN
        .iter()
        .fold(PortFilter::default(), |f, b| f.exclude_containing(b.usb_name()))
        .exclude_prefix(MIDI_IN_CLIENT)
        .exclude_prefix(MIDI_OUT_CLIENT)
        .exclude_prefix(CLIENT)
}

/// Whether a MIDI input can be a controller (see [`base_filter`]).
pub fn is_controller_port(name: &str) -> bool {
    base_filter().allows(name)
}

/// The wired controller to open among `names`: the first that looks like an APC mini, else the
/// first other input that can be a controller.
pub fn preferred_controller(names: &[&str]) -> Option<String> {
    let usable = || names.iter().filter(|n| is_controller_port(n));
    usable().find(|n| n.to_ascii_lowercase().contains("apc")).or_else(|| usable().next()).map(|n| n.to_string())
}

/// The wired controller to keep open, given the inputs present now (`(name, is_bluetooth)`) and
/// the one picked before: that one while it is still there (a controller in use isn't swapped for
/// a better one), else the preferred one.
#[cfg(test)]
pub fn pick_wired(ports: &[(&str, bool)], current: Option<&str>) -> Option<String> {
    pick_wired_ignoring(ports, current, &[])
}

/// Like [`pick_wired`], skipping any port name in `ignored`.
#[cfg(test)]
pub fn pick_wired_ignoring(ports: &[(&str, bool)], current: Option<&str>, ignored: &[String]) -> Option<String> {
    pick_wired_with_preference(ports, None, current, ignored)
}

/// Like [`pick_wired_ignoring`], prioritizing `preferred` whenever that wired port is present
/// (and not ignored), so an explicit user choice wins over automatic audio-interface ordering.
pub fn pick_wired_with_preference(
    ports: &[(&str, bool)],
    preferred: Option<&str>,
    current: Option<&str>,
    ignored: &[String],
) -> Option<String> {
    let wired: Vec<&str> = ports
        .iter()
        .filter(|(n, bt)| !bt && !ignored.iter().any(|ig| ig == n))
        .map(|(n, _)| *n)
        .collect();
    if let Some(pref) = preferred.filter(|p| wired.contains(p)) {
        return Some(pref.to_string());
    }
    match current {
        Some(c) if wired.contains(&c) => Some(c.to_string()),
        _ => preferred_controller(&wired),
    }
}

/// The service's filter: the wired pick and every Bluetooth controller's port, nothing else.
pub fn filter_for(wired: Option<&str>, ports: &[(&str, bool)]) -> PortFilter {
    filter_for_ignoring(wired, ports, &[])
}

/// Like [`filter_for`], additionally excluding every port name in `ignored` so ignored devices
/// stay closed and free for DAWs / other apps.
pub fn filter_for_ignoring(wired: Option<&str>, ports: &[(&str, bool)], ignored: &[String]) -> PortFilter {
    let mut only: Vec<String> = wired
        .filter(|w| !ignored.iter().any(|ig| ig == w))
        .map(str::to_string)
        .into_iter()
        .collect();
    only.extend(
        ports
            .iter()
            .filter(|(n, bt)| *bt && Some(*n) != wired && !ignored.iter().any(|ig| ig == n))
            .map(|(n, _)| n.to_string()),
    );
    let mut f = base_filter().only(only);
    if !ignored.is_empty() {
        f = f.exclude_all(ignored.iter().cloned());
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_ports_skip_loopbacks_the_pedal_and_our_own() {
        // Port names as midir lists them on Linux (ALSA sequencer "client:port c:p").
        assert!(!is_controller_port("Midi Through:Midi Through Port-0 14:0"));
        assert!(!is_controller_port("ToneX One:ToneX One MIDI 1 32:0"));
        assert!(!is_controller_port(&format!("{MIDI_OUT_CLIENT}:tonex-a2-out 129:0")));
        assert!(!is_controller_port(&format!("{MIDI_IN_CLIENT}:tonex-a2-in 128:0")));
        assert!(!is_controller_port(&format!("{CLIENT}:pod-hd-open-out 131:0")));
        assert!(is_controller_port("APC mini mk2:APC mini mk2 MIDI 1 24:0"));
        assert!(is_controller_port("nanoKONTROL2"));
    }

    #[test]
    fn the_wired_pick_prefers_an_apc_and_keeps_the_one_in_use() {
        let pedal = ("ToneX One:ToneX One MIDI 1 32:0", false);
        assert_eq!(pick_wired(&[pedal], None), None, "the pedal is not a controller");
        assert_eq!(pick_wired(&[pedal, ("nanoKONTROL2", false), ("APC mini mk2", false)], None).as_deref(), Some("APC mini mk2"));
        assert_eq!(pick_wired(&[pedal, ("nanoKONTROL2", false)], Some("nanoKONTROL2")).as_deref(), Some("nanoKONTROL2"));
        assert_eq!(pick_wired(&[pedal], Some("nanoKONTROL2")), None, "unplugged");
        assert_eq!(
            pick_wired(&[("nanoKONTROL2", false), ("APC mini mk2", false)], Some("nanoKONTROL2")).as_deref(),
            Some("nanoKONTROL2"),
            "a controller in use isn't swapped for a better one"
        );
        assert_eq!(pick_wired(&[("APC Bluetooth", true), ("FCB1010", false)], None).as_deref(), Some("FCB1010"), "Bluetooth ones are never the wired pick");
    }

    #[test]
    fn the_filter_opens_the_wired_pick_and_every_bluetooth_controller_only() {
        let ports = [("APC MINI", false), ("Keyboard", false), ("M-VAVE Chocolate", true), ("OpenRig BT Midi · Moto", true)];
        let f = filter_for(Some("APC MINI"), &ports);
        assert!(f.allows("APC MINI") && f.allows("M-VAVE Chocolate") && f.allows("OpenRig BT Midi · Moto"));
        assert!(!f.allows("Keyboard"), "left free for other programs");
        let none = filter_for(None, &[("Keyboard", false)]);
        assert!(!none.allows("Keyboard"));
        assert!(!filter_for(Some("ToneX One MIDI"), &[]).allows("ToneX One MIDI"), "the pedal never, whatever the pick");
    }

    #[test]
    fn ignored_ports_are_skipped_and_fall_back_to_next_controller() {
        let ports = [("Keystation 61", false), ("AXE I/O MIDI", false), ("M-VAVE Chocolate", false)];
        let ignored = vec!["Keystation 61".to_string(), "AXE I/O MIDI".to_string()];
        let pick = pick_wired_ignoring(&ports, Some("Keystation 61"), &ignored);
        assert_eq!(pick.as_deref(), Some("M-VAVE Chocolate"));
        let f = filter_for_ignoring(pick.as_deref(), &ports, &ignored);
        assert!(f.allows("M-VAVE Chocolate"));
        assert!(!f.allows("Keystation 61"));
        assert!(!f.allows("AXE I/O MIDI"));
    }

    #[test]
    fn preferred_wired_port_overrides_auto_selection() {
        let ports = [("MOTU M2 MIDI", false), ("Launchkey Mini", false), ("BT Pedal", true)];
        // Auto-pick chooses MOTU M2 first because it appears before Launchkey.
        assert_eq!(
            pick_wired_with_preference(&ports, None, None, &[]).as_deref(),
            Some("MOTU M2 MIDI")
        );
        // Explicit preference switches immediately even if MOTU M2 was currently open.
        assert_eq!(
            pick_wired_with_preference(&ports, Some("Launchkey Mini"), Some("MOTU M2 MIDI"), &[]).as_deref(),
            Some("Launchkey Mini")
        );
        // If preferred is unplugged, falls back cleanly without failing.
        assert_eq!(
            pick_wired_with_preference(&ports, Some("Unplugged Pad"), None, &[]).as_deref(),
            Some("MOTU M2 MIDI")
        );
    }
}
