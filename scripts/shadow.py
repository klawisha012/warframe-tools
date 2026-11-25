import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528); b=p.read(0x1aac5eb1670,0x1f80); p.close()
u=lambda o: struct.unpack_from("<I",b,o)[0]
print("check known 0x508/0x50c:", hex(u(0x508)), hex(u(0x50c)), hex(u(0x508)^u(0x50c)))
print("check 0x4d0/0x4d4:", hex(u(0x4d0)^u(0x4d4)))
C=0x9c084a47
print("offsets with v[o+4]==v[o]^C:")
for o in range(0,0x1f78,4):
    if u(o+4)==(u(o)^C): print(hex(o))
