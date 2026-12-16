//! Windows: the pedal's COM port, found by its device interface (no COM number guessing).

use anyhow::{anyhow, bail, Result};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::Communication::{EscapeCommFunction, SETDTR, SETRTS};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, WriteFile, OPEN_EXISTING};

/// `GUID_DEVINTERFACE_COMPORT`: every serial port the class driver (`usbser.sys`) exposes.
const GUID_DEVINTERFACE_COMPORT: GUID = GUID::from_u128(0x86E0_D1E0_8089_11D0_9CE4_0800_3E30_1F73);

/// The serial ports' interface paths (NUL-terminated UTF-16) whose USB ID is `vid:pid`.
fn port_paths(vid: u16, pid: u16) -> Vec<Vec<u16>> {
    let id = format!("vid_{vid:04x}&pid_{pid:04x}");
    crate::setupdi::interface_paths(&GUID_DEVINTERFACE_COMPORT)
        .into_iter()
        .filter(|p| String::from_utf16_lossy(&p[..p.len() - 1]).to_ascii_lowercase().contains(&id))
        .collect()
}

pub fn present(vid: u16, pid: u16) -> bool {
    !port_paths(vid, pid).is_empty()
}

pub fn send(vid: u16, pid: u16, frame: &[u8]) -> Result<()> {
    let path = port_paths(vid, pid)
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("The pedal's USB serial port went away. Replug it and try again."))?;
    unsafe {
        let h = CreateFileW(path.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            bail!(
                "Couldn't open the pedal's USB serial port (Windows error {}). Close IK's TONEX app if it's open, then try again.",
                GetLastError()
            );
        }
        // IK's firmware only listens once the host says it's there (DTR), as a terminal would.
        EscapeCommFunction(h, SETDTR);
        EscapeCommFunction(h, SETRTS);
        let mut written = 0u32;
        let ok = WriteFile(h, frame.as_ptr(), frame.len() as u32, &mut written, null_mut()) != 0;
        std::thread::sleep(Duration::from_millis(300));
        CloseHandle(h);
        if !ok || written as usize != frame.len() {
            bail!("Couldn't send the switch command to the pedal ({written} of {} bytes).", frame.len());
        }
    }
    Ok(())
}
