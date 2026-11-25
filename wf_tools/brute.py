import struct, random
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
F=[d[i*N:(i+1)*N] for i in range(n)]
A=390
random.seed(1)
S=[A]+random.sample(range(n),70)
def rol(v,r,w):
    m=(1<<w)-1
    return ((v<<r)&m)|(v>>(w-r))
for w in (16,32):
    for r in range(1,w):
        for off in range(0x400,0x1f80,2):
            raws=[struct.unpack_from("<H" if w==16 else "<I",f,off)[0] for f in (F[i] for i in S)]
            am=(OBJ+off)>>3
            if w==16: am&=0xFFFF
            K=rol(raws[0],r,w)^am^300
            vals=[rol(x,r,w)^am^K for x in raws]
            if all(0<=v<=3000 for v in vals):
                if any(v<290 for v in vals[1:]) or any(v>310 for v in vals[1:]):
                    print("w",w,"rot",r,hex(off),vals[:8])
