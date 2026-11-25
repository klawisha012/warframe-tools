import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); b=p.read(0x1aac5eb1670,0x1f80); p.close()
for o in (0x4c0,0x4c8,0x4d0,0x4d4,0x500,0x504,0x508,0x50c,0x510,0x518):
    print(hex(o), b[o:o+8].hex(), hex(struct.unpack_from("<Q",b,o)[0]))
