import json,struct
d=json.load(open(r"wf_tools\objs.json"))
for k,b in d.items():
    bb=bytes.fromhex(b); a=int(k,16)
    def dec(off):
        raw=struct.unpack_from("<I",bb,off)[0]
        x=((raw<<19)&0xFFFFFFFF | raw>>13) ^ (((a+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
        return struct.unpack("<i",struct.pack("<I",x))[0]
    print(k,"hp",dec(0x50c),"maxhp",dec(0x4d4))
