import sys
import struct
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

A = 0x1AAB44BE9B0
N = 0x1F80
DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 60.0


def rl(x):
    return ((x << 19) & 0xFFFFFFFF) | (x >> 13)


p = Process(11528)
b0 = p.read(A, N)
Ks = {}
for o in range(0x10, 0x1F78, 4):
    am = ((A + o) & 0xFFFFFFFF) >> 3
    Ks[o] = (rl(struct.unpack_from("<I", b0, o)[0]) ^ am ^ 300, am)
seq = {o: [] for o in Ks}
t0 = time.time()
while time.time() - t0 < DUR:
    b = p.read(A, N)
    if b:
        for o, (K, am) in Ks.items():
            raw = struct.unpack_from("<I", b, o)[0]
            v = rl(raw) ^ am ^ K
            s = seq[o]
            if len(s) < 400:
                s.append(v)
    time.sleep(0.3)
p.close()
for o, s in seq.items():
    if len(s) < 5:
        continue
    if all(0 <= v <= 330 for v in s) and min(s) < 296 and max(s) >= 299:
        print(f"DIP {o:#06x} min={min(s)} max={max(s)} series={s[:60]}", flush=True)
print("done", flush=True)
