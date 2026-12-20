# OpenRig audio probe (Android)

A dev tool that measures openrig-audio's Android backend (AAudio) on a real phone or tablet with
a USB audio interface whose output loops back into its input. A pedal with USB re-amp makes that
loop on its own; any other interface can use a cable from its output to its input. It drives
openrig-audio's own streams the way the OpenRig apps do, so its numbers are the apps' numbers:

| Test | What it does | What it reports |
|---|---|---|
| Round trip | For each latency mode (Low-Latency, Exclusive, Standard), 5 runs with freshly opened streams. Each run plays a click every half second and finds it again in the recording. | Time from handing the click to `render_block` until `read_into` returns it (what a player hears through the app), the same in stream frames, what Android granted (exclusive or not, low-latency or not, burst size), open time |
| Output / input legs | AAudio's own timestamps for each stream, plus openrig-audio's render ring | Each leg in ms. Together they should match the round trip, less the device's own processing |
| Glitch run | 10 minutes of a looped 1 kHz tone (exactly 48 samples a period at 48 kHz). Every captured sample is checked against the one a period earlier, which cancels the tone and leaves only discontinuities. One slipped sample shows. | Glitches with their times, AAudio underruns / overruns, short callbacks, worst gap between callbacks, the tuned buffer sizes |
| Monitor route | The loop device's input played on another output (default: the built-in speaker, muted) for a minute through `AudioRouteHandle`, like the PC-outputs panel | The router's latency estimate, xruns, burst sizes |

Results show on screen in plain words and are saved to the app's files folder
(`/sdcard/Android/data/fun.askit.openrig.audioprobe/files/results-<time>.json` and `.txt`).

## Settings: `probe.json`

The probe is generic. Anything device-specific comes from `probe.json` in the same files folder,
kept with the device's own app. For the ToneX One that's `packaging/android/audio-probe.json` in the
ToneX app's repo, which sends the pedal's re-amp and bypass messages. Fields (all optional):

| Field | Default | Meaning |
|---|---|---|
| `loop_device` | the default device | Name part of the device whose output loops into its input |
| `midi_port`, `setup`, `glitch_setup`, `teardown` | none | Hex MIDI messages sent to that port: before the tests, before the glitch run, and at the end (also after Stop or a failure) |
| `settle_ms` | 400 | Wait after the messages |
| `modes`, `latency_runs`, `clicks_per_run` | all three modes, 5, 6 | The round-trip runs |
| `glitch_minutes`, `glitch_mode` | 10, `SharedLowLatency` | The glitch run (0 skips it) |
| `monitor_output`, `monitor_seconds` | `speaker`, 60 | The monitor route (empty skips it) |
| `autostart` | false | Start as soon as the loop device is plugged in |

## A tablet adb can't reach

Many tablets have one USB-C port. With the interface plugged in, the tablet is a USB host and adb
can't reach it (the HONOR Pad 8 also has no Wireless debugging). So the probe runs on its own:

1. Tablet on the computer: build, install, push the settings, and start the probe:

   ```powershell
   powershell -ExecutionPolicy Bypass -File tools\android-audio-probe\build.ps1 -Install -Device <serial> -Config <probe.json>
   ```

2. Tap **Allow** on the microphone prompt. The probe says "Waiting: plug in …".
3. Unplug the computer and plug in the interface. With a pedal, unplug the guitar or turn it
   down: whatever reaches its input mixes into the loop and reads as glitches. The tests start after 3 s and take about 16
   minutes. The screen stays on; don't touch it.
4. When it says **Done**, plug the tablet back into the computer and pull the results:

   ```powershell
   adb -s <serial> pull /sdcard/Android/data/fun.askit.openrig.audioprobe/files/ probe-results
   ```

A phone with Wireless debugging (Android 11+) stays reachable with the interface plugged in:
`adb logcat -s OpenRigProbe` follows the run live.

## Build

Android SDK (build-tools, a platform), NDK r26+, JDK 17+, `cargo install cargo-ndk`,
`rustup target add aarch64-linux-android`. `build.ps1` makes a release build with local paths
remapped and checked, signs it with the SDK's debug key, and writes
`dist\android-audio-probe\openrig-audio-probe-v<version>.<build>.apk` without ever overwriting a
build. It's a dev tool, never published.
