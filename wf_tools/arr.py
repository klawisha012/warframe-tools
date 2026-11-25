import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528)
for a in (0x1aa910944c0,):
    b=p.read(a,0x200)
    ds=[struct.unpack_from("<I",b,i)[0] for i in range(0,0x200,4)]
    print("has 0x4d4 at",[hex(i*4) for i,v in enumerate(ds) if v in (0x4d4,0x50c,0x4d0)])
    print([hex(v) for v in ds[:40]])
p.close()
