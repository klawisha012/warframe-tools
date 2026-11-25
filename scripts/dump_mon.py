import sys
import time

sys.path.insert(0, r"wf_tools")
from wfmem import Process

OBJ = 0x1AAC5EB1670
DUR = float(sys.argv[1]) if len(sys.argv) > 1 else 90.0
OUT = r"wf_tools\frames.bin"

p = Process(11528)
with open(OUT, "wb") as f:
    t0 = time.time()
    while time.time() - t0 < DUR:
        b = p.read(OBJ, 0x1F80)
        if b:
            f.write(b)
        time.sleep(0.2)
p.close()
print("done")
