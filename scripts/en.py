import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("frames",n)
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
u=lambda i,o: struct.unpack_from("<I",d,i*N+o)[0]
hits=[]
for o in range(0x10,0x1f78,4):
    am=((OBJ+o)&0xFFFFFFFF)>>3
    K=rl(u(0,o))^am^10
    vals=[rl(u(i,o))^am^K for i in range(n)]
    if all(0<=v<=5000 for v in vals) and max(vals)-min(vals)>=10 and vals[-1]==35:
        hits.append((o,vals))
print("hits",len(hits))
for o,vals in hits[:5]:
    ch=[(i,vals[i]) for i in range(1,n) if vals[i]!=vals[i-1]]
    print(hex(o),"changes",ch[:10])
