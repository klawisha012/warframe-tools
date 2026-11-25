import sys,struct
sys.path.insert(0,r"wf_tools")
from wfmem import Process
p=Process(11528)
b=p.read(0x1aac5eb1670,0x1f80)
print("read ok" if b else "read FAIL")
if b:
    a=0x1aac5eb1670
    def dec(off):
        raw=struct.unpack_from("<I",b,off)[0]
        x=((raw<<19)&0xFFFFFFFF|raw>>13) ^ (((a+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
        return struct.unpack("<i",struct.pack("<I",x))[0]
    print("hp",dec(0x50c)-0x40000000,"max",dec(0x4d4)-0x40000000)
    print("pos",struct.unpack_from("<3f",b,0x70))
    print("id18", struct.unpack_from("<i",b,0x18)[0])
p.close()
