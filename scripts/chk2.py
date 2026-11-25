import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
F=[d[i*N:(i+1)*N] for i in range(n)]
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
def series(off,K):
    return [rl(struct.unpack_from("<I",f,off)[0]) ^ (((OBJ+off)&0xFFFFFFFF)>>3) ^ K for f in F]
for target in (300,35):
    raws=[struct.unpack_from("<I",f,0xbe8)[0] for f in F]
    K=(rl(raws[0]) ^ (((OBJ+0xbe8)&0xFFFFFFFF)>>3)) ^ target
    s=series(0xbe8,K)
    print("target",target,"K",hex(K))
    print(" first40", s[:40])
    print(" uniq", sorted(set(s))[:20])
