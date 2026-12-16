//! Firmware view state for Step 1 (RAM boot) on top of the `tonex-sdp` crate, which holds the
//! NXP SDP protocol, the per-OS USB HID transports and the bundled firmware images: one per pedal
//! ([`bundled_image`]). Both pedals' loaders look the same over USB, so in loader mode the user
//! says which pedal it is ([`FirmwareBootState::loader_board`], the last one seen preselected),
//! unless OpenRig found it on IK's firmware and switched it to the loader itself
//! ([`FirmwareBootState::stock`]).
//!
//! SAFETY: Step 1 only ever uploads to volatile OCRAM and jumps. Zero QSPI flash or OTP fuse
//! writes!

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use pod_midi::tonex::Board;
use tonex_sdp::stock::{StockPedal, STOCK_PEDALS};
pub use tonex_sdp::{
    boot_ram_firmware_with_timeout, is_sdp_present, FirmwareImage, BUNDLED_BOOT_STUB, BUNDLED_FW_VER,
    BUNDLED_FW_VERSION, TONEX_ONE_CHECK_FW, TONEX_ONE_FW, TONEX_PEDAL_FW,
};

/// The firmware this app carries for `board`; `None` for a board it has none for (ToneX One+).
pub fn bundled_image(board: Board) -> Option<&'static FirmwareImage> {
    match board {
        Board::ToneXOne => Some(&TONEX_ONE_FW),
        Board::ToneXPedal => Some(&TONEX_PEDAL_FW),
        Board::ToneXOnePlus | Board::Other(_) => None,
    }
}

/// The firmware with the hardware check (#25) for `board`: the ToneX One's RAM-only check build,
/// the TONEX Pedal's own test build (it has the check).
pub fn check_image(board: Board) -> Option<&'static FirmwareImage> {
    match board {
        Board::ToneXOne => Some(&TONEX_ONE_CHECK_FW),
        other => bundled_image(other),
    }
}

/// The pedals a loader-mode boot can be for, in the order the picker shows them.
pub const LOADER_BOARDS: [Board; 2] = [Board::ToneXOne, Board::ToneXPedal];

/// The file keeping the last pedal OpenRig saw (`ToneX One` / `ToneX Pedal`), for the loader picker.
fn last_board_path() -> std::path::PathBuf {
    pod_store::data_dir().join("last_pedal.txt")
}

fn read_last_board() -> Option<Board> {
    board_named(&pod_store::read_text(&last_board_path())?)
}

/// The loader-capable pedal whose USB name is `name` (`ToneX One` / `ToneX Pedal`).
fn board_named(name: &str) -> Option<Board> {
    LOADER_BOARDS.into_iter().find(|b| b.usb_name() == name.trim())
}

#[derive(Debug, Clone)]
pub struct BootProgress {
    pub running: bool,
    pub fraction: f32,
    pub message: String,
    pub last_ok: Option<String>,
    pub last_err: Option<String>,
    pub finished_ok_at: Option<Instant>,
}

impl Default for BootProgress {
    fn default() -> Self {
        Self {
            running: false,
            fraction: 0.0,
            message: String::new(),
            last_ok: None,
            last_err: None,
            finished_ok_at: None,
        }
    }
}

pub struct FirmwareBootState {
    pub open: bool,
    pub sdp_present: bool,
    /// A pedal on IK's firmware that OpenRig can switch to the loader itself (one-click boot).
    pub stock: Option<&'static StockPedal>,
    pub last_sdp_check: Instant,
    sdp_bg_present: Arc<AtomicBool>,
    /// `STOCK_PEDALS` index + 1 of the pedal the last background check found, 0 for none.
    stock_bg: Arc<AtomicUsize>,
    sdp_bg_busy: Arc<AtomicBool>,
    backup_bg_result: Arc<Mutex<Option<BackupScan>>>,
    backup_bg_busy: Arc<AtomicBool>,
    pub progress: Arc<Mutex<BootProgress>>,
    /// The newest verified stock backup of each pedal (its sidecar names it): Step 3 and 4 only
    /// ever use the connected pedal's own ([`Self::verified_backup`]).
    pub verified_backups: HashMap<Board, PathBuf>,
    /// A backup newer than the verified one, waiting for the user's OK (weak flash bits, #31).
    pub pending_backup_path: Option<std::path::PathBuf>,
    pub backup_notice: Option<String>,
    pub confirm_install: bool,
    pub confirm_restore: bool,
    pub risk_accepted: bool,
    /// "Upgrade" was clicked: once the new firmware runs from RAM (Step 1), open the install
    /// confirmation (Step 3).
    pub pending_upgrade: bool,
    /// The pedal a loader-mode boot is for: the user's pick, else the last pedal OpenRig saw.
    pub loader_board: Board,
    /// The Hardware check card's own state (#25).
    pub hw_ui: crate::views::firmware::HwCheckUi,
}

