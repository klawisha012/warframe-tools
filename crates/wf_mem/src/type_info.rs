//! Vtable-independent `TypeInfo` validation (`obj + 0x08 -> internTable`) and shared PE
//! `.text`/`.rdata` anchor scanning helpers for `wf_mem`.
//!
//! Strictly read-only via [`crate::geometry::Memory`]; zero Win32 calls, zero writes.

use crate::geometry::Memory;
use std::collections::HashMap;

/// Maximum `TypeDescriptor` inheritance depth walked when checking class ancestry.
const MAX_TYPEINFO_DEPTH: usize = 64;

fn read_u32<M: Memory>(mem: &M, addr: u64) -> Option<u32> {
    let mut buf = [0u8; 4];
    mem.read(addr, &mut buf).then(|| u32::from_le_bytes(buf))
}

fn read_u64<M: Memory>(mem: &M, addr: u64) -> Option<u64> {
    let mut buf = [0u8; 8];
    mem.read(addr, &mut buf).then(|| u64::from_le_bytes(buf))
}

/// Reads a single NUL-terminated ASCII class name from `internTable` for `intern_id`.
pub fn read_intern_name<M: Memory>(mem: &M, table: u64, intern_id: u32) -> Option<String> {
    if table == 0 {
        return None;
    }
    let bucket_addr = table.checked_add(((intern_id & 0xFFFF) as u64) * 16)?;
    let bucket_base = read_u64(mem, bucket_addr)?;
    if bucket_base == 0 {
        return None;
    }
    let str_addr = bucket_base.checked_add((intern_id >> 16) as u64)?;
    for &len in &[64usize, 32, 16] {
        let mut raw = [0u8; 64];
        let slice = &mut raw[..len];
        if mem.read(str_addr, slice) {
            if let Some(nul) = slice.iter().position(|&b| b == 0) {
                if nul == 0 || !slice[..nul].iter().all(|&b| (0x20..0x7F).contains(&b)) {
                    return None;
                }
                return std::str::from_utf8(&slice[..nul]).ok().map(str::to_owned);
            }
            if len == 64 {
                return None;
            }
            break;
        }
    }
    // Page-boundary fallback: read byte-by-byte until NUL (up to 64 bytes).
    let mut raw = [0u8; 64];
    for (i, slot) in raw.iter_mut().enumerate() {
        let mut b = [0u8; 1];
        if !mem.read(str_addr.checked_add(i as u64)?, &mut b) {
            return None;
        }
        if b[0] == 0 {
            if i == 0 {
                return None;
            }
            return std::str::from_utf8(&raw[..i]).ok().map(str::to_owned);
        }
        if !(0x20..0x7F).contains(&b[0]) {
            return None;
        }
        *slot = b[0];
    }
    None
}

/// Reads the concrete `TypeInfo` class name of `obj_addr` (`obj + 0x08 -> internTable`).
pub fn read_type_info_name<M: Memory>(
    mem: &M,
    module_base: u64,
    intern_table_rva: u64,
    obj_addr: u64,
) -> Option<String> {
    if module_base == 0 || intern_table_rva == 0 || obj_addr == 0 {
        return None;
    }
    let descriptor = read_u64(mem, obj_addr.checked_add(8)?)?;
    if descriptor == 0 {
        return None;
    }
    let intern_id = read_u32(mem, descriptor.checked_add(0x2C)?)?;
    let table = read_u64(mem, module_base.checked_add(intern_table_rva)?)?;
    read_intern_name(mem, table, intern_id)
}

/// Returns `true` iff `obj_addr`'s concrete `TypeInfo` class name equals `expected_class`.
pub fn verify_type_exact<M: Memory>(
    mem: &M,
    module_base: u64,
    intern_table_rva: u64,
    obj_addr: u64,
    expected_class: &str,
) -> bool {
    read_type_info_name(mem, module_base, intern_table_rva, obj_addr)
        .is_some_and(|name| name == expected_class)
}

