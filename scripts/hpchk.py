import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("frames",n)
prev=None
for i in range(n):
    f=d[i*N:(i+1)*N]
    raw=struct.unpack_from("<I",f,0x50c)[0]
    x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((OBJ+0x50c)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    hp=struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
    if hp!=prev:
        print(i,hp); prev=hp
print("pos0",struct.unpack_from("<3f",d,0x70))
print("posN",struct.unpack_from("<3f",d,(n-1)*N+0x70))
