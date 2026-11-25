import struct
N=0x1f80
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("ids",[struct.unpack_from("<i",d,i*N+0x18)[0] for i in range(0,n,n//20)][:21])
