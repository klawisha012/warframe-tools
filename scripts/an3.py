import json,struct
d=json.load(open(r"wf_tools\objs.json"))
live=bytes.fromhex(d["0x1aac5eb1670"])
ref=bytes.fromhex(d["0x1aab114a160"])
print("floats 10..6000 in live, aligned 4, where ref differs")
for off in range(0x400,len(live)-4,4):
    v=struct.unpack_from("<f",live,off)[0]
    if 10<=v<=6000 and v==v:
        r=struct.unpack_from("<f",ref,off)[0]
        if abs(r-v)>0.001:
            print(hex(off), round(v,3), "ref", round(r,3))
