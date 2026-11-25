import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("frames",n)
def hp(f):
    raw=struct.unpack_from("<I",f,0x50c)[0]
    x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((OBJ+0x50c)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    return struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
H=[hp(d[i*N:(i+1)*N]) for i in range(n)]
print("hp min/max",min(H),max(H),"uniq",sorted(set(H))[:10])
idx=[i for i,v in enumerate(H) if v==178]
print("frames with hp178:",idx[:10])