/// The stock backups found in the backups folder, and the last pedal seen (read on the same
/// background pass, so start-up never waits on the disk).
struct BackupScan {
    verified: HashMap<Board, PathBuf>,
    pending: Option<std::path::PathBuf>,
    last_board: Option<Board>,
}

impl FirmwareBootState {
    pub fn new() -> Self {
        let mut s = Self {
            open: false,
            sdp_present: false,
            stock: None,
            last_sdp_check: Instant::now() - Duration::from_secs(10),
            sdp_bg_present: Arc::new(AtomicBool::new(false)),
            stock_bg: Arc::new(AtomicUsize::new(0)),
            sdp_bg_busy: Arc::new(AtomicBool::new(false)),
            backup_bg_result: Arc::new(Mutex::new(None)),
            backup_bg_busy: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(BootProgress::default())),
            verified_backups: HashMap::new(),
            pending_backup_path: None,
            backup_notice: None,
            confirm_install: false,
            confirm_restore: false,
            risk_accepted: false,
            pending_upgrade: false,
            loader_board: Board::ToneXOne,
            hw_ui: Default::default(),
        };
        // Hash 16 MB stock backups on a background thread so startup renders immediately.
        s.refresh_backup_status_async();
        s
    }

    fn scan_backups() -> BackupScan {
        let dir = pod_store::data_dir().join("backups");
        let modified = |p: &std::path::PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut verified: HashMap<Board, PathBuf> = HashMap::new();
        let bins = std::fs::read_dir(&dir).into_iter().flatten().filter_map(|e| e.ok()).map(|e| e.path());
        for p in bins.filter(|p| p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bin"))) {
            // The sidecar names the pedal before anything is hashed: each file is read once.
            let Ok((board, _)) = crate::flash_ops::backup_board(&p) else { continue };
            if verified.get(&board).is_none_or(|v| modified(&p) > modified(v)) {
                verified.insert(board, p);
            }
        }
        let newest = verified.values().filter_map(modified).max();
        let pending = pod_midi::tonex_flash::find_pending_backup(&dir).filter(|p| newest.is_none_or(|v| modified(p) > Some(v)));
        BackupScan { verified, pending, last_board: read_last_board() }
    }

    pub fn refresh_backup_status_async(&mut self) {
        if self.backup_bg_busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let slot = Arc::clone(&self.backup_bg_result);
        let busy = Arc::clone(&self.backup_bg_busy);
        std::thread::spawn(move || {
            let found = Self::scan_backups();
            if let Ok(mut g) = slot.lock() {
                *g = Some(found);
            }
            busy.store(false, Ordering::Release);
        });
    }

    pub fn refresh_backup_status(&mut self) {
        self.set_scan(Self::scan_backups());
    }

    /// The newest verified stock backup of `board`, if there is one.
    pub fn verified_backup(&self, board: Board) -> Option<&PathBuf> {
        self.verified_backups.get(&board)
    }

    fn set_scan(&mut self, scan: BackupScan) {
        self.verified_backups = scan.verified;
        self.pending_backup_path = scan.pending;
        if let Some(b) = scan.last_board {
            self.loader_board = b;
        }
    }

    /// The pedal OpenRig is connected to now: preselects it for the next loader-mode boot and keeps
    /// it for the next start (written only when it changes, off the UI thread).
    pub fn note_board(&mut self, board: Option<Board>) {
        let Some(board) = board.filter(|b| LOADER_BOARDS.contains(b)) else { return };
        if board == self.loader_board {
            return;
        }
        self.loader_board = board;
        std::thread::spawn(move || {
            let _ = pod_store::write_atomic(&last_board_path(), board.usb_name().as_bytes());
        });
    }

    pub fn poll_sdp(&mut self, connected_open_fw: bool) {
        let found = self.backup_bg_result.try_lock().ok().and_then(|mut g| g.take());
        if let Some(found) = found {
            self.set_scan(found);
        }
        self.sdp_present = self.sdp_bg_present.load(Ordering::Acquire);
        self.stock = self.stock_bg.load(Ordering::Acquire).checked_sub(1).and_then(|i| STOCK_PEDALS.get(i));
        // A pedal found on IK's firmware says which one it is: no need to ask.
        if let Some(b) = self.stock.and_then(|p| board_named(p.name)) {
            self.loader_board = b;
        }
        let interval = if self.open {
            Duration::from_millis(600)
        } else if !connected_open_fw {
            Duration::from_millis(1200)
        } else {
            Duration::from_secs(4)
        };
        if self.last_sdp_check.elapsed() >= interval && !self.sdp_bg_busy.swap(true, Ordering::AcqRel) {
            self.last_sdp_check = Instant::now();
            let flag = Arc::clone(&self.sdp_bg_present);
            let stock = Arc::clone(&self.stock_bg);
            let busy = Arc::clone(&self.sdp_bg_busy);
            let look_for_stock = !connected_open_fw;
            std::thread::spawn(move || {
                let present = is_sdp_present();
                let found = if present || !look_for_stock {
                    0
                } else {
                    tonex_sdp::stock::find()
                        .and_then(|p| STOCK_PEDALS.iter().position(|q| std::ptr::eq(p, q)))
                        .map_or(0, |i| i + 1)
                };
                stock.store(found, Ordering::Release);
                flag.store(present, Ordering::Release);
                busy.store(false, Ordering::Release);
            });
        }
    }

    /// Shows `msg` as Step 1's error without starting a boot.
    pub fn fail(&self, msg: impl Into<String>) {
        if let Ok(mut p) = self.progress.lock() {
            p.running = false;
            p.fraction = 0.0;
            p.message.clear();
            p.last_err = Some(msg.into());
            p.finished_ok_at = None;
        }
    }

    pub fn snapshot(&self) -> BootProgress {
        self.progress.lock().map(|p| p.clone()).unwrap_or_default()
    }

    pub fn is_running(&self) -> bool {
        self.progress.lock().map(|p| p.running).unwrap_or(false)
    }

    /// Boots `image` into RAM: through the running Open Firmware's reboot to the loader when
    /// `already_running_open_fw`, through IK's firmware's own switch when `stock` is a pedal on it,
    /// else on a pedal already in loader mode.
    pub fn start_ram_boot(
        &mut self,
        ctx: eframe::egui::Context,
        already_running_open_fw: bool,
        stock: Option<&'static StockPedal>,
        image: &'static FirmwareImage,
    ) {
        {
            let Ok(mut p) = self.progress.lock() else { return };
            if p.running {
                return;
            }
            p.running = true;
            p.fraction = 0.02;
            p.message = if already_running_open_fw {
                format!("Rebooting the {} into SDP loader mode…", image.pedal)
            } else if stock.is_some() {
                format!("Switching the {} from IK's firmware to loader mode…", image.pedal)
            } else {
                format!("Looking for the {} in NXP SDP mode (1FC9:0135)…", image.pedal)
            };
            p.last_ok = None;
            p.last_err = None;
            p.finished_ok_at = None;
        }
        let shared = Arc::clone(&self.progress);
        std::thread::spawn(move || {
            let update = |frac: f32, msg: &str| {
                if let Ok(mut p) = shared.lock() {
                    p.fraction = frac;
                    p.message = msg.to_string();
                }
                ctx.request_repaint();
            };
            let timeout = if already_running_open_fw || stock.is_some() {
                Duration::from_secs(6)
            } else {
                Duration::from_secs(3)
            };
            let res = match stock {
                Some(p) => tonex_sdp::stock::enter_loader(p),
                None => Ok(()),
            }
            .and_then(|()| boot_ram_firmware_with_timeout(image, timeout, &update));
            if let Ok(mut p) = shared.lock() {
                p.running = false;
                match res {
                    Ok(hab) => {
                        p.fraction = 1.0;
                        p.message = "Booted into RAM! Waiting for USB Audio + MIDI…".into();
                        p.last_ok = Some(format!(
                            "Open Firmware {} for the {} booted to RAM (HAB 0x{hab:08X}, zero flash writes).",
                            image.version, image.pedal
                        ));
                        p.finished_ok_at = Some(Instant::now());
                    }
                    Err(e) => {
                        p.fraction = 0.0;
                        p.message.clear();
                        p.last_err = Some(format!("{e}"));
                        p.finished_ok_at = None;
                    }
                }
            }
            ctx.request_repaint();
        });
    }
}
