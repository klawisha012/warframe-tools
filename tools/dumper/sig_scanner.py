"""Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for Warframe.x64.exe."""
from collections import Counter
import hashlib
import struct

STATIC_RVAS = {
    "contextHandle": 0x2798870,
    "contextVtable": 0x219CD00,
    "regionVtable": 0x21A0A28,
    "internTable": 0x288E610,
    "entityType": 0x28BFB20,
    "cameraVtable": 0x20B8E28,
}

# Verified LotusHudRedux + PowerSuitAbility offsets for EXPECTED_SHA256 (image base 0x140000000).
STATIC_ABILITY_OFFSETS = {
    "avatar_client_owner_handle_off": 0x520,
    "owner_hud_handle_off": 0xB0,
    "vt_lotus_hud_redux_rva": 0x232AD58,
    "vt_power_suit_ability_rva": 0x2392BA0,
    "hud_abilities_vec_off": 0xD0,
    "hud_disp_timers_vec_off": 0x448,
    "hud_lua_timers_vec_off": 0x458,
    "hud_cpp_timers_vec_off": 0x478,
    "hud_ready_vec_off": 0x4B8,
    "hud_blocked_vec_off": 0x4C8,
    "hud_energy_off": 0x500,
    "ability_channeled_off": 0x63C,
    "ability_cooldown_off": 0x664,
    "ability_active_off": 0x678,
}

# Each key maps to candidate (pattern, disp_offset, insn_len) signatures in .text.
DEFAULT_SIGNATURES = {
    "contextHandle": (
        ("48 8B 05 ? ? ? ? 48 85 C0 74 ? 48 8B 08 48 8B 81 90 00 00 00", 3, 7),
        ("48 8B 0D ? ? ? ? 48 85 C9 74 ? 48 8B 09 48 8B 81 90 00 00 00", 3, 7),
    ),
    "contextVtable": (
        ("48 8D 05 ? ? ? ? 48 89 01 48 89 ? 90 00 00 00", 3, 7),
        ("48 8D 0D ? ? ? ? 48 39 08 75 ? 48 8B 80 90 00 00 00", 3, 7),
    ),
    "regionVtable": (
        ("48 8D 05 ? ? ? ? 48 89 01 48 89 ? 00 02 00 00", 3, 7),
        ("48 8D 0D ? ? ? ? 48 39 08 75 ? 48 8B 80 00 02 00 00", 3, 7),
    ),
    "internTable": (
        ("48 8B 05 ? ? ? ? 8B 49 2C 0F B7 D1 48 C1 E2 04", 3, 7),
        ("8B 41 2C 48 8B 05 ? ? ? ? 0F B7 D0 48 C1 E2 04", 6, 10),
    ),
    "entityType": (
        ("48 8D 0D ? ? ? ? 48 3B D1 74 ? 48 8B 52 18", 3, 7),
        ("48 8D 05 ? ? ? ? 48 3B D0 74 ? 48 8B 52 18", 3, 7),
    ),
    "cameraVtable": (
        ("48 8D 05 ? ? ? ? 48 89 01 0F 28 ? F0 04 00 00", 3, 7),
        ("48 8D 0D ? ? ? ? 48 8B 80 08 03 00 00 48 8B 00 48 39 08", 3, 7),
    ),
}

CS2_OFFSET_MAP = {
    "contextHandle": "contextHandle",
    "contextVtable": "vtableContextImpl",
    "regionVtable": "vtableRegionMgrImpl",
    "internTable": "internTable",
    "entityType": "typeEntity",
    "cameraVtable": "vtableCamera",
}


def parse_pattern(pattern: str) -> list[int | None]:
    tokens = pattern.split()
    if not tokens:
        raise ValueError("empty signature pattern")
    out: list[int | None] = []
    for tok in tokens:
        if tok in ("?", "??"):
            out.append(None)
        else:
            val = int(tok, 16)
            if not (0 <= val <= 0xFF):
                raise ValueError(f"byte out of range in pattern: {tok}")
            out.append(val)
    return out


