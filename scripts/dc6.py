import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
dc=0x1aa904ba4a0
p=Process(11528); b=p.read(dc,0x2200); p.close()
for rot in (17,19):
    for K in (0xac7e8740,0x8637d1b6,0x2c67b217,0x9c084a47):
        for o in range(0x1000,0x2200,4):
            raw=struct.unpack_from("<I",b,o)[0]
            x=((raw<<rot)&0xFFFFFFFF|raw>>(32-rot)) ^ (((dc+o)&0xFFFFFFFF)>>3) ^ K
            v=struct.unpack("<i",struct.pack("<I",x))[0]-0x40000000
            if v in (300,35) and rot==19:
                print("rot",rot,hex(K),hex(o),v)
