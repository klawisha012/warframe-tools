import struct
N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
for o in range(0x10,0x1f78,4):
    v=struct.unpack_from("<f",d,(n-1)*N+o)[0]
    if abs(v-35.0)<1e-4:
        seq=[round(struct.unpack_from("<f",d,i*N+o)[0],2) for i in range(0,n,max(1,n//25))]
        print(hex(o),seq)
