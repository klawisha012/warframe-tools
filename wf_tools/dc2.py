import sys,struct,json
sys.path.insert(0,r"wf_tools")
from wfmem import Process
A=0x1aac5eb1670
j=json.load(open(r"wf_tools\refs.json"))
refs=[int(x,16) for x in j["lvl1"].get(hex(A),[])]
print("refs",len(refs))
p=Process(11528)
def dec(dc):
    raw=p.read(dc+0x153c,4)
    if not raw: return None
    r=struct.unpack("<I",raw)[0]
    x=((r<<19)&0xFFFFFFFF|r>>13) ^ (((dc+0x153c)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    return struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
for r in refs:
    for delta in (0x0,):
        base=r-delta
        v=dec(base)
        if v is not None and 0<v<5000: print("ref",hex(r),"dc",hex(base),"hp",v)
p.close()
