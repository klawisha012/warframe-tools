import json,struct
d=json.load(open(r"wf_tools\objs.json"))
k="0x1aac5eb1670"
b=bytes.fromhex(d[k])
print("size",len(b))
# qwords pointing into heap
for off in range(0,0x400,8):
    w=struct.unpack_from("<Q",b,off)[0]
    if 0x1a000000000<=w<0x30000000000:
        print(hex(off),"->",hex(w))
print("---float triples plausible---")
for off in range(0,0x2000,4):
    try:
        a,c,e=struct.unpack_from("<3f",b,off)
    except: break
    if all(-4000<a0<4000 and abs(a0)>1 for a0 in (a,c,e)):
        print(hex(off),[round(a,2),round(c,2),round(e,2)])
print("---ints 1..3000 at aligned 8---")
for off in range(0,0x800,8):
    v=struct.unpack_from("<I",b,off)[0]
    if 1<=v<=3000: print(hex(off),v)
