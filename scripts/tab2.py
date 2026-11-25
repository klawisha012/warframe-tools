import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); base,_=p.module_base()
b=p.read(base+0x2831900,0x400); p.close()
for i in range(0,len(b),16):
    name=struct.unpack_from("<Q",b,i)[0]; val=struct.unpack_from("<Q",b,i+8)[0]
    print(hex(0x2831900+i), hex(name), hex(val))
