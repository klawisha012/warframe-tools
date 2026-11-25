import json,struct
d=json.load(open(r"wf_tools\objs.json"))
b=bytes.fromhex(d["0x1aac5eb1670"]); a=0x1aac5eb1670
def dec(base,off):
    raw=struct.unpack_from("<I",b,off)[0]
    x=((raw<<19)&0xFFFFFFFF | raw>>13) ^ (((base+off)&0xFFFFFFFF)>>3) ^ 0xac7e8740
    return x
print("same key, 0x400..0x620, values 0x40000000+small:")
for off in range(0x400,0x620,4):
    x=dec(a,off)
    if 0x40000000<=x<=0x40002000: print(hex(off), x-0x40000000)
