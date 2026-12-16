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
    iokit::callout_devices(vid, pid)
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

#[cfg(target_os = "macos")]
mod iokit {
    use std::ffi::{c_char, c_void, CStr, CString};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type IoObject = u32;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_CF_NUMBER_SINT32_TYPE: isize = 3;
    const K_IO_REGISTRY_ITERATE_RECURSIVELY: u32 = 1;
    const K_IO_REGISTRY_ITERATE_PARENTS: u32 = 2;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> CFStringRef;
        fn CFStringGetCString(s: CFStringRef, buf: *mut c_char, len: isize, encoding: u32) -> u8;
        fn CFNumberGetValue(n: CFTypeRef, ty: isize, out: *mut c_void) -> u8;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingServices(main_port: u32, matching: *mut c_void, existing: *mut IoObject) -> i32;
        fn IOIteratorNext(iterator: IoObject) -> IoObject;
        fn IOObjectRelease(object: IoObject) -> i32;
        fn IORegistryEntrySearchCFProperty(
            entry: IoObject,
            plane: *const c_char,
            key: CFStringRef,
            alloc: *const c_void,
            options: u32,
        ) -> CFTypeRef;
        fn IORegistryEntryCreateCFProperty(entry: IoObject, key: CFStringRef, alloc: *const c_void, options: u32) -> CFTypeRef;
    }

    fn cf_str(s: &str) -> CFStringRef {
        let c = CString::new(s).unwrap_or_default();
        unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), K_CF_STRING_ENCODING_UTF8) }
    }

    /// A number property of `entry` or the nearest parent having it (the USB device above the port).
    unsafe fn parent_u32(entry: IoObject, key: &str) -> Option<u32> {
        let k = cf_str(key);
        let v = IORegistryEntrySearchCFProperty(
            entry,
            c"IOService".as_ptr(),
            k,
            std::ptr::null(),
            K_IO_REGISTRY_ITERATE_RECURSIVELY | K_IO_REGISTRY_ITERATE_PARENTS,
        );
        CFRelease(k);
        if v.is_null() {
            return None;
        }
        let mut out: i32 = 0;
        let ok = CFNumberGetValue(v, K_CF_NUMBER_SINT32_TYPE, (&mut out as *mut i32).cast()) != 0;
        CFRelease(v);
        ok.then_some(out as u32)
    }

    unsafe fn string_prop(entry: IoObject, key: &str) -> Option<String> {
        let k = cf_str(key);
        let v = IORegistryEntryCreateCFProperty(entry, k, std::ptr::null(), 0);
        CFRelease(k);
        if v.is_null() {
            return None;
        }
        let mut buf = [0 as c_char; 512];
        let ok = CFStringGetCString(v, buf.as_mut_ptr(), buf.len() as isize, K_CF_STRING_ENCODING_UTF8) != 0;
        CFRelease(v);
        ok.then(|| CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
    }

    /// `/dev/cu.*` of every serial port whose USB device is `vid:pid`.
    pub fn callout_devices(vid: u16, pid: u16) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let matching = IOServiceMatching(c"IOSerialBSDClient".as_ptr());
            if matching.is_null() {
                return out;
            }
            let mut it: IoObject = 0;
            // Consumes `matching`.
            if IOServiceGetMatchingServices(0, matching, &mut it) != 0 {
                return out;
            }
            loop {
                let s = IOIteratorNext(it);
                if s == 0 {
                    break;
                }
                if parent_u32(s, "idVendor") == Some(u32::from(vid)) && parent_u32(s, "idProduct") == Some(u32::from(pid)) {
                    if let Some(p) = string_prop(s, "IOCalloutDevice") {
                        out.push(p);
                    }
                }
                IOObjectRelease(s);
            }
            IOObjectRelease(it);
        }
        out.sort();
        out
    }
}
