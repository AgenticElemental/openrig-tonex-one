# OpenRig test pedal (Bluetooth MIDI)

A small Android app that turns a phone into a 4-switch Bluetooth LE MIDI footswitch. Use it to
develop and test an OpenRig app's Bluetooth MIDI controller support (scan, connect, learn,
reconnect) without a hardware footswitch such as an M-VAVE Chocolate. It's a dev tool and is
not shipped.

- Advertises the standard BLE MIDI service (`03B80E5A-…`) as a peripheral. A host (Android's
  `MidiManager.openBluetoothDevice`, macOS, iOS) scans, connects and subscribes. It shows up
  under the phone's own Bluetooth name.
- Switches A-D send, on channel 1, one of:
  - CC 20-23: 127 on press, 0 on release.
  - Program 1-4: on press.
  - Notes 60-63: on press and release.
- MIDI the host sends back (lights) is shown as hex on the screen.
- **Echo** (switch under the modes): every packet the host writes is sent straight back to it,
  unchanged, so the host can time the round trip on its own clock. `cargo run -p openrig-midi
  --example ble_midi -- latency <name>` uses it to measure Bluetooth MIDI latency.
- Needs Android 8+ with Bluetooth LE peripheral mode (most phones since about 2017). It says so
  if the phone lacks it. Asks for "Nearby devices" once (Android 12+). It never scans, so no
  location permission.

Build (Android SDK + JDK 17+; Java only, no Rust, no Gradle):

```powershell
powershell -ExecutionPolicy Bypass -File tools\android-ble-midi-pedal\build.ps1 -Install -Device <serial>
```

Output: `dist\android-ble-midi-pedal\openrig-test-pedal.apk`, debug-signed. Or copy the APK to
the phone and open it, allowing installs from that source.
