//! Только чтение памяти Warframe (без записи и отладки): порт entity_dump / token_overlay / overlay_feed.
//!
//! Потоки: supervisor (поиск окна и переподключение) → watcher (раз в секунду полный снимок реестра,
//! внутри параллельный через Rayon) + быстрый цикл 20 Гц (позиции объектов параллельно, проекция).
//! Смещения верны для сборки с SHA-256 `EXPECTED_SHA256`.

use crate::{names, project, rarity, Name, Object, Shared, Snapshot};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
use crate::sys_proc_linux::Proc;

type R<T> = Result<T, String>;

const EXPECTED_SHA256: &str = "62ee408fbf604e06d331e0bc54384b89a7c2dc41a047608c48dcf302c69a88eb";
const CONTEXT_HANDLE_RVA: u64 = 0x27B7010;
/// Fallback global `CompactArray<Pair<u64, Handle>>` (`ptr` at `+0x272D278`, `byte_len: u32` at `+0x272D280`)
/// holding live subsystem singletons sorted by pointer key (including `RegionMgrImpl`), which stays
/// populated when `CONTEXT_HANDLE_RVA` points to the static null handle (Sanctuary Onslaught / client squad).
/// Because the array is key-sorted, `RegionMgrImpl`'s slot index shifts across sessions and multiplayer squads.
const CLIENT_REGION_ARRAY_RVA: u64 = 0x272D278;
const CLIENT_REGION_ENTRY_BYTES: usize = 16;
const CLIENT_REGION_MAX_ENTRIES: usize = 256;
const INTERN_TABLE_RVA: u64 = 0x28AE250;
const ENTITY_TYPE_RVA: u64 = 0x28DF960;
const MAX_BYTES: u32 = 64 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(50);

/// Resolved module-relative RVAs and subsystem field offsets for the attached `Warframe.x64.exe` build.
/// Zero fragile vtable RVAs: all engine classes (`ContextImpl`, `RegionMgrImpl`, `Camera`, `TennoAvatar`,
/// `DamageController`, `LotusInventoryController`, `PowerSuit`, `LotusHudRedux`, `PowerSuitAbility`)
/// are validated via `TypeInfo` (`obj + 0x08 -> internTable`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeRvas {
    pub context_handle: u64,
    pub client_region_array: u64,
    pub intern_table: u64,
    pub entity_type: u64,
    pub ability_offsets: crate::ability_reader::AbilityOffsets,
    pub vitals_offsets: crate::vitals::VitalsOffsets,
    pub cipher_u32: crate::vitals::StatCipher32,
    pub skeleton_offsets: crate::SkeletonOffsets,
}

impl RuntimeRvas {
    pub const fn static_known() -> Self {
        Self {
            context_handle: CONTEXT_HANDLE_RVA,
            client_region_array: CLIENT_REGION_ARRAY_RVA,
            intern_table: INTERN_TABLE_RVA,
            entity_type: ENTITY_TYPE_RVA,
            ability_offsets: crate::ability_reader::DEFAULT_OFFSETS,
            vitals_offsets: crate::vitals::DEFAULT_VITALS_OFFSETS,
            cipher_u32: crate::vitals::StatCipher32 {
                addr_shift: 0,
                rot_left: 0,
                value_op: crate::vitals::CipherOp::Xor,
                key: 0,
                shadow_op: crate::vitals::ShadowOp::Xor,
                shadow_mask: 0,
            },
            skeleton_offsets: crate::SkeletonOffsets::static_known(),
        }
    }

    /// Returns `true` only when core engine RVAs required to traverse the world registry and
    /// validate `TypeInfo` class names are resolved.
    pub const fn is_core_verified(&self) -> bool {
        self.context_handle != 0 && self.intern_table != 0
    }
}

