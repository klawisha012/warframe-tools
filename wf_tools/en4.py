import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
u=lambda i,o: struct.unpack_from("<I",d,i*N+o)[0]
def rol(v,r): return ((v<<r)&0xFFFFFFFF)|(v>>(32-r))
for mode in ("xoronly","sub"):
    for r in range(1,32):
        for o in range(0x10,0x1f78,4):
            if mode=="xoronly":
                f=lambda v: rol(v,r) ^ (rol(u(n-1,o),r) ^ 35)
            else:
                f=lambda v: rol(v,r) - (rol(u(n-1,o),r) - 35)
            vals=[f(u(i,o)) for i in range(0,n,max(1,n//50))]
            if all(0<=v<=5000 for v in vals) and vals[-1]==35 and 10 in vals:
                print(mode,r,hex(o),vals[:8])
