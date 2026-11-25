import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670; dc=0x1aa904ba4a0
p=Process(11528); b=p.read(dc,0x2200); p.close()
print("*(dc+0x28)=",hex(struct.unpack_from("<Q",b,0x28)[0]))
print("vt",hex(struct.unpack_from("<Q",b,0)[0]))
for o in range(0,0x2200-4,4):
    raw=struct.unpack_from("<I",b,o)[0]
    x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((dc+o)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    v=struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
    if 0<=v<=5000: print(hex(o),v)