pub fn scan_pattern(buf: &[u8], pattern: &str) -> Option<usize> {
    let mut spec: Vec<Option<u8>> = Vec::new();
    for tok in pattern.split_whitespace() {
        if tok == "?" || tok == "??" {
            spec.push(None);
        } else {
            spec.push(Some(u8::from_str_radix(tok, 16).ok()?));
        }
    }
    if spec.is_empty() || spec.len() > buf.len() {
        return None;
    }
    let (mut best_off, mut best_len, mut cur_off, mut cur_len) = (0usize, 0usize, 0usize, 0usize);
    for (i, b) in spec.iter().enumerate() {
        if b.is_some() {
            if cur_len == 0 {
                cur_off = i;
            }
            cur_len += 1;
            if cur_len > best_len {
                best_off = cur_off;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }
    if best_len == 0 {
        return Some(0);
    }
    let anchor: Vec<u8> = spec[best_off..best_off + best_len]
        .iter()
        .map(|b| b.unwrap())
        .collect();
    let limit = buf.len() - spec.len();
    let mut pos = best_off;
    while pos + best_len <= buf.len() {
        let rel = buf[pos..].windows(best_len).position(|w| w == anchor.as_slice())?;
        let hit = pos + rel;
        let cand = hit - best_off;
        if cand > limit {
            return None;
        }
        if spec
            .iter()
            .enumerate()
            .all(|(i, expected)| expected.is_none_or(|b| buf[cand + i] == b))
        {
            return Some(cand);
        }
        pos = hit + 1;
    }
    None
}

pub fn resolve_rip_rva(
    buf: &[u8],
    match_offset: usize,
    disp_offset: usize,
    insn_len: usize,
    section_rva: u64,
) -> Option<u64> {
    if insn_len == 0
        || match_offset.checked_add(disp_offset)?.checked_add(4)? > buf.len()
        || match_offset.checked_add(insn_len)? > buf.len()
    {
        return None;
    }
    let d_off = match_offset + disp_offset;
    let disp = i32::from_le_bytes(buf[d_off..d_off + 4].try_into().ok()?);
    let next_rip = section_rva.checked_add((match_offset + insn_len) as u64)?;
    let target = next_rip.checked_add_signed(disp as i64)?;
    (target > 0 && target <= 0xFFFF_FFFF).then_some(target)
}

/// Verified `.text` signatures against `Warframe.x64.exe`: `(pattern, disp_offset, insn_len, delta)`.
const TEXT_SIGNATURES: &[(&[(&str, usize, usize, i64)], fn(&mut RuntimeRvas, u64))] = &[
    (
        &[
            ("48 8B 05 ? ? ? ? 48 8B 08 48 8B 81 90 00 00 00 48 8B 08", 3, 7, 0),
            ("48 8B 05 ? ? ? ? 48 83 38 00 75 ? 49 8B 87 88 07 00 00", 3, 7, 0),
        ],
        |r, v| r.context_handle = v,
    ),
    (
        &[
            ("4C 8B 15 ? ? ? ? 41 0F B7 C0 48 03 C0 49 C1 E8 10 4D 8B 0C C2 4D 03 C8", 3, 7, 0),
            ("4C 8B 15 ? ? ? ? 44 8B 09 41 0F B7 C0 48 03 C0 49 C1 E8 10 49 8B 04 C2 49 03 C0", 3, 7, 0),
            ("48 8B 05 ? ? ? ? 41 0F B7 C8 48 03 C9 49 C1 E8 10 48 8B 0C C8 49 03 C8", 3, 7, 0),
        ],
        |r, v| r.intern_table = v,
    ),
    (
        &[(
            "B9 48 00 00 00 83 05 ? ? ? ? 03 E8 ? ? ? ? B9 30 00 00 00 48 89 00 48 89 40 08 48 89 40 10 66 C7 40 18 01 01 48 89 05 ? ? ? ? 33 C0",
            42,
            46,
            -0x10,
        )],
        |r, v| r.client_region_array = v,
    ),
];

/// Resolves core engine RVAs from `.text` starting from zeroed [`RuntimeRvas::default`]
/// (strict fail-closed: never seeds stale static RVAs on an unverified build).
pub fn resolve_rvas_from_text(text: &[u8], text_rva: u64) -> (RuntimeRvas, usize) {
    let mut rvas = RuntimeRvas::default();
    let mut matched = 0usize;
    for &(rules, setter) in TEXT_SIGNATURES {
        for &(pat, disp_off, insn_len, delta) in rules {
            if let Some(hit) = scan_pattern(text, pat) {
                if let Some(rva) = resolve_rip_rva(text, hit, disp_off, insn_len, text_rva)
                    .and_then(|v| v.checked_add_signed(delta))
                    .filter(|&v| v > 0 && v <= 0xFFFF_FFFF)
                {
                    setter(&mut rvas, rva);
                    matched += 1;
                    break;
                }
            }
        }
    }
    (rvas, matched)
}

fn resolve_entity_type_from_pe(pe: &[u8]) -> Option<u64> {
    let (text_va, text) = crate::type_info::find_pe_section_slice(pe, b".text")?;
    let (rdata_va, rdata) = crate::type_info::find_pe_section_slice(pe, b".rdata")?;
    let s_cam = crate::type_info::find_unique_cstr_rva(rdata, rdata_va, b"Camera")?;
    let xrefs = crate::type_info::collect_rip_lea_xrefs(text, text_va, &[s_cam]);
    for &x in xrefs.get(&s_cam)? {
        if let Some((_, Some(parent_ti))) =
            crate::type_info::resolve_class_typeinfo_from_registration(text, text_va, x)
        {
            return Some(parent_ti);
        }
    }
    None
}

/// Resolves live skeleton bone-buffer offsets directly from `Avatar::EyePosition()` in `.text`,
/// anchored by the unique error string `"Bad Avatar SimTransform in EyePosition()"`.
pub fn resolve_skeleton_offsets_from_pe_bytes(pe_bytes: &[u8]) -> Option<crate::SkeletonOffsets> {
    let (text_va, text_vsz, text_raw, text_rsz) = crate::type_info::find_pe_section(pe_bytes, b".text")?;
    let (rdata_va, _, rdata_raw, rdata_rsz) = crate::type_info::find_pe_section(pe_bytes, b".rdata")?;
    let text = pe_bytes.get(text_raw..text_raw + text_rsz.max(text_vsz).min(pe_bytes.len() - text_raw))?;
    let rdata = pe_bytes.get(rdata_raw..rdata_raw + rdata_rsz.min(pe_bytes.len() - rdata_raw))?;
    let needle = b"Bad Avatar SimTransform in EyePosition()\0";
    let s_off = rdata.windows(needle.len()).position(|w| w == needle)?;
    let s_rva = rdata_va + s_off as u64;
    let xrefs = crate::type_info::collect_rip_lea_xrefs(text, text_va, &[s_rva]);
    let xref_pos = *xrefs.get(&s_rva)?.first()?;
    let win_start = xref_pos.saturating_sub(0x900);
    let win = &text[win_start..xref_pos];
    // Triple-buffer `(active + 2) % 3` division magic inside Avatar::EyePosition().
    let div3 = [0x48u8, 0xB8, 0xAB, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0x48, 0x83, 0xC1, 0x02, 0x48, 0xF7, 0xE1];
    let magic = win.windows(div3.len()).position(|w| w == div3)?;
    let pre = &win[magic.saturating_sub(0x60)..magic];
    let post = &win[magic + div3.len()..(magic + div3.len() + 0x90).min(win.len())];

    let read_u32 = |s: &[u8], i: usize| -> u64 {
        u32::from_le_bytes(s[i..i + 4].try_into().unwrap()) as u64
    };
    let head_p = pre.windows(10).position(|w| {
        w[0..3] == [0x44, 0x8B, 0x8E] && w[7..10] == [0x41, 0x83, 0xF9]
    })?;
    let skel_p = pre.windows(10).position(|w| {
        w[0..3] == [0x4C, 0x8B, 0x86] && w[7..10] == [0x4D, 0x85, 0xC0]
    })?;
    let use_prev_p = pre.windows(9).position(|w| {
        w[0..3] == [0x41, 0x80, 0xB8] && w[7] == 0x00 && w[8] == 0x74
    })?;
    let active_p = pre.windows(7).rposition(|w| w[0..3] == [0x41, 0x8B, 0x88])?;
    let buf_p = post.windows(8).position(|w| w[0..4] == [0x4A, 0x03, 0x84, 0x01])?;
    let ready_p = post.windows(9).position(|w| {
        w[0..3] == [0x41, 0x80, 0xB8] && w[7] == 0x00 && w[8] == 0x74
    })?;
    let mut out = crate::SkeletonOffsets {
        avatar_world_mat_off: 0xA0,
        avatar_skel_ptr_off: read_u32(pre, skel_p + 3),
        avatar_head_bone_off: read_u32(pre, head_p + 3),
        skel_buffers_off: read_u32(post, buf_p + 4),
        skel_mesh_handle_off: 0x4B0,
        skel_active_buf_off: read_u32(pre, active_p + 3),
        skel_buf_ready_off: read_u32(post, ready_p + 3),
        skel_use_prev_off: read_u32(pre, use_prev_p + 3),
        mesh_sdata_handle_off: 0x6A0,
        sdata_bones_off: 0x78,
    };
    // Follow `call GetBoneMatrix` (`41 8B D1 49 8B C8 E8 <rel32>`) to extract `skel_mesh_handle_off`.
    if let Some(call_p) = post.windows(11).position(|w| w[0..7] == [0x41, 0x8B, 0xD1, 0x49, 0x8B, 0xC8, 0xE8]) {
        let rel = i32::from_le_bytes(post[call_p + 7..call_p + 11].try_into().unwrap()) as i64;
        let next_pos = (win_start + magic + div3.len() + call_p + 11) as i64;
        let callee = (next_pos + rel) as usize;
        if let Some(body) = text.get(callee..callee.saturating_add(16).min(text.len())) {
            if body.len() >= 7 && body[0..3] == [0x48, 0x8B, 0x81] {
                out.skel_mesh_handle_off = read_u32(body, 3);
            }
        }
    }
    out.is_verified().then_some(out)
}

/// Resolves all engine RVAs, `entity_type`, `ability_offsets`, `vitals_offsets`, and `skeleton_offsets`
/// directly from PE `.text`/`.rdata` starting from zeroed [`RuntimeRvas::default`] (strict fail-closed).
pub fn resolve_rvas_from_pe_bytes(pe_bytes: &[u8]) -> (RuntimeRvas, usize) {
    let Some((va, vsize, raw_ptr, raw_size)) = crate::type_info::find_pe_section(pe_bytes, b".text") else {
        return (RuntimeRvas::default(), 0);
    };
    let span = raw_size.max(vsize).min(pe_bytes.len().saturating_sub(raw_ptr));
    if raw_ptr >= pe_bytes.len() || span == 0 {
        return (RuntimeRvas::default(), 0);
    }
    let (mut rvas, mut matched) = resolve_rvas_from_text(&pe_bytes[raw_ptr..raw_ptr + span], va);
    if let Some(entity_ti) = resolve_entity_type_from_pe(pe_bytes) {
        rvas.entity_type = entity_ti;
        matched += 1;
    }
    if rvas.intern_table != 0 {
        rvas.ability_offsets =
            crate::ability_reader::resolve_ability_offsets_from_pe_bytes(pe_bytes, rvas.intern_table)
                .unwrap_or_default();
        rvas.vitals_offsets =
            crate::vitals::resolve_vitals_offsets_from_pe_bytes(pe_bytes, rvas.intern_table)
                .unwrap_or_default();
    }
    rvas.cipher_u32 = crate::vitals::resolve_u32_cipher_from_pe_bytes(pe_bytes).unwrap_or_default();
    rvas.skeleton_offsets = resolve_skeleton_offsets_from_pe_bytes(pe_bytes).unwrap_or_default();
    (rvas, matched)
}

#[cfg(windows)]
#[repr(C)]
struct ModuleEntry {
    size: u32, module_id: u32, pid: u32, glbl: u32, proc_cnt: u32, base: usize, base_size: u32, module: isize,
    name: [u16; 256], path: [u16; 260],
}
#[cfg(windows)]
#[repr(C)] struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[cfg(windows)]
#[repr(C)] struct Point { x: i32, y: i32 }

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn CloseHandle(handle: isize) -> i32;
    fn ReadProcessMemory(process: isize, address: usize, buffer: *mut u8, size: usize, read: *mut usize) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Module32FirstW(snapshot: isize, entry: *mut ModuleEntry) -> i32;
    fn Module32NextW(snapshot: isize, entry: *mut ModuleEntry) -> i32;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, buffer: *mut u16, len: *mut u32) -> i32;
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
    fn IsWindowVisible(window: isize) -> i32;
    fn IsWindow(window: isize) -> i32;
    fn IsIconic(window: isize) -> i32;
    fn GetWindowTextW(window: isize, buffer: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    fn GetClientRect(window: isize, rect: *mut Rect) -> i32;
    fn ClientToScreen(window: isize, point: *mut Point) -> i32;
}

/// Дескриптор с правами PROCESS_QUERY_INFORMATION | PROCESS_VM_READ; ReadProcessMemory потокобезопасен.
#[cfg(windows)]
pub(crate) struct Process(isize);
#[cfg(windows)]
impl Drop for Process { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
/// Только чтение через `process_vm_readv(2)`; `maps` прочитан один раз при подключении.
#[cfg(target_os = "linux")]
pub(crate) struct Process(Proc);

impl Process {
    #[cfg(windows)]
    pub(crate) fn open(pid: u32) -> R<Self> {
        let handle = unsafe { OpenProcess(0x0400 | 0x0010, 0, pid) };
        if handle == 0 { Err(format!("Не удалось открыть процесс {pid} (права или игра закрыта)")) } else { Ok(Self(handle)) }
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn open(pid: u32) -> R<Self> { Proc::open(pid).map(Self) }

    #[cfg(windows)]
    fn read_into(&self, address: u64, out: &mut [u8]) -> R<()> {
        if address == 0 { return Err("null pointer".into()); }
        let mut got = 0usize;
        let ok = unsafe { ReadProcessMemory(self.0, address as usize, out.as_mut_ptr(), out.len(), &mut got) };
        if ok == 0 || got != out.len() { Err(format!("cannot read {} bytes at {address:#x}", out.len())) } else { Ok(()) }
    }
    #[cfg(target_os = "linux")]
    fn read_into(&self, address: u64, out: &mut [u8]) -> R<()> { self.0.read_into(address, out) }

    fn bytes(&self, address: u64, len: usize) -> R<Vec<u8>> {
        let mut buf = vec![0u8; len];
        self.read_into(address, &mut buf)?;
        Ok(buf)
    }

    fn q(&self, address: u64) -> R<u64> {
        let mut b = [0u8; 8];
        self.read_into(address, &mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    fn pos(&self, address: u64) -> R<[f32; 3]> {
        let mut b = [0u8; 12];
        self.read_into(address, &mut b)?;
        Ok([f32_at(&b, 0), f32_at(&b, 4), f32_at(&b, 8)])
    }

    #[cfg(windows)]
    fn exe_path(&self) -> R<String> {
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(self.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return Err("Не удалось определить exe игры".into());
        }
        Ok(String::from_utf16_lossy(&buf[..len as usize]))
    }
    #[cfg(target_os = "linux")]
    fn exe_path(&self) -> R<String> { self.0.exe_path() }

    fn exe_sha256_and_path(&self) -> R<(String, String)> {
        let path = self.exe_path()?;
        let mut file = std::fs::File::open(&path).map_err(|e| format!("Не удалось прочитать {path}: {e}"))?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher).map_err(|e| format!("Ошибка чтения {path}: {e}"))?;
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok((digest, path))
    }

    #[cfg(windows)]
    fn resolve_runtime_rvas(&self, pid: u32) -> R<(u64, RuntimeRvas)> {
        let (base, _mod_size) = self.module_info(pid, "Warframe.x64.exe")?;
        let (digest, path) = self.exe_sha256_and_path()?;
        if digest == EXPECTED_SHA256 {
            return Ok((base, RuntimeRvas::static_known()));
        }
        // Strict SHA-256 gate: on any updated build, NEVER trust static RVAs or static offsets.
        // Resolve every required RVA/offset from PE .text/.rdata (or fail closed to zeroed defaults).
        let (rvas, matched) = if let Ok(pe) = std::fs::read(&path) {
            resolve_rvas_from_pe_bytes(&pe)
        } else {
            let mut hdr = [0u8; 0x1000];
            if self.read_into(base, &mut hdr).is_ok() {
                if let Some((va, vsize, _, raw_size)) = crate::type_info::find_pe_section(&hdr, b".text") {
                    let len = vsize.max(raw_size).min(128 * 1024 * 1024);
                    let mut text = vec![0u8; len];
                    let mut off = 0usize;
                    while off < len {
                        let chunk = (len - off).min(1024 * 1024);
                        if self.read_into(base + va + off as u64, &mut text[off..off + chunk]).is_err() {
                            text.truncate(off);
                            break;
                        }
                        off += chunk;
                    }
                    resolve_rvas_from_text(&text, va)
                } else {
                    (RuntimeRvas::default(), 0)
                }
            } else {
                (RuntimeRvas::default(), 0)
            }
        };
        if !rvas.is_core_verified() {
            return Err(format!(
                "Обновлённая сборка игры ({}): не удалось однозначно разрешить базовые RVA (найдено {matched}/4)",
                &digest[..12.min(digest.len())]
            ));
        }
        match resolve_with(self, base, &rvas) {
            Ok(_) => Ok((base, rvas)),
            Err(err) => Err(format!(
                "Обновлённая сборка игры ({}): сигнатуры .text/.rdata нашли {matched}/4 RVA; {err}",
                &digest[..12.min(digest.len())]
            )),
        }
    }

    /// Hotfix fallback на Linux: `.text`/`.rdata` читаются из файла образа, чтобы не подгружать страницы в память игры
    /// (ADR 0029); при несовпадении SHA-256 статические смещения не доверяются.
    #[cfg(target_os = "linux")]
    fn resolve_runtime_rvas(&self, pid: u32) -> R<(u64, RuntimeRvas)> {
        let (base, _mod_size) = self.module_info(pid, "Warframe.x64.exe")?;
        let (digest, path) = self.exe_sha256_and_path()?;
        if digest == EXPECTED_SHA256 {
            return Ok((base, RuntimeRvas::static_known()));
        }
        let (rvas, matched) = std::fs::read(&path)
            .map(|pe| resolve_rvas_from_pe_bytes(&pe))
            .unwrap_or((RuntimeRvas::default(), 0));
        if !rvas.is_core_verified() {
            return Err(format!(
                "Обновлённая сборка игры ({}): не удалось однозначно разрешить базовые RVA (найдено {matched}/4)",
                &digest[..12.min(digest.len())]
            ));
        }
        match resolve_with(self, base, &rvas) {
            Ok(_) => Ok((base, rvas)),
            Err(err) => Err(format!(
                "Обновлённая сборка игры ({}): сигнатуры .text/.rdata нашли {matched}/4 RVA; {err}",
                &digest[..12.min(digest.len())]
            )),
        }
    }

    #[cfg(test)]
    #[cfg(windows)]
    fn verify_build(&self) -> R<()> {
        let (digest, _) = self.exe_sha256_and_path()?;
        if digest == EXPECTED_SHA256 { Ok(()) } else { Err(format!("Неподдерживаемая сборка игры: {digest}")) }
    }

    #[cfg(test)]
    #[cfg(windows)]
    fn module_base(&self, pid: u32) -> R<u64> { self.module(pid, "Warframe.x64.exe") }

    fn module(&self, pid: u32, name: &str) -> R<u64> { self.module_info(pid, name).map(|(b, _)| b) }

    #[cfg(windows)]
    pub(crate) fn module_info(&self, pid: u32, name: &str) -> R<(u64, u64)> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(0x08 | 0x10, pid);
            if snap == -1 { return Err("Не удалось получить список модулей".into()); }
            let mut entry: ModuleEntry = std::mem::zeroed();
            entry.size = std::mem::size_of::<ModuleEntry>() as u32;
            let mut ok = Module32FirstW(snap, &mut entry);
            let mut found = None;
            while ok != 0 {
                let len = entry.name.iter().position(|&c| c == 0).unwrap_or(entry.name.len());
                if String::from_utf16_lossy(&entry.name[..len]).eq_ignore_ascii_case(name) {
                    found = Some((entry.base as u64, entry.base_size as u64));
                    break;
                }
                ok = Module32NextW(snap, &mut entry);
            }
            CloseHandle(snap);
            found.ok_or_else(|| format!("Модуль {name} не найден"))
        }
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn module_info(&self, _: u32, name: &str) -> R<(u64, u64)> { self.0.module_info(name) }
}

impl crate::geometry::Memory for Process {
    fn read(&self, addr: u64, out: &mut [u8]) -> bool { self.read_into(addr, out).is_ok() }
}

fn f32_at(b: &[u8], i: usize) -> f32 { f32::from_le_bytes(b[i..i + 4].try_into().unwrap()) }
fn u64_at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
fn finite(v: &[f32]) -> bool { v.iter().all(|x| x.is_finite()) }

#[cfg(windows)]
extern "system" fn collect_window(window: isize, out: isize) -> i32 {
    unsafe {
        if IsWindowVisible(window) != 0 {
            let mut title = [0u16; 16];
            let n = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            if n == 8 && String::from_utf16_lossy(&title[..8]) == "Warframe" {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                (*(out as *mut Vec<(isize, u32)>)).push((window, pid));
            }
        }
    }
    1
}

#[cfg(windows)]
fn game_window(pid: Option<u32>) -> R<(isize, u32)> {
    let mut found: Vec<(isize, u32)> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut found as *mut _ as isize); }
    found.retain(|(_, owner)| pid.is_none_or(|p| p == *owner));
    match found.as_slice() {
        [one] => Ok(*one),
        _ => Err(format!("Ожидалось одно окно Warframe, найдено {}; укажите --pid", found.len())),
    }
}
#[cfg(target_os = "linux")]
fn game_window(pid: Option<u32>) -> R<(isize, u32)> { crate::sys_x11_linux::find_game_window(pid).map(|(w, p)| (w as isize, p)) }

/// Прямоугольник клиентской области окна `[x, y, ширина, высота]` в экранных координатах.
#[cfg(windows)]
fn client_rect(hwnd: isize) -> R<[i32; 4]> {
    let (mut rect, mut origin) = (Rect { left: 0, top: 0, right: 0, bottom: 0 }, Point { x: 0, y: 0 });
    if unsafe { GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 } {
        return Err("Не удалось получить размер окна игры".into());
    }
    Ok([origin.x, origin.y, rect.right, rect.bottom])
}
#[cfg(target_os = "linux")]
fn client_rect(hwnd: isize) -> R<[i32; 4]> { crate::sys_x11_linux::client_rect(hwnd as u64) }

#[cfg(windows)]
fn window_minimized(hwnd: isize) -> R<bool> { Ok(unsafe { IsIconic(hwnd) } != 0) }
#[cfg(target_os = "linux")]
fn window_minimized(hwnd: isize) -> R<bool> { Ok(!crate::sys_x11_linux::is_viewable(hwnd as u64)?) }

#[cfg(windows)]
fn window_alive(hwnd: isize) -> R<bool> { Ok(unsafe { IsWindow(hwnd) } != 0) }
#[cfg(target_os = "linux")]
fn window_alive(hwnd: isize) -> R<bool> { crate::sys_x11_linux::alive(hwnd as u64) }

// ---------- снимок реестра ----------

struct TypeInfo {
    names: Vec<String>,
    is_entity: bool,
    categories: Vec<String>,
    is_door_hint: bool,
    service: bool,
    capability_relevant: bool,
}

/// Базовые классы декораций, являющихся игровыми объектами (контейнеры, коллекционки, бочки, мины, цели).
/// Остальные `Decoration` без игровой категории (интерьер корабля/Додзё, мебель, кастомизация, пропы) — служебные.
const GAMEPLAY_DECO: &[&str] = &[
    "BaseMediumLootCrate", "CollectibleDeco", "LoreFragmentDeco", "GameplayObject",
    "LotusExplodingDecoration", "ExplodingTank", "ProximityMine", "Malfunction",
    "ArachnoidSpawnerDeco", "ThumperLureItem", "VulnerableToTypeDecoration", "BardAmplifierDecoration",
    "SentientCityDynamicDestructibleTemplate", "SentientCitySmallDestructibleTemplate",
];

/// Небоевые/служебные аватары: игрок, оператор, витрины, спутники, союзники, корабль, меню, мотоцикл.
const SERVICE_AVATAR: &[&str] = &[
    "TennoAvatar", "LotusMainMenuAvatar", "Lotus2DAvatar", "LotusMirrorAvatar", "LotusCloneAvatar",
    "Orbiter", "LotusSentinelAvatar", "PetAvatar", "LotusRoboPetAvatar",
    "BaseSyndicateAllyAvatar", "MotorcycleAvatar", "RandomizedAvatar",
];

/// Служебные и фоновые сущности движка (эффекты, звук, триггеры, объёмы, хинты, маркеры, свет, камеры,
/// кат-сцены, спавнеры, порты, пробы, ткань, рэгдоллы, снаряды, обвес, декор уровня/корабля, игрок и спутники).
/// Классификация основана на полном дереве нативных классов `Entity` из `Warframe.x64.exe` и runtime-снимках.
/// Объекты пользовательских категорий (`safes`, `caches`, `containers`, `scan`, `reputation`, `pickups`,
/// `interaction`, `enemies`) служебными не считаются; внутренняя категория `objectives` для маршрутизатора — служебная.
fn service(h: &[String], categories: &[String]) -> bool {
    if categories.iter().any(|c| !matches!(c.as_str(), "objectives" | "exit_pad" | "extraction_unlocked" | "floor_switch" | "door_control" | "navmesh_bridge")) { return false; }
    let name = h[0].as_str();
    let has = |s: &str| h.iter().any(|x| x == s);
    if has("AmmoCrate") || has("LandscapeResourceNode") { return false; }
    if has("Decoration") {
        return !(h.iter().any(|x| GAMEPLAY_DECO.contains(&x.as_str()))
            || name.contains("ExplodingBarrel")
            || name.contains("DeathOrb"));
    }
    if has("BaseAvatar") {
        if has("LotusRogueSentinelAvatar") { return false; }
        if matches!(name, "BaseAvatar" | "Avatar" | "LotusAvatar" | "RailJackAvatar") { return true; }
        if h.iter().any(|x| SERVICE_AVATAR.contains(&x.as_str())) { return true; }
        return ["Ally", "Kalymos", "HubAvatar", "ShipAvatar", "DisplayAvatar"].iter().any(|k| name.contains(k));
    }
    true
}

fn categories(name: &str, h: &[String]) -> Vec<String> {
    let has = |s: &str| h.iter().any(|x| x == s);
    let mut c = Vec::new();
    if name.contains("SafeDeposit") && has("Decoration") { c.push("safes"); }
    if name.ends_with("StorageLockerCache") { c.extend(["caches", "containers"]); }
    else if has("BaseMediumLootCrate") || name.ends_with("StorageLocker") { c.push("containers"); }
    if name.ends_with("ScanDeco") || has("LoreFragmentDeco") || has("CollectibleDeco") { c.push("scan"); }
    let is_reputation_pickup = has("PickUp")
        && !has("PickUpAction")
        && (name.contains("DogTag")
            || name == "VoidAngelItem"
            || name.contains("SentientCore")
            || name.contains("Toroid")
            || name.contains("OrokinMatrix"));
    if has("SyndicateObjectPickup") || is_reputation_pickup { c.push("reputation"); }
    else if has("PickUp") && !has("PickUpAction") { c.push("pickups"); }
    // Разрушаемые объекты с добычей миссии (например, контейнеры/урны/лимo в Tau Fornax Mayhem).
    if has("SentientCityDynamicDestructibleTemplate")
        || has("SentientCitySmallDestructibleTemplate")
        || name == "FNXxVeinDamagedADestructible"
    {
        c.push("destructibles");
    }
    if matches!(name, "PanicButton" | "IntelHackAction") || has("CipherAction") { c.push("interaction"); }
    // Динамические мосты/ворота, открываемые нажимными плитами (подтверждено живым дампом #106).
    if name == "DynamicNavmeshBridge" {
        c.push("navmesh_bridge");
    }
    // Кнопки, терминалы, пульты лифтов/дверей и нажимные плиты на полу (для автоматического открытия преград).
    let low = name.to_ascii_lowercase();
    let is_excluded = low.contains("pickup") || low.contains("ammo") || low.contains("locker")
        || low.contains("crate") || low.contains("zipline") || low.contains("turret") || low.contains("rampart")
        || low.contains("jump") || low.contains("bridge") || low.contains("teleport") || low.contains("mantle")
        || low.contains("markerinfo") || low.contains("lensflare") || low.contains("masterscript") || low.ends_with("deco");
    if !is_excluded {
        let is_floor_switch = low == "floortriggerspawner"
            || low == "floorsquaretriggerspawner"
            || (low.contains("floor") && low.contains("trigger"))
            || low.contains("pressureplate") || low.contains("pressurepad")
            || low.contains("floorswitch") || low.contains("floorbutton") || low.contains("floorpad")
            || low.contains("steppad") || low.contains("switchplate") || low.contains("platetrigger")
            || (low.contains("plate") && (low.contains("trigger") || low.contains("switch") || low.contains("orokin")));
        if is_floor_switch {
            c.push("floor_switch");
        }
        let is_door_ctrl = has("CipherAction")
            || (has("ContextAction") && (low.contains("button") || low.contains("console") || low.contains("terminal")
                || low.contains("elevator") || low.contains("door") || low.contains("panel") || low.contains("switch")
                || low.contains("hack") || low.contains("lever") || low.contains("lock")))
            || low.contains("panicbutton") || low.contains("doorswitch") || low.contains("controlpanel")
            || low.contains("hackaction") || low.contains("elevatorbutton") || low.contains("elevatorpanel");
        if is_door_ctrl && !is_floor_switch && !c.contains(&"interaction") {
            c.push("door_control");
        }
    }
    // Маркеры целей миссии: текущие отличаются флагом ACTIVE_FLAG.
    // ExitMarkerInfo не получает ACTIVE_FLAG (всегда 0x00020000), поэтому он читается как `exit_pad`,
    // а момент разблокировки эвакуации определяется по активному эффекту `NewExtractionMarker` (`extraction_unlocked`).
    if has("ObjectiveMarkerInfo") { c.push("objectives"); }
    if has("ExitMarkerInfo") { c.push("exit_pad"); }
    if name == "NewExtractionMarker" { c.push("extraction_unlocked"); }
    // Компаньоны игрока (страж, кубрау, кават, МОА), кот Калимос, мотоцикл 1999 и Орбитер наследуют LotusNpcAvatar,
    // но врагами не являются; вражеский страж LotusRogueSentinelAvatar, дроны и вражеские звери
    // (Хьёкка, Драк, дикие/фракционные кубрау и каваты) остаются врагами.
    let is_hostile_override = has("LotusRogueSentinelAvatar")
        || h.iter().any(|x| {
            [
                "Corrupted",
                "Orokin",
                "Grineer",
                "Corpus",
                "EliteAlert",
                "Arbitration",
                "ShieldDrone",
                "Hyekka",
                "Drahk",
                "Feral",
                "Wild",
                "Kuva",
                "Enemy",
                "Hostile",
            ]
            .iter()
            .any(|k| x.contains(k))
        });
    let companion = !is_hostile_override
        && (has("PetAvatar")
            || has("LotusRoboPetAvatar")
            || has("LotusSentinelAvatar")
            || h.iter().any(|x| {
                [
                    "KubrowPet",
                    "KavatPet",
                    "CatbrowPet",
                    "PredasitePet",
                    "VulpaphylaPet",
                    "MoaPet",
                    "HoundPet",
                    "Kalymos",
                ]
                .iter()
                .any(|k| x.contains(k))
            }));
    if has("LotusNpcAvatar") && !companion && !crate::is_non_hostile_npc(name, h) {
        c.push("enemies");
    }
    c.sort();
    c.into_iter().map(String::from).collect()
}

fn resolve_via_context(p: &Process, base: u64, rvas: &RuntimeRvas) -> R<(u64, u64, u64)> {
    if !rvas.is_core_verified() {
        return Err("core engine RVAs are unverified".into());
    }
    let cell = p.q(base + rvas.context_handle).map_err(|e| format!("ctx_handle: {e}"))?;
    let context = p.q(cell).map_err(|e| format!("ctx_cell: {e}"))?;
    if !crate::type_info::verify_type_exact(p, base, rvas.intern_table, context, "ContextImpl") {
        return Err("current context is unavailable or failed ContextImpl TypeInfo check".into());
    }
    let reg_handle = p.q(context + 0x90).map_err(|e| format!("ctx_reg_handle: {e}"))?;
    let region = p.q(reg_handle).map_err(|e| format!("ctx_reg_cell: {e}"))?;
    if !crate::type_info::verify_type_exact(p, base, rvas.intern_table, region, "RegionMgrImpl") {
        return Err("RegionMgr is unavailable or failed RegionMgrImpl TypeInfo check".into());
    }
    Ok((cell, context, region))
}

fn pick_client_region_from_entries<F>(
    entries: &[u8],
    mut inspect_handle: F,
) -> Option<(u64, u64)>
where
    F: FnMut(u64) -> Option<(u64, bool, u32)>,
{
    let mut best: Option<(u64, u64, u32)> = None;
    for chunk in entries.chunks_exact(CLIENT_REGION_ENTRY_BYTES) {
        let reg_cell = u64_at(chunk, 8);
        if reg_cell == 0 {
            continue;
        }
        let Some((region, is_region_mgr, reg_len)) = inspect_handle(reg_cell) else {
            continue;
        };
        if !is_region_mgr {
            continue;
        }
        if best.is_none_or(|(_, _, best_len)| reg_len > best_len) {
            best = Some((reg_cell, region, reg_len));
        }
    }
    best.map(|(reg_cell, region, _)| (reg_cell, region))
}

fn resolve_via_client_owner(p: &Process, base: u64, rvas: &RuntimeRvas) -> R<(u64, u64, u64)> {
    if rvas.client_region_array == 0 || rvas.intern_table == 0 {
        return Err("client RegionMgr array RVA is unresolved".into());
    }
    let mut hdr = [0u8; 12];
    p.read_into(base + rvas.client_region_array, &mut hdr)
        .map_err(|e| format!("client_reg_array: {e}"))?;
    let array_ptr = u64_at(&hdr, 0);
    let byte_len = u32::from_le_bytes(hdr[8..12].try_into().unwrap()) as usize;
    if array_ptr == 0 || byte_len < CLIENT_REGION_ENTRY_BYTES || byte_len % CLIENT_REGION_ENTRY_BYTES != 0 {
        return Err(format!("client RegionMgr array unavailable (ptr={array_ptr:#x}, len={byte_len})"));
    }
    let count = (byte_len / CLIENT_REGION_ENTRY_BYTES).min(CLIENT_REGION_MAX_ENTRIES);
    let entries = p
        .bytes(array_ptr, count * CLIENT_REGION_ENTRY_BYTES)
        .map_err(|e| format!("client_reg_entries: {e}"))?;
    let Some((reg_cell, region)) = pick_client_region_from_entries(&entries, |cell| {
        let region = p.q(cell).ok()?;
        let is_region_mgr =
            crate::type_info::verify_type_exact(p, base, rvas.intern_table, region, "RegionMgrImpl");
        let len = if is_region_mgr {
            header(p, region).map(|(_, l)| l).unwrap_or(0)
        } else {
            0
        };
        Some((region, is_region_mgr, len))
    }) else {
        return Err(format!("client RegionMgr not found in {count} entries"));
    };
    Ok((reg_cell, array_ptr, region))
}

fn resolve_with(p: &Process, base: u64, rvas: &RuntimeRvas) -> R<(u64, u64, u64)> {
    match resolve_via_context(p, base, rvas) {
        Ok(found) => Ok(found),
        Err(primary_err) => resolve_via_client_owner(p, base, rvas)
            .map_err(|fallback_err| format!("{primary_err} | {fallback_err}")),
    }
}

fn header(p: &Process, region: u64) -> R<(u64, u32)> {
    let mut d = [0u8; 12];
    p.read_into(region + 0x200, &mut d)?;
    let (pointer, len) = (u64_at(&d, 0), u32::from_le_bytes(d[8..12].try_into().unwrap()));
    if len % 8 != 0 || len > MAX_BYTES { return Err(format!("invalid registry byte length: {len}")); }
    if len != 0 && pointer == 0 { return Err("registry has a null data pointer".into()); }
    Ok((pointer, len))
}

fn type_info_with(p: &Process, base: u64, rvas: &RuntimeRvas, table: u64, descriptor: u64) -> R<TypeInfo> {
    let (mut names, mut seen, mut current, mut is_entity) = (Vec::new(), Vec::new(), descriptor, false);
    while current != 0 {
        if seen.contains(&current) || seen.len() >= 64 { return Err("invalid type inheritance chain".into()); }
        seen.push(current);
        if rvas.entity_type != 0 && current == base + rvas.entity_type { is_entity = true; }
        let mut d = [0u8; 0x30];
        p.read_into(current, &mut d)?;
        let parent = u64_at(&d, 0x18);
        let id = u32::from_le_bytes(d[0x2C..0x30].try_into().unwrap());
        let address = p.q(table + (id & 0xFFFF) as u64 * 16)? + (id >> 16) as u64;
        // Ограниченное чтение может зайти на нечитаемую страницу; короткие длины сохраняют имена в конце.
        let raw = [256usize, 128, 64, 32, 16].iter().find_map(|&n| p.bytes(address, n).ok())
            .filter(|r| r.contains(&0)).ok_or_else(|| format!("cannot read complete type name at {address:#x}"))?;
        let end = raw.iter().position(|&b| b == 0).unwrap();
        let name = String::from_utf8_lossy(&raw[..end]).into_owned();
        if name == "Entity" { is_entity = true; }
        names.push(name);
        current = parent;
    }
    let categories = categories(&names[0], &names);
    let is_door_hint = matches!(names[0].as_str(), "NpcDoorHint" | "LaserDoorHint");
    let service = service(&names, &categories);
    let capability_relevant = crate::capability_reader::is_capability_or_marker_class(&names);
    Ok(TypeInfo { names, is_entity, categories, is_door_hint, service, capability_relevant })
}

struct Obj { address: u64, handle: u64, info: Arc<TypeInfo>, id: i32, position: Option<[f32; 3]> }
struct Capture { objects: Vec<Obj>, errors: usize, stable: bool }
enum Item { Skip, Err, Obj(Obj) }

#[cfg(test)]
#[cfg(windows)]
fn capture(p: &Process, base: u64, cache: &mut HashMap<u64, Arc<TypeInfo>>, camera: u64) -> R<Capture> {
    capture_with(p, base, &RuntimeRvas::static_known(), cache, camera)
}

/// Снимок реестра. Проход 1 (параллельно): ячейка → объект → заголовок. Типы разрешаются по уникальным
/// дескрипторам. Проход 2 (параллельно): позиция только у нужных объектов (камера, аватар, интерактивные).
fn capture_with(p: &Process, base: u64, rvas: &RuntimeRvas, cache: &mut HashMap<u64, Arc<TypeInfo>>, camera: u64) -> R<Capture> {
    let root = resolve_with(p, base, rvas)?;
    let region = root.2;
    let (pointer, len) = header(p, region)?;
    let slots = if len > 0 { p.bytes(pointer, len as usize)? } else { Vec::new() };
    let table = p.q(base + rvas.intern_table)?;

    let first: Vec<R<Option<(u64, u64, u64, i32)>>> = slots.par_chunks_exact(8).map(|c| {
        let cell = u64_at(c, 0);
        let obj = p.q(cell)?;
        if obj == 0 { return Ok(None); }
        let mut head = [0u8; 0x28];
        p.read_into(obj, &mut head)?;
        if u64_at(&head, 16) != cell { return Err("object handle changed during capture".into()); }
        Ok(Some((cell, obj, u64_at(&head, 8), i32::from_le_bytes(head[0x18..0x1C].try_into().unwrap()))))
    }).collect();

    let descriptors: HashSet<u64> = first.iter().flatten().flatten().map(|t| t.2).collect();
    for d in descriptors {
        if !cache.contains_key(&d) {
            if let Ok(info) = type_info_with(p, base, rvas, table, d) { cache.insert(d, Arc::new(info)); }
        }
    }
    let cache = &*cache;
    let items: Vec<Item> = first.par_iter().map(|r| {
        let Ok(Some((cell, obj, desc, id))) = r else { return if r.is_err() { Item::Err } else { Item::Skip } };
        let Some(info) = cache.get(desc) else { return Item::Err };
        if *obj != camera && !info.is_entity && info.categories.is_empty() && !info.is_door_hint && !info.capability_relevant { return Item::Skip; }
        let read = || -> R<Option<[f32; 3]>> {
            if p.q(*cell)? != *obj { return Err("object handle changed during capture".into()); }
            let position = if info.is_entity { Some(p.pos(*obj + 0x70)?).filter(|v| finite(v)) } else { None };
            if p.q(*cell)? != *obj { return Err("object handle changed during capture".into()); }
            Ok(position)
        };
        match read() {
            Ok(position) => Item::Obj(Obj { address: *obj, handle: *cell, info: info.clone(), id: *id, position }),
            Err(_) => Item::Err,
        }
    }).collect();

    let (mut objects, mut errors) = (Vec::new(), 0);
    for item in items { match item { Item::Obj(o) => objects.push(o), Item::Err => errors += 1, Item::Skip => {} } }

    let stable = root == resolve_with(p, base, rvas)? && (pointer, len) == header(p, region)?
        && slots == if len > 0 { p.bytes(pointer, len as usize)? } else { Vec::new() };
    Ok(Capture { objects, errors, stable })
}

// ---------- кадр для быстрого цикла ----------

struct Entry { address: u64, handle: u64, info: Arc<TypeInfo> }
struct Frame {
    camera: u64, camera_handle: u64, player: u64, player_handle: u64,
    in_operator: bool,
    avatars: Vec<(u64, u64, bool)>, // все TennoAvatar (адрес, handle, is_operator) для 20 Гц переключения Варфрейм/Оператор
    suit_hierarchy: Vec<String>,
    objects: Vec<Entry>, catalog: Arc<Vec<Object>>, names: Arc<HashMap<String, Name>>, captured: Instant, partial: bool,
    door_hints: Vec<(u64, u64)>, // NpcDoorHint / LaserDoorHint для классификации динамических дверей PhysX
}
#[derive(Default)]
struct Registry { frame: Option<Arc<Frame>>, error: Option<String> }

fn describe(name: &str, hierarchy: &[&String]) -> Name {
    if let Some(label) = names::lookup_alias(name) {
        let kind = if names::PUBLIC_INFERRED.contains(&name) { "inferred" } else { "description" };
        return Name { name_ru: label.into(), kind: kind.into() };
    }
    for parent in hierarchy {
        // Общие корни ничего не говорят о роли объекта.
        if parent.as_str() != name && !matches!(parent.as_str(), "Entity" | "BaseEntity" | "Object") {
            if let Some(label) = names::lookup_alias(parent) { return Name { name_ru: label.into(), kind: "category".into() }; }
        }
    }
    Name { name_ru: name.into(), kind: "unknown".into() }
}

/// Родитель берётся только если он общий для всех вхождений класса, иначе категория не угадывается.
fn snapshot_names(entries: &[Entry]) -> HashMap<String, Name> {
    let mut chains: HashMap<&str, Vec<&[String]>> = HashMap::new();
    let mut seen = HashSet::new();
    for e in entries {
        if !seen.insert(Arc::as_ptr(&e.info)) { continue; }
        for (i, name) in e.info.names.iter().enumerate() { chains.entry(name).or_default().push(&e.info.names[i..]); }
    }
    chains.into_iter().map(|(name, variants)| {
        let common: Vec<&String> = variants[0].iter().filter(|x| variants.iter().all(|v| v.contains(x))).collect();
        (name.to_owned(), describe(name, &common))
    }).collect()
}

#[cfg(test)]
#[cfg(windows)]
fn build_frame(p: &Process, base: u64, cache: &mut HashMap<u64, Arc<TypeInfo>>) -> R<Frame> {
    build_frame_with(p, base, &RuntimeRvas::static_known(), cache)
}

fn read_player_suit_hierarchy(
    p: &Process,
    base: u64,
    rvas: &RuntimeRvas,
    avatar: u64,
    cache: &mut HashMap<u64, Arc<TypeInfo>>,
) -> Vec<String> {
    if !rvas.vitals_offsets.is_verified() {
        return Vec::new();
    }
    let Ok(ic) = p
        .q(avatar + rvas.vitals_offsets.avatar_inventory_ctrl_handle_off)
        .and_then(|h| p.q(h))
    else {
        return Vec::new();
    };
    let Ok(suit) = p
        .q(ic + rvas.vitals_offsets.ic_power_suit_handle_off)
        .and_then(|h| p.q(h))
    else {
        return Vec::new();
    };
    let Ok(desc) = p.q(suit + 0x08) else {
        return Vec::new();
    };
    if let Some(info) = cache.get(&desc) {
        return info.names.clone();
    }
    let Ok(table) = p.q(base + rvas.intern_table) else {
        return Vec::new();
    };
    if let Ok(info) = type_info_with(p, base, rvas, table, desc) {
        let names = info.names.clone();
        cache.insert(desc, Arc::new(info));
        return names;
    }
    Vec::new()
}

fn build_frame_with(p: &Process, base: u64, rvas: &RuntimeRvas, cache: &mut HashMap<u64, Arc<TypeInfo>>) -> R<Frame> {
    let region = resolve_with(p, base, rvas)?.2;
    let direct_camera = p
        .q(region + 0x308)
        .and_then(|h| p.q(h))
        .ok()
        .filter(|&c| {
            c != 0 && crate::type_info::verify_type_exact(p, base, rvas.intern_table, c, "Camera")
        });
    let cap = capture_with(p, base, rvas, cache, direct_camera.unwrap_or(0))?;
    let cam_obj = direct_camera
        .and_then(|cam| cap.objects.iter().find(|o| o.address == cam && o.position.is_some()))
        .or_else(|| {
            cap.objects.iter().find(|o| {
                o.position.is_some() && o.info.names.iter().any(|n| n == "Camera")
            })
        })
        .ok_or_else(|| "Current camera was not found in the registry snapshot".to_owned())?;
    let camera = cam_obj.address;
    let camera_handle = cam_obj.handle;
    let camera_pos = cam_obj.position.unwrap();
    let dist = |o: &Obj| { let q = o.position.unwrap(); (0..3).map(|i| (q[i] - camera_pos[i]).powi(2)).sum::<f32>() };
    let player = cap.objects.iter()
        .filter(|o| o.id >= 0 && o.position.is_some() && o.info.names.iter().any(|n| n == "TennoAvatar"))
        .min_by(|a, b| dist(a).total_cmp(&dist(b))).ok_or("No active TennoAvatar")?;
    let is_op = |o: &Obj| o.info.names.iter().any(|n| n.contains("Operator") || n.contains("Drifter"));
    let in_operator = is_op(player);
    let warframe_addr = if in_operator {
        cap.objects.iter()
            .filter(|o| o.id >= 0 && o.position.is_some() && o.info.names.iter().any(|n| n == "TennoAvatar") && !is_op(o))
            .min_by(|a, b| dist(a).total_cmp(&dist(b)))
            .map_or(player.address, |o| o.address)
    } else {
        player.address
    };
    let mut suit_hierarchy = read_player_suit_hierarchy(p, base, rvas, warframe_addr, cache);
    if suit_hierarchy.is_empty() {
        if let Some(owned_suit) = cap.objects.iter().find(|o| {
            o.info.names.iter().any(|n| n == "PowerSuit")
                && p.q(o.address + 0xF8).and_then(|h| p.q(h)).ok() == Some(warframe_addr)
        }) {
            suit_hierarchy = owned_suit.info.names.clone();
        }
    }
    // Все сущности с позицией: GUI фильтрует служебные по галочке, а быстрый цикл читает только выбранное и категории.
    let positioned = |o: &&Obj| o.position.is_some();
    let objects: Vec<Entry> = cap.objects.iter().filter(positioned)
        .map(|o| Entry { address: o.address, handle: o.handle, info: o.info.clone() }).collect();
    let me = player.position.unwrap();
    let catalog = cap.objects.iter().filter(positioned).filter_map(|o| o.position.map(|pos| Object {
        address: o.address, handle: o.handle, pos, kind: o.info.names[0].clone(), hierarchy: o.info.names.clone(), categories: o.info.categories.clone(),
        projected: None, distance: (0..3).map(|i| (pos[i] - me[i]).powi(2)).sum::<f32>().sqrt(),
        rarity: rarity(&o.info.names[0]), head: None, torso: None, bones: crate::SkeletonBoneIndices::default(), bounds: None, weakpoints: Vec::new(), service: o.info.service })).collect();
    let door_hints = cap.objects.iter().filter(|o| o.info.is_door_hint).map(|o| (o.address, o.handle)).collect();
    let avatars = cap.objects.iter()
        .filter(|o| o.id >= 0 && o.position.is_some() && o.info.names.iter().any(|n| n == "TennoAvatar"))
        .map(|o| (o.address, o.handle, is_op(o)))
        .collect();
    Ok(Frame { camera, camera_handle, player: player.address, player_handle: player.handle,
               in_operator, avatars, suit_hierarchy,
               names: Arc::new(snapshot_names(&objects)), objects, catalog: Arc::new(catalog), captured: Instant::now(),
               partial: cap.errors > 0 || !cap.stable, door_hints })
}

fn sleep_unless(stop: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end { std::thread::sleep(TICK); }
}

/// Коробка триггера дверного хинта (`NpcDoorHint` / `LaserDoorHint`): границы в мировых координатах по +0x100 (min) и +0x110 (max).
fn read_door_box(p: &Process, address: u64, handle: u64) -> R<([f32; 3], [f32; 3])> {
    if p.q(handle)? != address { return Err("door hint handle changed".into()); }
    let b = p.bytes(address + 0x100, 28)?;
    let lo: [f32; 3] = std::array::from_fn(|i| f32_at(&b, i * 4));
    let hi: [f32; 3] = std::array::from_fn(|i| f32_at(&b, 16 + i * 4));
    let sane = lo.iter().chain(&hi).all(|v| v.is_finite() && v.abs() < 5000.0) && (0..3).all(|i| lo[i] <= hi[i]);
    if sane { Ok((lo, hi)) } else { Err("invalid door box".into()) }
}

/// Статическая коллизия движения из PhysX (стены, перекрытия, перила, полы):
/// строго твёрдые формы симуляции (`FLAG_SIMULATION | FLAG_SCENE_QUERY`, без триггеров и
/// без 68-метровых не-твёрдых `flags=0x02` query-объёмов / декоративных hitscan-мешей).
fn blocks_movement(s: &crate::geometry::ShapeInfo) -> bool {
    use crate::geometry::{FLAG_SCENE_QUERY, FLAG_SIMULATION, FLAG_TRIGGER};
    !s.dynamic
        && s.flags & FLAG_SIMULATION != 0
        && s.flags & FLAG_SCENE_QUERY != 0
        && s.flags & FLAG_TRIGGER == 0
}

static PHYSX_TARGET: RwLock<Option<(u32, u64)>> = RwLock::new(None);

/// Дополнительная статическая геометрия (`Visual Static Geometry`, ADR-0011):
/// не-триггерные статические формы вне `Static World Collision` и `Sight Geometry`.
pub fn is_visual_static(s: &crate::geometry::ShapeInfo) -> bool {
    !s.dynamic
        && s.flags & crate::geometry::FLAG_TRIGGER == 0
        && !blocks_movement(s)
        && !crate::aim::blocks_view(s)
}

/// Читает `Visual Static Geometry` из PhysX, переиспользуя общий `MeshCache`.
pub fn read_visual_static(
    mem: &impl crate::geometry::Memory,
    physx: u64,
    cache: &mut crate::geometry::MeshCache,
) -> Result<crate::geometry::GeometrySnap, String> {
    crate::geometry::Geometry::read(mem, physx, is_visual_static, cache).map(|g| g.export_snap())
}

static VISUAL_MESH_CACHE: OnceLock<Mutex<crate::geometry::MeshCache>> = OnceLock::new();

/// Возвращает актуальный снимок `Visual Static Geometry` для сохранения `SceneDump` / `Run Replay`:
/// берёт кэшированный `VISUAL_STATIC` или выполняет разовое чтение из процесса по требованию.
pub fn capture_visual_static() -> Option<crate::geometry::GeometrySnap> {
    if let Some(cached) = crate::router::VISUAL_STATIC.read().unwrap().as_ref() {
        return Some((**cached).clone());
    }
    let (pid, physx) = (*PHYSX_TARGET.read().unwrap())?;
    let proc = Process::open(pid).ok()?;
    let mut cache = VISUAL_MESH_CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    read_visual_static(&proc, physx, &mut cache).ok()
}

/// Геометрия уровня из PhysX: `GEOM` для видимости наводки (`VIEW_BITS`) и `COLLISION` для паркура.
/// Меши берутся из общего кэша `cache`, поэтому оба прохода дешёвые.
fn refresh_geometry(p: &Process, physx: u64, watch: &mut crate::geometry::StaticWatch, cache: &mut crate::geometry::MeshCache) {
    let hud_geom = crate::router::LIVE_HUD_GEOM_ENABLED.load(Ordering::Relaxed);
    if !watch.changed(p, physx).unwrap_or(false) {
        if hud_geom && crate::router::VISUAL_STATIC.read().unwrap().is_none() {
            if let Ok(vis) = read_visual_static(p, physx, cache) {
                *crate::router::VISUAL_STATIC.write().unwrap() = Some(Arc::new(vis));
            }
        }
        return;
    }
    match (
        crate::geometry::Geometry::read(p, physx, crate::aim::blocks_view, cache),
        crate::geometry::Geometry::read(p, physx, blocks_movement, cache),
    ) {
        (Ok(view), Ok(coll)) => {
            *crate::router::GEOM.write().unwrap() = Some(Arc::new(view));
            *crate::router::COLLISION.write().unwrap() = Some(Arc::new(coll));
            if hud_geom {
                *crate::router::VISUAL_STATIC.write().unwrap() =
                    read_visual_static(p, physx, cache).ok().map(Arc::new);
            } else {
                *crate::router::VISUAL_STATIC.write().unwrap() = None;
            }
        }
        _ => *watch = Default::default(), // повторим на следующей секунде
    }
}

fn watch(p: &Process, pid: u32, base: u64, rvas: &RuntimeRvas, registry: &RwLock<Registry>, stop: &AtomicBool) {
    let mut cache = HashMap::new();
    let (mut physx, mut geom_watch, mut meshes) = (None, crate::geometry::StaticWatch::default(), HashMap::new());
    while !stop.load(Ordering::Relaxed) {
        let result = build_frame_with(p, base, rvas, &mut cache);
        let mut door_hints = None;
        let mut r = registry.write().unwrap();
        match result {
            Ok(frame) => { door_hints = Some(frame.door_hints.clone()); r.frame = Some(Arc::new(frame)); r.error = None; }
            Err(e) => {
                if r.frame.as_ref().is_some_and(|f| f.captured.elapsed() > Duration::from_secs(2)) { r.frame = None; }
                r.error = Some(e);
            }
        }
        drop(r);
        if physx.is_none() {
            physx = p.module(pid, "PhysX.dll").ok();
            if let Some(px) = physx {
                *PHYSX_TARGET.write().unwrap() = Some((pid, px));
            }
        }
        if let Some(px) = physx {
            refresh_geometry(p, px, &mut geom_watch, &mut meshes);
            if let Some(player) = *crate::LIVE_PLAYER.read().unwrap() {
                let door_boxes: Vec<([f32; 3], [f32; 3])> = door_hints.as_ref().map_or_else(Vec::new, |hints| {
                    hints.iter()
                        .filter_map(|&(a, h)| read_door_box(p, a, h).ok())
                        .collect()
                });
                let mut exclude = vec![player];
                if let Some(frame_arc) = registry.read().unwrap().frame.clone() {
                    for ent in &frame_arc.objects {
                        if ent.info.categories.iter().any(|c| c == "enemies") {
                            if let Ok(pos) = p.pos(ent.address + 0x70) {
                                if finite(&pos) { exclude.push(pos); }
                            }
                        }
                    }
                }
                if let Ok(dyn_obs) = crate::geometry::Geometry::read_dynamic_near(
                    p, px, player, 28.0, &exclude, &door_boxes, &mut meshes,
                ) {
                    *crate::router::DYNAMIC_OBSTACLES.write().unwrap() = dyn_obs;
                }
            }
        }
        sleep_unless(stop, Duration::from_secs(1));
    }
}

/// Бит флагов в заголовке объекта (+0x24): у игрока, оператора и живых врагов он есть, а у неактивных врагов-заготовок
/// нет. Заготовки стоят на месте, в игре не видны, но наследуют LotusNpcAvatar (проверено на живой игре: 4 из 17
/// врагов с флагами 0x08120000 против 0x081A0000/0x091A0000). Такие враги пропускаются каждый тик: флаг может появиться позже.
const ACTIVE_FLAG: u32 = 0x80000;
const HEAD_OFFSET: u64 = 0x4B0;

fn is_friendly_faction_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("TENNO")
        || name.eq_ignore_ascii_case("TENNO_TEAM")
        || name.eq_ignore_ascii_case("TENNO_ALLY")
        || name.eq_ignore_ascii_case("FRIENDLY")
        || name.eq_ignore_ascii_case("ALLY")
}

