import struct, json
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read()
n=len(d)//N
print("frames",n)
F=[d[i*N:(i+1)*N] for i in range(n)]
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
cands={}
for target in (300,35):
    res=[]
    for off in range(0x400,0x1f80,4):
        raws=[struct.unpack_from("<I",f,off)[0] for f in F]
        if len(set(raws))<2: continue
        K=(rl(raws[0]) ^ (((OBJ+off)&0xFFFFFFFF)>>3)) ^ target
        vals=[rl(r) ^ (((OBJ+off)&0xFFFFFFFF)>>3) ^ K for r in raws]
        if all(0<=v<=3000 for v in vals):
            res.append((off, min(vals), max(vals)))
    cands[target]=res
    print("target",target,"cand",len(res))
    for off,lo,hi in res[:20]: print(hex(off),lo,hi)
