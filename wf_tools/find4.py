import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
F=[d[i*N:(i+1)*N] for i in range(n)]
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
for target in (300,35):
    print("=== target",target)
    out=[]
    for off in range(0x400,0x1f80,4):
        raws=[struct.unpack_from("<I",f,off)[0] for f in F]
        if len(set(raws))<3: continue
        base=(rl(raws[0]) ^ (((OBJ+off)&0xFFFFFFFF)>>3)); K=base^target
        vals=[rl(r) ^ (((OBJ+off)&0xFFFFFFFF)>>3) ^ K for r in raws]
        if all(0<=v<=3000 for v in vals) and vals[0]==target:
            out.append((len(set(vals)),off,min(vals),max(vals)))
    out.sort(reverse=True)
    for u,off,lo,hi in out[:15]: print(hex(off),"uniq",u,"range",lo,hi)
