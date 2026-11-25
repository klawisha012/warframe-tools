import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528)
base,_=p.module_base()
for rva in (0x28319b0,0x28319f0):
    b=p.read(base+rva,0x50)
    print(hex(rva), b.hex() if b else None)
p.close()
