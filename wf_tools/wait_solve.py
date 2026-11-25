import sys
import struct
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

OBJ = 0x1AAC5EB1670
DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 120.0
ANCHORS = {300: "shield", 35: "energy"}


def rl(x):
    return ((x << 19) & 0xFFFFFFFF) | (x >> 13)


p = Process(11528)
base = p.read(OBJ, 0x1F80)
print("baseline at", time.strftime("%H:%M:%S"), flush=True)
prev = base
t0 = time.time()
found = {}
while time.time() - t0 < DUR:
    time.sleep(0.2)
    cur = p.read(OBJ, 0x1F80)
    if not cur:
        break
    for off in range(0, 0x1F78, 4):
        if cur[off:off + 4] == prev[off:off + 4]:
            continue
        ro = struct.unpack_from("<I", prev, off)[0]
        rn = struct.unpack_from("<I", cur, off)[0]
        am = ((OBJ + off) & 0xFFFFFFFF) >> 3
        for T, name in ANCHORS.items():
            if name in found:
                continue
            K = rl(ro) ^ am ^ T
            v = rl(rn) ^ am ^ K
            if 0 <= v <= 3000:
                print(f"HIT {name}: off={off:#06x} value {T} -> {v} at {time.time()-t0:.1f}s", flush=True)
                found[name] = (off, T, v)
    prev = cur
p.close()
print("done", flush=True)