/// Returns `true` iff `obj_addr`'s `TypeInfo` inheritance chain contains `expected_ancestor`.
pub fn verify_type_inherits<M: Memory>(
    mem: &M,
    module_base: u64,
    intern_table_rva: u64,
    obj_addr: u64,
    expected_ancestor: &str,
) -> bool {
    if module_base == 0 || intern_table_rva == 0 || obj_addr == 0 {
        return false;
    }
    let Some(table) = module_base
        .checked_add(intern_table_rva)
        .and_then(|a| read_u64(mem, a))
        .filter(|&t| t != 0)
    else {
        return false;
    };
    let Some(mut current) = obj_addr
        .checked_add(8)
        .and_then(|a| read_u64(mem, a))
        .filter(|&d| d != 0)
    else {
        return false;
    };
    let mut seen = [0u64; MAX_TYPEINFO_DEPTH];
    let mut depth = 0usize;
    while current != 0 && depth < MAX_TYPEINFO_DEPTH {
        if seen[..depth].contains(&current) {
            return false;
        }
        seen[depth] = current;
        depth += 1;
        let Some(parent) = current.checked_add(0x18).and_then(|a| read_u64(mem, a)) else {
            return false;
        };
        let Some(intern_id) = current.checked_add(0x2C).and_then(|a| read_u32(mem, a)) else {
            return false;
        };
        if let Some(name) = read_intern_name(mem, table, intern_id) {
            if name == expected_ancestor {
                return true;
            }
        } else {
            return false;
        }
        current = parent;
    }
    false
}

// ---------- Shared PE section & anchor scanning helpers ----------

pub fn i32_le(slice: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(slice[off..off + 4].try_into().unwrap())
}

pub fn u32_le(slice: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(slice[off..off + 4].try_into().unwrap())
}

/// Locates a named PE section header and returns `(virtual_address, virtual_size, raw_ptr, raw_size)`.
pub fn find_pe_section(pe_header: &[u8], section_name: &[u8]) -> Option<(u64, usize, usize, usize)> {
    if pe_header.len() < 0x100 || &pe_header[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(pe_header[0x3C..0x40].try_into().ok()?) as usize;
    if e_lfanew + 24 > pe_header.len() || &pe_header[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return None;
    }
    let num_sections =
        u16::from_le_bytes(pe_header[e_lfanew + 6..e_lfanew + 8].try_into().ok()?) as usize;
    let opt_size =
        u16::from_le_bytes(pe_header[e_lfanew + 20..e_lfanew + 22].try_into().ok()?) as usize;
    let sec_table = e_lfanew + 24 + opt_size;
    if sec_table + num_sections * 40 > pe_header.len() {
        return None;
    }
    for i in 0..num_sections {
        let off = sec_table + i * 40;
        let name_raw = &pe_header[off..off + 8];
        let len = name_raw.iter().position(|&b| b == 0).unwrap_or(8);
        if &name_raw[..len] == section_name {
            let vsize = u32::from_le_bytes(pe_header[off + 8..off + 12].try_into().ok()?) as usize;
            let va = u32::from_le_bytes(pe_header[off + 12..off + 16].try_into().ok()?) as u64;
            let raw_size =
                u32::from_le_bytes(pe_header[off + 16..off + 20].try_into().ok()?) as usize;
            let raw_ptr =
                u32::from_le_bytes(pe_header[off + 20..off + 24].try_into().ok()?) as usize;
            return Some((va, vsize, raw_ptr, raw_size));
        }
    }
    None
}

/// Returns `(virtual_address, raw_section_bytes)` for a named PE section.
pub fn find_pe_section_slice<'a>(pe: &'a [u8], section_name: &[u8]) -> Option<(u64, &'a [u8])> {
    let (va, _, raw_ptr, raw_size) = find_pe_section(pe, section_name)?;
    let end = raw_ptr.checked_add(raw_size)?.min(pe.len());
    (raw_ptr <= end).then(|| (va, &pe[raw_ptr..end]))
}

/// Finds exact NUL-terminated C-string RVAs in `.rdata` (preceded by NUL or non-printable byte).
pub fn find_exact_cstr_rvas(rdata: &[u8], rdata_va: u64, needle: &[u8]) -> Vec<u64> {
    let mut pat = Vec::with_capacity(needle.len() + 1);
    pat.extend_from_slice(needle);
    pat.push(0);
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + pat.len() <= rdata.len() {
        let Some(rel) = rdata[pos..].windows(pat.len()).position(|w| w == pat.as_slice()) else {
            break;
        };
        let idx = pos + rel;
        if idx == 0 || !(0x20..0x7F).contains(&rdata[idx - 1]) {
            out.push(rdata_va + idx as u64);
        }
        pos = idx + 1;
    }
    out
}

pub fn find_unique_cstr_rva(rdata: &[u8], rdata_va: u64, needle: &[u8]) -> Option<u64> {
    let hits = find_exact_cstr_rvas(rdata, rdata_va, needle);
    (hits.len() == 1).then(|| hits[0])
}

