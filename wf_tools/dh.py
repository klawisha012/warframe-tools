import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); b=p.read(A,0x1f80); p.close()
def dec(o,K):
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",b,o)[0]
    return struct.unpack("<i",struct.pack("<I",((raw<<19)&0xFFFFFFFF|raw>>13)^am^K))[0]
for o in (0x0be4,0x0be8,0x0bec,0x0c64,0x0c68,0x064c,0x0650):
    print(hex(o),"healthkey",dec(o,0xac7e8740))
