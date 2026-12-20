"""BLE MIDI probe: finds a Bluetooth LE MIDI device (OpenRig BT Midi, or any other), connects as a
host, prints what it sends, and times round trips to OpenRig BT Midi.

    python probe.py                 list BLE MIDI devices in range
    python probe.py watch [NAME]    connect, print every message with its arrival time
    python probe.py rtt [NAME] [-n 200] [--gap 0.05]
                                    round trips: sends OpenRig's probe SysEx (F0 7D 4F 52 50 ...
                                    F7), the app answers it at once from its Bluetooth thread,
                                    and the time from write to answer is printed with a summary
    python probe.py rtt [NAME] --echo
                                    the same through the app's Echo switch (Settings ›
                                    Bluetooth): sends CC 119 on channel 16 and times its return,
                                    the path any host's channel messages take

NAME matches part of the advertised name (case ignored); without one the first BLE MIDI device
found is used. Needs Python 3.9+ and `pip install bleak`. Windows, macOS, Linux.

Round trip = host write -> link -> phone's GATT callback -> notify -> link -> host. One way is
about half; the connection interval (7.5 ms with low latency, often 15-30 ms otherwise) is most
of it, so compare runs with the app's Low latency switch on and off.
"""

import asyncio
import statistics
import sys
import time

from bleak import BleakClient, BleakScanner

SERVICE = "03b80e5a-ede8-4b33-a751-6ce34ec4c700"
CHAR = "7772e5db-3868-4112-a1a9-f2669d106bf3"
PROBE = bytes([0xF0, 0x7D, 0x4F, 0x52, 0x50])  # OpenRig "ORP" probe; the answer has 0x51 at [4]


def now_ms():
    return time.perf_counter() * 1000.0


class Decoder:
    """BLE-MIDI packets to (timestamp, message) pairs (running status, SysEx over packets)."""

    def __init__(self):
        self.running = None
        self.sysex = None

    def feed(self, pkt):
        out = []
        if len(pkt) < 2 or not pkt[0] & 0x80:
            return out
        hi = pkt[0] & 0x3F
        ts = 0
        i = 1
        msg = []
        need = 0
        while i < len(pkt):
            b = pkt[i]
            if self.sysex is not None:
                # A bit-7 byte followed by another one is a timestamp (also when it reads F7).
                if b & 0x80 and i + 1 < len(pkt) and pkt[i + 1] & 0x80:
                    ts = (hi << 7) | (b & 0x7F)
                elif b == 0xF7:
                    self.sysex.append(b)
                    out.append((ts, bytes(self.sysex)))
                    self.sysex = None
                elif not b & 0x80:
                    self.sysex.append(b)
                i += 1
                continue
            if b & 0x80 and not msg:
                # A timestamp byte, then a status byte or running-status data.
                ts = (hi << 7) | (b & 0x7F)
                i += 1
                if i >= len(pkt):
                    break
                b = pkt[i]
                if b == 0xF0:
                    self.sysex = [b]
                    i += 1
                    continue
                if b & 0x80:
                    self.running = b
                    i += 1
                    msg = [b]
                    need = length(b) - 1
                    if need == 0:
                        out.append((ts, bytes(msg)))
                        msg = []
                    continue
            if not msg:
                if self.running is None:
                    i += 1
                    continue
                msg = [self.running]
                need = length(self.running) - 1
            msg.append(b)
            need -= 1
            i += 1
            if need <= 0:
                out.append((ts, bytes(msg)))
                msg = []
        return out


def length(status):
    s = status & 0xF0
    if s in (0xC0, 0xD0):
        return 2
    if s < 0xF0:
        return 3
    return {0xF1: 2, 0xF2: 3, 0xF3: 2}.get(status, 1)


def packet(msg, ms):
    ts = int(ms) & 0x1FFF
    return bytes([0x80 | (ts >> 7), 0x80 | (ts & 0x7F)]) + msg[:-1] + bytes([0x80 | (ts & 0x7F)]) + msg[-1:] if msg[0] == 0xF0 else bytes([0x80 | (ts >> 7), 0x80 | (ts & 0x7F)]) + msg


def describe(m):
    s = m[0] & 0xF0
    ch = (m[0] & 0x0F) + 1
    if s == 0xB0:
        return f"CC {m[1]} = {m[2]}  ch {ch}"
    if s == 0x90:
        return f"Note on {m[1]} vel {m[2]}  ch {ch}"
    if s == 0x80:
        return f"Note off {m[1]}  ch {ch}"
    if s == 0xC0:
        return f"Program {m[1] + 1}  ch {ch}"
    if s == 0xE0:
        return f"Pitch bend {(m[2] << 7 | m[1]) - 8192}  ch {ch}"
    if s == 0xD0:
        return f"Pressure {m[1]}  ch {ch}"
    return m.hex(" ")


