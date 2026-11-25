import sys
import struct
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

OBJ = 0x1AAC5EB1670
DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 90.0
ANCHORS = {300: ("shield", -1), 10: ("energy", 140)}


def rl(x):
    return ((x << 19) & 0xFFFFFFFF) | (x >> 13)


p = Process(11528)
base = p.read(OBJ, 0x1F80)
hist = [base]
t0 = time.time()
while time.time() - t0 < DUR:
    time.sleep(0.2)
    cur = p.read(OBJ, 0x1F80)
    if not cur:
        break
    hist.append(cur)
    prev = hist[-2]
    for off in range(0, 0x1F78, 4):
        if cur[off:off + 4] == prev[off:off + 4]:
            continue
        ro = struct.unpack_from("<I", prev, off)[0]
        rn = struct.unpack_from("<I", cur, off)[0]
        am = ((OBJ + off) & 0xFFFFFFFF) >> 3
        for T, (name, up) in ANCHORS.items():
            K = rl(ro) ^ am ^ T
            v = rl(rn) ^ am ^ K
            if up < 0:
                ok = 0 <= v <= T + 20 and T - v >= 1
            else:
                ok = 0 <= v <= T + up and abs(v - T) >= 1
            if ok:
                print(f"CAND {name} off={off:#06x} {T}->{v} at {time.time()-t0:.1f}s", flush=True)
    if len(hist) > 10:
        hist.pop(0)
p.close()
print("done", flush=True)
