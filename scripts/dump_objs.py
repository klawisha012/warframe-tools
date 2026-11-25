import sys, struct, json, time
sys.path.insert(0, r"wf_tools")
from wfmem import Process
P=[0x1aab114a160,0x1aaba4a2c90,0x1aac5eb1670,0x1aacdb151f0,0x1aad356ae90]
p=Process(11528)
out={}
for a in P:
    b=p.read(a,0x2200)
    out[hex(a)]=b.hex() if b else None
p.close()
json.dump(out,open(r"wf_tools\objs.json","w"))
print("saved", {k:(len(v)//2 if v else 0) for k,v in out.items()})
