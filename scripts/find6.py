import struct
OBJ=0x1aac5eb1670; N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
F=[d[i*N:(i+1)*N] for i in range(n)]
A=390
for target in (300.0,10.0):
    print("=== float target",target)
    for off in range(0x400,0x1f80,4):
        vals=[struct.unpack_from("<f",f,off)[0] for f in F]
        if abs(vals[A]-target)<1e-6 and all(-1e-6<=v<=5000 for v in vals):
            u=len(set(round(v,4) for v in vals))
            if u>1:
                print(hex(off),"uniq",u,"min",round(min(vals),2),"max",round(max(vals),2))
