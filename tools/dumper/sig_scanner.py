"""Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for Warframe.x64.exe."""
import struct

STATIC_RVAS = {
    "contextHandle": 0x2798870,
    "contextVtable": 0x219CD00,
    "regionVtable": 0x21A0A28,
    "internTable": 0x288E610,
    "entityType": 0x28BFB20,
    "cameraVtable": 0x20B8E28,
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