/// Scans `.text` in a single pass for all RIP-relative `LEA r64, [rip + disp32]` targeting `targets`.
pub fn collect_rip_lea_xrefs(
    text: &[u8],
    text_va: u64,
    targets: &[u64],
) -> HashMap<u64, Vec<usize>> {
    let mut out: HashMap<u64, Vec<usize>> = targets.iter().map(|&t| (t, Vec::new())).collect();
    if targets.is_empty() || text.len() < 7 {
        return out;
    }
    for i in 1..text.len() - 5 {
        if text[i] == 0x8D && matches!(text[i - 1], 0x48 | 0x4C) && (text[i + 1] & 0xC7) == 0x05 {
            let disp = i32::from_le_bytes(text[i + 2..i + 6].try_into().unwrap());
            if let Some(target) = (text_va + (i + 6) as u64).checked_add_signed(disp as i64) {
                if let Some(list) = out.get_mut(&target) {
                    list.push(i - 1);
                }
            }
        }
    }
    out
}

/// Extracts `(typeinfo_rva, parent_typeinfo_rva)` from an Evolution Engine `RegisterTypeInfo` thunk
/// starting at the `LEA rdx, [rip + "ClassName"]` instruction offset `reg_off`.
pub fn resolve_class_typeinfo_from_registration(
    text: &[u8],
    text_va: u64,
    reg_off: usize,
) -> Option<(u64, Option<u64>)> {
    let text_end_rva = text_va + text.len() as u64;
    let end = (reg_off + 0x70).min(text.len());
    let mut saw_factory = false;
    let mut parent_rva: Option<u64> = None;
    let mut typeinfo_rva: Option<u64> = None;
    let mut p = reg_off;
    while p + 7 <= end {
        let rex = text[p];
        if matches!(rex, 0x48 | 0x4C) && text[p + 1] == 0x8D && (text[p + 2] & 0xC7) == 0x05 {
            let modrm = text[p + 2];
            let disp = i32_le(text, p + 3);
            if let Some(target) = (text_va + (p + 7) as u64).checked_add_signed(disp as i64) {
                if rex == 0x48
                    && modrm == 0x0D
                    && target >= text_va
                    && target < text_end_rva
                    && !saw_factory
                {
                    saw_factory = true;
                } else if rex == 0x4C
                    && modrm == 0x0D
                    && target >= text_end_rva
                    && parent_rva.is_none()
                {
                    parent_rva = Some(target);
                } else if rex == 0x48 && modrm == 0x0D && target >= text_end_rva {
                    typeinfo_rva = Some(target);
                }
            }
            p += 7;
        } else {
            p += 1;
        }
    }
    if !saw_factory {
        return None;
    }
    Some((typeinfo_rva?, parent_rva))
}

/// Extracts a class's `.rdata` vtable RVA from its `RegisterTypeInfo` thunk (used strictly for
/// static PE analysis such as reading a virtual method pointer inside `.text`, never for runtime
/// object validation).
pub fn resolve_class_vtable_from_registration(
    text: &[u8],
    text_va: u64,
    rdata_va: u64,
    rdata_len: usize,
    reg_off: usize,
) -> Option<u64> {
    let text_end_rva = text_va + text.len() as u64;
    let rdata_end_rva = rdata_va + rdata_len as u64;
    let end = (reg_off + 0x70).min(text.len());
    let mut factory_rva = None;
    let mut p = reg_off;
    while p + 7 <= end {
        if text[p] == 0x48 && text[p + 1] == 0x8D && text[p + 2] == 0x0D {
            let disp = i32_le(text, p + 3);
            if let Some(target) = (text_va + (p + 7) as u64).checked_add_signed(disp as i64) {
                if target >= text_va && target < text_end_rva {
                    factory_rva = Some(target);
                    break;
                }
            }
            p += 7;
        } else {
            p += 1;
        }
    }
    let factory_rva = factory_rva?;
    let mut fn_off = usize::try_from(factory_rva.checked_sub(text_va)?).ok()?;
    if fn_off + 5 <= text.len() && text[fn_off] == 0xE9 {
        let rel = i32_le(text, fn_off + 1);
        let ctor_rva = (factory_rva + 5).checked_add_signed(rel as i64)?;
        fn_off = usize::try_from(ctor_rva.checked_sub(text_va)?).ok()?;
    }
    let ctor_end = (fn_off + 0x60).min(text.len());
    if ctor_end < fn_off + 7 {
        return None;
    }
    for q in fn_off..=ctor_end - 7 {
        if text[q] == 0x48 && text[q + 1] == 0x8D && text[q + 2] == 0x05 {
            let disp = i32_le(text, q + 3);
            if let Some(cand) = (text_va + (q + 7) as u64).checked_add_signed(disp as i64) {
                if cand >= rdata_va && cand < rdata_end_rva {
                    let tail = &text[q + 7..(q + 24).min(text.len())];
                    let stores_vt = tail.windows(3).any(|w| {
                        w[0] == 0x48 && w[1] == 0x89 && matches!(w[2], 0x01 | 0x03 | 0x06 | 0x07)
                    });
                    if stores_vt {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}
