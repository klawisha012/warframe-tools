import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528)
for a in (0x1aa910944c0,0x1aa6cc50b40):
    b=p.read(a,0x100)
    print("===",hex(a))
    if b:
        for i in range(0,len(b),8): print(hex(i),hex(struct.unpack_from("<Q",b,i)[0]))
p.close()
