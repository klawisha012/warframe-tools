import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670
p=Process(11528); base,size=p.module_base()
hits=p.scan_qword(A)
print("refs",len(hits))
def dec32(dc,off):
    raw=p.read(dc+off,4)
    if not raw: return None
    r=struct.unpack("<I",raw)[0]
    x=((r<<19)&0xFFFFFFFF|r>>13) ^ (((dc+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    return struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
for r in hits:
    dc=r-0x28
    vt=p.read(dc,8)
    if not vt: continue
    v=struct.unpack("<Q",vt)[0]
    if base<=v<base+size:
        hp=dec32(dc,0x153c)
        if hp is not None and 0<hp<5000:
            print("DC",hex(dc),"hp",hp)
p.close()