fn is_allied_faction(
    target_faction: Option<u32>,
    player_faction: Option<u32>,
    target_faction_name: Option<&str>,
) -> bool {
    let Some(tf) = target_faction.filter(|&id| id != 0) else {
        return false;
    };
    if player_faction.is_some_and(|pf| pf != 0 && pf == tf) {
        return true;
    }
    target_faction_name.is_some_and(is_friendly_faction_name)
}

fn read_intern_string(p: &Process, table: u64, id: u32) -> Option<String> {
    if table == 0 || id == 0 {
        return None;
    }
    let address = p.q(table + (id & 0xFFFF) as u64 * 16).ok()? + (id >> 16) as u64;
    let raw = [64usize, 32, 16]
        .iter()
        .find_map(|&n| p.bytes(address, n).ok())
        .filter(|r| r.contains(&0))?;
    let end = raw.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&raw[..end]).into_owned())
}

fn read_avatar_faction(p: &Process, addr: u64, vitals: &crate::vitals::VitalsOffsets) -> Option<u32> {
    if !vitals.is_verified() {
        return None;
    }
    let mut b = [0u8; 4];
    let replicated_off = vitals.avatar_faction_off.saturating_sub(0x24);
    for off in [vitals.avatar_faction_off, replicated_off] {
        if off != 0 && p.read_into(addr + off, &mut b).is_ok() {
            let id = u32::from_le_bytes(b);
            if id != 0 {
                return Some(id);
            }
        }
    }
    None
}

