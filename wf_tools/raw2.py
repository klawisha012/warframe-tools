import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); b=p.read(0x1aac5eb1670,0x1f80); p.close()
for o in range(0x480,0x520,4):
    print(hex(o), hex(struct.unpack_from("<I",b,o)[0]))