def _longest_anchor(spec: list[int | None]) -> tuple[int, bytes]:
    best_off, best_run = 0, b""
    cur_off, cur = 0, bytearray()
    for idx, b in enumerate(spec):
        if b is not None:
            if not cur:
                cur_off = idx
            cur.append(b)
            if len(cur) > len(best_run):
                best_off, best_run = cur_off, bytes(cur)
        else:
            cur.clear()
    return best_off, best_run


def scan_pattern(buf: bytes | bytearray | memoryview, pattern: str, start: int = 0) -> int | None:
    """Return first byte offset in `buf` (>= `start`) matching IDA-style `pattern`, or None."""
    spec = parse_pattern(pattern)
    plen = len(spec)
    raw = bytes(buf) if isinstance(buf, memoryview) else buf
    limit = len(raw) - plen
    if start < 0 or limit < start:
        return None
    anchor_off, anchor = _longest_anchor(spec)
    if not anchor:
        return start
    checks = [(i, b) for i, b in enumerate(spec) if b is not None]
    pos = start + anchor_off
    while True:
        hit = raw.find(anchor, pos)
        if hit < 0:
            return None
        cand = hit - anchor_off
        if cand > limit:
            return None
        if cand >= start and all(raw[cand + i] == b for i, b in checks):
            return cand
        pos = hit + 1


def resolve_rip_rva(
    buf: bytes | bytearray | memoryview,
    match_offset: int,
    disp_offset: int,
    insn_len: int,
    section_rva: int = 0,
) -> int:
    """Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-relative instruction."""
    if match_offset < 0 or disp_offset < 0 or insn_len <= 0:
        raise ValueError("negative offset in RIP-relative resolver")
    if match_offset + disp_offset + 4 > len(buf) or match_offset + insn_len > len(buf):
        raise ValueError("instruction extends past section buffer")
    disp32 = struct.unpack_from("<i", buf, match_offset + disp_offset)[0]
    target = section_rva + match_offset + insn_len + disp32
    if not (0 < target <= 0xFFFFFFFF):
        raise ValueError(f"resolved RVA out of 32-bit module bounds: {target:#x}")
    return target


def parse_pe_sections(pe_bytes: bytes | bytearray | memoryview) -> dict[str, tuple[int, bytes]]:
    """Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image."""
    raw = memoryview(pe_bytes)
    if len(raw) < 0x100 or bytes(raw[0:2]) != b"MZ":
        return {}
    e_lfanew = struct.unpack_from("<I", raw, 0x3C)[0]
    if e_lfanew + 24 > len(raw) or bytes(raw[e_lfanew : e_lfanew + 4]) != b"PE\x00\x00":
        return {}
    _, num_sections, _, _, _, opt_size, _ = struct.unpack_from("<HHIIIHH", raw, e_lfanew + 4)
    sec_table = e_lfanew + 24 + opt_size
    if sec_table + num_sections * 40 > len(raw):
        return {}
    sections: dict[str, tuple[int, bytes]] = {}
    for idx in range(num_sections):
        off = sec_table + idx * 40
        name_raw, vsize, va, raw_size, raw_ptr = struct.unpack_from("<8sIIII", raw, off)
        name = bytes(name_raw).split(b"\x00", 1)[0].decode("ascii", errors="ignore")
        span = min(raw_size, vsize) if vsize else raw_size
        end = min(len(raw), raw_ptr + max(raw_size, span))
        if 0 <= raw_ptr <= end:
            sections[name] = (va, bytes(raw[raw_ptr:end]))
    return sections


