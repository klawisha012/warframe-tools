import sys
import struct
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

OBJ = int(sys.argv[1], 16)
DUR = float(sys.argv[2]) if len(sys.argv) > 2 else 100.0
ANCHORS = {300: "shield", 110: "energy"}
LIMIT = {"shield": 315, "energy": 400}


def rl(x):
    return ((x << 19) & 0xFFFFFFFF) | (x >> 13)


p = Process(11528)
prev = p.read(OBJ, 0x1F80)
t0 = time.time()
checked = set()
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
            K = rl(ro) ^ am ^ T
            v = rl(rn) ^ am ^ K
            if 0 <= v <= LIMIT[name] and v != T:
                key = (name, off)
                if key in checked:
                    continue
                time.sleep(0.5)
                c2 = p.read(OBJ, 0x1F80)
                if not c2:
                    break
                v2 = rl(struct.unpack_from("<I", c2, off)[0]) ^ am ^ K
                if 0 <= v2 <= LIMIT[name]:
                    checked.add(key)
                    print(f"STABLE {name} off={off:#06x} {T}->{v} then {v2} at {time.time()-t0:.1f}s", flush=True)
    prev = cur
p.close()
print("done", flush=True)