static FACTION_ALLY_CACHE: OnceLock<RwLock<(u64, HashMap<u32, bool>)>> = OnceLock::new();

fn faction_id_is_friendly_name(p: &Process, table: u64, faction_id: u32) -> bool {
    if table == 0 || faction_id == 0 {
        return false;
    }
    let lock = FACTION_ALLY_CACHE.get_or_init(|| RwLock::new((0, HashMap::new())));
    {
        let guard = lock.read().unwrap();
        if guard.0 == table {
            if let Some(&cached) = guard.1.get(&faction_id) {
                return cached;
            }
        }
    }
    let friendly = read_intern_string(p, table, faction_id)
        .is_some_and(|name| is_friendly_faction_name(&name));
    let mut guard = lock.write().unwrap();
    if guard.0 != table {
        guard.0 = table;
        guard.1.clear();
    }
    if guard.1.len() < 128 {
        guard.1.insert(faction_id, friendly);
    }
    friendly
}

fn enemy_is_allied(
    p: &Process,
    addr: u64,
    player_faction: Option<u32>,
    intern_table: Option<u64>,
    vitals: &crate::vitals::VitalsOffsets,
) -> bool {
    let tf = read_avatar_faction(p, addr, vitals);
    if is_allied_faction(tf, player_faction, None) {
        return true;
    }
    match (tf, intern_table) {
        (Some(id), Some(table)) => faction_id_is_friendly_name(p, table, id),
        _ => false,
    }
}

/// Mirrors `Avatar::IsDead()` (`hp <= 0 || dead_flag != 0`) and `DamageController::IsInvulnerable()`
/// (`mInvulnerable != 0 || mDamageMultiplier <= 0.0 || mIsPreDeath != 0`) so downed bosses/capture
/// targets (Ambulas, CaptureTarget pre-capture), 0-HP targets, and invulnerable units/dropships
/// are never targeted or shot.
fn is_target_damageable(
    dead_flag: u8,
    decoded_hp: Option<i32>,
    dc_invulnerable: bool,
    dc_dmg_mult: Option<f32>,
    dc_is_predeath: bool,
) -> bool {
    if dead_flag & 1 != 0 {
        return false;
    }
    if decoded_hp.is_some_and(|hp| hp <= 0) {
        return false;
    }
    if dc_invulnerable || dc_is_predeath {
        return false;
    }
    if dc_dmg_mult.is_some_and(|m| m.is_finite() && m <= 0.0) {
        return false;
    }
    true
}

fn enemy_is_damageable(p: &Process, addr: u64, vitals: &crate::vitals::VitalsOffsets) -> Option<bool> {
    if !vitals.is_verified() {
        return Some(true);
    }
    let mut dead = [0u8; 1];
    p.read_into(addr + vitals.avatar_dead_off, &mut dead).ok()?;
    let decoded_hp = {
        let mut hp_buf = [0u8; 8];
        if p.read_into(addr + vitals.avatar_hp_off - 4, &mut hp_buf).is_ok() {
            let shadow = u32::from_le_bytes(hp_buf[0..4].try_into().unwrap());
            let raw = u32::from_le_bytes(hp_buf[4..8].try_into().unwrap());
            crate::vitals::decode_enc_i32_with_cipher(
                raw,
                shadow,
                addr + vitals.avatar_hp_off,
                vitals.cipher_i32,
            )
        } else {
            None
        }
    };
    let (mut dc_invuln, mut dc_dmg_mult, mut dc_predeath) = (false, None, false);
    if let Ok(dc) = p.q(addr + vitals.avatar_damage_ctrl_handle_off).and_then(|h| p.q(h)) {
        if dc != 0 && p.q(dc + vitals.dc_owner_off).ok() == Some(addr) {
            let mut b = [0u8; 1];
            if p.read_into(dc + vitals.dc_invulnerable_off, &mut b).is_ok() {
                dc_invuln = b[0] != 0;
            }
            let mut f = [0u8; 4];
            if p.read_into(dc + vitals.dc_dmg_mult_off, &mut f).is_ok() {
                dc_dmg_mult = Some(f32::from_le_bytes(f));
            }
            if p.read_into(dc + vitals.dc_is_predeath_off, &mut b).is_ok() {
                dc_predeath = b[0] != 0;
            }
        }
    }
    Some(is_target_damageable(dead[0], decoded_hp, dc_invuln, dc_dmg_mult, dc_predeath))
}

fn is_decoration_damageable(decoded_hp: Option<i32>, invulnerable: u8) -> bool {
    invulnerable == 0 && decoded_hp.is_some_and(|hp| hp > 0)
}

/// Mirrors `Decoration::CanTakeDamage()` (`mInvulnerable == 0`) and `Decoration::GetHealth()`
/// (`+0x68C` encrypted `i32` > 0): rejects static non-breakable props without valid encrypted
/// health (`None`), indestructible props (`hp == 0`), invulnerable boss-phase props (`+0x699 != 0`),
/// and already-destroyed objects before their handle is freed.
fn decoration_is_damageable(p: &Process, addr: u64, vitals: &crate::vitals::VitalsOffsets) -> Option<bool> {
    if !vitals.is_verified() {
        return Some(true);
    }
    let mut invuln = [0u8; 1];
    p.read_into(addr + vitals.decoration_invuln_off, &mut invuln).ok()?;
    if invuln[0] != 0 {
        return Some(false);
    }
    let mut hp_buf = [0u8; 8];
    p.read_into(addr + vitals.decoration_hp_off - 4, &mut hp_buf).ok()?;
    let shadow = u32::from_le_bytes(hp_buf[0..4].try_into().unwrap());
    let raw = u32::from_le_bytes(hp_buf[4..8].try_into().unwrap());
    let decoded = crate::vitals::decode_enc_i32_with_cipher(
        raw,
        shadow,
        addr + vitals.decoration_hp_off,
        vitals.cipher_i32,
    );
    Some(is_decoration_damageable(decoded, invuln[0]))
}

fn read_entity_bounds(p: &Process, addr: u64, pos: [f32; 3]) -> Option<([f32; 3], [f32; 3])> {
    let bmin = p.pos(addr + 0x100).ok()?;
    let bmax = p.pos(addr + 0x110).ok()?;
    crate::valid_entity_bounds(pos, bmin, bmax)
}

fn bounds_center_or_pos(pos: [f32; 3], bounds: Option<([f32; 3], [f32; 3])>) -> [f32; 3] {
    bounds.map_or(pos, |(lo, hi)| [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ])
}

static SKELETON_BONE_CACHE: OnceLock<RwLock<(u64, HashMap<u64, crate::SkeletonBoneIndices>)>> =
    OnceLock::new();

#[derive(Default)]
struct AvatarAnimatedPose {
    head: Option<[f32; 3]>,
    torso: Option<[f32; 3]>,
    bones: crate::SkeletonBoneIndices,
}

