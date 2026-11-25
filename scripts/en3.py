import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
def rol(v,r,w):
    m=(1<<w)-1
    return ((v<<r)&m)|(v>>(w-r))
fmt={16:"<H",32:"<I"}
u=lambda i,o,w: struct.unpack_from(fmt[w],d,i*N+o)[0]
for w in (16,32):
    for r in range(1,w):
        for o in range(0x10,0x1f78,2 if w==16 else 4):
            am=((OBJ+o)>>3)&((1<<w)-1)
            last=u(n-1,o,w)
            K=rol(last,r,w)^am^35
            v0=rol(u(0,o,w),r,w)^am^K
            if v0==10 or True:
                vals=[rol(u(i,o,w),r,w)^am^K for i in range(0,n,max(1,n//60))]
                if all(0<=v<=5000 for v in vals) and vals[-1]==35 and 10 in vals and len(set(vals))>2:
                    print("w",w,"r",r,hex(o),vals[:10])
