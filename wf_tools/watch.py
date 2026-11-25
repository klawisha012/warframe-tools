import sys,struct,time
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); base=p.read(A,0x1f80)
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
offs=[0x0be8,0x0bec,0x0c68,0x0650,0x0508,0x050c]
Ks={}
for o in offs:
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",base,o)[0]
    Ks[o]=rl(raw)^am^300
seqs={o:[] for o in offs}
for i in range(10):
    b=p.read(A,0x1f80); time.sleep(0.5)
    for o in offs:
        am=((A+o)&0xFFFFFFFF)>>3
        raw=struct.unpack_from("<I",b,o)[0]
        seqs[o].append(struct.unpack("<i",struct.pack("<I",rl(raw)^am^Ks[o]))[0])
p.close()
for o in offs: print(hex(o),seqs[o])
