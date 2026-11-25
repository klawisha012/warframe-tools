import sys, struct, time
sys.path.insert(0, r"wf_tools")
from wfmem import Process
p = Process(11528)
base, _ = p.module_base()
vt = base + 0x22F5230
t=time.time()
hits = p.scan_qword(vt)
print(f"vtable={vt:#x} hits={len(hits)} in {time.time()-t:.1f}s")
for h in hits[:40]:
    print(hex(h))
p.close()
