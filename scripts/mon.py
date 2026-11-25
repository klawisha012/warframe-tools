import sys,struct,time
sys.path.insert(0, r"wf_tools")
from wfmem import Process
OBJ=0x1aac5eb1670
p=Process(11528)
prev=p.read(OBJ,0x1f80)
t0=time.time(); seen={}
while time.time()-t0 < 50:
    time.sleep(0.25)
    cur=p.read(OBJ,0x1f80)
    if not cur: print("read fail"); break
    for off in range(0,len(cur),4):
        if cur[off:off+4]!=prev[off:off+4]:
            v=struct.unpack_from("<I",cur,off)[0]
            pc=struct.unpack_from("<I",prev,off)[0]
            print(f"{time.time()-t0:5.2f} +{off:#06x} {pc:#010x} -> {v:#010x}")
    prev=cur
p.close()
