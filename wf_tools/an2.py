import json,struct
d=json.load(open(r"wf_tools\objs.json"))
for k,b in d.items():
    bb=bytes.fromhex(b)
    pos=struct.unpack_from("<3f",bb,0x70)
    print(k,"pos",[round(x,2) for x in pos],"int18",struct.unpack_from("<I",bb,0x18)[0],"int2e8",struct.unpack_from("<I",bb,0x2e8)[0])
