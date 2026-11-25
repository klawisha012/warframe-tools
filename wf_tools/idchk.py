import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0; N=0x1f80
p=Process(11528); b=p.read(A,0x40); p.close()
print("now 0x18",hex(struct.unpack_from("<I",b,0x18)[0]))
d=open(r"wf_tools\frames.bin","rb").read(); n=len(d)//N
print("last 0x18",hex(struct.unpack_from("<I",d,(n-1)*N+0x18)[0]))
print("pos now",struct.unpack_from("<3f",b,0x70) if len(b)>=0x7c else None)
