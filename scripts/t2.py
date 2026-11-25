import sys,struct,time
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528)
S=[]
for _ in range(3):
    S.append(p.read(0x1aac5eb1670,0x1f80)); time.sleep(0.3)
p.close()
u=lambda b,o: struct.unpack_from("<I",b,o)[0]
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
cands=[]
for o in range(0x10,0x1f78,4):
    if u(S[0],o+8)==1 and u(S[0],o+0xC)==0 and u(S[0],o)!=0 and u(S[0],o+4)!=0:
        cands.append(o)
print("triplets",len(cands))
for o in cands:
    A=0x1aac5eb1670
    am=((A+o+4)&0xFFFFFFFF)>>3
    for T in (300,10,270):
        K=rl(u(S[0],o+4))^am^T
        vals=[rl(u(b,o+4))^am^K for b in S]
        if all(0<=v<=5000 for v in vals):
            print(hex(o+4),"T",T,vals)
