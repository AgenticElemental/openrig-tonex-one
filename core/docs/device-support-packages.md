# OpenRig Device Support Packages: Architecture Design

Status: Design proposal (2026-12-20). Pure documentation; no Rust, Cargo, or target-app changes yet. Extends [device-drivers.md](file:///c:/AIdev/OpenRig/core/docs/device-drivers.md) for the unified `openrig-unified` app (`openrig/`).

## 1. Goal and User Experience

Today, `openrig-unified` compiles every driver directly into one executable (`driver-tonex-one`, `driver-pod-hd-pro`, and always-present `openrig-driver-standalone`), while individual drivers embed their own bundled assets (for example, `pod-hd-pro` currently embeds `models.json` and `fx_params.json` via `catalog.rs:179-180`; `.phf` firmware, FX2 images, and `dsp_costs.json` are not bundled in the unified driver today). As OpenRig adds more devices and optional firmware/asset bundles, keeping every device's heavy assets inside the base binary bloats downloads for users who only own one pedal.

Target experience:

1. **Thin base OpenRig download:** ships `openrig-core`, `openrig-device`, `openrig-driver-standalone`, a signed lightweight **Device Index** (VID/PID/MIDI-ID matching rules), and thin protocol drivers.
2. **Plug-in auto-detection:** when a user plugs in a supported device whose package is not installed, `openrig-unified`'s background scanner detects it from the shared `PortSnapshot` and shows a non-blocking banner: `"POD HD Pro detected - Download support package (v1.0.0, 4.2 MB)?"` with **Install**, **Not now**, and **Offline file...** actions.
3. **Pre-download / offline manager:** `Settings -> Device Packages` lists all known devices (Installed, Update Available, Not Installed), showing version, size, last verified timestamp, and **Install / Update / Remove / Import `.orpkg`** controls so users can prepare before going offline to a gig.
4. **Zero-hardware fallback unchanged:** if no physical device is connected, `DriverRegistry::resolve_startup` still opens Standalone automatically.

## 2. Recommended Hybrid Architecture

### Tier 1 (Default): Compiled-In Thin Drivers + Downloadable `.orpkg` Asset/Firmware Packages

- **What stays compiled into `openrig-unified`:** thin `openrig-device::Driver` + `Session` protocol code (~150-300 KB per device, with large firmware binaries and catalogs moved out of the base executable).
- **What moves into (or ships inside) downloadable `.orpkg` packages:**
  - OpenRig-authored device firmware images (`.bin`, FX2 RAM images)
  - Model, parameter, and DSP-cost JSON catalogs (`models.json`, `fx_params.json`, `dsp_costs.json`)
  - Factory/starter preset packs and sample IRs
  - Device artwork, front-panel diagrams, and maintenance wizard scripts/text
- **Why Tier 1 is the default:**
  - **Zero Rust ABI fragility:** no `cdylib` version skew across Rust compiler upgrades.
  - **Store & OS signing compliance:** clean macOS notarization, Windows SmartScreen, and Android Play Store / APK rules (no downloaded native code execution).
  - **Works identically on Desktop and Android** without platform-specific dynamic loading hacks.
  - **Immediate detection:** compiled-in matchers still claim hardware deterministically inside `DriverRegistry::probe_all(&ports)`.

### Tier 2 (Optional, Desktop Only): Out-of-Process Sidecar IPC Drivers

For rapid out-of-tree or community-maintained devices that should ship without waiting for a base OpenRig release:

- Package includes a platform-specific, Ed25519-signed executable (`openrig-drv-<id>`) running as a child process.
- Communicates over `stdin`/`stdout` (or local pipe) using a versioned length-prefixed framed IPC protocol mirroring `openrig-device` (`Hello`/`Capabilities`, `Probe`, `Connect`, `DeviceCommand`, `DeviceEvent`, `Maintenance`, `Shutdown`).
- **Crash isolation and bounded shutdown:** a hung USB driver crashes only the sidecar, never the egui window. To enforce `AGENTS.md` Rule 5 (`SHUTDOWN_BUDGET = 400 ms`), all IPC reads/writes and child-process wait calls must carry explicit bounded timeouts (with kill/detach fallback on stall).

### Rejected Alternatives

| Approach | Why rejected as primary path |
|---|---|
| Raw Rust `cdylib` plugins | No stable Rust ABI; segfault risk; blocked by iOS/Android store policies; macOS notarization friction. |
| WASM Component Model | No direct native USB/WinUSB/libusbK/BLE/CoreMIDI access without building a large custom host-ABI surface. |
| Monolithic all-in-one binary | Bundles every device's future firmware, presets, and catalogs for every user; grows linearly with each supported pedal. |

## 3. Package Format, Index, and Security

### Remote Index (`index.json` + `index.json.sig`)

```json
{
  "schema": 1,
  "generated_at": "2026-12-20T00:00:00Z",
  "packages": [
    {
      "id": "pod-hd-pro",
      "display_name": "POD HD Pro",
      "vendor": "Line 6",
      "tier": 1,
      "version": "1.0.0",
      "min_app_version": "2.0.0",
      "max_app_version": null,
      "size_bytes": 4194304,
      "sha256": "<hex>",
      "url": "https://.../pod-hd-pro-1.0.0.orpkg",
      "match": {
        "usb_vid_pid": ["0e41:4157", "1209:000a"],
        "midi_name_contains": []
      }
    }
  ]
}
```

*(Note: the existing `openrig-driver-pod-hd-pro` matches stock `0e41:4157` only today; `1209:000a` represents the planned match once the custom UAC2 FX2 firmware ships.)*

### Archive Layout (`<id>-<version>.orpkg`, zip or tar.zst)

```
manifest.json          # id, version, tier, min_app_version, file SHA-256 map, entrypoints
manifest.json.sig      # detached Ed25519 signature over manifest.json
catalog/
  models.json
  fx_params.json
  dsp_costs.json
firmware/              # optional (OpenRig-authored binaries only; never proprietary vendor dumps)
presets/               # optional starter packs
assets/                # optional panel art / icons
sidecar/               # Tier 2 Desktop only: per-OS signed binary
```

### Security and Atomic Storage

- **Mandatory verification before unpack:**
  1. Verify Ed25519 signature over `index.json` (`index.json.sig`) and `manifest.json` (`manifest.json.sig`) against pinned public keys embedded in `openrig-core`.
  2. Verify outer archive SHA-256 matches the signed `index.json` entry.
  3. Verify every extracted file's SHA-256 matches `manifest.json`, rejecting path traversal (`..`), absolute paths, and symlinks.
- **Atomic install and active version pointer:** unpack into `<data_dir>/packages/.staging/<id>-<ver>/`, verify completely, swap atomically into `<data_dir>/packages/<id>/<ver>/`, and update `<data_dir>/packages/installed.json` via atomic write-and-rename (mapping each `<id>` to its `active_version` and optional `previous_version`, resolved by `PackageStore` to `<data_dir>/packages/<id>/<active_version>/` with no OS symlink requirement on Windows). Retain `previous_version` until the first successful session open for instant rollback.
- **Legal/IP boundary:** packages only carry OpenRig-authored firmware, catalogs, and explicitly redistributable assets. Proprietary vendor firmware (such as Line 6 `.phf` files) stays user-supplied locally and is never hosted inside `.orpkg` archives.
- **Offline operation:** once unpacked in `<data_dir>/packages/`, no network call is ever required to open or use the device.

## 4. Integration Sketch with Existing Crates

Matches current symbols in `openrig-device`, `openrig-core`, and `openrig-unified` (`openrig/`):

1. **`openrig-device` (headless, `#![forbid(unsafe_code)]`):**
   - Add `PackageSpec` and `PackageMatch` descriptors (VID/PID list, MIDI name patterns, required `package_id`) plus optional `Driver::required_package(&self) -> Option<&PackageSpec>` (default `None` so `StandaloneDriver` and existing drivers remain source-compatible).
   - Add `DeviceEntry` / `StartupDecision` awareness for uninstalled matches without changing `Driver::probe(&self, ports: &PortSnapshot) -> Vec<Candidate>` semantics:
     - `PackageStatus::{Installed(Version), UpdateAvailable { current, latest }, Missing}`
     - Background scanner (`openrig/src/scanner.rs`, which runs off the UI thread; currently parses USB instance IDs via `parse_usb_instance_id` on Windows, uses `openrig_usb` on Android, and returns an empty USB list on other desktop targets until implemented) feeds one shared `PortSnapshot` to both `DriverRegistry::probe_all` and `PackageIndex::match_ports`.
2. **`openrig-core` (`rig_app`):**
   - Add `PackageStore` (background download/verify/unpack worker, progress channel, cancel flag, `<= 400 ms` bounded shutdown join obeying `AGENTS.md` Rule 5).
   - Add a **Device Package banner** on Standalone/Device Picker when a `Missing` package matches a plugged-in USB/MIDI device, plus `Settings -> Device Packages` panel.
   - If a Tier 1 driver's package is `Missing`, `RigApp` hides hardware-maintenance/firmware actions that need missing assets (consistent with the binary hide-when-unavailable `Capabilities` policy in [device-drivers.md](file:///c:/AIdev/OpenRig/core/docs/device-drivers.md)) and offers one-click install.
3. **`openrig-unified` (`openrig/src/lib.rs`):**
   - `build_live_registry_with_dir(data_dir)` resolves each driver's active package directory from `PackageStore` (`installed.json` -> `<data_dir>/packages/<id>/<active_version>/`) and passes a `PackageHandle` to each optional driver constructor (`TonexOneDriver`, `PodHdProDriver`).
   - Existing Cargo features (`driver-tonex-one`, `driver-pod-hd-pro`) remain supported for single-driver test builds.
4. **Adoption Ledger (`core/ADOPTION.md`):**
   - Any implementation phase starts with a row in `core/ADOPTION.md` covering ToneX, POD, and Standalone; pure doc work here does not modify sibling targets.

## 5. Phased Rollout Plan

| Phase | Scope | Risk | Deliverable |
|---|---|---|---|
| **Phase 1** | Externalize heavy assets & catalogs to Tier 1 `.orpkg` | Low | `PackageStore` + Ed25519/SHA-256 verifier + offline `.orpkg` import; move catalogs (e.g., `models.json`, `fx_params.json`, future `dsp_costs.json`) and OpenRig-authored firmware binaries out of the base binary while keeping thin drivers compiled in. |
| **Phase 2** | Remote index + plug-in auto-prompt + Device Packages UI | Low-Medium | Signed `index.json` check (opt-in / non-blocking), hot-plug install banner on `PortSnapshot` match, `Settings -> Device Packages` manager (install, pre-download, update, remove, offline cache). |
| **Phase 3** | Optional Desktop Tier 2 Sidecar IPC | Medium | Framed `stdin`/`stdout` protocol crate (`openrig-ipc`) + sidecar host driver in `openrig-unified` (desktop only), with explicit IPC timeouts enforcing `SHUTDOWN_BUDGET = 400 ms`. |

## 6. Open Decisions Before Phase 1 Implementation

1. **Hosting:** GitHub Releases assets (free, matches existing updater) vs dedicated CDN bucket for `.orpkg` + `index.json`.
2. **Key management:** single pinned Ed25519 release key with backup rotation slot (`keys: [pubkey_cur, pubkey_next]`).
3. **Android bundling:** Play Store policy allows Tier 1 data/asset `.orpkg` downloads cleanly; Tier 2 executable sidecars remain strictly desktop-only.