fn read_world_matrix(p: &Process, addr: u64, pos: [f32; 3], off: &crate::SkeletonOffsets) -> Option<[f32; 16]> {
    let mut raw = [0u8; 64];
    p.read_into(addr + off.avatar_world_mat_off, &mut raw).ok()?;
    let m: [f32; 16] = std::array::from_fn(|i| f32_at(&raw, i * 4));
    if !finite(&m) {
        return None;
    }
    let d2 = (m[12] - pos[0]).powi(2) + (m[13] - pos[1]).powi(2) + (m[14] - pos[2]).powi(2);
    (d2 <= 2.0 * 2.0).then_some(m)
}

/// Reads the active triple-buffered bone matrix array `(buf_ptr, bone_count, mesh_handle)` from `AnimInstance`.
fn read_skel_active_buffer(
    p: &Process,
    skel: u64,
    off: &crate::SkeletonOffsets,
) -> Option<(u64, u32, u64)> {
    if skel < 0x10000 || !off.is_verified() {
        return None;
    }
    let span = (off.skel_use_prev_off - off.skel_buffers_off + 1) as usize;
    if !(48..=512).contains(&span) {
        return None;
    }
    let mut hdr = [0u8; 512];
    let slice = &mut hdr[..span];
    p.read_into(skel + off.skel_buffers_off, slice).ok()?;
    let act_rel = (off.skel_active_buf_off - off.skel_buffers_off) as usize;
    let ready_rel = (off.skel_buf_ready_off - off.skel_buffers_off) as usize;
    let prev_rel = (off.skel_use_prev_off - off.skel_buffers_off) as usize;
    if act_rel + 4 > span || ready_rel >= span || prev_rel >= span {
        return None;
    }
    let active = u32::from_le_bytes(slice[act_rel..act_rel + 4].try_into().ok()?);
    let ready = slice[ready_rel];
    let use_prev = slice[prev_rel];
    let slot = if use_prev != 0 {
        (active.wrapping_add(2) % 3) as usize
    } else if ready != 0 {
        (active % 3) as usize
    } else {
        return None;
    };
    let bptr = u64_at(slice, slot * 16);
    let blen = u32::from_le_bytes(slice[slot * 16 + 8..slot * 16 + 12].try_into().ok()?);
    let nbones = blen / 48;
    if bptr < 0x10000 || nbones == 0 || nbones > 1024 {
        return None;
    }
    let mesh_rel = off.skel_mesh_handle_off.checked_sub(off.skel_buffers_off)? as usize;
    let mesh_handle = if mesh_rel + 8 <= span { u64_at(slice, mesh_rel) } else { 0 };
    Some((bptr, nbones, mesh_handle))
}

fn read_bone_world(
    p: &Process,
    world_mat: &[f32; 16],
    pos: [f32; 3],
    bptr: u64,
    nbones: u32,
    bone_idx: u32,
) -> Option<[f32; 3]> {
    if bone_idx == 0 || bone_idx >= nbones {
        return None;
    }
    let mut raw = [0u8; 48];
    p.read_into(bptr + bone_idx as u64 * 48, &mut raw).ok()?;
    let bm: [f32; 12] = std::array::from_fn(|i| f32_at(&raw, i * 4));
    let w = crate::transform_bone_local_to_world(world_mat, &bm)?;
    let d2 = (w[0] - pos[0]).powi(2) + (w[1] - pos[1]).powi(2) + (w[2] - pos[2]).powi(2);
    (d2 <= 6.0 * 6.0).then_some(w)
}

fn resolve_sdata_bones(
    p: &Process,
    mesh_handle: u64,
    intern_table: Option<u64>,
    off: &crate::SkeletonOffsets,
) -> crate::SkeletonBoneIndices {
    let Some(table) = intern_table.filter(|&t| t != 0) else {
        return crate::SkeletonBoneIndices::default();
    };
    if mesh_handle < 0x10000 {
        return crate::SkeletonBoneIndices::default();
    }
    let Ok(mesh) = p.q(mesh_handle) else {
        return crate::SkeletonBoneIndices::default();
    };
    if mesh < 0x10000 {
        return crate::SkeletonBoneIndices::default();
    }
    let Ok(sdata_h) = p.q(mesh + off.mesh_sdata_handle_off) else {
        return crate::SkeletonBoneIndices::default();
    };
    if sdata_h < 0x10000 {
        return crate::SkeletonBoneIndices::default();
    }
    let Ok(sdata) = p.q(sdata_h) else {
        return crate::SkeletonBoneIndices::default();
    };
    if sdata < 0x10000 {
        return crate::SkeletonBoneIndices::default();
    }

    let lock = SKELETON_BONE_CACHE.get_or_init(|| RwLock::new((0, HashMap::new())));
    {
        let guard = lock.read().unwrap();
        if guard.0 == table {
            if let Some(&cached) = guard.1.get(&sdata) {
                return cached;
            }
        }
    }

    let mut hdr = [0u8; 16];
    let resolved = if p.read_into(sdata + off.sdata_bones_off, &mut hdr).is_ok() {
        let dptr = u64_at(&hdr, 0);
        let dlen = u32::from_le_bytes(hdr[8..12].try_into().unwrap()) as usize;
        let count = (dlen / 12).min(512);
        if dptr >= 0x10000 && count > 1 {
            if let Ok(raw) = p.bytes(dptr, count * 12) {
                let owned: Vec<String> = (0..count)
                    .map(|i| {
                        let nid = u32::from_le_bytes(raw[i * 12..i * 12 + 4].try_into().unwrap());
                        read_intern_string(p, table, nid).unwrap_or_default()
                    })
                    .collect();
                let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
                crate::classify_skeleton_bones(&refs)
            } else {
                crate::SkeletonBoneIndices::default()
            }
        } else {
            crate::SkeletonBoneIndices::default()
        }
    } else {
        crate::SkeletonBoneIndices::default()
    };

    let mut guard = lock.write().unwrap();
    if guard.0 != table {
        guard.0 = table;
        guard.1.clear();
    }
    if guard.1.len() < 512 {
        guard.1.insert(sdata, resolved);
    }
    resolved
}

/// Reads an enemy avatar's live animated head and torso bone world coordinates from `*(avatar + 0x130)`.
/// Tracks crawling, crouching, bending, staggering, and knocked-down poses directly from the rendered skeleton.
fn read_avatar_animated_pose(
    p: &Process,
    addr: u64,
    pos: [f32; 3],
    intern_table: Option<u64>,
    off: &crate::SkeletonOffsets,
    prefer_head_ext: bool,
) -> AvatarAnimatedPose {
    let mut out = AvatarAnimatedPose::default();
    if !off.is_verified() {
        return out;
    }
    let Some(world_mat) = read_world_matrix(p, addr, pos, off) else {
        return out;
    };
    let Ok(skel) = p.q(addr + off.avatar_skel_ptr_off) else {
        return out;
    };
    let Some((bptr, nbones, mesh_handle)) = read_skel_active_buffer(p, skel, off) else {
        return out;
    };
    let mut h_raw = [0u8; 4];
    let m_head_bone = p
        .read_into(addr + off.avatar_head_bone_off, &mut h_raw)
        .ok()
        .map(|()| u32::from_le_bytes(h_raw))
        .filter(|&i| i > 0 && i < nbones);
    let sdata_bones = resolve_sdata_bones(p, mesh_handle, intern_table, off);

    // Esoptrolyst (Hokra Brothers) weakpoint crystal sits on GAME_C1_HEAD2 (front of upper hood,
    // above chest-level m_head_bone GAME_C1_HEAD1 and just below GAME_C1_HEADEXT1).
    if prefer_head_ext {
        if let Some(hi) = sdata_bones.head_ext.filter(|&i| i > 0 && i < nbones) {
            if let Some(w) = read_bone_world(p, &world_mat, pos, bptr, nbones, hi) {
                out.head = Some(w);
                out.bones.head = Some(hi);
            }
        }
    }
    if out.head.is_none() {
        if let Some(hi) = m_head_bone {
            if let Some(w) = read_bone_world(p, &world_mat, pos, bptr, nbones, hi) {
                out.head = Some(w);
                out.bones.head = Some(hi);
            }
        }
    }
    if out.head.is_none() {
        if let Some(hi) = sdata_bones.head.filter(|&i| i > 0 && i < nbones) {
            if let Some(w) = read_bone_world(p, &world_mat, pos, bptr, nbones, hi) {
                out.head = Some(w);
                out.bones.head = Some(hi);
            }
        }
    }
    if let Some(ti) = sdata_bones.torso.filter(|&i| i > 0 && i < nbones) {
        if Some(ti) == out.bones.head {
            out.torso = out.head;
            out.bones.torso = Some(ti);
        } else if let Some(w) = read_bone_world(p, &world_mat, pos, bptr, nbones, ti) {
            out.torso = Some(w);
            out.bones.torso = Some(ti);
        }
    }
    out
}

/// Fast 1 kHz live animated bone lookup for the currently locked combat target (zero string/cache lookups).
fn read_avatar_bone_fast(
    p: &Process,
    addr: u64,
    pos: [f32; 3],
    bone_idx: Option<u32>,
    off: &crate::SkeletonOffsets,
) -> Option<[f32; 3]> {
    if !off.is_verified() {
        return None;
    }
    let world_mat = read_world_matrix(p, addr, pos, off)?;
    let skel = p.q(addr + off.avatar_skel_ptr_off).ok()?;
    let (bptr, nbones, _) = read_skel_active_buffer(p, skel, off)?;
    let idx = bone_idx.or_else(|| {
        let mut raw = [0u8; 4];
        p.read_into(addr + off.avatar_head_bone_off, &mut raw).ok()?;
        let v = u32::from_le_bytes(raw);
        (v > 0 && v < nbones).then_some(v)
    })?;
    read_bone_world(p, &world_mat, pos, bptr, nbones, idx)
}

#[derive(Default)]
struct AvatarTracker {
    active_addr: u64,
    prev_pos: HashMap<u64, [f32; 3]>,
    last_moved: HashMap<u64, Instant>,
}

static AVATAR_TRACKER: OnceLock<Mutex<AvatarTracker>> = OnceLock::new();

