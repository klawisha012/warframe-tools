import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
for off in (0x1d88,0x1d8a,0x15b2,0x9ee,0x50a):
    vals=[struct.unpack_from("<H",d,i*N+off)[0] for i in range(n)]
    # decode w16 rot9
    def rol(v,r): return ((v<<r)&0xFFFF)|(v>>(16-r))
    am=((OBJ+off)>>3)&0xFFFF
    K=rol(vals[390],9)^am^300
    s=[rol(v,9)^am^K for v in vals]
    print(hex(off),"uniq",sorted(set(s))[:12],"seq",s[380:400])
