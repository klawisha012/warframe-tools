import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670
p=Process(11528); b=p.read(A,0x1f80); p.close()
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
print("id",struct.unpack_from("<i",b,0x18)[0])
# energy: K anchored at 10 -> solve using frame? use K from log? recompute: we know current raw should decode to 110
# derive K from assumed value 110
def dec(o,T):
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",b,o)[0]
    K=rl(raw)^am^T
    return K
for o,T,name in ((0x1b60,110,"energy"),(0x144c,300,"shield"),(0x1e30,300,"shield2"),(0x0be8,300,"be8")):
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",b,o)[0]
    print(name,hex(o),"K",hex(rl(raw)^am^T))
