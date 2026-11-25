import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
prev=None
for i in range(n):
    raw=struct.unpack_from("<I",d,i*N+0x50c)[0]
    x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((OBJ+0x50c)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    v=struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
    if v!=prev: print(i,v); prev=v
print("id0",struct.unpack_from("<i",d,0x18)[0],"idN",struct.unpack_from("<i",d,(n-1)*N+0x18)[0])
