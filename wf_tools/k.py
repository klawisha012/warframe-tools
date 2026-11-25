import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); b=p.read(A,0x1f80); p.close()
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
raw=struct.unpack_from("<I",b,0xbe8)[0]; am=((A+0xbe8)&0xFFFFFFFF)>>3
print("raw",hex(raw),"am",hex(am))
for v in (292,300,296):
    print(v,"K",hex(rl(raw)^am^v))
