import json,struct
d=json.load(open(r"wf_tools\objs.json"))
b=bytes.fromhex(d["0x1aac5eb1670"]); a=0x1aac5eb1670
r=bytes.fromhex(d["0x1aab114a160"])
for off in range(0,0x1f80,4):
    raw=struct.unpack_from("<I",b,off)[0]
    x=((raw<<19)&0xFFFFFFFF | raw>>13) ^ (((a+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    if 0x40000000<=x<=0x40010000:
        rr=struct.unpack_from("<I",r,off)[0]
        xr=((rr<<19)&0xFFFFFFFF | rr>>13) ^ (((a+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
        print(hex(off), x-0x40000000, "inactive:", hex(xr))
