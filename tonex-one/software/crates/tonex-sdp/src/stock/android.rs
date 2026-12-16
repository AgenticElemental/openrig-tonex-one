//! Android: the USB host API (core `openrig-usb`). Android has no serial driver for apps, so the
//! frame goes straight to the CDC data interface's bulk OUT endpoint, after the line-state request
//! a serial driver would send (DTR + RTS).

use anyhow::{anyhow, bail, Result};
use openrig_usb::TransferType;
use std::time::Duration;

/// USB class codes: CDC communications (control) and CDC data.
const CLASS_CDC: u8 = 0x02;
const CLASS_CDC_DATA: u8 = 0x0A;
/// CDC `SET_CONTROL_LINE_STATE`, class request to an interface.
const SET_CONTROL_LINE_STATE: u8 = 0x22;
const DTR_RTS: u16 = 0x0003;

pub fn present(vid: u16, pid: u16) -> bool {
    openrig_usb::find(vid, pid).is_some()
}

pub fn send(vid: u16, pid: u16, frame: &[u8]) -> Result<()> {
    let info = openrig_usb::find(vid, pid).ok_or_else(|| anyhow!("The pedal went away. Replug it and try again."))?;
    if !openrig_usb::has_permission(&info) {
        openrig_usb::request_permission(&info).map_err(|e| anyhow!("Couldn't ask Android for USB permission: {e}"))?;
        bail!("Allow OpenRig to use the pedal in Android's prompt, then tap the button again.");
    }
    let mut dev = openrig_usb::open(&info).map_err(|e| anyhow!("Couldn't open the pedal over USB: {e}"))?;
    let comm = dev.interfaces().iter().find(|i| i.class == CLASS_CDC).map(|i| i.number);
    let (data_if, ep_out) = dev
        .interfaces()
        .iter()
        .filter(|i| i.class == CLASS_CDC_DATA)
        .find_map(|i| {
            i.endpoints
                .iter()
                .find(|e| !e.is_in() && e.transfer == TransferType::Bulk)
                .map(|e| (i.number, e.address))
        })
        .ok_or_else(|| anyhow!("The pedal shows no USB serial interface."))?;
    if let Some(c) = comm {
        // Without the control interface claimed, some phones refuse its class requests.
        let _ = dev.claim(c, true);
        let _ = dev.control_out(0x21, SET_CONTROL_LINE_STATE, DTR_RTS, u16::from(c), &[], 1000);
    }
    dev.claim(data_if, true).map_err(|e| anyhow!("Couldn't claim the pedal's serial interface: {e}"))?;
    let n = dev.write(ep_out, frame, 1000).map_err(|e| anyhow!("Couldn't send the switch command: {e}"))?;
    std::thread::sleep(Duration::from_millis(300));
    if n != frame.len() {
        bail!("Couldn't send the switch command to the pedal ({n} of {} bytes).", frame.len());
    }
    Ok(())
}
