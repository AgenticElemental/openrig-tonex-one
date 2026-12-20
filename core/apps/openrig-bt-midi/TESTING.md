# Testing OpenRig BT Midi on real devices

The emulator covers the UI. Bluetooth needs two real devices: a phone or tablet running BT Midi,
and a host (another Android device running an OpenRig app, a PC with Bluetooth, a Mac).

About 15 minutes. You need:

- the phone, on USB adb;
- the host tablet with an OpenRig app that takes Bluetooth MIDI controllers (OpenRig for ToneX One
  on Android), on adb too if possible;
- a PC with Bluetooth and `pip install bleak`, for the round trips.

`$P` is the phone's adb serial (`adb devices`); the APK is the newest
`dist/openrig-bt-midi/OpenRig-BT-Midi-v*.apk`.

## 1. Install and start (1 min)

```
adb -s $P install -r dist/openrig-bt-midi/OpenRig-BT-Midi-v0.1.0-android.N.apk
adb -s $P shell am start -n fun.askit.openrig.btmidi/fun.askit.openrig.core.OpenRigActivity
```

Allow Nearby devices and notifications. The status reads **Waiting for a host**. Settings ›
Bluetooth shows the name hosts will list it under. If it's the phone's model name and another
device nearby has the same model, rename it (hosts find the phone again by its name).

## 2. Android host (3 min)

On the tablet: the OpenRig app's Bluetooth controllers › Scan › the phone's name › Use.

- The phone shows the tablet's name in green, and the notification "OpenRig BT Midi is on Bluetooth".
- With the default layout (A–D on CC 20–23), the ToneX app's default map: A previous preset,
  B next, C preset 1, D preset 2 (values ≥ 64 act, the release is ignored).
- Lights: if the host sends the CC back, the pad stays lit with it.
- Background: press Home on the phone, wait 1 min, come back; the link is still up (the
  notification stayed). Its Stop action ends it.
- Reconnect: force-stop the phone app (`adb -s $P shell am force-stop fun.askit.openrig.btmidi`),
  start it again; the tablet reconnects by name with no taps.

## 3. Touch to air (3 min per setting)

Settings › Playing › **Send-time readout** on (it logs each send). Then, in two terminals:

```
adb -s $P shell getevent -lt > touches.txt
adb -s $P logcat -c; adb -s $P logcat --pid=(adb -s $P shell pidof fun.askit.openrig.btmidi) > log.txt
```

Tap pad A about 30 times, a little apart (not faster than 3 a second). Stop both, then:

```
python tools/ble-midi-probe/touch_latency.py touches.txt log.txt
```

It prints touch → notify (from the screen reporting the finger to the packet handed to
Bluetooth): min / median / p90 / max. Do it with **Low latency** on, then off (Settings ›
Bluetooth; it only changes the link, so touch → notify should match, and the next step shows
the difference).

## 4. Round trip from a PC (2 min per setting)

Disconnect the tablet first, or leave it (the app serves several hosts; numbers are cleaner
alone). On the PC:

```
python tools/ble-midi-probe/probe.py                       (lists it)
python tools/ble-midi-probe/probe.py rtt "<name>" -n 300
```

That's the app's probe SysEx answer (always on). Then Settings › Bluetooth › **Echo** on, and:

```
python tools/ble-midi-probe/probe.py rtt "<name>" -n 300 --echo
```

Each prints min / median / p90 / p99 / max round trip; one way is about half. Repeat both with
Low latency off. Turn Echo off afterwards (it's off again at the next start anyway).

## 5. Report

- touch → notify, Low latency on and off;
- round trip, probe and Echo, on and off;
- what the host did per pad, whether lights followed, background and reconnect results;
- the phone model and Android version, the host, the APK's build label (About).
