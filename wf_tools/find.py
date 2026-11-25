import sys,struct,time
sys.path.insert(0, r"wf_tools")
from wfmem import Process
OBJ=0x1aac5eb1670
p=Process(11528)
samples=[]
for _ in range(6):
    b=p.read(OBJ,0x1f80); samples.append(b); time.sleep(0.35)
p.close()
def dec(raw,addr,off,K):
    x=((raw<<19)&0xFFFFFFFF | raw>>13) ^ (((addr+off)&0xFFFFFFFF)>>3) ^ K
    return x
for target in (300,35):
    print("=== target",target)
    for off in range(0x400,0x1f80,4):
        raws=[struct.unpack_from("<I",s,off)[0] for s in samples]
        K=dec(raws[0],OBJ,off,target) ^ target ^ 0  # K = rotl^addr^target via dec inverse
        K = (((raws[0]<<19)&0xFFFFFFFF | raws[0]>>13) ^ (((OBJ+off)&0xFFFFFFFF)>>3)) ^ target
        vals=[dec(r,OBJ,off,K) for r in raws]
        if all(0<=v<=3000 for v in vals[1:]) and vals[0]==target:
            print(hex(off), vals, "K=",hex(K))
