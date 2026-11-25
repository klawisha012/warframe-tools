import sys,struct,time
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0; N=0x1f80
p=Process(11528); b=p.read(A,N)
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
offs=[0x0be8,0x0bec,0x0c68,0x0c64,0x0650,0x050c]
K={}
for o in offs:
    am=((A+o)&0xFFFFFFFF)>>3
    Ks=rl(struct.unpack_from("<I",b,o)[0])^am^300
    K[o]=(Ks,am)
seq={o:[] for o in offs}
t0=time.time()
while time.time()-t0<45:
    b=p.read(A,N)
    if not b: continue
    for o in offs:
        Ks,am=K[o]
        raw=struct.unpack_from("<I",b,o)[0]
        seq[o].append(rl(raw)^am^Ks)
    time.sleep(0.4)
p.close()
for o in offs:
    s=seq[o]; print(hex(o),"min",min(s),"max",max(s),s if len(set(s))<6 else s[:24])
