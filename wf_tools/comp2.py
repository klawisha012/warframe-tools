import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528)
for o,q in ((0x10,0x1aabdd90730),(0x28,0x1aabe0b3500),(0x120,0x1ab10e5bf30),(0x128,0x1aabec8b010),(0x130,0x1aac84259e0),(0x138,0x1aab40a2bf0),(0x1e0,0x1aac45cf760)):
    b=p.read(q,0x40)
    if b:
        back=struct.unpack_from("<Q",b,0x28)[0]
        vt=struct.unpack_from("<Q",b,0)[0]
        print(hex(o),"back28",hex(back),"isA",back==A,"vt_in_module",0x7ff78ef30000<=vt<0x7ff792800000)
p.close()
