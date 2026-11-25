import json,struct
d=json.load(open(r"wf_tools\objs.json"))
b=bytes.fromhex(d["0x1aac5eb1670"]); a=0x1aac5eb1670
for off in range(0x400,0x620,4):
    raw=struct.unpack_from("<I",b,off)[0]
    x=((raw<<19)&0xFFFFFFFF | raw>>13) ^ (((a+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    v=struct.unpack("<i",struct.pack("<I",x))[0]
    if 0<=v<=3000: print(hex(off),v,"raw",hex(raw))
