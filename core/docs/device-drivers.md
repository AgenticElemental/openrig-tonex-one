# OpenRig device drivers: design

Status: **Phases 0-6 complete (`openrig-device 0.1.0`, `openrig-core 1.33.0`, `openrig-driver-standalone 0.1.0`, `openrig-driver-tonex-one 0.1.0`, `openrig-driver-pod-hd-pro 0.1.0`, Unified `OpenRig v1.0.0`, contributor template & docs)** (2026-12-11).

## Why

Builty's TonexOneController supports five devices without anyone forking it. Each device is one
driver file (`usb_tonex_one.c`, `usb_tonex.c`, `usb_valeton_gp5.c`…) behind one dispatcher, so a
new device arrives as a pull request. OpenRig should work the same way. Someone with a Helix, a
GP-5 or a Boss pedal writes a driver and gets the whole OpenRig shell (rig screen, setlists, MIDI
and key mapping, A/B, backups, updater) without copying an app.

It also takes most of the work out of the adoption ledger. A feature built once in core reaches
every driver that declares the capability, so there is no longer a sibling app to catch up.

## Where we are today

Core already owns the look and the generic machinery:

| Piece | What it does | Where |
|---|---|---|
| `RigModule` | The **whole app**: `meta()`, `init()`, `update()` per frame | `openrig-core/src/shell.rs` |
| `FlowView` + `FlowHost` | App describes its chain each frame, gets `RigEvent`s back | `openrig-core/src/rig/` |
| `InspectorHost` | App draws each card body | `rig/inspector.rs` |
| `fx_card` | One card for every `openrig-fx` model | `openrig-core/src/fx_card/` |
| `openrig-midi` | Controllers off the UI thread, maps, Learn | `core/crates/openrig-midi` |
| `AppMeta` | Identity, repo, credits, paths | `openrig-core/src/meta.rs` |

The boundary is at the wrong height. `RigModule` is "an app", so each target still owns its device
I/O, its state model, its preset library and setlists, unsaved tracking, flashing UI and MIDI glue.
`tonex.rs` alone is 4.4k lines. Three apps means three copies of the same ideas, kept in step by
hand through the ledger.

## The proposal

Split `RigModule` in two:

```
            ┌──────────────── openrig-core (egui) ────────────────┐
            │  RigApp: shell, rig screen, library, setlists,      │
            │  mapping, A/B, unsaved, backups, maintenance UI     │
            └───────▲───────────────────────────────┬─────────────┘
       DeviceEvent  │                               │  DeviceCommand
            ┌───────┴───────────────────────────────▼─────────────┐
            │  openrig-device (no egui): Driver / Session traits, │
            │  RigState model, Capabilities, ParamSpec            │
            └───────▲──────────────▲──────────────▲───────────────┘
                    │              │              │
            tonex-one driver   pod-hd-pro driver   standalone driver
            (SysEx, SDP)       (pod-proto, USB)   (openrig-fx/audio)
```

- **`openrig-device`** (new core crate, no egui, no OS MIDI calls of its own): the traits and the
  shared state model. Drivers depend on this only, so a driver can be unit-tested headless and
  reused by a CLI, a test bench or a future mobile app.
- **Driver crates** live in their target's repo (`tonex-one/software/crates/…`,
  `pod-hd-pro/crates/…`), or in a contributor's PR. They talk to the hardware.
- **Optional driver UI crate** (egui) for the few cards a generic card can't draw: ToneX's 4-Tap
  editor before it moved to core, POD's pedalboard view, firmware-specific panels.
- **`RigApp`** in core replaces most of each app's `update()`: it draws everything from
  `RigState` plus `Capabilities`, and turns user actions into `DeviceCommand`s.

### The traits (sketch)