fn tick(p: &Process, base: u64, rvas: &RuntimeRvas, hwnd: isize, pid: u32, registry: &RwLock<Registry>) -> R<Snapshot> {
    let (frame, watch_error) = { let r = registry.read().unwrap(); (r.frame.clone(), r.error.clone()) };
    let frame = frame.filter(|f| f.captured.elapsed() <= Duration::from_secs(5))
        .ok_or_else(|| watch_error.clone().unwrap_or_else(|| "Поиск объектов…".into()))?;
    if p.q(frame.camera_handle)? != frame.camera || p.q(frame.player_handle)? != frame.player {
        return Err("Camera or player changed; refreshing".into());
    }
    let rect = client_rect(hwnd)?;
    let raw = p.bytes(frame.camera + 0x4F0, 64)?;
    let matrix: [f32; 16] = std::array::from_fn(|i| f32_at(&raw, i * 4));
    // 20 Гц выбор активного аватара (Варфрейм vs Оператор) по отрезку луча 3rd-person камеры
    // `cam_pos + t*fwd` (`t ∈ [0.4, 3.2]`, устойчиво при приближении камеры к стене!) + бонус
    // движущегося аватара + гистерезис: неподвижная оболочка Варфрейма / скрытый Оператор
    // не перехватывают `in_operator` и не создают ложных телепортов 100 м/с у стен.
    let (mut active_avatar, mut player, mut in_operator, mut frame_captured) =
        (frame.player, p.pos(frame.player + 0x70)?, frame.in_operator, frame.captured);
    if frame.avatars.len() >= 2 {
        if let Ok(cam_pos) = p.pos(frame.camera + 0x70) {
            if finite(&cam_pos) {
                let f3 = [matrix[3], matrix[7], matrix[11]];
                let fl = (f3[0] * f3[0] + f3[1] * f3[1] + f3[2] * f3[2]).sqrt();
                let fwd = if fl.is_finite() && fl > 1e-4 { [f3[0] / fl, f3[1] / fl, f3[2] / fl] } else { [0.0; 3] };
                let now = Instant::now();
                let mut tr = AVATAR_TRACKER.get_or_init(|| Mutex::new(AvatarTracker::default())).lock().unwrap();
                if tr.prev_pos.len() > 16 {
                    tr.prev_pos.clear();
                    tr.last_moved.clear();
                }
                let mut live_av: Vec<(u64, [f32; 3], bool, bool)> = Vec::with_capacity(frame.avatars.len());
                for &(addr, handle, is_op) in &frame.avatars {
                    if p.q(handle).ok() != Some(addr) { continue; }
                    if let Ok(pos) = p.pos(addr + 0x70) {
                        if !finite(&pos) { continue; }
                        if let Some(&prev) = tr.prev_pos.get(&addr) {
                            let dp2 = (0..3).map(|i| (pos[i] - prev[i]).powi(2)).sum::<f32>();
                            if dp2 > 0.03 * 0.03 {
                                tr.last_moved.insert(addr, now);
                            }
                        }
                        tr.prev_pos.insert(addr, pos);
                        let recently_moved = tr
                            .last_moved
                            .get(&addr)
                            .is_some_and(|t| now.duration_since(*t) <= Duration::from_millis(140));
                        live_av.push((addr, pos, is_op, recently_moved));
                    }
                }
                // В Warframe скрытый Оператор (пока активен Варфрейм) привязан точно к
                // `(wf.x, wf.y + 1.50, wf.z)` и движется вместе с Варфреймом; исключаем его
                // детерминированно, чтобы `[5]` выход и стены никогда не зацикливали `in_operator`.
                let is_tucked_op = |pos: [f32; 3], is_op: bool| -> bool {
                    is_op && live_av.iter().any(|&(_, wp, w_op, _)| {
                        let dxz = (pos[0] - wp[0]).hypot(pos[2] - wp[2]);
                        let dy = pos[1] - wp[1];
                        !w_op
                            && ((dxz < 0.95 && dy > 0.95 && dy < 2.25)
                                || (dxz < 1.65 && dy > 1.10 && dy < 1.90))
                    })
                };
                let active_candidates: Vec<_> = live_av
                    .iter()
                    .copied()
                    .filter(|&(_, pos, is_op, _)| !is_tucked_op(pos, is_op))
                    .collect();
                let moved_cnt = active_candidates.iter().filter(|x| x.3).count();
                let mut best: Option<(f32, u64, [f32; 3], bool)> = None;
                for (addr, pos, is_op, recently_moved) in active_candidates {
                    let torso = [pos[0], pos[1] + 1.0, pos[2]];
                    let rel = [torso[0] - cam_pos[0], torso[1] - cam_pos[1], torso[2] - cam_pos[2]];
                    let along = if fl > 1e-4 { rel[0] * fwd[0] + rel[1] * fwd[1] + rel[2] * fwd[2] } else { 2.0 };
                    let t_seg = along.clamp(0.4, 3.2);
                    let seg_pt = [
                        cam_pos[0] + fwd[0] * t_seg,
                        cam_pos[1] + fwd[1] * t_seg,
                        cam_pos[2] + fwd[2] * t_seg,
                    ];
                    let d2 = (0..3).map(|i| (torso[i] - seg_pt[i]).powi(2)).sum::<f32>();
                    let behind_pen = if fl > 1e-4 && along < 0.0 { 25.0 } else { 0.0 };
                    let move_bonus = if moved_cnt == 1 && recently_moved { -8.0 } else { 0.0 };
                    let hyst_bonus = if tr.active_addr == addr {
                        if is_op && recently_moved { -8.5 } else { -2.5 }
                    } else {
                        0.0
                    };
                    let score = d2 + behind_pen + move_bonus + hyst_bonus;
                    if best.is_none_or(|b| score < b.0) {
                        best = Some((score, addr, pos, is_op));
                    }
                }
                if let Some((_, addr, pos, is_op)) = best {
                    tr.active_addr = addr;
                    active_avatar = addr;
                    player = pos;
                    in_operator = is_op;
                    frame_captured = now;
                }
            }
        }
    }
    if !finite(&matrix) || !finite(&player) { return Err("Invalid camera or player coordinates".into()); }
    let player_faction = read_avatar_faction(p, active_avatar, &rvas.vitals_offsets);
    let intern_table = p.q(base + rvas.intern_table).ok();
    // Live boss HitProxy weakspot sub-entities: attach ONLY by verified owner handle (+0x388/+0x3A0)
    // so unrelated map props/floor proxies never pull aim to enemies' feet.
    let mut proxy_by_owner: HashMap<u64, Vec<crate::Weakpoint>> = HashMap::new();
    for e in &frame.objects {
        let Some(mult) = crate::classify_hitproxy_weakpoint_multiplier(&e.info.names[0], &e.info.names) else {
            continue;
        };
        if p.q(e.handle).ok() != Some(e.address) {
            continue;
        }
        let Ok(wpos) = p.pos(e.address + 0x70) else {
            continue;
        };
        if !finite(&wpos) {
            continue;
        }
        let owner = p.q(e.address + 0x388).ok().and_then(|h| p.q(h).ok()).filter(|&a| a != 0)
            .or_else(|| p.q(e.address + 0x3A0).ok().and_then(|h| p.q(h).ok()).filter(|&a| a != 0));
        if let Some(owner_addr) = owner {
            proxy_by_owner
                .entry(owner_addr)
                .or_default()
                .push(crate::Weakpoint { pos: wpos, multiplier: mult });
        }
    }
    // Каждый тик читаем только категоризированные игровые объекты (цели, враги, маркеры, консоли): сущностей на миссии десятки тысяч.
    let objects: Vec<Object> = frame.objects.par_iter().filter(|e| !e.info.categories.is_empty()).filter_map(|e| {
        if p.q(e.handle).ok()? != e.address { return None; }
        let enemy = e.info.categories.iter().any(|c| c == "enemies");
        let destructible = e.info.categories.iter().any(|c| c == "destructibles");
        let need_active = enemy || e.info.categories.iter().any(|c| c == "objectives" || c == "extraction_unlocked");
        if need_active {
            let mut flags = [0u8; 4];
            p.read_into(e.address + 0x24, &mut flags).ok()?;
            if u32::from_le_bytes(flags) & ACTIVE_FLAG == 0 { return None; }
        }
        if enemy
            && (enemy_is_allied(p, e.address, player_faction, intern_table, &rvas.vitals_offsets)
                || !enemy_is_damageable(p, e.address, &rvas.vitals_offsets)?)
        {
            return None;
        }
        if destructible && !decoration_is_damageable(p, e.address, &rvas.vitals_offsets)? {
            return None;
        }
        let pos = p.pos(e.address + 0x70).ok()?;
        if !finite(&pos) { return None; }
        let bounds = (enemy || destructible)
            .then(|| read_entity_bounds(p, e.address, pos))
            .flatten();
        // Живой анимированный скелет (`*(avatar+0x130)`) отслеживает ползание, присед, наклон и сбитие с ног;
        // при отсутствии анимации (далеко за стеной) откатываемся к `+0x4B0` и живому AABB (`+0x100/+0x110`).
        let (head, torso, bones) = if enemy {
            let prefer_head_ext = e.info.names.iter().any(|n| n.contains("Esoptrolyst"));
            let pose = read_avatar_animated_pose(
                p,
                e.address,
                pos,
                intern_table,
                &rvas.skeleton_offsets,
                prefer_head_ext,
            );
            let head = pose.head.or_else(|| {
                let raw_head = p.pos(e.address + HEAD_OFFSET).ok();
                crate::resolve_posture_head(&e.info.names[0], &e.info.names, pos, bounds, raw_head)
            });
            let torso = pose.torso.or_else(|| bounds.map(|_| bounds_center_or_pos(pos, bounds)));
            (head, torso, pose.bones)
        } else if destructible {
            let c = bounds_center_or_pos(pos, bounds);
            (Some(c), Some(c), crate::SkeletonBoneIndices::default())
        } else {
            (None, None, crate::SkeletonBoneIndices::default())
        };
        let weakpoints = if enemy {
            let attached: Vec<crate::Weakpoint> = proxy_by_owner
                .get(&e.address)
                .map(|list| {
                    list.iter()
                        .copied()
                        .filter(|wp| {
                            // Reject root/feet-origin proxies that share the avatar's ground anchor.
                            (wp.pos[1] - pos[1]).abs() >= 0.25
                                || (wp.pos[0] - pos[0]).hypot(wp.pos[2] - pos[2]) >= 0.25
                        })
                        .collect()
                })
                .unwrap_or_default();
            crate::resolve_enemy_weakpoints(&e.info.names[0], &e.info.names, pos, head, &attached)
        } else {
            Vec::new()
        };
        let distance = (0..3).map(|i| (pos[i] - player[i]).powi(2)).sum::<f32>().sqrt();
        let mut cats = e.info.categories.clone();
        if cats.iter().any(|c| c == "exit_pad")
            && crate::hud_waypoint::read_marker_doorway_pos(p, e.address).is_some()
            && !cats.iter().any(|c| c == "extraction_unlocked")
        {
            cats.push("extraction_unlocked".to_owned());
        }
        Some(Object { address: e.address, handle: e.handle, pos, kind: e.info.names[0].clone(), hierarchy: e.info.names.clone(),
                      categories: cats, projected: project(&matrix, &pos),
                      distance, rarity: rarity(&e.info.names[0]), head, torso, bones, bounds, weakpoints, service: e.info.service })
    }).collect();
    let cap_objects: Vec<Object> = frame.objects.par_iter()
        .filter(|e| e.info.capability_relevant)
        .filter_map(|e| {
            if p.q(e.handle).ok()? != e.address { return None; }
            if e.info.categories.iter().any(|c| c == "objectives" || c == "extraction_unlocked") {
                let mut flags = [0u8; 4];
                p.read_into(e.address + 0x24, &mut flags).ok()?;
                if u32::from_le_bytes(flags) & ACTIVE_FLAG == 0 { return None; }
            }
            let pos = p.pos(e.address + 0x70).ok()?;
            if !finite(&pos) { return None; }
            let distance = (0..3).map(|i| (pos[i] - player[i]).powi(2)).sum::<f32>().sqrt();
            Some(Object {
                address: e.address,
                handle: e.handle,
                pos,
                kind: e.info.names[0].clone(),
                hierarchy: e.info.names.clone(),
                categories: e.info.categories.clone(),
                projected: None,
                distance,
                rarity: rarity(&e.info.names[0]),
                head: None,
                torso: None,
                bones: crate::SkeletonBoneIndices::default(),
                bounds: None,
                weakpoints: Vec::new(),
                service: e.info.service,
            })
        })
        .collect();
    let energy = crate::LIVE_VITALS.read().unwrap().energy.unwrap_or(150.0);
    let mut live_cap = crate::capability_reader::sense_capabilities_with_suit(
        &cap_objects,
        &frame.suit_hierarchy,
        player,
        in_operator,
        energy,
    );
    let form = crate::capability_reader::avatar_form_from_vehicle(live_cap.vehicle);
    let ability_avatar = if form == wf_proto::AvatarForm::Necramech {
        crate::capability_reader::nearest_necramech_avatar(&cap_objects, player)
            .unwrap_or(active_avatar)
    } else {
        active_avatar
    };
    let mut live_ab = crate::ability_reader::read_ability_bar_with_offsets(
        p,
        base,
        ability_avatar,
        form,
        &frame.suit_hierarchy,
        &rvas.ability_offsets,
        &rvas.vitals_offsets,
    );
    if ability_avatar != active_avatar
        && live_ab
            .slots
            .iter()
            .all(|s| matches!(s, wf_proto::AbilitySlotTelemetry::Unavailable))
    {
        live_ab = crate::ability_reader::read_ability_bar_with_offsets(
            p,
            base,
            active_avatar,
            form,
            &frame.suit_hierarchy,
            &rvas.ability_offsets,
            &rvas.vitals_offsets,
        );
    }
    if live_ab.energy.is_none() && ability_avatar != active_avatar {
        live_ab.energy = crate::vitals::read_active_form_energy_with_offsets(
            p,
            base,
            active_avatar,
            true,
            &rvas.vitals_offsets,
        );
    }
    live_ab.suit_class = crate::capability_reader::extract_active_suit_class(
        form,
        &frame.suit_hierarchy,
        &cap_objects,
        player,
    );
    // Do not pass `frame.partial`: transient entity churn (`!cap.stable` / `cap.errors > 0`)
    // happens constantly during combat and would flicker `in_combat_zone` off and wipe ability arming.
    live_ab.in_combat_zone = crate::ability_reader::detect_in_combat_zone(
        watch_error.is_some(),
        &frame.suit_hierarchy,
        &objects,
        &frame.catalog,
    );
    if let Some(active_energy) = live_ab.energy {
        live_cap.frame_energy = active_energy;
    }
    let live_markers = crate::capability_reader::sense_interactive_markers(&cap_objects, player);
    crate::capability_reader::publish_live_capabilities(live_cap, live_markers);
    crate::ability_reader::publish_live_abilities(live_ab);
    let marker_cands: Vec<crate::hud_waypoint::RawMarkerCandidate<'_>> = frame.objects.iter()
        .filter(|e| crate::hud_waypoint::classify_waypoint_kind(&e.info.names).is_some())
        .filter_map(|e| {
            if p.q(e.handle).ok()? != e.address { return None; }
            let pos = p.pos(e.address + 0x70).ok().filter(|v| finite(v)).unwrap_or([0.0; 3]);
            Some(crate::hud_waypoint::RawMarkerCandidate {
                address: e.address,
                hierarchy: &e.info.names,
                pos,
            })
        })
        .collect();
    let live_hud_wp = crate::hud_waypoint::extract_hud_waypoint_with_mem(p, &marker_cands, player, Instant::now());
    crate::hud_waypoint::publish_live_hud_waypoint(live_hud_wp);
    let has_fornax_spy = frame.objects.iter().any(|e| {
        e.info
            .names
            .first()
            .is_some_and(|n| n.starts_with("FornaxSpyHackNode"))
    });
    if has_fornax_spy {
        let spy_ents: Vec<crate::spy_reader::RawSpyEntity<'_>> = frame
            .objects
            .iter()
            .filter(|e| {
                e.info.names.first().is_some_and(|n| {
                    n.starts_with("FornaxSpyHackNode")
                        || matches!(
                            n.as_str(),
                            "FornaxNodeHack"
                                | "ObjectiveAMarkerInfo"
                                | "ObjectiveBMarkerInfo"
                                | "ObjectiveCMarkerInfo"
                                | "PortCounter"
                        )
                })
            })
            .filter_map(|e| {
                if p.q(e.handle).ok()? != e.address {
                    return None;
                }
                let pos = p.pos(e.address + 0x70).ok().filter(|v| finite(v))?;
                Some(crate::spy_reader::RawSpyEntity {
                    address: e.address,
                    hierarchy: &e.info.names,
                    pos,
                })
            })
            .collect();
        let spy_markers = crate::spy_reader::extract_spy_consoles_with_mem(
            p,
            base,
            rvas.client_region_array,
            rvas.intern_table,
            rvas.cipher_u32,
            rvas.vitals_offsets.cipher_u16,
            &spy_ents,
        );
        crate::spy_reader::publish_live_spy_consoles(spy_markers);
    } else {
        crate::spy_reader::publish_live_spy_consoles(Vec::new());
    }
    Ok(Snapshot { pid, rect, objects: Arc::new(objects),
                  catalog: frame.catalog.clone(), names: frame.names.clone(), partial: frame.partial || watch_error.is_some(),
                  hidden: window_minimized(hwnd)?, updated: Instant::now(),
                  frame_captured, in_operator,
                  camera: frame.camera, avatar: active_avatar, matrix, player })
}

/// Позиция камеры из view-projection: точка, где клип-координаты x, y и w одновременно равны нулю.
pub fn eye_from_matrix(m: &[f32; 16]) -> Option<[f32; 3]> {
    let r = |k: usize| [m[k] as f64, m[4 + k] as f64, m[8 + k] as f64, m[12 + k] as f64];
    let (a, b, c) = (r(0), r(1), r(3));
    let det3 = |p: [f64; 3], q: [f64; 3], s: [f64; 3]| {
        p[0] * (q[1] * s[2] - q[2] * s[1]) - p[1] * (q[0] * s[2] - q[2] * s[0]) + p[2] * (q[0] * s[1] - q[1] * s[0])
    };
    let cols = |i: usize| [a[i], b[i], c[i]];
    let (c0, c1, c2, rhs) = (cols(0), cols(1), cols(2), [-a[3], -b[3], -c[3]]);
    let d = det3(c0, c1, c2);
    if !d.is_finite() || d.abs() < 1e-12 {
        return None;
    }
    // Правило Крамера по столбцам.
    let e = [(det3(rhs, c1, c2) / d) as f32, (det3(c0, rhs, c2) / d) as f32, (det3(c0, c1, rhs) / d) as f32];
    e.iter().all(|v| v.is_finite()).then_some(e)
}

/// Оси камеры (вправо, вверх, вперёд) из строк x, y, w view-projection.
fn camera_axes(m: &[f32; 16]) -> Option<[[f32; 3]; 3]> {
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (l.is_finite() && l > 1e-6).then(|| [v[0] / l, v[1] / l, v[2] / l])
    };
    Some([norm([m[0], m[4], m[8]])?, norm([m[1], m[5], m[9]])?, norm([m[3], m[7], m[11]])?])
}

/// Позиция аватара в памяти замирает на 150–250 мс в начале каждого BJ (и в части анимаций), затем прыгает на ~5 м,
/// а камера всё это время едет. Пока позиция стоит, а камера сдвинулась, ведём игрока за камерой
/// с тем же смещением в осях камеры, что было на последней свежей пробе.
#[derive(Default)]
struct EyeFill {
    last_raw: Option<[f32; 3]>,
    raw_since: Option<Instant>,
    /// Смещение «камера − игрок» в осях камеры на последней свежей пробе.
    local: Option<[f32; 3]>,
}

impl EyeFill {
    fn filter(&mut self, raw: [f32; 3], m: &[f32; 16], now: Instant) -> [f32; 3] {
        let (eye, axes) = match (eye_from_matrix(m), camera_axes(m)) {
            (Some(e), Some(a)) => (e, a),
            _ => return raw,
        };
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        if self.last_raw != Some(raw) {
            self.last_raw = Some(raw);
            self.raw_since = Some(now);
            let off = [eye[0] - raw[0], eye[1] - raw[1], eye[2] - raw[2]];
            self.local = Some([dot(off, axes[0]), dot(off, axes[1]), dot(off, axes[2])]);
            return raw;
        }
        let stale = self.raw_since.is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(40));
        let Some(l) = self.local.filter(|_| stale) else { return raw };
        let est: [f32; 3] = std::array::from_fn(|k| eye[k] - (l[0] * axes[0][k] + l[1] * axes[1][k] + l[2] * axes[2][k]));
        let d = ((est[0] - raw[0]).powi(2) + (est[1] - raw[1]).powi(2) + (est[2] - raw[2]).powi(2)).sqrt();
        // Больше 8 м за замирание не бывает — это смена камеры (катсцена, оператор), не движение.
        if d > 0.2 && d < 8.0 { est } else { raw }
    }
}

fn publish(shared: &RwLock<Shared>, result: R<Snapshot>) {
    let mut s = shared.write().unwrap();
    match result {
        // Матрица и позиция игрока сбрасываются парой: обе взяты в один момент тика. Дальше ими владеет быстрый поток
        // (иначе 20 Гц тик затирал бы позицию, ведомую за камерой во время замирания).
        Ok(snapshot) => {
            if crate::LIVE_PLAYER.read().unwrap().is_none() {
                *crate::LIVE.write().unwrap() = Some(snapshot.matrix);
                *crate::LIVE_PLAYER.write().unwrap() = Some(snapshot.player);
            }
            s.snapshot = Some(snapshot);
            s.error.clear();
        }
        Err(e) => {
            *crate::LIVE.write().unwrap() = None;
            *crate::LIVE_CAMERA_POS.write().unwrap() = None;
            *crate::LIVE_PLAYER.write().unwrap() = None;
            *crate::LIVE_TARGET_TRACK.write().unwrap() = None;
            *crate::LIVE_INCARNON.write().unwrap() = crate::vitals::IncarnonRead::Unavailable;
            crate::ability_reader::publish_live_abilities(
                crate::ability_reader::AbilityBarSnapshot::empty(),
            );
            crate::hud_waypoint::publish_live_hud_waypoint(None);
            crate::spy_reader::publish_live_spy_consoles(Vec::new());
            s.snapshot = None;
            s.error = e;
        }
    }
}

