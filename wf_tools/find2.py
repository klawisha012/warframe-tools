import sys,struct,time,json
sys.path.insert(0, r"wf_tools")
from wfmem import Process
OBJ=0x1aac5eb1670
p=Process(11528)
S=[]
for _ in range(24):
    b=p.read(OBJ,0x1f80); S.append(b); time.sleep(0.4)
p.close()
def rl(x): return ((x<<19)&0xFFFFFFFF)|(x>>13)
out={}
for target in (300,35):
    res=[]
    for off in range(0x400,0x1f80,4):
        raws=[struct.unpack_from("<I",s,off)[0] for s in S]
        if len(set(raws))<2: continue
        base=(rl(raws[0]) ^ (((OBJ+off)&0xFFFFFFFF)>>3))
        K=base ^ target
        vals=[rl(r) ^ (((OBJ+off)&0xFFFFFFFF)>>3) ^ K for r in raws]
        if all(0<=v<=3000 for v in vals):
            res.append((off,vals[0],min(vals),max(vals),hex(K)))
    out[target]=res
    print("target",target,"candidates",len(res))
    for off,v0,lo,hi,k in res[:25]:
        print(hex(off),v0,lo,hi,k)
json.dump(out,open(r"wf_tools\cand.json","w"))
