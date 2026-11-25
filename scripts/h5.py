import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
def hp(i):
    f=d[i*N:(i+1)*N]; raw=struct.unpack_from("<I",f,0x50c)[0]
    x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((OBJ+0x50c)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    return struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
prev=None
for i in range(n):
    v=hp(i)
    if v!=prev: print(i,v); prev=v
print("last",n-1)
