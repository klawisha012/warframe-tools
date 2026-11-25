import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); b=p.read(A,0x1f80); p.close()
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
def dec(o,K):
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",b,o)[0]
    return struct.unpack("<i",struct.pack("<I",rl(raw)^am^K))[0]
print("shield 0xbe8 K18bd6567 ->",dec(0xbe8,0x18bd6567))
print("0xbec K18bd6567 ->",dec(0xbec,0x18bd6567))
print("shadowkey",hex(struct.unpack_from("<I",b,0xbe8)[0]^struct.unpack_from("<I",b,0xbec)[0]))
print("health",dec(0x50c,0xac7e8740)-0x40000000)
print("id",struct.unpack_from("<i",b,0x18)[0])
