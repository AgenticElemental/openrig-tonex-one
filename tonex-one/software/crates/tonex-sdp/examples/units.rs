//! Lists the OpenRig pedals plugged in: `cargo run -p tonex-sdp --example units`.
fn main() {
    for u in tonex_sdp::units::openrig_units() {
        println!("{:<40} chip id {}", u.serial, u.chip_uid.map_or("-".into(), tonex_sdp::units::chip_uid_hex));
    }
}