def scan_rvas(
    pe_or_text: bytes | bytearray | memoryview,
    *,
    text_rva: int = 0x1000,
    signatures: dict | None = None,
    fallback: dict[str, int] | None = None,
) -> tuple[dict[str, int], set[str]]:
    """Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to static RVAs."""
    sigs = DEFAULT_SIGNATURES if signatures is None else signatures
    resolved = dict(STATIC_RVAS if fallback is None else fallback)
    sections = parse_pe_sections(pe_or_text)
    if ".text" in sections:
        sec_rva, text_buf = sections[".text"]
    else:
        sec_rva, text_buf = text_rva, pe_or_text

    matched: set[str] = set()
    for name, rules in sigs.items():
        for pattern, disp_off, insn_len in rules:
            hit = scan_pattern(text_buf, pattern)
            if hit is None:
                continue
            try:
                resolved[name] = resolve_rip_rva(text_buf, hit, disp_off, insn_len, section_rva=sec_rva)
                matched.add(name)
                break
            except ValueError:
                continue
    return resolved, matched


def to_cs2_offsets(resolved_rvas: dict[str, int], base_offsets: dict[str, int] | None = None) -> dict[str, int]:
    """Overlay resolved signature RVAs onto `cs2_export.OFFSETS` naming."""
    import cs2_export

    out = dict(cs2_export.OFFSETS if base_offsets is None else base_offsets)
    for sig_key, cs2_key in CS2_OFFSET_MAP.items():
        if sig_key in resolved_rvas:
            out[cs2_key] = resolved_rvas[sig_key]
    return out


def _find_exact_cstr_rvas(rdata: bytes, rdata_va: int, needle: bytes) -> list[int]:
    pat = needle + b"\x00"
    out: list[int] = []
    pos = 0
    while True:
        idx = rdata.find(pat, pos)
        if idx < 0:
            break
        if idx == 0 or rdata[idx - 1] == 0:
            out.append(rdata_va + idx)
        pos = idx + 1
    return out


def _find_unique_cstr_rva(rdata: bytes, rdata_va: int, needle: bytes) -> int | None:
    hits = _find_exact_cstr_rvas(rdata, rdata_va, needle)
    return hits[0] if len(hits) == 1 else None


def _collect_rip_lea_xrefs(text: bytes, text_va: int, targets: set[int]) -> dict[int, list[int]]:
    out: dict[int, list[int]] = {t: [] for t in targets}
    if not targets or len(text) < 7:
        return out
    pos = 1
    limit = len(text) - 5
    while True:
        idx = text.find(b"\x8d", pos, limit)
        if idx < 0:
            break
        if text[idx - 1] in (0x48, 0x4C) and (text[idx + 1] & 0xC7) == 0x05:
            disp = struct.unpack_from("<i", text, idx + 2)[0]
            target = text_va + idx + 6 + disp
            if target in out:
                out[target].append(idx - 1)
        pos = idx + 1
    return out


def _resolve_class_from_registration(
    text: bytes, text_va: int, rdata_va: int, rdata_len: int, reg_off: int
) -> tuple[int, int, int | None] | None:
    text_end_rva = text_va + len(text)
    rdata_end_rva = rdata_va + rdata_len
    end = min(len(text), reg_off + 0x70)
    factory_rva: int | None = None
    parent_rva: int | None = None
    typeinfo_rva: int | None = None
    p = reg_off
    while p + 7 <= end:
        rex = text[p]
        if rex in (0x48, 0x4C) and text[p + 1] == 0x8D and (text[p + 2] & 0xC7) == 0x05:
            modrm = text[p + 2]
            disp = struct.unpack_from("<i", text, p + 3)[0]
            target = text_va + p + 7 + disp
            if rex == 0x48 and modrm == 0x0D and text_va <= target < text_end_rva and factory_rva is None:
                factory_rva = target
            elif rex == 0x4C and modrm == 0x0D and target >= text_end_rva and parent_rva is None:
                parent_rva = target
            elif rex == 0x48 and modrm == 0x0D and target >= text_end_rva:
                typeinfo_rva = target
            p += 7
        else:
            p += 1
    if factory_rva is None or typeinfo_rva is None:
        return None
    fn_off = factory_rva - text_va
    if fn_off < 0 or fn_off >= len(text):
        return None
    if fn_off + 5 <= len(text) and text[fn_off] == 0xE9:
        rel = struct.unpack_from("<i", text, fn_off + 1)[0]
        ctor_rva = factory_rva + 5 + rel
        fn_off = ctor_rva - text_va
    if fn_off < 0 or fn_off >= len(text):
        return None
    vt_rva: int | None = None
    for q in range(fn_off, min(len(text) - 7, fn_off + 0x60) + 1):
        if text[q] == 0x48 and text[q + 1] == 0x8D and text[q + 2] == 0x05:
            disp = struct.unpack_from("<i", text, q + 3)[0]
            cand = text_va + q + 7 + disp
            if rdata_va <= cand < rdata_end_rva:
                tail = text[q + 7 : min(len(text), q + 24)]
                if any(b"\x48\x89" + bytes([m]) in tail for m in (0x01, 0x03, 0x06, 0x07)):
                    vt_rva = cand
                    break
    if vt_rva is None:
        return None
    return vt_rva, typeinfo_rva, parent_rva


