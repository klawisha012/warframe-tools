import struct
OBJ=0x1aab44be9b0; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
u=lambda i,o: struct.unpack_from("<I",d,i*N+o)[0]
hits=[]
for o in range(0x10,0x1f78,4):
    am=((OBJ+o)&0xFFFFFFFF)>>3
    K=rl(u(0,o))^am^300
    vals=[rl(u(i,o))^am^K for i in range(n)]
    if all(0<=v<=330 for v in vals) and len(set(vals))>2:
        hits.append((o,min(vals),max(vals),vals))
print("hits",len(hits))
for o,mn,mx,vals in hits[:8]:
    ch=[(i,vals[i]) for i in range(1,n) if vals[i]!=vals[i-1]][:12]
    print(hex(o),mn,mx,ch)
