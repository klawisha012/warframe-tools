import sys, struct, json
sys.path.insert(0, r"wf_tools")
from wfmem import Process
p=Process(11528)
base,size=p.module_base()
objs=[0x1aab114a160,0x1aaba4a2c90,0x1aac5eb1670,0x1aacdb151f0,0x1aad356ae90]
res={}
cur=objs
for depth in (1,2):
    nxt=[]
    for v in cur:
        hits=[h for h in p.scan_qword(v)]
        res.setdefault(str(v),[]).extend(hits)
        nxt.extend(hits)
    print("depth",depth,"refs",len(nxt))
    cur=sorted(set(nxt))[:400]
# how many level2 refs land inside the module image?
allrefs=[]
for k,v in res.items():
    for a in v:
        inside = base <= a < base+size
        allrefs.append((int(k),a,inside))
print("total refs", len(allrefs), "inside module", sum(1 for x in allrefs if x[2]))
json.dump([[hex(k),hex(a),i] for k,a,i in allrefs], open(r"wf_tools\refs.json","w"))
for k,a,i in allrefs[:80]:
    print(hex(k),"<-",hex(a), "MODULE" if i else "")
p.close()
