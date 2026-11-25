import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aab44be9b0
p=Process(11528); b=p.read(A,0x1f80); p.close()
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
def dec(o,K):
    am=((A+o)&0xFFFFFFFF)>>3
    raw=struct.unpack_from("<I",b,o)[0]
    x=rl(raw)^am^K
    return struct.unpack("<i",struct.pack("<I",x))[0]
print("health0x50c",dec(0x50c,0xac7e8740),"max0x4d4",dec(0x4d4,0xac7e8740))
print("energy 0x1b60 K18bd6654 ->",dec(0x1b60,0x18bd6654))
print("shield 0x144c K18bd647b ->",dec(0x144c,0x18bd647b))
print("0xbe8 K18bd6567 ->",dec(0xbe8,0x18bd6567))
print("0x1e30 K18bd6fb8 ->",dec(0x1e30,0x18bd6fb8))
