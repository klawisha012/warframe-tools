import re
p=r"B:\01_Программирование\подготовка к собесам\go\wf_tools\wait2.py"
s=open(p,encoding="utf-8").read()
s=s.replace('ANCHORS = {300: "shield", 35: "energy"}','ANCHORS = {300: ("shield", -1), 10: ("energy", 140)}')
s=s.replace('for T, name in ANCHORS.items():','for T, (name, up) in ANCHORS.items():')
s=s.replace('            d_old = rl(ro) ^ am ^ (rl(ro) ^ am ^ T)\n','')
s=s.replace('''            if 0 <= v <= T + 20 and T - v >= 1:
                v2 = rl(struct.unpack_from("<I", cur, off)[0]) ^ am ^ K
                v3 = rl(struct.unpack_from("<I", hist[-1], off)[0]) ^ am ^ K
                print(f"CAND {name} off={off:#06x} {T}->{v} at {time.time()-t0:.1f}s", flush=True)''','''            if up < 0:
                ok = 0 <= v <= T + 20 and T - v >= 1
            else:
                ok = 0 <= v <= T + up and abs(v - T) >= 1
            if ok:
                print(f"CAND {name} off={off:#06x} {T}->{v} at {time.time()-t0:.1f}s", flush=True)''')
open(p,"w",encoding="utf-8").write(s)
print("patched")
