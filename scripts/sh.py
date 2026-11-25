import struct
OBJ=0x1aab44be9b0; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("frames",n)
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
u=lambda i,o: struct.unpack_from("<I",d,i*N+o)[0]
hits=[]
for o in range(0x10,0x1f78,4):
    am=((OBJ+o)&0xFFFFFFFF)>>3
    K=rl(u(n-1,o))^am^300
    vals=[rl(u(i,o))^am^K for i in range(n)]
    if all(0<=v<=320 for v in vals) and min(vals)<290 and vals[-1]==300 and len(set(vals))>2:
        hits.append((o,min(vals),vals))
print("hits",len(hits))
for o,m,vals in hits[:6]:
    print(hex(o),"min",m,[ (i,vals[i]) for i in range(1,n) if vals[i]!=vals[i-1]][:14])