```rust
/// One kind of device. Static, cheap, no I/O.
pub trait Driver: Send + Sync + 'static {
    fn info(&self) -> DriverInfo;              // id "tonex-one", name, vendor, AppMeta parts
    /// Look for devices. Runs on a background thread (AGENTS rule 5); may block briefly.
    fn probe(&self, ports: &PortSnapshot) -> Vec<Candidate>;
    /// Open one. Also on a background thread. The returned session owns its I/O thread.
    fn connect(&self, c: &Candidate, waker: Waker) -> anyhow::Result<Box<dyn Session>>;
}

/// One connected device.
pub trait Session: Send {
    fn capabilities(&self) -> &Capabilities;
    fn state(&self) -> &RigState;              // last known state, never blocks
    fn send(&mut self, cmd: DeviceCommand) -> anyhow::Result<()>;   // queued, never blocks
    fn poll(&mut self) -> Option<DeviceEvent>; // drained by the UI each frame
    /// Bounded shutdown (<= 400 ms join), connection drop detached (AGENTS rule 5).
    fn close(self: Box<Self>);
    /// Optional long-running jobs: firmware update, RAM boot, flash backup, capture upload.
    fn maintenance(&mut self) -> Option<&mut dyn Maintenance> { None }
}
```

`PortSnapshot` is one enumeration of USB IDs, MIDI ports, serial ports and audio devices, taken
once per scan and shared by every driver. Probing then costs no extra OS calls per driver, and two
drivers can never open the same port at once.

### The state model

What the rig screen already draws, made device-neutral:

```rust
pub struct RigState {
    pub presets: PresetTable,      // slots: number, name, colour, saved/unsaved, active
    pub chain: Chain,              // lanes + blocks, same shape as FlowView (fixed or free-form)
    pub globals: Vec<Param>,       // master volume, input trim, tempo, tuning ref…
    pub io: IoState,               // levels, routing, audio engine status where it exists
}
pub struct Block { pub id: BlockId, pub kind: BlockKind, pub on: bool, pub model: ModelRef, pub params: Vec<Param> }
pub struct Param { pub id: ParamId, pub spec: ParamSpec, pub value: f32, pub saved: f32 }
pub struct ParamSpec { pub label: String, pub range: (f32, f32), pub unit: Unit, pub curve: Curve, pub steps: Option<u32>, pub default: f32 }
```

- `saved` next to `value` gives the unsaved markers (red `*`, "Mix, On/Off" hover) to every driver
  for free. Today each app computes them itself.
- `ParamSpec` is enough for core to draw a working card for any block, so a new driver gets a
  usable UI on day one. Drivers whose models are `openrig-fx` models (Standalone; ToneX blocks
  that mirror them) set `ModelRef::Fx(..)` and get `fx_card` instead.

### Capabilities

Core shows only what a driver declares. A first list, from what the three apps do today:

