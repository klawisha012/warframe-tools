import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
F=[d[i*N:(i+1)*N] for i in range(n)]
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
A=390
for target in (300,10):
    print("=== target",target)
    res=[]
    for off in range(0x400,0x1f80,4):
        raws=[struct.unpack_from("<I",f,off)[0] for f in F]
        base=(rl(raws[A]) ^ (((OBJ+off)&0xFFFFFFFF)>>3)); K=base^target
        vals=[rl(r) ^ (((OBJ+off)&0xFFFFFFFF)>>3) ^ K for r in raws]
        if all(0<=v<=3000 for v in vals):
            res.append((len(set(vals)),off,min(vals),max(vals),vals[A]))
    res.sort(reverse=True)
    for u,off,lo,hi,va in res[:12]: print(hex(off),"uniq",u,"min",lo,"max",hi)
