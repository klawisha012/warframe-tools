import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); base,_=p.module_base()
hits=p.scan_qword(base+0x22F5230)
print("hits",len(hits))
for h in hits:
    b=p.read(h,0x1f80)
    if not b: continue
    eid=struct.unpack_from("<i",b,0x18)[0]
    pos=struct.unpack_from("<3f",b,0x70)
    print(hex(h),"id",eid,"pos",[round(x,1) for x in pos])
p.close()
