# Writing an OpenRig Device Driver

Adding support for a new guitar pedal or amp modeler to OpenRig requires one headless Rust crate implementing `openrig_device::Driver` and `openrig_device::Session`. You do not need to write any `egui` UI code: `openrig-core`'s `RigApp` renders your rig flow, preset list, banks, inspector cards, tuner, looper, shared library translation, and firmware maintenance dialogs straight from `RigState` and `Capabilities`.

## Quick Start

1. Copy `core/crates/openrig-device/examples/driver-template.rs` into your new crate (for example `openrig-driver-<slug>`).
2. Depend only on `openrig-device` (plus your USB/MIDI protocol crate) - zero `egui` dependencies.
3. Implement `Driver`:
   - `info()`: stable lowercase kebab-case `id` (e.g. `"valeton-gp5"`), `display_name`, `vendor`, `is_fallback: false`.
   - `probe(&PortSnapshot)`: inspect the shared USB VID/PID/serial and MIDI port snapshot and return matching `Candidate`s. Do not open OS ports inside `probe`.
   - `connect(&Candidate, WakeFn)`: open the device on the background worker thread and return a `Box<dyn Session>`.
   - `demo_state()`: return a realistic offline `(Capabilities, RigState)` snapshot so CI and screenshot validation can test your device without hardware.
4. Implement `Session`:
   - `capabilities()`: return binary `Capabilities` matching the live device and detected firmware version. Anything `false` or `None` is completely hidden by `RigApp`.
   - `state()`: return the latest `&RigState` without blocking. Pair live `Param::value` with `Param::saved` for automatic unsaved markers.
   - `send(DeviceCommand)`: enqueue writes to your I/O thread without blocking.
   - `poll()`: drain one `DeviceEvent` without blocking (`<= 10 ms`).
   - `close(self: Box<Self>)`: stop your I/O thread within `SHUTDOWN_BUDGET` (`400 ms`). On Windows, detach WinMM MIDI or USB handle drops onto a background thread so a wedged USB driver can never freeze the UI window.
   - Optional: implement `maintenance()` for firmware/backup jobs, `export_preset()` for lossless disk storage, and `import_snapshot()` for cross-device preset translation with explicit `TranslationLoss` entries.

## Required Conformance Tests

Add a unit test in your driver crate calling both helpers from `openrig_device::testkit`:

```rust
use openrig_device::driver::noop_wake;
use openrig_device::testkit::{assert_driver_conformance, assert_session_conformance};

#[test]
fn passes_openrig_device_conformance() {
    let driver = MyPedalDriver::new();
    assert_driver_conformance(&driver);
    let session = driver.connect(&MyPedalDriver::demo_candidate(), noop_wake()).unwrap();
    assert_session_conformance(session);
}
```

Verify the reference template itself:

```powershell
cargo run --manifest-path core/Cargo.toml -p openrig-device --example driver-template
```

## Registering Into Unified OpenRig

1. Add your crate as an optional feature-gated dependency in `openrig/Cargo.toml`.
2. Register `Arc::new(MyPedalDriver::new())` inside `build_live_registry()` in `openrig/src/main.rs`.
3. Run `cargo test --manifest-path openrig/Cargo.toml` to verify startup resolution and cross-device snapshot translation.
