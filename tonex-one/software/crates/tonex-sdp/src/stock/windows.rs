//! Windows: the pedal's COM port, found by its device interface (no COM number guessing).

use anyhow::{anyhow, bail, Result};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::Communication::{EscapeCommFunction, SETDTR, SETRTS};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, WriteFile, OPEN_EXISTING};

/// `GUID_DEVINTERFACE_COMPORT`: every serial port the class driver (`usbser.sys`) exposes.
const GUID_DEVINTERFACE_COMPORT: GUID = GUID::from_u128(0x86E0_D1E0_8089_11D0_9CE4_0800_3E30_1F73);

/// The serial ports' interface paths (NUL-terminated UTF-16) whose USB ID is `vid:pid`.
fn port_paths(vid: u16, pid: u16) -> Vec<Vec<u16>> {
    let id = format!("vid_{vid:04x}&pid_{pid:04x}");
    let mut out = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(&GUID_DEVINTERFACE_COMPORT, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as isize {
            return out;
        }
        let mut idx = 0u32;
        loop {
            let mut ifd: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            ifd.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &GUID_DEVINTERFACE_COMPORT, idx, &mut ifd) == 0 {
                break;
            }
            idx += 1;
            let mut need = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &ifd, null_mut(), 0, &mut need, null_mut());
            if need == 0 {
                continue;
            }
            // u32-aligned buffer: the detail struct starts with a u32.
            let mut buf = vec![0u32; (need as usize).div_ceil(4)];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &ifd, detail, need, null_mut(), null_mut()) == 0 {
                continue;
            }
            let p = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let mut len = 0usize;
            while *p.add(len) != 0 {
                len += 1;
            }
            let path = std::slice::from_raw_parts(p, len + 1).to_vec();
            if String::from_utf16_lossy(&path[..len]).to_ascii_lowercase().contains(&id) {
                out.push(path);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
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