def resolve_ability_offsets_from_pe(pe_bytes: bytes | bytearray | memoryview) -> dict[str, int] | None:
    """Resolve all 14 LotusHudRedux + PowerSuitAbility offsets from PE `.rdata`/`.text` string anchors.

    Returns `None` (strict fail-closed) if any single offset cannot be uniquely resolved.
    """
    sections = parse_pe_sections(pe_bytes)
    if ".text" not in sections or ".rdata" not in sections:
        return None
    text_va, text = sections[".text"]
    rdata_va, rdata = sections[".rdata"]

    s_hud_cls = _find_unique_cstr_rva(rdata, rdata_va, b"LotusHudRedux")
    s_psa_cls = _find_unique_cstr_rva(rdata, rdata_va, b"PowerSuitAbility")
    s_panel = _find_unique_cstr_rva(rdata, rdata_va, b"AbilityPanel.Ability")
    s_blocked = _find_unique_cstr_rva(rdata, rdata_va, b".Blocked.gotoAndPlay")
    s_dots = _find_unique_cstr_rva(rdata, rdata_va, b"AbilityDots.Ability")
    s_atc = _find_unique_cstr_rva(rdata, rdata_va, b"AbilityTimerComplete")
    s_uat = _find_unique_cstr_rva(rdata, rdata_va, b"UpdateAbilityTimer")
    s_ebar = _find_unique_cstr_rva(rdata, rdata_va, b"AbilityPanel.EnergyBar.gotoAndStop")
    s_act = _find_unique_cstr_rva(rdata, rdata_va, b")   Active: ")
    s_cd = _find_unique_cstr_rva(rdata, rdata_va, b"   Cooldown: ")
    s_inuse = _find_unique_cstr_rva(rdata, rdata_va, b"/Lotus/Language/Game/AbilityInUse")
    anchors = [s_hud_cls, s_psa_cls, s_panel, s_blocked, s_dots, s_atc, s_uat, s_ebar, s_act, s_cd, s_inuse]
    if any(a is None for a in anchors):
        return None

    xrefs = _collect_rip_lea_xrefs(text, text_va, set(anchors))  # type: ignore[arg-type]

    # 1. LotusHudRedux & PowerSuitAbility vtable RVAs
    if len(xrefs[s_hud_cls]) != 1 or len(xrefs[s_psa_cls]) != 1:  # type: ignore[index]
        return None
    hud_reg = _resolve_class_from_registration(text, text_va, rdata_va, len(rdata), xrefs[s_hud_cls][0])  # type: ignore[index]
    psa_reg = _resolve_class_from_registration(text, text_va, rdata_va, len(rdata), xrefs[s_psa_cls][0])  # type: ignore[index]
    if not hud_reg or not psa_reg or hud_reg[2] is None:
        return None
    vt_hud, _, hud_parent_ti = hud_reg
    vt_psa, _, _ = psa_reg

    # 2. GetLotusHudRedux -> owner_hud_handle_off (0xB0) & callers -> avatar_client_owner_handle_off (0x520)
    owner_hud_off: int | None = None
    get_hud_rva: int | None = None
    parent_xrefs = _collect_rip_lea_xrefs(text, text_va, {hud_parent_ti})[hud_parent_ti]
    for x in parent_xrefs:
        win_lo = max(0, x - 0x80)
        win = text[win_lo:x]
        for k in range(len(win) - 11):
            if win[k : k + 3] == b"\x48\x8b\x81":
                disp = struct.unpack_from("<i", win, k + 3)[0]
                if 0x20 <= disp <= 0x400 and b"\x48\x83\x38\x00" in win[k + 7 : k + 18]:
                    fn_start = win_lo + k
                    floor = max(0, fn_start - 0x40)
                    while fn_start > floor and text[fn_start - 1] != 0xCC:
                        fn_start -= 1
                    owner_hud_off = disp
                    get_hud_rva = text_va + fn_start
                    break
        if owner_hud_off is not None:
            break
    if owner_hud_off is None or get_hud_rva is None:
        return None

    avatar_owner_counts: Counter[int] = Counter()
    pos = 0
    while True:
        idx = text.find(b"\xe8", pos)
        if idx < 0 or idx + 5 > len(text):
            break
        rel = struct.unpack_from("<i", text, idx + 1)[0]
        if text_va + idx + 5 + rel == get_hud_rva:
            win = text[max(0, idx - 0x24) : idx]
            for k in range(len(win) - 12):
                if (
                    win[k] == 0x48
                    and win[k + 1] == 0x8B
                    and (win[k + 2] & 0xF8) == 0x80
                    and win[k + 7 : k + 13] == b"\x48\x8b\x08\x48\x85\xc9"
                ):
                    disp = struct.unpack_from("<i", win, k + 3)[0]
                    if 0x100 <= disp <= 0x2000:
                        avatar_owner_counts[disp] += 1
        pos = idx + 1
    if not avatar_owner_counts:
        return None
    avatar_owner_off = avatar_owner_counts.most_common(1)[0][0]

    # 3. LotusHudRedux::UpdateAbilityBar -> hud_abilities_vec_off, hud_ready_vec_off, hud_blocked_vec_off
    if len(xrefs[s_blocked]) != 1:  # type: ignore[index]
        return None
    bx = xrefs[s_blocked][0]  # type: ignore[index]
    panel_cands = [x for x in xrefs[s_panel] if bx - 0x700 <= x < bx]  # type: ignore[index]
    dots_cands = [x for x in xrefs[s_dots] if bx - 0x400 <= x < bx]  # type: ignore[index]
    if not panel_cands or not dots_cands:
        return None
    px, dx = panel_cands[-1], dots_cands[-1]

    hud_ab_off: int | None = None
    w = text[max(0, px - 0x30) : px]
    for k in range(len(w) - 7, -1, -1):
        if w[k] == 0x48 and w[k + 1] == 0x8D and (w[k + 2] & 0xC0) == 0x80:
            disp = struct.unpack_from("<i", w, k + 3)[0]
            if 0x40 <= disp <= 0x300:
                hud_ab_off = disp
                break

    hud_ready_off: int | None = None
    w = text[dx : min(len(text), dx + 0x80)]
    for k in range(len(w) - 6):
        if w[k] == 0x48 and w[k + 1] == 0x8B and (w[k + 2] & 0xC7) == 0x83:
            disp = struct.unpack_from("<i", w, k + 3)[0]
            if 0x200 <= disp <= 0x800:
                hud_ready_off = disp
                break

    hud_blocked_off: int | None = None
    w = text[max(0, bx - 0x50) : bx]
    for k in range(len(w) - 7, -1, -1):
        if w[k] == 0x48 and w[k + 1] == 0x8B and (w[k + 2] & 0xC7) == 0x83:
            disp = struct.unpack_from("<i", w, k + 3)[0]
            if 0x200 <= disp <= 0x800:
                hud_blocked_off = disp
                break

    if hud_ab_off is None or hud_ready_off is None or hud_blocked_off is None:
        return None

    # 4. LotusHudRedux::UpdateAbilityTimers -> hud_disp_timers_vec_off, hud_lua_timers_vec_off, hud_cpp_timers_vec_off
    if len(xrefs[s_atc]) != 1:  # type: ignore[index]
        return None
    ax = xrefs[s_atc][0]  # type: ignore[index]
    uat_cands = [x for x in xrefs[s_uat] if ax <= x < ax + 0x100]  # type: ignore[index]
    if not uat_cands:
        return None
    ux = uat_cands[0]

    hud_disp_off: int | None = None
    w = text[ux : min(len(text), ux + 0x40)]
    for k in range(len(w) - 7):
        if w[k] in (0x48, 0x49, 0x4C, 0x4D) and w[k + 1] == 0x8B and w[k + 2] in (0x84, 0x8C, 0x94) and w[k + 3] == 0x24:
            disp = struct.unpack_from("<i", w, k + 4)[0]
            if 0x200 <= disp <= 0x800:
                hud_disp_off = disp
                break

    hud_lua_off: int | None = None
    w = text[max(0, ax - 0x350) : ax]
    for k in range(len(w) - 16, -1, -1):
        if w[k] in (0x49, 0x4D) and w[k + 1] == 0x8B and w[k + 2] == 0x94 and w[k + 3] == 0x24:
            disp = struct.unpack_from("<i", w, k + 4)[0]
            if 0x200 <= disp <= 0x800 and disp != hud_disp_off:
                hud_lua_off = disp
                break

    cpp_counts: Counter[int] = Counter()
    w2 = text[max(0, ax - 0x500) : max(0, ax - 0x350)]
    for k in range(len(w2) - 7):
        if w2[k] in (0x49, 0x4D) and w2[k + 1] in (0x8B, 0x8D) and (w2[k + 2] & 0xC7) == 0x84 and w2[k + 3] == 0x24:
            disp = struct.unpack_from("<i", w2, k + 4)[0]
            if 0x200 <= disp <= 0x800 and disp not in (hud_disp_off, hud_lua_off):
                cpp_counts[disp] += 1
    if hud_disp_off is None or hud_lua_off is None or not cpp_counts:
        return None
    hud_cpp_off = cpp_counts.most_common(1)[0][0]

    # 5. LotusHudRedux::UpdateEnergyBar -> hud_energy_off
    hud_energy_off: int | None = None
    for ex in xrefs[s_ebar]:  # type: ignore[index]
        w = text[max(0, ex - 0x150) : ex]
        disps = [
            struct.unpack_from("<i", w, k + 4)[0]
            for k in range(len(w) - 7)
            if w[k : k + 3] == b"\xf3\x0f\x10"
            and (w[k + 3] & 0xC0) == 0x80
            and 0x100 <= struct.unpack_from("<i", w, k + 4)[0] <= 0x1000
        ]
        dset = set(disps)
        for d in disps:
            if (d + 4) in dset and (d + 8) in dset:
                hud_energy_off = d
                break
        if hud_energy_off is not None:
            break
    if hud_energy_off is None:
        return None

    # 6. PowerSuit::DumpDebugInfo -> ability_active_off, ability_cooldown_off
    if len(xrefs[s_act]) != 1 or len(xrefs[s_cd]) != 1:  # type: ignore[index]
        return None
    ab_active_off: int | None = None
    w = text[xrefs[s_act][0] : min(len(text), xrefs[s_act][0] + 0x50)]  # type: ignore[index]
    for k in range(len(w) - 6):
        if w[k] == 0x44 and w[k + 1] == 0x38 and (w[k + 2] & 0xC0) == 0x80:
            disp = struct.unpack_from("<i", w, k + 3)[0]
            if 0x400 <= disp <= 0x7E0:
                ab_active_off = disp
                break

    ab_cd_off: int | None = None
    w = text[xrefs[s_cd][0] : min(len(text), xrefs[s_cd][0] + 0x30)]  # type: ignore[index]
    for k in range(len(w) - 7):
        if w[k : k + 3] == b"\xf3\x0f\x10" and (w[k + 3] & 0xC0) == 0x80:
            disp = struct.unpack_from("<i", w, k + 4)[0]
            if 0x400 <= disp <= 0x7E0:
                ab_cd_off = disp
                break

    if ab_active_off is None or ab_cd_off is None:
        return None

    # 7. PowerSuit::TryActivateAbility -> ability_channeled_off anchored by AbilityInUse + ability_active_off
    pat_act = struct.pack("<i", ab_active_off)
    pat_act1 = struct.pack("<i", ab_active_off + 1)
    ab_chan_off: int | None = None
    for ix in xrefs[s_inuse]:  # type: ignore[index]
        w = text[max(0, ix - 0x300) : ix]
        pos = 0
        while True:
            p = w.find(pat_act, pos)
            if p < 0:
                break
            if p >= 2 and w[p - 2] == 0x80 and (w[p - 1] & 0xF8) == 0xB8 and pat_act1 in w[p + 4 : p + 20]:
                modrm = w[p - 1]
                back = w[max(0, p - 0x22) : p - 2]
                cands = [
                    struct.unpack_from("<i", back, k + 2)[0]
                    for k in range(len(back) - 6)
                    if back[k] == 0x80
                    and back[k + 1] == modrm
                    and back[k + 6] == 0x00
                    and 0x400 <= struct.unpack_from("<i", back, k + 2)[0] <= 0x7E0
                ]
                if len(cands) >= 2:
                    ab_chan_off = cands[0]
                    break
            pos = p + 1
        if ab_chan_off is not None:
            break
    if ab_chan_off is None:
        return None

    return {
        "avatar_client_owner_handle_off": avatar_owner_off,
        "owner_hud_handle_off": owner_hud_off,
        "vt_lotus_hud_redux_rva": vt_hud,
        "vt_power_suit_ability_rva": vt_psa,
        "hud_abilities_vec_off": hud_ab_off,
        "hud_disp_timers_vec_off": hud_disp_off,
        "hud_lua_timers_vec_off": hud_lua_off,
        "hud_cpp_timers_vec_off": hud_cpp_off,
        "hud_ready_vec_off": hud_ready_off,
        "hud_blocked_vec_off": hud_blocked_off,
        "hud_energy_off": hud_energy_off,
        "ability_channeled_off": ab_chan_off,
        "ability_cooldown_off": ab_cd_off,
        "ability_active_off": ab_active_off,
    }


def resolve_ability_offsets_for_build(
    pe_bytes: bytes | bytearray | memoryview,
    expected_sha256: str,
) -> tuple[str, dict[str, int] | None, str]:
    """Strict SHA-256 invalidation gate for ability offsets.

    Returns `(sha256, offsets_or_none, source)`:
    - matching SHA-256 -> `STATIC_ABILITY_OFFSETS`, `"static_verified_sha256"`;
    - mismatched SHA-256 + all 14 anchors resolved -> resolved dict, `"pe_string_anchor_resolved"`;
    - mismatched SHA-256 + any anchor unresolved -> `None`, `"invalidated_unresolved"`.
    """
    digest = hashlib.sha256(pe_bytes).hexdigest()
    if digest.lower() == expected_sha256.lower():
        return digest, dict(STATIC_ABILITY_OFFSETS), "static_verified_sha256"
    resolved = resolve_ability_offsets_from_pe(pe_bytes)
    if resolved is not None:
        return digest, resolved, "pe_string_anchor_resolved"
    return digest, None, "invalidated_unresolved"