/// Запускает чтение в фоне; при закрытии игры переподключается к новому окну.
pub fn start(shared: Arc<RwLock<Shared>>, pid: Option<u32>) {
    std::thread::spawn(move || loop {
        let attached = game_window(pid).and_then(|(hwnd, pid)| {
            let process = Process::open(pid)?;
            let (base, rvas) = process.resolve_runtime_rvas(pid)?;
            Ok((hwnd, pid, process, base, rvas))
        });
        let (hwnd, pid, process, base, rvas) = match attached {
            Ok(a) => a,
            Err(e) => {
                publish(&shared, Err(e));
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        let registry = RwLock::new(Registry::default());
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| watch(&process, pid, base, &rvas, &registry, &stop));
            // Быстрый поток: матрица камеры (64 байта), позиция игрока и залоченный враг (~500–1000 Гц).
            s.spawn(|| {
                let mut fill = EyeFill::default();
                let mut fast_tick: u32 = 0;
                while !stop.load(Ordering::Relaxed) {
                    let addrs = shared.read().unwrap().snapshot.as_ref().map(|s| (s.camera, s.avatar, s.player));
                    if let Some((camera, avatar, snap_player)) = addrs {
                        // Если быстрое чтение позиции не удалось — берём позицию последнего тика, чтобы не застыть.
                        let player = process.pos(avatar + 0x70).ok().filter(|v| finite(v)).or(Some(snap_player));
                        let cam_pos = process.pos(camera + 0x70).ok().filter(|v| finite(v));
                        let matrix = process.bytes(camera + 0x4F0, 64).ok()
                            .map(|raw| std::array::from_fn::<f32, 16, _>(|i| f32_at(&raw, i * 4)))
                            .filter(|m| finite(m));
                        if let Some(m) = matrix { *crate::LIVE.write().unwrap() = Some(m); }
                        if let Some(cp) = cam_pos { *crate::LIVE_CAMERA_POS.write().unwrap() = Some(cp); }
                        if let Some(p) = player {
                            let p = matrix.map_or(p, |m| fill.filter(p, &m, Instant::now()));
                            *crate::LIVE_PLAYER.write().unwrap() = Some(p);
                        }
                        if (fast_tick & 3) == 0 {
                            let inc = crate::vitals::read_active_incarnon_with_offsets(
                                &process,
                                base,
                                avatar,
                                &rvas.vitals_offsets,
                            );
                            *crate::LIVE_INCARNON.write().unwrap() = inc;
                        }
                        fast_tick = fast_tick.wrapping_add(1);
                        // 1 кГц чтение залоченной цели (поза + статус активности/разрушения) для мгновенного сброса наводки.
                        let tgt_ref = *crate::LIVE_TARGET_REF.read().unwrap();
                        if let Some(tgt) = tgt_ref {
                            let now_t = Instant::now();
                            if tgt.addr != 0 && process.q(tgt.handle).ok() == Some(tgt.addr) {
                                match tgt.kind {
                                    crate::LiveTargetKind::Enemy => {
                                        let mut flags_b = [0u8; 4];
                                        let active = process.read_into(tgt.addr + 0x24, &mut flags_b).is_ok()
                                            && (u32::from_le_bytes(flags_b) & ACTIVE_FLAG != 0);
                                        let player_faction =
                                            read_avatar_faction(&process, avatar, &rvas.vitals_offsets);
                                        let intern_table = process.q(base + rvas.intern_table).ok();
                                        let alive = active
                                            && !enemy_is_allied(
                                                &process,
                                                tgt.addr,
                                                player_faction,
                                                intern_table,
                                                &rvas.vitals_offsets,
                                            )
                                            && enemy_is_damageable(&process, tgt.addr, &rvas.vitals_offsets)
                                                .unwrap_or(false);
                                        if let Ok(t_pos) = process.pos(tgt.addr + 0x70) {
                                            if finite(&t_pos) {
                                                let aim_pos = read_avatar_bone_fast(
                                                    &process,
                                                    tgt.addr,
                                                    t_pos,
                                                    tgt.bone_idx,
                                                    &rvas.skeleton_offsets,
                                                )
                                                .or_else(|| {
                                                    let bounds = read_entity_bounds(&process, tgt.addr, t_pos);
                                                    let raw_head = process.pos(tgt.addr + HEAD_OFFSET).ok();
                                                    crate::resolve_posture_head(
                                                        "",
                                                        &[],
                                                        t_pos,
                                                        bounds,
                                                        raw_head,
                                                    )
                                                })
                                                .unwrap_or([t_pos[0], t_pos[1] + 1.55, t_pos[2]]);
                                                *crate::LIVE_TARGET_TRACK.write().unwrap() =
                                                    Some(crate::LiveTargetTrack {
                                                        addr: tgt.addr,
                                                        pos: t_pos,
                                                        aim_pos,
                                                        vel: [0.0; 3],
                                                        alive,
                                                        updated: now_t,
                                                    });
                                            }
                                        }
                                    }
                                    crate::LiveTargetKind::Destructible => {
                                        let alive = decoration_is_damageable(
                                            &process,
                                            tgt.addr,
                                            &rvas.vitals_offsets,
                                        )
                                        .unwrap_or(false);
                                        if !alive {
                                            *crate::LIVE_TARGET_TRACK.write().unwrap() =
                                                Some(crate::LiveTargetTrack {
                                                    addr: tgt.addr,
                                                    pos: [0.0; 3],
                                                    aim_pos: [0.0; 3],
                                                    vel: [0.0; 3],
                                                    alive: false,
                                                    updated: now_t,
                                                });
                                        } else if let Ok(t_pos) = process.pos(tgt.addr + 0x70) {
                                            if finite(&t_pos) {
                                                let bounds = read_entity_bounds(&process, tgt.addr, t_pos);
                                                let aim_pos = bounds_center_or_pos(t_pos, bounds);
                                                *crate::LIVE_TARGET_TRACK.write().unwrap() =
                                                    Some(crate::LiveTargetTrack {
                                                        addr: tgt.addr,
                                                        pos: t_pos,
                                                        aim_pos,
                                                        vel: [0.0; 3],
                                                        alive: true,
                                                        updated: now_t,
                                                    });
                                            }
                                        }
                                    }
                                }
                            } else if tgt.addr != 0 {
                                // Handle already cleared/freed: publish `alive: false` immediately so aim stops on the next arbiter tick.
                                *crate::LIVE_TARGET_TRACK.write().unwrap() =
                                    Some(crate::LiveTargetTrack {
                                        addr: tgt.addr,
                                        pos: [0.0; 3],
                                        aim_pos: [0.0; 3],
                                        vel: [0.0; 3],
                                        alive: false,
                                        updated: now_t,
                                    });
                            } else {
                                *crate::LIVE_TARGET_TRACK.write().unwrap() = None;
                            }
                        } else if crate::LIVE_TARGET_TRACK.read().unwrap().is_some() {
                            *crate::LIVE_TARGET_TRACK.write().unwrap() = None;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            // На Linux `window_alive` возвращает `Err` при обрыве X11-соединения: `unwrap_or(false)` завершает цикл, и супервизор переподключается.
            while window_alive(hwnd).unwrap_or(false) {
                let started = Instant::now();
                let res = tick(&process, base, &rvas, hwnd, pid, &registry);
                if let Ok(ref snap) = res {
                    // Stage 3A: подтверждённые цепочки (HP, щит, энергия, reserve_ammo); экспериментальные
                    // поля (ammo_in_clip, channel slot, TennoAvatar+0x518) выключены до живой проверки.
                    let (v, w) = crate::vitals::read_vitals_and_weapon_with_offsets(
                        &process,
                        base,
                        snap.avatar,
                        None,
                        false,
                        &rvas.vitals_offsets,
                    );
                    if let Some(energy) = v.energy {
                        crate::capability_reader::update_live_frame_energy(energy);
                    }
                    *crate::LIVE_VITALS.write().unwrap() = v;
                    *crate::LIVE_WEAPON.write().unwrap() = w;
                }
                publish(&shared, res);
                std::thread::sleep(TICK.saturating_sub(started.elapsed()));
            }
            stop.store(true, Ordering::Relaxed);
        });
        publish(&shared, Err("Окно игры закрыто; ожидание запуска".into()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VP с камерой в `eye`, взгляд вдоль +Z (оси: x вправо, y вверх).
    fn vp_at(eye: [f32; 3]) -> [f32; 16] {
        let mut m = [0.0f32; 16];
        (m[0], m[12]) = (1.0, -eye[0]);
        (m[5], m[13]) = (1.0, -eye[1]);
        (m[11], m[15]) = (1.0, -eye[2]);
        m
    }

    #[test]
    fn eye_fill_follows_camera_while_avatar_position_is_frozen() {
        let mut f = EyeFill::default();
        let t0 = Instant::now();
        let boom = [0.4, 1.5, -2.0]; // камера над плечом и сзади
        let at = |p: [f32; 3]| [p[0] + boom[0], p[1] + boom[1], p[2] + boom[2]];
        let p0 = [10.0, 0.0, 10.0];
        assert_eq!(f.filter(p0, &vp_at(at(p0)), t0), p0);
        // Позиция в памяти стоит, игрок (и камера) уехал на 3 м вперёд за 150 мс.
        let p1 = [10.0, 0.5, 13.0];
        let est = f.filter(p0, &vp_at(at(p1)), t0 + Duration::from_millis(150));
        assert!((est[2] - 13.0).abs() < 0.01 && (est[1] - 0.5).abs() < 0.01, "{est:?}");
        // Первые 40 мс одинаковой позиции — ещё не замирание.
        let mut g = EyeFill::default();
        g.filter(p0, &vp_at(at(p0)), t0);
        assert_eq!(g.filter(p0, &vp_at(at(p1)), t0 + Duration::from_millis(20)), p0);
        // Свежая позиция снова главная.
        assert_eq!(f.filter(p1, &vp_at(at(p1)), t0 + Duration::from_millis(170)), p1);
    }
    #[test]
    fn safes_are_a_category_and_engine_helpers_are_service() {
        let h = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let safe = h(&["LASxSafeDepositCaseMergedDeco", "LASxMilitaryGasContainerDeco", "Decoration", "Entity"]);
        assert_eq!(categories(&safe[0], &safe), ["safes"]);
        assert!(!service(&safe, &categories(&safe[0], &safe)));
        let fx = h(&["NinetyNineInfestedSafeDepositBoxLoopSeq", "Sequencer", "Entity"]);
        assert!(categories(&fx[0], &fx).is_empty() && service(&fx, &[]));
        let hack = h(&["IntelHackAction", "CipherAction", "RestrictableOverlayAction", "OverlayWaitForInputAction", "ContextAction", "Trigger", "VolumeEntity", "Entity"]);
        assert_eq!(categories(&hack[0], &hack), ["interaction"]);
        assert!(!service(&hack, &categories(&hack[0], &hack)));
        let lich_hack = h(&["InfestedLichHack", "CipherAction", "ContextAction", "Trigger", "VolumeEntity", "Entity"]);
        assert_eq!(categories(&lich_hack[0], &lich_hack), ["interaction"]);
        assert!(!service(&lich_hack, &categories(&lich_hack[0], &lich_hack)));
        // Фоновые пропы, декор корабля, кат-сцены, хинты дверей и позиционеры — служебные.
        for srv in [
            &["Decoration", "Entity"][..],
            &["DynamicMallSignStandingA", "Decoration", "Entity"][..],
            &["InfestedPuddleDeco", "LotusEffectDecoration", "EffectDecoration", "Entity"][..],
            &["LisetDecoration", "Decoration", "Entity"][..],
            &["UIProjectorDeco", "Decoration", "Entity"][..],
            &["LichInfestationCystCustomizationAttachment", "SuitCustomizationAttachment", "Decoration", "Entity"][..],
            &["NpcDoorHint", "NpcNavBridgeHint", "Entity"][..],
            &["ModStationContextActionPositioner", "Entity"][..],
            &["Cinematic", "CinematicBase", "Entity"][..],
            &["TennoShipAvatar", "TennoAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["KubrowShipAvatar", "KubrowPetAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
        ] {
            let chain = h(srv);
            let cats = categories(&chain[0], &chain);
            assert!(service(&chain, &cats), "{} должен считаться служебным", chain[0]);
        }
        // Игровые декорации (бочки, контейнеры, сканирование) — не служебные.
        let barrel = h(&["ExplodingBarrelFrozen", "ExplodingTank", "LotusExplodingDecoration", "Decoration", "Entity"]);
        assert!(!service(&barrel, &categories(&barrel[0], &barrel)));
        let cat = h(&["KalymosCaptureAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"]);
        assert!(categories(&cat[0], &cat).is_empty(), "кот не враг");
        assert!(service(&cat, &[]));
        let bike = h(&["1999MotorcycleAvatar", "MotorcycleAvatar", "LotusVehicleAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"]);
        assert!(categories(&bike[0], &bike).is_empty(), "мотоцикл не враг");
        assert!(service(&bike, &[]));
        let runner = h(&["InfestedRunner1999Avatar", "RunnerAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"]);
        assert_eq!(categories(&runner[0], &runner), ["enemies"]);
        assert!(!service(&runner, &categories(&runner[0], &runner)));
        let rogue = h(&["LotusRogueSentinelAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"]);
        assert_eq!(categories(&rogue[0], &rogue), ["enemies"]);
        assert!(!service(&rogue, &categories(&rogue[0], &rogue)));
        let arb_drone = h(&["EliteAlertShieldDroneAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"]);
        assert_eq!(categories(&arb_drone[0], &arb_drone), ["enemies"]);
        // Вражеские звери (Хьёкка, Драк, дикие кубрау/каваты) — враги, а питомцы игрока (`PetAvatar`) — нет.
        for hostile_beast in [
            &["HyekkaAvatar", "KavatAvatar", "QuadrupedAvatarBase", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["GrineerCatbrowAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["DrahkAvatar", "KubrowAvatar", "QuadrupedAvatarBase", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["FeralKubrowAvatar", "KubrowAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["WildKavatAvatar", "KavatAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
        ] {
            let chain = h(hostile_beast);
            assert_eq!(categories(&chain[0], &chain), ["enemies"], "{} должен быть врагом", chain[0]);
            assert!(!service(&chain, &categories(&chain[0], &chain)));
        }
        for player_pet in [
            &["KavatPetAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["KubrowPetAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["PredasitePetAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["VulpaphylaPetAvatar", "PetAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
            &["SentinelAvatar", "LotusSentinelAvatar", "LotusNpcAvatar", "LotusAvatar", "Avatar", "BaseAvatar", "Entity"][..],
        ] {
            let chain = h(player_pet);
            assert!(categories(&chain[0], &chain).is_empty(), "{} — питомец игрока, не враг", chain[0]);
        }
        // Маркер цели остаётся в внутренней категории `objectives` для маршрутизатора, но в списке считается служебным.
        let mark = h(&["CaptureTargetObjectiveMarker", "AttackMarkerInfo", "ObjectiveMarkerInfo", "MarkerInfo", "BaseMarkerInfo", "Entity"]);
        assert_eq!(categories(&mark[0], &mark), ["objectives"]);
        assert!(service(&mark, &categories(&mark[0], &mark)));
        // Разрушаемые объекты с добычей миссии (`Tau Fornax Mayhem`): ящики, урны, клетки, лимо, повреждённая вена.
        for mayhem_obj in [
            &["DrugBoxCrateDestructible", "SentientCityDynamicDestructibleTemplate", "Decoration", "Entity"][..],
            &["FNXxDrugUrnOpenFullDestructible", "SentientCitySmallDestructibleTemplate", "Decoration", "Entity"][..],
            &["SentMafiaLimoDestructible", "SentientCityDynamicDestructibleTemplate", "Decoration", "Entity"][..],
            &["FNXxVeinDamagedADestructible", "Decoration", "Entity"][..],
        ] {
            let chain = h(mayhem_obj);
            let cats = categories(&chain[0], &chain);
            assert_eq!(cats, ["destructibles"], "{} должен попадать в destructibles", chain[0]);
            assert!(!service(&chain, &cats));
        }
        // Декоративные укрытия без добычи (`SentientCityDestructibleTemplate`) не должны попадать в `destructibles`.
        let shelter = h(&["HomelessShelterNarrowPostDestructible", "SentientCityDestructibleTemplate", "Decoration", "Entity"]);
        assert!(categories(&shelter[0], &shelter).is_empty());
        // Объекты, обмениваемые на репутацию (карточки Форнакса, перья Заримана, воки, жетоны), попадают в `reputation`.
        for rep_obj in [
            &["TauFornaxDogTagJackPickup", "BaseDogTagPickupScript", "BaseDogTagPickup", "SyndicateObjectPickup", "LotusPickUp", "PickUp", "Entity"][..],
            &["ZarimanDogTagCommon", "SyndicateObjectPickup", "LotusPickUp", "PickUp", "Entity"][..],
            &["EntratiLabDogTagRare", "SyndicateObjectPickup", "LotusPickUp", "PickUp", "Entity"][..],
            &["HexDogTagAmir", "SyndicateObjectPickup", "LotusPickUp", "PickUp", "Entity"][..],
            &["VoidAngelItem", "LotusPickUp", "PickUp", "Entity"][..],
        ] {
            let chain = h(rep_obj);
            let cats = categories(&chain[0], &chain);
            assert_eq!(cats, ["reputation"], "{} должен попадать в reputation", chain[0]);
            assert!(!service(&chain, &cats));
        }
        let dec = h(&["DogTagNewLokaDecoration", "Decoration", "Entity"]);
        assert!(categories(&dec[0], &dec).is_empty());
        assert!(service(&dec, &[]));
    }

    #[test]
    fn client_region_array_scan_finds_shifted_slot_and_prefers_populated_region() {
        let mut entries = Vec::new();
        let rows: [(u64, u64); 10] = [
            (0x1001, 0),      // null handle
            (0x1002, 0xA001), // other singleton
            (0x1003, 0xA002), // stale empty RegionMgr
            (0x1004, 0xA003), // other singleton
            (0x1005, 0xA004), // other singleton
            (0x1006, 0xA005), // other singleton
            (0x1007, 0xA006), // old hardcoded +0x68 slot now occupied by non-RegionMgr
            (0x1008, 0xA007), // other singleton
            (0x1009, 0xA008), // active populated RegionMgr shifted to slot 8 (+0x88)
            (0x100A, 0xA009), // other singleton
        ];
        for (key, cell) in rows {
            entries.extend_from_slice(&key.to_le_bytes());
            entries.extend_from_slice(&cell.to_le_bytes());
        }
        let found = pick_client_region_from_entries(&entries, |cell| match cell {
            0xA002 => Some((0x2002, true, 0)),
            0xA006 => Some((0x2006, false, 0)),
            0xA008 => Some((0x2008, true, 4096)),
            _ => Some((0x2000 + cell, false, 0)),
        });
        assert_eq!(found, Some((0xA008, 0x2008)));
    }

    #[test]
    fn target_damageable_rejects_zero_hp_invulnerable_and_predeath_targets() {
        assert!(is_target_damageable(0, Some(325), false, Some(1.0), false));
        assert!(is_target_damageable(0, None, false, None, false));
        assert!(!is_target_damageable(1, Some(325), false, Some(1.0), false));
        assert!(!is_target_damageable(0, Some(0), false, Some(1.0), false));
        assert!(!is_target_damageable(0, Some(-10), false, Some(1.0), false));
        assert!(!is_target_damageable(0, Some(500), true, Some(1.0), false));
        assert!(!is_target_damageable(0, Some(500), false, Some(0.0), false));
        assert!(!is_target_damageable(0, Some(500), false, Some(1.0), true));
        assert!(is_decoration_damageable(Some(100), 0));
        assert!(!is_decoration_damageable(None, 0));
        assert!(!is_decoration_damageable(Some(0), 0));
        assert!(!is_decoration_damageable(Some(-1), 0));
        assert!(!is_decoration_damageable(Some(100), 1));
    }

    #[test]
    fn allied_faction_filters_tenno_summons_and_keeps_hostile_factions() {
        let tenno = 0x64a6_0000u32;
        let orokin = 0x9b9b_0001u32;
        let tenno_team = 0x7777_0002u32;
        // Same faction as player (Nekros shadows, mind-controlled enemies, specters, companions).
        assert!(is_allied_faction(Some(tenno), Some(tenno), None));
        // Explicit friendly faction names even if player faction is unavailable or differs.
        assert!(is_allied_faction(Some(tenno), None, Some("TENNO")));
        assert!(is_allied_faction(Some(tenno_team), Some(tenno), Some("TENNO_TEAM")));
        assert!(is_allied_faction(Some(tenno_team), None, Some("tenno_ally")));
        // Hostile factions remain valid targets.
        assert!(!is_allied_faction(Some(orokin), Some(tenno), Some("Orokin")));
        assert!(!is_allied_faction(Some(orokin), Some(tenno), Some("Grineer")));
        assert!(!is_allied_faction(Some(orokin), Some(tenno), Some("Corpus")));
        // Missing/zero faction does not falsely suppress targets.
        assert!(!is_allied_faction(None, Some(tenno), None));
        assert!(!is_allied_faction(Some(0), Some(0), None));
    }

    #[test]
    fn resolves_shifted_rip_relative_signatures_in_pe_and_fails_closed_when_unmatched() {
        let shift = 0x1480u64;
        let text_rva = 0x1000u64;
        let rdata_rva = 0x200_0000u64;
        let mut text = vec![0x90u8; 0x6000];
        let mut rdata = vec![0u8; 0x1000];
        rdata[0x20..0x27].copy_from_slice(b"Camera\0");
        let s_cam_rva = rdata_rva + 0x20;
        let mut cur = 0x1480usize;

        let mut place = |prefix: &[u8], target: u64, suffix: &[u8]| {
            let next_rip = text_rva + (cur + prefix.len() + 4) as u64;
            let disp = (target as i64 - next_rip as i64) as i32;
            text[cur..cur + prefix.len()].copy_from_slice(prefix);
            text[cur + prefix.len()..cur + prefix.len() + 4].copy_from_slice(&disp.to_le_bytes());
            text[cur + prefix.len() + 4..cur + prefix.len() + 4 + suffix.len()].copy_from_slice(suffix);
            cur += prefix.len() + 4 + suffix.len() + 0x40;
        };

        // 1. context_handle
        place(
            &[0x48, 0x8B, 0x05],
            CONTEXT_HANDLE_RVA + shift,
            &[0x48, 0x8B, 0x08, 0x48, 0x8B, 0x81, 0x90, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x08],
        );
        // 2. intern_table
        place(
            &[0x4C, 0x8B, 0x15],
            INTERN_TABLE_RVA + shift,
            &[0x41, 0x0F, 0xB7, 0xC0, 0x48, 0x03, 0xC0, 0x49, 0xC1, 0xE8, 0x10, 0x4D, 0x8B, 0x0C, 0xC2, 0x4D, 0x03, 0xC8],
        );
        // 3. client_region_array (singleton store at +0x10 -> resolves -0x10)
        place(
            &[
                0xB9, 0x48, 0x00, 0x00, 0x00, 0x83, 0x05, 0x01, 0x00, 0x00, 0x00, 0x03,
                0xE8, 0x00, 0x00, 0x00, 0x00, 0xB9, 0x30, 0x00, 0x00, 0x00, 0x48, 0x89, 0x00,
                0x48, 0x89, 0x40, 0x08, 0x48, 0x89, 0x40, 0x10, 0x66, 0xC7, 0x40, 0x18, 0x01, 0x01,
                0x48, 0x89, 0x05,
            ],
            CLIENT_REGION_ARRAY_RVA + shift + 0x10,
            &[0x33, 0xC0],
        );
        // 4. Camera registration -> entity_type (parent TypeInfo)
        let emit_lea = |buf: &mut [u8], pos: usize, rex: u8, modrm: u8, target: u64| {
            let disp = (target as i64 - (text_rva + pos as u64 + 7) as i64) as i32;
            buf[pos] = rex;
            buf[pos + 1] = 0x8D;
            buf[pos + 2] = modrm;
            buf[pos + 3..pos + 7].copy_from_slice(&disp.to_le_bytes());
        };
        emit_lea(&mut text, 0x200, 0x48, 0x15, s_cam_rva);
        emit_lea(&mut text, 0x210, 0x48, 0x0D, text_rva + 0x300);
        emit_lea(&mut text, 0x220, 0x4C, 0x0D, ENTITY_TYPE_RVA + shift);
        emit_lea(&mut text, 0x230, 0x48, 0x0D, 0x28B_6BC0 + shift);

        let (resolved, matched) = resolve_rvas_from_text(&text, text_rva);
        assert_eq!(matched, 3);
        assert!(resolved.is_core_verified());
        assert_eq!(resolved.context_handle, CONTEXT_HANDLE_RVA + shift);
        assert_eq!(resolved.intern_table, INTERN_TABLE_RVA + shift);
        assert_eq!(resolved.client_region_array, CLIENT_REGION_ARRAY_RVA + shift);
        assert_eq!(resolved.entity_type, 0);

        // Minimal PE32+ wrapper with `.text` + `.rdata`.
        let text_ptr = 0x400usize;
        let rdata_ptr = text_ptr + text.len();
        let mut pe = vec![0u8; rdata_ptr + rdata.len()];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x86..0x88].copy_from_slice(&2u16.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        let sec = 0x80 + 24 + 0xF0;
        pe[sec..sec + 5].copy_from_slice(b".text");
        pe[sec + 8..sec + 12].copy_from_slice(&(text.len() as u32).to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&(text_rva as u32).to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&(text.len() as u32).to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&(text_ptr as u32).to_le_bytes());
        let sec2 = sec + 40;
        pe[sec2..sec2 + 6].copy_from_slice(b".rdata");
        pe[sec2 + 8..sec2 + 12].copy_from_slice(&(rdata.len() as u32).to_le_bytes());
        pe[sec2 + 12..sec2 + 16].copy_from_slice(&(rdata_rva as u32).to_le_bytes());
        pe[sec2 + 16..sec2 + 20].copy_from_slice(&(rdata.len() as u32).to_le_bytes());
        pe[sec2 + 20..sec2 + 24].copy_from_slice(&(rdata_ptr as u32).to_le_bytes());
        pe[text_ptr..text_ptr + text.len()].copy_from_slice(&text);
        pe[rdata_ptr..rdata_ptr + rdata.len()].copy_from_slice(&rdata);

        let (pe_resolved, pe_matched) = resolve_rvas_from_pe_bytes(&pe);
        assert_eq!(pe_matched, 4);
        assert!(pe_resolved.is_core_verified());
        assert_eq!(pe_resolved.context_handle, CONTEXT_HANDLE_RVA + shift);
        assert_eq!(pe_resolved.intern_table, INTERN_TABLE_RVA + shift);
        assert_eq!(pe_resolved.client_region_array, CLIENT_REGION_ARRAY_RVA + shift);
        assert_eq!(pe_resolved.entity_type, ENTITY_TYPE_RVA + shift);
        // Synthetic PE has no ability/vitals anchors -> both fail closed to default()!
        assert!(!pe_resolved.ability_offsets.is_verified());
        assert!(!pe_resolved.vitals_offsets.is_verified());

        // Strict fail-closed: blank PE must NOT fall back to static_known()!
        let (empty_resolved, empty_matched) = resolve_rvas_from_pe_bytes(&vec![0x90u8; 0x1000]);
        assert_eq!(empty_matched, 0);
        assert_eq!(empty_resolved, RuntimeRvas::default());
        assert!(!empty_resolved.is_core_verified());
    }

    #[test]
    #[ignore]
    fn resolves_all_runtime_rvas_from_real_warframe_exe() {
        let pe = std::fs::read(r"A:\SteamLibrary\steamapps\common\Warframe\Warframe.x64.exe")
            .expect("Warframe.x64.exe must exist locally");
        let (resolved, matched) = resolve_rvas_from_pe_bytes(&pe);
        assert_eq!(matched, 4);
        assert_eq!(resolved, RuntimeRvas::static_known());
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_enemies() {
        let (hwnd, pid) = game_window(None).unwrap();
        let p = Process::open(pid).unwrap();
        let base = p.module_base(pid).unwrap();
        let mut cache = HashMap::new();
        let frame = build_frame(&p, base, &mut cache).unwrap();
        let registry = RwLock::new(Registry { frame: Some(Arc::new(frame)), error: None });
        let snap = tick(&p, base, &RuntimeRvas::static_known(), hwnd, pid, &registry).unwrap();
        println!("player={:?}", snap.player);
        let mut v: Vec<_> = snap.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).collect();
        v.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        for o in v.iter().take(30) {
            println!("d={:.1} dy={:.1} {}", o.distance, o.pos[1] - snap.player[1], o.kind);
        }
    }

    /// Геометрия PhysX: время чтения, число форм и лучи от глаз игрока по кругу и вниз для двух наборов форм —
    /// «видимые» меши (aim::VIEW_BITS) и коллизия движения (без этих битов). Нужна запущенная игра.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_geometry() {
        use crate::geometry::{Geometry, ShapeInfo, FLAG_TRIGGER, FLAG_SCENE_QUERY};
        let (hwnd, pid) = game_window(None).unwrap();
        let p = Process::open(pid).unwrap();
        let base = p.module_base(pid).unwrap();
        let physx = p.module(pid, "PhysX.dll").unwrap();
        let frame = build_frame(&p, base, &mut HashMap::new()).unwrap();
        let registry = RwLock::new(Registry { frame: Some(Arc::new(frame)), error: None });
        let snap = tick(&p, base, &RuntimeRvas::static_known(), hwnd, pid, &registry).unwrap();
        let eye = [snap.player[0], snap.player[1] + crate::aim::HEAD, snap.player[2]];
        let mut cache = HashMap::new();
        let movement = |s: &ShapeInfo| !s.dynamic && s.flags & FLAG_TRIGGER == 0 && s.flags & FLAG_SCENE_QUERY != 0 && s.query[0] & crate::aim::VIEW_BITS == 0;
        for (name, g) in [("view", None), ("movement", Some(movement))] {
            let t = Instant::now();
            let geom = match g { None => Geometry::read(&p, physx, crate::aim::blocks_view, &mut cache), Some(f) => Geometry::read(&p, physx, f, &mut cache) }.unwrap();
            let read = t.elapsed();
            let t = Instant::now();
            let geom2 = Geometry::read(&p, physx, |s: &ShapeInfo| if g.is_none() { crate::aim::blocks_view(s) } else { movement(s) }, &mut cache).unwrap();
            println!("{name}: shapes={} skipped={} read {read:?}, cached re-read {:?}", geom.shapes(), geom.skipped, t.elapsed());
            drop(geom2);
            let down = geom.raycast(eye, [eye[0], eye[1] - 20.0, eye[2]]).map(|t| t * 20.0);
            let up = geom.raycast(eye, [eye[0], eye[1] + 50.0, eye[2]]).map(|t| t * 50.0);
            let t = Instant::now();
            let ring: Vec<String> = (0..24).map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 24.0;
                let b = [eye[0] + 60.0 * a.cos(), eye[1], eye[2] + 60.0 * a.sin()];
                geom.raycast(eye, b).map_or("-".into(), |t| format!("{:.1}", t * 60.0))
            }).collect();
            println!("  floor {down:?} ceiling {up:?} ring(60 m, 15°) [{}] in {:?}", ring.join(" "), t.elapsed());
        }
        let mut w = crate::geometry::StaticWatch::default();
        let t = Instant::now();
        let first = w.changed(&p, physx).unwrap();
        let t1 = t.elapsed();
        let t = Instant::now();
        let second = w.changed(&p, physx).unwrap();
        println!("static watch: first={first} in {t1:?}, again={second} in {:?}", t.elapsed());
        let geom = Geometry::read(&p, physx, crate::aim::blocks_view, &mut cache).unwrap();
        for o in snap.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).take(15) {
            let head = o.head.unwrap_or([o.pos[0], o.pos[1] + crate::aim::HEAD, o.pos[2]]);
            println!("  enemy d={:.1} dy={:.1} geom_visible={} {}", o.distance, o.pos[1] - snap.player[1], !geom.blocked(eye, head), o.kind);
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_dynamic_masks() {
        use crate::geometry::{Geometry, ShapeInfo, FLAG_TRIGGER};
        let pid = std::env::var("WF_PID").ok().and_then(|s| s.parse().ok())
            .unwrap_or_else(|| game_window(None).expect("Warframe window not found").1);
        let p = Process::open(pid).unwrap();
        let physx = p.module(pid, "PhysX.dll").unwrap();
        let mut cache = HashMap::new();
        let dyn_g = Geometry::read(&p, physx, |s: &ShapeInfo| s.dynamic && s.flags & FLAG_TRIGGER == 0, &mut cache).unwrap();
        let mut hist: HashMap<(u32, u8, String), usize> = HashMap::new();
        for info in dyn_g.infos() {
            *hist.entry((info.query[0], info.flags, format!("{:?}", info.kind))).or_default() += 1;
        }
        let mut items: Vec<_> = hist.into_iter().collect();
        items.sort_by(|a, b| b.1.cmp(&a.1));
        println!("pid={pid} total_dynamic_shapes={}", dyn_g.shapes());
        for ((q0, flags, kind), cnt) in items.into_iter().take(25) {
            println!("  count={cnt:4} q0={q0:#010x} flags={flags:#04x} kind={kind}");
        }
    }

    /// Нужна запущенная поддерживаемая игра: `cargo test --release live -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_snapshot() {
        let (hwnd, pid) = game_window(None).unwrap();
        let p = Process::open(pid).unwrap();
        p.verify_build().unwrap();
        let base = p.module_base(pid).unwrap();
        let mut cache = HashMap::new();
        let t = Instant::now();
        let frame = build_frame(&p, base, &mut cache).unwrap();
        println!("capture#1 {:?}: objects={} partial={} names={}", t.elapsed(), frame.objects.len(), frame.partial, frame.names.len());
        let t = Instant::now();
        let frame = build_frame(&p, base, &mut cache).unwrap();
        println!("capture#2 {:?}: objects={} partial={}", t.elapsed(), frame.objects.len(), frame.partial);
        let registry = RwLock::new(Registry { frame: Some(Arc::new(frame)), error: None });
        let t = Instant::now();
        let snap = tick(&p, base, &RuntimeRvas::static_known(), hwnd, pid, &registry).unwrap();
        println!("tick {:?}: objects={} visible={} rect={:?}", t.elapsed(), snap.objects.len(),
                 snap.objects.iter().filter(|o| o.projected.is_some()).count(), snap.rect);
        let door_hints = registry.read().unwrap().frame.as_ref().unwrap().door_hints.clone();
        let boxes: Vec<_> = door_hints.iter().filter_map(|&(a, h)| read_door_box(&p, a, h).ok()).collect();
        println!("door boxes read: {}/{} ; first: {:?}", boxes.len(), door_hints.len(), boxes.first());
    }

    /// Нужна запущенная игра под Proton: `cargo test -p wf_mem --lib live_linux_attach -- --ignored --nocapture`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn live_linux_attach() {
        let (hwnd, pid) = game_window(None).unwrap();
        let p = Process::open(pid).unwrap();
        let (base, size) = p.module_info(pid, "Warframe.x64.exe").unwrap();
        let (digest, path) = p.exe_sha256_and_path().unwrap();
        println!("pid={pid} base={base:#x} size={size:#x} exe={path} sha256={digest} expected_build={}", digest == EXPECTED_SHA256);
        // Независимая проверка: база — минимальный `start` среди отображений с точным именем `Warframe.x64.exe`.
        let maps = std::fs::read_to_string(format!("/proc/{pid}/maps")).unwrap();
        let lowest = crate::sys_proc_linux::parse_maps(&maps).into_iter()
            .filter(|m| m.path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Warframe.x64.exe")))
            .map(|m| m.start)
            .min();
        assert_eq!(Some(base), lowest);
        println!("rect={:?} minimized={} alive={} focused={}", client_rect(hwnd).unwrap(), window_minimized(hwnd).unwrap(),
                 window_alive(hwnd).unwrap(), crate::aim::game_focused(pid));
    }

    #[test]
    fn skeleton_offsets_resolve_from_live_exe_if_installed() {
        assert!(crate::SkeletonOffsets::static_known().is_verified());
        let exe = std::path::Path::new(r"A:\SteamLibrary\steamapps\common\Warframe\Warframe.x64.exe");
        if let Ok(pe) = std::fs::read(exe) {
            let resolved = resolve_skeleton_offsets_from_pe_bytes(&pe)
                .expect("skeleton offsets should resolve from Warframe.x64.exe");
            assert_eq!(resolved, crate::SkeletonOffsets::static_known());
        }
    }
}
#[cfg(test)] #[cfg(windows)] mod tmp_probe { // TEMPPROBE
    use super::*;
    #[test] #[ignore] fn all_types() {
        let (_h, pid) = game_window(None).unwrap(); let p = Process::open(pid).unwrap(); let base = p.module_base(pid).unwrap();
        let mut cache = HashMap::new();
        let _ = capture(&p, base, &mut cache, 0).unwrap();
        let mut v: Vec<String> = cache.values().map(|t| t.names.join(" < ")).collect(); v.sort(); v.dedup();
        std::fs::write(std::env::temp_dir().join("types.txt"), v.join("\n")).unwrap();
        println!("types {}", v.len());
    }
}
