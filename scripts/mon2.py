import sys
import struct
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

OBJ = 0x1AAC5EB1670
DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 180.0
OUT = r"wf_tools\changes.log"

p = Process(11528)
prev = p.read(OBJ, 0x1F80)
t0 = time.time()
with open(OUT, "w", encoding="utf-8") as f:
    f.write(f"start {time.strftime('%H:%M:%S')}\n")
    while time.time() - t0 < DUR:
        time.sleep(0.2)
        cur = p.read(OBJ, 0x1F80)
        if not cur:
            f.write("read fail\n")
            break
        for off in range(0, len(cur), 4):
            if cur[off:off + 4] != prev[off:off + 4]:
                v = struct.unpack_from("<I", cur, off)[0]
                pc = struct.unpack_from("<I", prev, off)[0]
                f.write(f"{time.time() - t0:7.2f} +{off:#06x} {pc:#010x} -> {v:#010x}\n")
        prev = cur
        f.flush()
p.close()
print("done")
