# OpenRig BT Midi

**Your phone or tablet as a Bluetooth MIDI controller you design**, by **[askit.fun](https://askit.fun)**.

Pads, faders, knobs, XY pads, text labels and tilt: place them anywhere, size them, colour and
label them, and choose what each one sends. Any Bluetooth MIDI host can use it with no extra
hardware: OpenRig, a Mac, an iPhone or iPad, Windows, Linux, a DAW, a synth app.

**❤️ [Support OpenRig](https://askit.fun/openrig/support/?app=btmidi)**: OpenRig is free, with no ads and no tracking. If it's useful to you, a contribution keeps it going.

<p align="center"><img src="core/apps/openrig-bt-midi/android/icon-512.png" width="160" alt="OpenRig BT Midi icon"></p>

## Download

Android 8.0 or later, on a phone or tablet with Bluetooth LE (almost every device since 2017).

1. Open the **[latest release](https://github.com/askitcommv-bit/openrig-bt-midi/releases/latest)** on the phone and download `OpenRig-BT-Midi-vX.Y.Z.apk`.
2. Open it. Android asks once to allow installs from your browser or file manager ("Install unknown apps"), then installs it.
3. Open **OpenRig BT Midi** and allow **Nearby devices** (Android's Bluetooth permission; it is never used for location).

Each APK has a `.sha256` next to it. After that the app updates itself: it checks this
repository's releases once a day (you can turn that off), checks the SHA-256 of the download,
and hands it to Android's installer, which asks you to confirm.

## Connect it

The app advertises itself under your phone's Bluetooth name ("Waiting for a host"). Connect to it from the host:

| Host | Where |
|---|---|
| **OpenRig** (Android, Windows, macOS) | Bluetooth MIDI controllers: **Scan**, then **Use** next to the phone. No pairing needed. |
| **macOS** | Audio MIDI Setup > Window > Show MIDI Studio > Bluetooth icon: **Connect**. |
| **iPhone / iPad** | The music app's Bluetooth MIDI page (GarageBand: Settings > Advanced > Bluetooth MIDI Devices). |
| **Windows** | Settings > Bluetooth & devices > Add device > Bluetooth. Apps on Windows MIDI Services see it as a port; older apps need a bridge such as MIDIberry. |
| **Linux** | `bluetoothctl`: scan, pair, connect; BlueZ's MIDI plugin adds an ALSA MIDI port. |

The status in the app turns green with the host's name once the host listens. Several hosts can
connect at once. The link stays up while the app is in the background (a notification says so,
with a Stop button).

## What it does

- **Controls:** pads (momentary or toggle; CC on/off values, notes with velocity, program change with optional bank select, page switching), faders and knobs (CC with any range, 14-bit CC, pitch bend, channel pressure, optional spring back), XY pads (two of those at once), text labels and dividers, and **tilt** (tip the device to send a CC or pitch bend; tap to switch it on, hold to re-centre).
- **Lights follow the host:** when the host sends the same message back (a CC, a note, a program change), the pad lights accordingly, so it shows the host's real state.
- **Layouts:** as many as you like, each landscape or portrait, with several pages. It starts with **Footswitch**, four big switches on CC 20–23, which OpenRig maps out of the box. Templates: footswitch + expression, a 16-preset grid, a mixer, a knob bank, a two-page performance layout, or blank.
- **Editor:** hold the pencil for a second (so a stray foot never opens it), then add, drag, resize, copy, delete, snap to a grid, undo and redo. Tap a control to set its label, colour and what it sends.
- **Files:** export a layout to a file or share it; open a `.btmidi.json` file to add it.
- **Made for feet and fingers:** multi-touch, big hit areas, every press lights in the same frame its message leaves, an optional haptic tick, and the screen stays on while you play.
- **Low latency:** messages go out the moment you touch, several in one Bluetooth packet when they pile up, continuous moves merged so a fader never lags behind. Ask for a short connection interval (Settings > Low latency).

## Privacy

No account, no analytics, no ads. Layouts stay on the device unless you export them. The app
talks to the internet only to check this repository for updates (which can be turned off) and
when you open a link.

## Build from source

The app is Rust (egui) with a few small Java helpers, built without Gradle. You need the Android SDK (build-tools, platform 35), NDK r26+, JDK 17+ (21 recommended), Rust with `rustup target add aarch64-linux-android`, and `cargo install cargo-ndk`. Then, from this repository's root:

```powershell
pwsh core/packaging/android/build-apk.ps1 -App core/apps/openrig-bt-midi -Install
```

It builds a signed APK in `dist/openrig-bt-midi/` (at the repository root; debug key unless a release key is configured: see `core/packaging/android/README.md`) and installs it on the connected device.

A desktop preview of the screens (no Bluetooth) runs with `cargo run -p openrig-bt-midi --bin bt-midi-preview` from `core/` (`-- --portrait` or `-- --tablet` for other shapes).

`core/tools/ble-midi-probe/probe.py` is a desktop Bluetooth MIDI host for checking it: it lists devices, prints what they send, and times round trips to the app.

## License

MIT or Apache-2.0, at your option. Made by [askit.fun](https://askit.fun).
