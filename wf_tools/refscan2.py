import sys
import struct
import json
import time
sys.path.insert(0, r"wf_tools")
from wfmem import Process

p = Process(11528)
base, size = p.module_base()
objs = [0x1aab114a160, 0x1aaba4a2c90, 0x1aac5eb1670, 0x1aacdb151f0, 0x1aad356ae90]


def scan_pointers(targets):
    targets = set(targets)
    hits = {}
    chunk = 4 << 20
    for rbase, rsize, _prot in p.regions():
        off = 0
        while off < rsize:
            want = min(chunk, rsize - off)
            data = p.read(rbase + off, want)
            if data:
                n = len(data) // 8
                words = struct.unpack("<%dQ" % n, data[: n * 8])
                for i, w in enumerate(words):
                    if w in targets:
                        hits.setdefault(w, []).append(rbase + off + i * 8)
            off += want
    return hits


t = time.time()
lvl1 = scan_pointers(objs)
print("level1 targets found:", len(lvl1), "time %.1fs" % (time.time() - t))
for k, v in lvl1.items():
    print(hex(k), "refs:", [hex(x) for x in v[:10]])

all_lvl1 = sorted({a for v in lvl1.values() for a in v})
t = time.time()
lvl2 = scan_pointers(all_lvl1)
print("level2 scanned in %.1fs, refs: %d" % (time.time() - t, len(lvl2)))
inside = [(k, v) for k, v in lvl2.items() if any(base <= a < base + size for a in v)]
print("level2 refs inside module:", len(inside))
for k, v in inside[:40]:
    for a in v:
        if base <= a < base + size:
            print(hex(k), "<- static", hex(a), "rva", hex(a - base))
json.dump(
    {"lvl1": {hex(k): [hex(x) for x in v] for k, v in lvl1.items()},
     "lvl2": {hex(k): [hex(x) for x in v] for k, v in lvl2.items()}},
    open(r"wf_tools\refs.json", "w"),
)
p.close()
