"""Touch-to-air latency of OpenRig BT Midi, from two captures on the phone:

    adb shell getevent -lt > touches.txt      (the kernel's touch events, with timestamps)
    adb logcat --pid=<pidof fun.askit.openrig.btmidi> > log.txt
                                              (with Settings > Send-time readout on: one
                                               "notify ... mono_us= wall_us=" line per packet)

    python touch_latency.py touches.txt log.txt

Each notify is paired with the last finger-down before it (within 300 ms) and the gap is
printed with a summary: the time from the screen reporting the touch to the packet handed to
Bluetooth (Android's input pipeline, the app's frame, the JNI notify call). getevent's clock is
CLOCK_MONOTONIC on current Android; the script also tries the wall clock and keeps whichever
pairs up.
"""

import re
import statistics
import sys

STAMP = re.compile(r"\[\s*(\d+)\.(\d+)\]")
NOTIFY = re.compile(r"notify .* mono_us=(\d+) wall_us=(\d+)")


def touches(path):
    out = []
    for line in open(path, encoding="utf-8", errors="replace"):
        m = STAMP.search(line)
        # A finger going down: BTN_TOUCH DOWN, or a new tracking id (ffffffff = finger up).
        down = ("BTN_TOUCH" in line and "DOWN" in line) or ("ABS_MT_TRACKING_ID" in line and "ffffffff" not in line)
        if m and down:
            us = int(m.group(1)) * 1_000_000 + int(m.group(2).ljust(6, "0")[:6])
            if not out or us - out[-1] > 20_000:  # one finger-down, however many lines report it
                out.append(us)
    return out


def notifies(path):
    out = []
    for line in open(path, encoding="utf-8", errors="replace"):
        m = NOTIFY.search(line)
        if m:
            out.append((int(m.group(1)), int(m.group(2))))
    return out


def pair(downs, sends):
    gaps = []
    for s in sends:
        before = [d for d in downs if 0 <= s - d <= 300_000]
        if before:
            gaps.append((s - before[-1]) / 1000.0)
    return gaps


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    downs = touches(sys.argv[1])
    sends = notifies(sys.argv[2])
    if not downs or not sends:
        sys.exit(f"{len(downs)} touches, {len(sends)} notify lines: nothing to pair (readout on?)")
    mono = pair(downs, [m for m, _ in sends])
    wall = pair(downs, [w for _, w in sends])
    gaps, clock = (mono, "monotonic") if len(mono) >= len(wall) else (wall, "wall")
    if not gaps:
        sys.exit("No notify within 300 ms of a touch on either clock")
    gaps.sort()
    pct = lambda p: gaps[min(len(gaps) - 1, int(p * len(gaps)))]
    print(f"{len(gaps)} presses paired ({clock} clock), {len(sends) - len(gaps)} notifies unpaired")
    print(f"  touch -> notify: min {gaps[0]:.1f}  median {statistics.median(gaps):.1f}  p90 {pct(0.9):.1f}  max {gaps[-1]:.1f} ms")


if __name__ == "__main__":
    main()
