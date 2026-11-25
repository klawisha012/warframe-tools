import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); b=p.read(0x1aac5eb1670,0x1f80); p.close()
u=lambda o: struct.unpack_from("<I",b,o)[0]
q=lambda o: struct.unpack_from("<Q",b,o)[0]
for off in range(0x10,0x1f80,4):
    Q=q(off-0xc)
    P=Q & ~1
    if (Q&1) and 0x10000000000 < P < 0x40000000000 and P%4==0:
        print(hex(off-0xc),"Q",hex(Q),"shadow",hex(u(off-4)),"val",hex(u(off)))
