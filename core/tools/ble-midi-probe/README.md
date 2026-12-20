# BLE MIDI probe

A desktop Bluetooth LE MIDI host for checking OpenRig BT Midi (or any BLE MIDI controller):
list devices, watch what they send, time round trips.

```
pip install bleak
python probe.py                list BLE MIDI devices in range
python probe.py watch [NAME]   print every message with its arrival time and gap
python probe.py rtt [NAME] -n 300 --gap 0.05
python probe.py rtt [NAME] --echo
```

`rtt` writes OpenRig's probe SysEx (`F0 7D 4F 52 50 <seq> <seq> F7`, 7D = non-commercial ID);
OpenRig BT Midi answers it straight from its Bluetooth thread with byte 4 set to `51`, so the
time from write to answer is the link's round trip (plus the phone's GATT callback). Half of
it is roughly one way. Run it with the app's Low latency switch on and off to compare.

`rtt --echo` uses the app's Echo switch (Settings › Bluetooth, off at every start): every
packet a host writes comes straight back unchanged, so the probe times CC 119 on channel 16 (the
value carries the sequence number). That's the path any host's channel messages take, and
other hosts (the desktop OpenRig's Bluetooth test) can use it too.

Windows needs no pairing: the probe connects directly. Other hosts may stay connected (the app
serves several at once), but for clean timing numbers, measure with the probe alone.
