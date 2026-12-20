//! OpenRig BT Midi in a desktop window: the same screens in core's shell, no Bluetooth. For
//! designing layouts and checking the UI. `--portrait` opens a phone-shaped window; `--tablet` a
//! tablet-shaped one; otherwise a landscape phone.

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let size = if args.iter().any(|a| a == "--portrait") {
        [412.0, 892.0]
    } else if args.iter().any(|a| a == "--tablet") {
        [1280.0, 800.0]
    } else {
        [892.0, 412.0]
    };
    openrig_core::run_app::<openrig_bt_midi::ui::App>(Some(size))
}
