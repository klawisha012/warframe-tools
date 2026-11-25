import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670
p=Process(11528); base,size=p.module_base()
hits=p.scan_qword(A)
cands={}
for r in hits:
    dc=r-0x28
    b=p.read(dc,0x2000)
    if not b: continue
    for o in range(0,0x2000-4,4):
        raw=struct.unpack_from("<I",b,o)[0]
        x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((dc+o)&0xFFFFFFFF)>>3) ^ 0xac7e8740
        v=struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
        if v==178 or v==300:
            cands.setdefault(dc,[]).append((hex(o),v))
for dc,l in list(cands.items())[:20]:
    print(hex(dc),l[:6])
p.close()
