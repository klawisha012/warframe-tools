import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670
p=Process(11528); b=p.read(A,0x1f80)
for o in range(0,0x1f80-8,8):
    q=struct.unpack_from("<Q",b,o)[0]
    if 0x10000000000<q<0x40000000000 and q%8==0:
        v=p.read(q+0x28,8)
        if v and struct.unpack("<Q",v)[0]==A:
            print("DC candidate at avatar+",hex(o),"->",hex(q))
p.close()