| Capability | ToneX One | POD HD Pro | Standalone |
|---|---|---|---|
| `PresetSlots(n)` select / rename / save / reorder | 16 | 512 (banks) | unlimited |
| `FixedChain` / `FreeChain` (insert, remove, move) | fixed slots, lanes | fixed DSP blocks | free |
| `BlockTypes` (change effect type) | yes | yes (Line 6 models) | yes |
| `ParamWrite` live / `ParamWriteBulk` (whole state) | live (SysEx 0x26/0x27) | bulk resend | live |
| `NamLoad`, `IrLoad` | yes | via pod-nam | yes |
| `Tuner`, `TunerMute` | yes | check | yes |
| `Meters` | yes | check | yes |
| `Looper(modes)` | yes (reverse, half) | no | yes |
| `AbCompare` | yes | check | yes |
| `OnDeviceMidiMap` (learned maps stored on the device) | yes | no | n/a |
| `HostMidi` (core's `openrig-midi` controllers drive it) | yes | yes | yes |
| `AudioEngine` (core's audio panel, IN/OUT rows) | USB audio | ASIO | yes |
| `Maintenance`: firmware update, RAM boot, flash backup | yes | yes (pod_flash) | no |

Adding a capability is a core change and a ledger row. Each driver says yes, no or not yet, so the
ledger status for that row comes straight from the code.

### Commands and events

```rust
pub enum DeviceCommand {
    SelectPreset(u16), SavePreset(u16), RenamePreset(u16, String), MovePreset { from: u16, to: u16 },
    SetParam { block: BlockId, param: ParamId, value: f32 },
    SetBlockOn(BlockId, bool), ChangeModel(BlockId, ModelRef), MoveBlock { block: BlockId, to: Slot },
    SetGlobal(ParamId, f32), Tuner(bool), Looper(LooperCommand), LoadNam(..), LoadIr(..),
    Raw(Vec<u8>),   // escape hatch for driver UI crates only, never from core
}
pub enum DeviceEvent {
    Connected, Disconnected { reason: String }, StateChanged(StateDelta),
    Meters(MeterFrame), Tuner(TunerReading), Notice(String), Progress(JobProgress),
}
```

`RigEvent` from the rig screen maps one-to-one onto these. That mapping moves out of every app
and into core once.

### Library, setlists and backups

Core owns the library on disk, keyed by `DriverInfo::id`. Each driver gives a preset as
`PresetBlob { format: &'static str, version: u32, bytes: Vec<u8> }` plus the `RigState` view of it.
Core stores, copies, exports and backs it up (`auto_backup.rs`) without understanding the bytes.
**Presets carry over between devices (decided 2026-12-08).** One library, browsable from any
driver. A preset made for another device shows a device badge and can be opened, played and
saved on the current one through a translator:

- `Translate { from: driver id, to: driver id, fn(&RigState) -> Translation }`, registered in core.
  Translation goes through `RigState`, never blob to blob, so N drivers need N mappings to and
  from the shared model, not N² translators.
- `Translation { state, report: Vec<Loss> }`: everything that didn't map exactly (a model the
  target lacks and its nearest stand-in, a param clamped, a block dropped because the chain is
  full). Core shows the report before saving, and nothing is overwritten silently: the original
  blob stays in the library next to the translated copy.
- **ToneX One ↔ Standalone** first, and close to exact: both use `openrig-fx` models, NAM and IR.
  Standalone → ToneX can lose blocks past the pedal's fixed slots or its delay memory
  (`delay_max_p0`); the report says which.
- **POD HD Pro** later, best effort: Line 6 models have no `openrig-fx` twin, so only NAM/IR,
  levels and on/off states carry over unless someone writes a model mapping table.
- Libraries for MIDI and key maps don't carry over automatically (control layouts differ), but
  can be copied by hand where the targets match.

### Maintenance

Firmware update, RAM boot, flash backup and capture upload stay device-specific. Only the UI is
shared: `Maintenance` lists the jobs (`id, label, danger level, needs confirm`), runs one on its own
thread and reports `Progress` and a result. Core draws the confirm dialog, the progress, the
"don't unplug" banner and the error. ToneX's `flash_ops.rs` and POD's `pod_flash.rs` keep their
logic and lose their UI code.

### Threading (AGENTS rule 5)

- `probe` and `connect` run only on core's device thread, never on the egui thread.
- A session runs its own I/O thread. `send` queues; `poll` drains a channel. The UI never blocks.
- `close` joins with a bound of 400 ms or less and detaches the MIDI/USB drop onto a background
  thread, as ToneX's `ControllerWatch` already does.

## Packaging

**Decided 2026-12-08: one OpenRig app that opens any supported device that is connected, and falls
back to Standalone.** Every driver is compiled in.

What happens when it starts:

| Supported devices connected and free | What opens |
|---|---|
| none | Standalone (the PC rig, no hardware) |
| exactly one | that device |
| several | a device picker; the last device used is preselected |

- **Supported means a compiled-in driver claimed it in `probe`.** Unknown hardware is never listed
  or touched.
- **Several windows at once, one device each.** You can start OpenRig again to get another window:
  the ToneX One in one, the POD HD Pro in another, Standalone in a third. The current
  single-instance rule (`single_instance_mutex` per app) becomes a **per-device claim**: a
  cross-process named lock keyed by driver id + device serial (or port, when there's no serial).
  Starting OpenRig while another window holds a device brings that window to the front instead of
  opening the device twice. The picker shows devices in use by another window, greyed out, with
  "Show that window".
- **Switching devices without restarting:** a device menu in the top bar (beside the brand) lists
  every connected supported device plus Standalone. Switching closes the session (bounded, rule 5),
  keeps unsaved edits as a draft, and opens the other.
- **Hot-plug:** when a supported device is plugged in while a window runs Standalone, a banner
  offers "ToneX One connected: Open here / Open in new window / Ignore". A device unplugged
  mid-session keeps its window and last state on screen, marked offline, and reconnects by itself
  when it returns (stale-while-revalidate, as the playbook asks).
- **Standalone is a driver too** (`standalone`, always present, never needs probing). Its audio
  engine is only started in a window that runs Standalone, so a pedal window never grabs the
  audio interface.
- **Branding:** window title `<device> · OpenRig v<version> — by askit.fun` (`OpenRig v<version> —
  by askit.fun` with no device), status bar and About as now. The top-bar subtitle (`for ToneX One`)
  follows the open device.
- **Data:** one data dir (`OpenRig`), with per-driver subfolders for device-specific settings; the
  shared library sits at the top (see presets carry over). First launch imports the existing
  branded apps' data dirs once and leaves the originals untouched.
- **Updates:** one release line and one exe (`OpenRig-v…`).
- **The branded apps are retired (decided 2026-12-08).** Each gets one final version whose in-app
  updater installs OpenRig, imports that app's data, and opens it on the same device. After that
  no further branded releases. Their GitHub repos and mirrors keep their history; the README and
  latest release point to OpenRig. Bundled ToneX firmware ships inside OpenRig from then on, so
  the firmware updater flow is unchanged for pedal users.
- **Branded builds** (core plus one driver, via a Cargo feature) stay possible for testing or a
  device-specific release, but are no longer the product.
- **No runtime plugins (DLLs).** They mean a stable ABI, code-signing questions and a security
  surface. Drivers are compiled in and arrive by PR, like Builty's.

## Contributor story

1. Copy `core/crates/openrig-device/examples/driver-template/`.
2. Implement `Driver` and `Session` against `openrig-device` only.
3. Pass the conformance tests in `openrig-device::testkit`: a mock transport, a scripted session,
   checks that every declared capability answers its commands, that `close` stays within 400 ms
   and that `poll` never blocks.
4. Add a demo scene (state snapshot) so screenshots and the rig screen can be checked without the
   hardware.
5. Open a PR. The driver ships in the all-in-one build, and a branded build if the device warrants
   one.

## Migration, one shippable step at a time

No big-bang rewrite. Each phase ships, gets a version bump, and leaves the apps working.

| Phase | What | Risk |
|---|---|---|
| 0 | This doc; agree the shape | done |
| 1 | `openrig-device` crate (`0.1.0`): traits, `RigState`, binary hide-when-false `Capabilities` (incl. per-type settings, live EQ spectrum, output routing, UAC2 format, tap tempo/sync, Stage view, preset notes, clear slot), `DriverRegistry` + Standalone fallback resolver, `testkit`, `driver-template` | done (`core/crates/openrig-device`) |
| 2 | **Standalone** moves first: `openrig-driver-standalone 0.1.0` (headless `openrig-fx` + lazy `openrig-audio`, passes conformance testkit) + `openrig-core 1.32.0` `rig_app` (background probing, binary hide-when-unavailable `Capabilities`, Device Picker, Device Switcher, Standalone auto-fallback, hot-plug banner) + runnable `core/apps/openrig` | done (`core/crates/openrig-driver-standalone`, `core/crates/openrig-core/src/rig_app/`, `core/apps/openrig`) |
| 3 | **ToneX One** driver (`openrig-driver-tonex-one 0.1.0`) wrapping `pod-midi` + `tonex-sdp` with firmware-adaptive binary `Capabilities`, Maintenance (RAM boot / SDP status), per-type settings, tempo sync, UAC2, output routing, cross-device translation, and testkit conformance | done (`tonex-one/software-fx/crates/openrig-driver-tonex-one`) |
| 4 | **POD HD Pro** driver (`openrig-driver-pod-hd-pro 0.1.0`) wrapping `pod-session` / `pod-proto` with 8-bank 512-preset support, Line 6 catalog models, Maintenance, cross-device translation, and real Simulator testkit conformance | done (`pod-hd-pro/crates/openrig-driver-pod-hd-pro`) |
| 5 | **Unified OpenRig v1.0.0 app**: all-in-one binary with Standalone + ToneX One + POD HD Pro compiled in, native SetupAPI/MIDI PortScanner, cross-process per-device claim locks, multi-window hot-plug ("Open in new window"), non-destructive legacy data import, Shared Cross-Device Library with translation preview, and footprint/speed release profile | done (`openrig/`, `core/crates/openrig-core/src/rig_app/`) |
| 6 | Runnable driver template (`openrig-device/examples/driver-template.rs`), conformance testkit, and contributor guide (`core/docs/writing-a-driver.md`) | done (`core/crates/openrig-device/examples/`, `core/docs/writing-a-driver.md`) |

Rule 2 (one target at a time) still holds: each phase touches core and one app only.

## Decided capabilities policy (2026-12-10)

- **Hide unavailable features completely (binary on/off):** every field in `openrig_device::Capabilities` defaults to `false` or `None`. Anything absent is hidden in `RigApp` rather than shown disabled. Because `Session::capabilities(&self)` is queried on the live session, older firmware automatically hides features it cannot run without version checks in `RigApp`.
- **Standalone fallback:** `DriverRegistry::resolve_startup` opens Standalone automatically when 0 free physical devices are connected, auto-opens the sole free physical device when 1 is connected (with Standalone one click away in the top-bar switcher), and opens the Device Picker when 2+ free physical devices are connected.

## Open questions

1. ~~Translator or separate libraries?~~ **Decided: presets carry over** (see "Library, setlists
   and backups").
2. ~~All-in-one or branded apps?~~ **Decided: one OpenRig app** that opens any supported, connected
   device, several windows allowed, Standalone as fallback (see "Packaging").
3. ~~Where do outside drivers live?~~ **Decided 2026-12-08: in the OpenRig repo**, under
   `drivers/<driver-id>/`, by pull request. Rules for an outside driver:
   - It depends on `openrig-device` only (plus its own protocol crates), never on egui or app code,
     except in its optional UI crate.
   - It passes the testkit and ships a demo scene; CI runs both, so it is checked on every change
     without the hardware.
   - The PR names who tested it on which hardware and firmware, and `drivers/MAINTAINERS.md` lists
     a maintainer per driver.
   - A driver that breaks and has no maintainer to fix it is switched off (not deleted) until
     someone does. Shown in the picker as "not supported in this version".
   - Core changes that touch `openrig-device` must keep every driver building (they're in the same
     workspace, so the compiler checks it).
4. ~~Rename `pod-midi` in `tonex-one`?~~ **Decided 2026-12-08: yes, in phase 3** it becomes
   `drivers/tonex-one/` (crate `openrig-driver-tonex-one`). Not before: the live ToneX work edits
   it now. The other `pod-*` copies in `tonex-one/software/crates` (`pod-device`, `pod-store`,
   `pod-tone3000`) are checked at the same time: whatever is generic moves to core
   (`openrig-device`, the shared library, `pod-tone3000` already exists in core), the rest goes
   into the driver. POD HD Pro's own crates become `drivers/pod-hd-pro/` in phase 4.

All design questions are answered; Phase 1 (`openrig-device 0.1.0`) and Phase 2 (`openrig-driver-standalone 0.1.0` + `openrig-core 1.32.0` `rig_app` + `core/apps/openrig`) are built and tested; next step is Phase 3 (`openrig-driver-tonex-one`).
