import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); base,size=p.module_base(); b=p.read(A,0x1f80); p.close()
print("vtable",hex(struct.unpack_from("<Q",b,0)[0]),"expect",hex(base+0x22F5230))
print("health",)
for o in range(0x08,0x200,8):
    q=struct.unpack_from("<Q",b,o)[0]
    if 0x10000000000<q<0x40000000000:
        t=p.read(q,8) if False else None
        print(hex(o),"->",hex(q))