async def find(name):
    print("Scanning for BLE MIDI devices…")
    found = await BleakScanner.discover(timeout=6.0, return_adv=True, service_uuids=[SERVICE])
    devs = [(d, a) for d, a in found.values() if SERVICE in [u.lower() for u in a.service_uuids]]
    if name:
        devs = [(d, a) for d, a in devs if name.lower() in (d.name or a.local_name or "").lower()]
    return sorted(devs, key=lambda x: -(x[1].rssi or -999))


async def cmd_list():
    devs = await find(None)
    if not devs:
        print("None found. Is the app open with Bluetooth on (status: Waiting for a host)?")
    for d, a in devs:
        print(f"  {d.name or a.local_name or '(no name)'}  {d.address}  rssi {a.rssi}")


async def connect(name):
    devs = await find(name)
    if not devs:
        sys.exit("No BLE MIDI device found" + (f" matching '{name}'" if name else ""))
    d = devs[0][0]
    print(f"Connecting to {d.name} ({d.address})…")
    client = BleakClient(d)
    await client.connect()
    print("Connected.")
    return client


async def cmd_watch(name):
    client = await connect(name)
    dec = Decoder()
    t0 = now_ms()
    last = [None]

    def on(_, data):
        t = now_ms()
        for ts, m in dec.feed(bytes(data)):
            gap = "" if last[0] is None else f"  +{t - last[0]:7.1f} ms"
            last[0] = t
            print(f"{(t - t0) / 1000:9.3f} s{gap}  [ts {ts:4d}]  {describe(m)}")

    await client.start_notify(CHAR, on)
    print("Listening; Ctrl+C stops.")
    try:
        while client.is_connected:
            await asyncio.sleep(0.5)
    finally:
        await client.disconnect()


# Echo mode's test message: CC 119 on channel 16, the value carrying the sequence number.
ECHO_CC = bytes([0xBF, 119])


async def cmd_rtt(name, n, gap, echo):
    client = await connect(name)
    dec = Decoder()
    pending = {}
    rtts = []

    def on(_, data):
        t = now_ms()
        for _, m in dec.feed(bytes(data)):
            seq = None
            if echo and len(m) == 3 and m[:2] == ECHO_CC:
                seq = m[2]
            elif len(m) >= 8 and m[:4] == PROBE[:4] and m[4] in (0x51, 0x50):
                # 0x51: the app's probe answer; 0x50: the probe itself, back through Echo.
                seq = m[5] << 7 | m[6]
            if seq is not None and seq in pending:
                rtts.append(t - pending.pop(seq))

    await client.start_notify(CHAR, on)
    await asyncio.sleep(1.0)  # let the link settle (connection interval negotiation)
    for i in range(n):
        if echo:
            seq = i & 0x7F
            msg = ECHO_CC + bytes([seq])
        else:
            seq = i & 0x3FFF
            msg = PROBE + bytes([seq >> 7 & 0x7F, seq & 0x7F, 0xF7])
        pending[seq] = now_ms()
        await client.write_gatt_char(CHAR, packet(msg, now_ms()), response=False)
        await asyncio.sleep(gap)
    await asyncio.sleep(0.5)
    await client.disconnect()
    lost = len(pending)
    if not rtts:
        sys.exit("No answers: " + ("is Echo on (Settings › Bluetooth)?" if echo else "is it OpenRig BT Midi (v0.1+)?"))
    rtts.sort()
    pct = lambda p: rtts[min(len(rtts) - 1, int(p * len(rtts)))]
    print(f"{len(rtts)} round trips, {lost} unanswered")
    print(f"  min {rtts[0]:.1f}  median {statistics.median(rtts):.1f}  p90 {pct(0.9):.1f}  p99 {pct(0.99):.1f}  max {rtts[-1]:.1f} ms")
    print(f"  one way ~ {statistics.median(rtts) / 2:.1f} ms (median / 2)")


def main():
    a = sys.argv[1:]
    cmd = a[0] if a else "list"
    rest = [x for x in a[1:] if not x.startswith("-")]
    opt = lambda k, d: type(d)(a[a.index(k) + 1]) if k in a else d
    name = rest[0] if rest and cmd in ("watch", "rtt") and not rest[0].replace(".", "").isdigit() else None
    if cmd == "list":
        asyncio.run(cmd_list())
    elif cmd == "watch":
        asyncio.run(cmd_watch(name))
    elif cmd == "rtt":
        asyncio.run(cmd_rtt(name, opt("-n", 200), opt("--gap", 0.05), "--echo" in a))
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
