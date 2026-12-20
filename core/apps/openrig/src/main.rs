//! Unified OpenRig launcher (Phase 2).
//!
//! Registers all compiled-in [`openrig_device::Driver`] implementations (currently
//! [`openrig_driver_standalone::StandaloneDriver`]; Phase 3/4 will register hardware pedal
//! drivers alongside it) and boots [`openrig_core::rig_app::run_unified_app`].
//!
//! Pass `--demo-multi-device` to register two virtual demo pedals so you can preview the
//! Device Picker, top-bar Device Switcher, and binary capability hiding without hardware.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use openrig_core::rig_app::{default_unified_meta, run_unified_app, RigAppConfig};
use openrig_device::{DriverRegistry, PortSnapshot, UsbDeviceInfo};
use openrig_driver_standalone::StandaloneDriver;

fn main() -> openrig_core::eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let demo_multi = args.iter().any(|a| a == "--demo-multi-device");
    let force_standalone = args.iter().any(|a| a == "--standalone");

    let mut registry = DriverRegistry::new();
    registry
        .register(Arc::new(StandaloneDriver::new()))
        .expect("register Standalone fallback driver");

    let scanner: openrig_core::rig_app::PortScanner = if demo_multi {
        registry
            .register(Arc::new(openrig_device::testkit::MockDriver::usb_pedal(
                "demo-compact",
                "Demo Compact Pedal",
                0x1111,
                0x0001,
            )))
            .expect("register demo-compact");
        registry
            .register(Arc::new(openrig_device::testkit::MockDriver::usb_pedal(
                "demo-rack",
                "Demo Studio Rack",
                0x2222,
                0x0002,
            )))
            .expect("register demo-rack");

        Arc::new(|| PortSnapshot {
            usb: vec![
                UsbDeviceInfo {
                    vid: 0x1111,
                    pid: 0x0001,
                    serial: Some("DEMO-01".into()),
                    product: Some("Demo Compact Pedal (16 slots, Reorderable)".into()),
                    path: "demo-usb-1".into(),
                    ..Default::default()
                },
                UsbDeviceInfo {
                    vid: 0x2222,
                    pid: 0x0002,
                    serial: Some("DEMO-02".into()),
                    product: Some("Demo Studio Rack (Fixed slots, No PC Audio)".into()),
                    path: "demo-usb-2".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
    } else {
        Arc::new(PortSnapshot::default)
    };

    let mut meta = default_unified_meta();
    meta.version = env!("CARGO_PKG_VERSION").into();

    run_unified_app(RigAppConfig {
        meta,
        registry: Arc::new(registry),
        scanner,
        last_claim_key: None,
        target_claim_key: None,
        force_standalone,
        enable_device_locks: !demo_multi,
        legacy_sources: Vec::new(),
        tone3000_factory: None,
        demo_mode: demo_multi,
    })
}
