//! macOS and Linux: the pedal's serial device node (`/dev/cu.*`, `/dev/ttyACM*`), found by its USB ID.

use anyhow::{anyhow, bail, Result};
use std::ffi::CString;
use std::time::Duration;

#[cfg(target_os = "linux")]
fn port_paths(vid: u16, pid: u16) -> Vec<String> {
    let read_hex = |p: std::path::PathBuf| {
        std::fs::read_to_string(p).ok().and_then(|s| u16::from_str_radix(s.trim(), 16).ok())
    };
    let Ok(rd) = std::fs::read_dir("/sys/class/tty") else { return Vec::new() };
    let mut out: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with("ttyACM") {
                return None;
            }
            // .../ttyACMn/device is the CDC interface; its parent is the USB device.
            let usb = std::fs::canonicalize(e.path().join("device")).ok()?.parent()?.to_path_buf();
            (read_hex(usb.join("idVendor")) == Some(vid) && read_hex(usb.join("idProduct")) == Some(pid))
                .then(|| format!("/dev/{name}"))
        })
        .collect();
    out.sort();
    out
}

#[cfg(target_os = "macos")]
fn port_paths(vid: u16, pid: u16) -> Vec<String> {
    crate::iokit::callout_devices(vid, pid)
}

pub fn present(vid: u16, pid: u16) -> bool {
    !port_paths(vid, pid).is_empty()
}

pub fn send(vid: u16, pid: u16, frame: &[u8]) -> Result<()> {
    let path = port_paths(vid, pid)
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("The pedal's USB serial port went away. Replug it and try again."))?;
    let c = CString::new(path.clone())?;
    unsafe {
        let fd = libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK);
        if fd < 0 {
            bail!(
                "Couldn't open {path} ({}). Close IK's TONEX app if it's open, then try again.",
                std::io::Error::last_os_error()
            );
        }
        // IK's firmware only listens once the host says it's there (DTR), as a terminal would.
        let bits: libc::c_int = libc::TIOCM_DTR | libc::TIOCM_RTS;
        libc::ioctl(fd, libc::TIOCMBIS as _, &bits);
        let n = libc::write(fd, frame.as_ptr().cast(), frame.len());
        std::thread::sleep(Duration::from_millis(300));
        libc::close(fd);
        if n != frame.len() as isize {
            bail!("Couldn't send the switch command to the pedal ({path}: {n} of {} bytes).", frame.len());
        }
    }
    Ok(())
}
