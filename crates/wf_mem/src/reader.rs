//! Только чтение памяти Warframe (без записи и отладки): порт entity_dump / token_overlay / overlay_feed.
//!
//! Потоки: supervisor (поиск окна и переподключение) → watcher (раз в секунду полный снимок реестра,
//! внутри параллельный через Rayon) + быстрый цикл 20 Гц (позиции объектов параллельно, проекция).
//! Смещения верны для сборки с SHA-256 `EXPECTED_SHA256`.

use crate::nav::{LinkBox, LinkKind};
use crate::{names, project, rarity, Name, Object, Shared, Snapshot};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

type R<T> = Result<T, String>;

const EXPECTED_SHA256: &str = "dae100202115919c89440c9ef320f691113ee8dcaf01205cbd180072c35aabdb";
const CONTEXT_HANDLE_RVA: u64 = 0x2798870;
const CONTEXT_VTABLE_RVA: u64 = 0x219CD00;
const REGION_VTABLE_RVA: u64 = 0x21A0A28;
const INTERN_TABLE_RVA: u64 = 0x288E610;
const ENTITY_TYPE_RVA: u64 = 0x28BFB20;
const CAMERA_VTABLE_RVA: u64 = 0x20B8E28;
const MAX_BYTES: u32 = 64 * 1024 * 1024;
const TICK: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeRvas {
    pub context_handle: u64,
    pub context_vtable: u64,
    pub region_vtable: u64,
    pub intern_table: u64,
    pub entity_type: u64,
    pub camera_vtable: u64,
}

impl RuntimeRvas {
    pub const fn static_known() -> Self {
        Self {
            context_handle: CONTEXT_HANDLE_RVA,
            context_vtable: CONTEXT_VTABLE_RVA,
            region_vtable: REGION_VTABLE_RVA,
            intern_table: INTERN_TABLE_RVA,
            entity_type: ENTITY_TYPE_RVA,
            camera_vtable: CAMERA_VTABLE_RVA,
        }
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

const TEXT_SIGNATURES: &[(&[(&str, usize, usize)], fn(&mut RuntimeRvas, u64))] = &[
    (
        &[
            ("48 8B 05 ? ? ? ? 48 85 C0 74 ? 48 8B 08 48 8B 81 90 00 00 00", 3, 7),
            ("48 8B 0D ? ? ? ? 48 85 C9 74 ? 48 8B 09 48 8B 81 90 00 00 00", 3, 7),
        ],
        |r, v| r.context_handle = v,
    ),
    (
        &[
            ("48 8D 05 ? ? ? ? 48 89 01 48 89 ? 90 00 00 00", 3, 7),
            ("48 8D 0D ? ? ? ? 48 39 08 75 ? 48 8B 80 90 00 00 00", 3, 7),
        ],
        |r, v| r.context_vtable = v,
    ),
    (
        &[
            ("48 8D 05 ? ? ? ? 48 89 01 48 89 ? 00 02 00 00", 3, 7),
            ("48 8D 0D ? ? ? ? 48 39 08 75 ? 48 8B 80 00 02 00 00", 3, 7),
        ],
        |r, v| r.region_vtable = v,
    ),
    (
        &[
            ("48 8B 05 ? ? ? ? 8B 49 2C 0F B7 D1 48 C1 E2 04", 3, 7),
            ("8B 41 2C 48 8B 05 ? ? ? ? 0F B7 D0 48 C1 E2 04", 6, 10),
        ],
        |r, v| r.intern_table = v,
    ),
    (
        &[
            ("48 8D 0D ? ? ? ? 48 3B D1 74 ? 48 8B 52 18", 3, 7),
            ("48 8D 05 ? ? ? ? 48 3B D0 74 ? 48 8B 52 18", 3, 7),
        ],
        |r, v| r.entity_type = v,
    ),
    (
        &[
            ("48 8D 05 ? ? ? ? 48 89 01 0F 28 ? F0 04 00 00", 3, 7),
            ("48 8D 0D ? ? ? ? 48 8B 80 08 03 00 00 48 8B 00 48 39 08", 3, 7),
        ],
        |r, v| r.camera_vtable = v,
    ),
];

pub fn resolve_rvas_from_text(text: &[u8], text_rva: u64) -> (RuntimeRvas, usize) {
    resolve_rvas_with_mask(text, text_rva).0
}

fn resolve_rvas_with_mask(text: &[u8], text_rva: u64) -> ((RuntimeRvas, usize), u8) {
    let mut rvas = RuntimeRvas::static_known();
    let mut matched = 0usize;
    let mut mask = 0u8;
    for (idx, &(rules, setter)) in TEXT_SIGNATURES.iter().enumerate() {
        for &(pat, disp_off, insn_len) in rules {
            if let Some(hit) = scan_pattern(text, pat) {
                if let Some(rva) = resolve_rip_rva(text, hit, disp_off, insn_len, text_rva) {
                    setter(&mut rvas, rva);
                    matched += 1;
                    mask |= 1u8 << idx;
                    break;
                }
            }
        }
    }
    ((rvas, matched), mask)
}

fn find_pe_section(pe_header: &[u8], section_name: &[u8]) -> Option<(u64, usize, usize, usize)> {
    if pe_header.len() < 0x100 || &pe_header[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(pe_header[0x3C..0x40].try_into().ok()?) as usize;
    if e_lfanew + 24 > pe_header.len() || &pe_header[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return None;
    }
    let num_sections = u16::from_le_bytes(pe_header[e_lfanew + 6..e_lfanew + 8].try_into().ok()?) as usize;
    let opt_size = u16::from_le_bytes(pe_header[e_lfanew + 20..e_lfanew + 22].try_into().ok()?) as usize;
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
            let raw_size = u32::from_le_bytes(pe_header[off + 16..off + 20].try_into().ok()?) as usize;
            let raw_ptr = u32::from_le_bytes(pe_header[off + 20..off + 24].try_into().ok()?) as usize;
            return Some((va, vsize, raw_ptr, raw_size));
        }
    }
    None
}

pub fn resolve_rvas_from_pe_bytes(pe_bytes: &[u8]) -> (RuntimeRvas, usize) {
    let Some((va, vsize, raw_ptr, raw_size)) = find_pe_section(pe_bytes, b".text") else {
        return (RuntimeRvas::static_known(), 0);
    };
    let span = raw_size.max(vsize).min(pe_bytes.len().saturating_sub(raw_ptr));
    if raw_ptr >= pe_bytes.len() || span == 0 {
        return (RuntimeRvas::static_known(), 0);
    }
    resolve_rvas_from_text(&pe_bytes[raw_ptr..raw_ptr + span], va)
}

fn refine_vtables_from_memory<M: crate::geometry::Memory>(
    mem: &M,
    base: u64,
    module_size: u64,
    rvas: &mut RuntimeRvas,
    matched_mask: u8,
) {
    let read_q = |addr: u64| -> Option<u64> {
        if addr == 0 {
            return None;
        }
        let mut b = [0u8; 8];
        mem.read(addr, &mut b).then(|| u64::from_le_bytes(b))
    };
    let in_mod = |vt: u64| vt > base && vt < base.saturating_add(module_size);

    let Some(ctx_cell) = read_q(base.wrapping_add(rvas.context_handle)).filter(|&c| c != 0) else {
        return;
    };
    let Some(ctx) = read_q(ctx_cell).filter(|&p| p != 0) else {
        return;
    };
    if read_q(ctx.wrapping_add(0x10)) != Some(ctx_cell) {
        return;
    }
    if matched_mask & (1 << 1) == 0 {
        if let Some(vt) = read_q(ctx).filter(|&vt| in_mod(vt)) {
            rvas.context_vtable = vt - base;
        }
    }
    let Some(reg_cell) = read_q(ctx.wrapping_add(0x90)).filter(|&c| c != 0) else {
        return;
    };
    let Some(reg) = read_q(reg_cell).filter(|&p| p != 0) else {
        return;
    };
    if read_q(reg.wrapping_add(0x10)) != Some(reg_cell) {
        return;
    }
    if matched_mask & (1 << 2) == 0 {
        if let Some(vt) = read_q(reg).filter(|&vt| in_mod(vt)) {
            rvas.region_vtable = vt - base;
        }
    }
    if matched_mask & (1 << 5) == 0 {
        if let Some(cam_cell) = read_q(reg.wrapping_add(0x308)).filter(|&c| c != 0) {
            if let Some(cam) = read_q(cam_cell).filter(|&p| p != 0) {
                if read_q(cam.wrapping_add(0x10)) == Some(cam_cell) {
                    if let Some(vt) = read_q(cam).filter(|&vt| in_mod(vt)) {
                        rvas.camera_vtable = vt - base;
                    }
                }
            }
        }
    }
}

#[repr(C)]
struct ModuleEntry {
    size: u32, module_id: u32, pid: u32, glbl: u32, proc_cnt: u32, base: usize, base_size: u32, module: isize,
    name: [u16; 256], path: [u16; 260],
}
#[repr(C)] struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)] struct Point { x: i32, y: i32 }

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
struct Process(isize);
impl Drop for Process { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

impl Process {
    fn open(pid: u32) -> R<Self> {
        let handle = unsafe { OpenProcess(0x0400 | 0x0010, 0, pid) };
        if handle == 0 { Err(format!("Не удалось открыть процесс {pid} (права или игра закрыта)")) } else { Ok(Self(handle)) }
    }

    fn read_into(&self, address: u64, out: &mut [u8]) -> R<()> {
        if address == 0 { return Err("null pointer".into()); }
        let mut got = 0usize;
        let ok = unsafe { ReadProcessMemory(self.0, address as usize, out.as_mut_ptr(), out.len(), &mut got) };
        if ok == 0 || got != out.len() { Err(format!("cannot read {} bytes at {address:#x}", out.len())) } else { Ok(()) }
    }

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

    fn exe_sha256_and_path(&self) -> R<(String, String)> {
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(self.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
            return Err("Не удалось определить exe игры".into());
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let mut file = std::fs::File::open(&path).map_err(|e| format!("Не удалось прочитать {path}: {e}"))?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher).map_err(|e| format!("Ошибка чтения {path}: {e}"))?;
        let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok((digest, path))
    }

    fn resolve_runtime_rvas(&self, pid: u32) -> R<(u64, RuntimeRvas)> {
        let (base, mod_size) = self.module_info(pid, "Warframe.x64.exe")?;
        let (digest, _path) = self.exe_sha256_and_path()?;
        if digest == EXPECTED_SHA256 {
            return Ok((base, RuntimeRvas::static_known()));
        }
        // Hotfix fallback: read-only PE `.text` signature scan + self-referential vtable cross-ref.
        let mut hdr = [0u8; 0x1000];
        let ((mut rvas, matched), mask) = if self.read_into(base, &mut hdr).is_ok() {
            if let Some((va, vsize, _, raw_size)) = find_pe_section(&hdr, b".text") {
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
                resolve_rvas_with_mask(&text, va)
            } else {
                ((RuntimeRvas::static_known(), 0), 0)
            }
        } else {
            ((RuntimeRvas::static_known(), 0), 0)
        };
        refine_vtables_from_memory(self, base, mod_size, &mut rvas, mask);
        match resolve_with(self, base, &rvas) {
            Ok(_) => Ok((base, rvas)),
            Err(err) => Err(format!(
                "Обновлённая сборка игры ({}): сигнатуры .text нашли {matched}/6 RVA; {err}",
                &digest[..12.min(digest.len())]
            )),
        }
    }

    #[cfg(test)]
    fn verify_build(&self) -> R<()> {
        let (digest, _) = self.exe_sha256_and_path()?;
        if digest == EXPECTED_SHA256 { Ok(()) } else { Err(format!("Неподдерживаемая сборка игры: {digest}")) }
    }

    #[cfg(test)]
    fn module_base(&self, pid: u32) -> R<u64> { self.module(pid, "Warframe.x64.exe") }

    fn module(&self, pid: u32, name: &str) -> R<u64> { self.module_info(pid, name).map(|(b, _)| b) }

    fn module_info(&self, pid: u32, name: &str) -> R<(u64, u64)> {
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
}

impl crate::geometry::Memory for Process {
    fn read(&self, addr: u64, out: &mut [u8]) -> bool { self.read_into(addr, out).is_ok() }
}

fn f32_at(b: &[u8], i: usize) -> f32 { f32::from_le_bytes(b[i..i + 4].try_into().unwrap()) }
fn u64_at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
fn finite(v: &[f32]) -> bool { v.iter().all(|x| x.is_finite()) }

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

fn game_window(pid: Option<u32>) -> R<(isize, u32)> {
    let mut found: Vec<(isize, u32)> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut found as *mut _ as isize); }
    found.retain(|(_, owner)| pid.is_none_or(|p| p == *owner));
    match found.as_slice() {
        [one] => Ok(*one),
        _ => Err(format!("Ожидалось одно окно Warframe, найдено {}; укажите --pid", found.len())),
    }
}

// ---------- снимок реестра ----------

struct TypeInfo {
    names: Vec<String>,
    is_entity: bool,
    categories: Vec<String>,
    is_level: bool,
    link: Option<LinkKind>,
    service: bool,
    capability_relevant: bool,
}

/// Базовые классы декораций, являющихся игровыми объектами (контейнеры, коллекционки, бочки, мины, цели).
/// Остальные `Decoration` без игровой категории (интерьер корабля/Додзё, мебель, кастомизация, пропы) — служебные.
const GAMEPLAY_DECO: &[&str] = &[
    "BaseMediumLootCrate", "CollectibleDeco", "LoreFragmentDeco", "GameplayObject",
    "LotusExplodingDecoration", "ExplodingTank", "ProximityMine", "Malfunction",
    "ArachnoidSpawnerDeco", "ThumperLureItem", "VulnerableToTypeDecoration", "BardAmplifierDecoration",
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
/// Объекты пользовательских категорий (`safes`, `caches`, `containers`, `scan`, `syndicate`, `pickups`,
/// `interaction`, `enemies`) служебными не считаются; внутренняя категория `objectives` для маршрутизатора — служебная.
fn service(h: &[String], categories: &[String]) -> bool {
    if categories.iter().any(|c| !matches!(c.as_str(), "objectives" | "exit_pad" | "extraction_unlocked" | "floor_switch" | "door_control")) { return false; }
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
    if has("SyndicateObjectPickup") { c.push("syndicate"); }
    else if has("PickUp") && !has("PickUpAction") { c.push("pickups"); }
    if matches!(name, "PanicButton" | "IntelHackAction") || has("CipherAction") { c.push("interaction"); }
    // Кнопки, терминалы, пульты лифтов/дверей и нажимные плиты на полу (для автоматического открытия преград).
    let low = name.to_ascii_lowercase();
    let is_excluded = low.contains("pickup") || low.contains("ammo") || low.contains("locker")
        || low.contains("crate") || low.contains("zipline") || low.contains("turret") || low.contains("rampart")
        || low.contains("jump") || low.contains("bridge") || low.contains("teleport") || low.contains("mantle")
        || low.contains("markerinfo") || low.contains("lensflare") || low.contains("masterscript") || low.ends_with("deco");
    if !is_excluded {
        let is_floor_switch = low.contains("pressureplate") || low.contains("pressurepad")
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
    // но врагами не являются; вражеский страж LotusRogueSentinelAvatar остаётся врагом.
    let companion = !has("LotusRogueSentinelAvatar") && h.iter().any(|x|
        ["Sentinel", "Kubrow", "Kavat", "Predasite", "Vulpaphyla", "MoaPet", "Kalymos"].iter().any(|k| x.contains(k)));
    if has("LotusNpcAvatar") && !companion && !has("BaseSyndicateAllyAvatar") && !has("MotorcycleAvatar") && !has("Orbiter") && !name.contains("Ally") {
        c.push("enemies");
    }
    c.sort();
    c.into_iter().map(String::from).collect()
}

fn resolve_with(p: &Process, base: u64, rvas: &RuntimeRvas) -> R<(u64, u64, u64)> {
    let cell = p.q(base + rvas.context_handle)?;
    let context = p.q(cell)?;
    if p.q(context)? != base + rvas.context_vtable { return Err("current context is unavailable or has an unexpected vtable".into()); }
    let region = p.q(p.q(context + 0x90)?)?;
    if p.q(region)? != base + rvas.region_vtable { return Err("RegionMgr is unavailable or has an unexpected vtable".into()); }
    Ok((cell, context, region))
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
        if current == base + rvas.entity_type { is_entity = true; }
        let mut d = [0u8; 0x30];
        p.read_into(current, &mut d)?;
        let parent = u64_at(&d, 0x18);
        let id = u32::from_le_bytes(d[0x2C..0x30].try_into().unwrap());
        let address = p.q(table + (id & 0xFFFF) as u64 * 16)? + (id >> 16) as u64;
        // Ограниченное чтение может зайти на нечитаемую страницу; короткие длины сохраняют имена в конце.
        let raw = [256usize, 128, 64, 32, 16].iter().find_map(|&n| p.bytes(address, n).ok())
            .filter(|r| r.contains(&0)).ok_or_else(|| format!("cannot read complete type name at {address:#x}"))?;
        let end = raw.iter().position(|&b| b == 0).unwrap();
        names.push(String::from_utf8_lossy(&raw[..end]).into_owned());
        current = parent;
    }
    let categories = categories(&names[0], &names);
    let is_level = names.iter().any(|n| n == "LevelInfo");
    // Сущности уровня, которые соединяют части навмеша (подтверждено: их триггер-коробки касаются разных частей).
    let link = match names[0].as_str() {
        "DynamicNavmeshBridge" | "FlyBridgeAction" => Some(LinkKind::Bridge),
        "NpcDoorHint" | "LaserDoorHint" => Some(LinkKind::Door),
        "ZarimanBreakableHatchDoorA" => Some(LinkKind::Hatch),
        "JumpAcross" => Some(LinkKind::JumpAcross),
        "JumpDown" => Some(LinkKind::JumpDown),
        "JumpAction" | "WallJumpAction" | "MantleUp" => Some(LinkKind::JumpUp),
        "TeleportAction" => Some(LinkKind::Teleport),
        _ => None,
    };
    let service = service(&names, &categories);
    let capability_relevant = crate::capability_reader::is_capability_or_marker_class(&names);
    Ok(TypeInfo { names, is_entity, categories, is_level, link, service, capability_relevant })
}

struct Obj { address: u64, handle: u64, info: Arc<TypeInfo>, id: i32, position: Option<[f32; 3]> }
struct Capture { objects: Vec<Obj>, errors: usize, stable: bool }
enum Item { Skip, Err, Obj(Obj) }

#[cfg(test)]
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
        if *obj != camera && !info.is_entity && info.categories.is_empty() && !info.is_level && info.link.is_none() && !info.capability_relevant { return Item::Skip; }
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
    levels: Vec<(u64, u64)>, // (адрес, дескриптор) LevelInfo: у каждого свой навмеш
    links: Vec<(u64, u64, LinkKind)>, // сущности-связи уровня: мосты, двери, люки, прыжки
}
#[derive(Default)]
struct Registry { frame: Option<Arc<Frame>>, error: Option<String> }

fn describe(name: &str, hierarchy: &[&String]) -> Name {
    let find = |n: &str| names::NAMES.iter().find(|(k, _)| *k == n).map(|(_, v)| *v);
    if let Some(label) = find(name) {
        let kind = if names::PUBLIC_INFERRED.contains(&name) { "inferred" } else { "description" };
        return Name { name_ru: label.into(), kind: kind.into() };
    }
    for parent in hierarchy {
        // Общие корни ничего не говорят о роли объекта.
        if parent.as_str() != name && !matches!(parent.as_str(), "Entity" | "BaseEntity" | "Object") {
            if let Some(label) = find(parent) { return Name { name_ru: label.into(), kind: "category".into() }; }
        }
    }
    Name { name_ru: "Неизвестный объект".into(), kind: "unknown".into() }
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
    let Ok(ic) = p.q(avatar + 0x8E8).and_then(|h| p.q(h)) else {
        return Vec::new();
    };
    let Ok(suit) = p.q(ic + 0xD00).and_then(|h| p.q(h)) else {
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
    let camera = p.q(p.q(region + 0x308)?)?;
    if p.q(camera)? != base + rvas.camera_vtable { return Err("Camera vtable does not match".into()); }
    let cap = capture_with(p, base, rvas, cache, camera)?;
    let cameras: Vec<&Obj> = cap.objects.iter().filter(|o| o.address == camera).collect();
    let camera_pos = match cameras.as_slice() {
        [c] if c.position.is_some() => c.position.unwrap(),
        _ => return Err("Current camera was not found in the registry snapshot".into()),
    };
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
        pos, kind: o.info.names[0].clone(), hierarchy: o.info.names.clone(), categories: o.info.categories.clone(),
        projected: None, distance: (0..3).map(|i| (pos[i] - me[i]).powi(2)).sum::<f32>().sqrt(),
        rarity: rarity(&o.info.names[0]), head: None, service: o.info.service })).collect();
    let levels = cap.objects.iter().filter(|o| o.info.is_level).map(|o| (o.address, o.handle)).collect();
    let links = cap.objects.iter().filter_map(|o| o.info.link.map(|k| (o.address, o.handle, k))).collect();
    let avatars = cap.objects.iter()
        .filter(|o| o.id >= 0 && o.position.is_some() && o.info.names.iter().any(|n| n == "TennoAvatar"))
        .map(|o| (o.address, o.handle, is_op(o)))
        .collect();
    Ok(Frame { camera, camera_handle: cameras[0].handle, player: player.address, player_handle: player.handle,
               in_operator, avatars, suit_hierarchy,
               names: Arc::new(snapshot_names(&objects)), objects, catalog: Arc::new(catalog), captured: Instant::now(),
               partial: cap.errors > 0 || !cap.stable, levels, links })
}

fn sleep_unless(stop: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end { std::thread::sleep(TICK); }
}

const MESH_VTABLE_RVA: u64 = 0x20F5230;
const MESH_TYPE_RVA: u64 = 0x28C3C50;
const LEVEL_MESH_HANDLE: usize = 0x4D8;
const MAX_ARRAY_BYTES: u32 = 16 * 1024 * 1024;

/// Массив из заголовка навмеша: (указатель u64, размер u32, ёмкость u32).
fn mesh_array(p: &Process, head: &[u8], off: usize, stride: u32) -> R<Vec<u8>> {
    let size = u32::from_le_bytes(head[off + 8..off + 12].try_into().unwrap());
    let cap = u32::from_le_bytes(head[off + 12..off + 16].try_into().unwrap());
    if size == 0 || size > cap || size > MAX_ARRAY_BYTES || size % stride != 0 { return Err(format!("invalid mesh array at +{off:#x}")); }
    p.bytes(u64_at(head, off), size as usize)
}

/// Заголовок NavMeshRuntime уровня с проверкой vtable и типа: (адрес меша, заголовок, матрица уровня).
fn mesh_head(p: &Process, base: u64, address: u64, handle: u64) -> R<(u64, Vec<u8>, [f32; 16])> {
    if p.q(handle)? != address { return Err("level handle changed".into()); }
    let data = p.bytes(address, LEVEL_MESH_HANDLE + 8)?;
    let mesh_handle = u64_at(&data, LEVEL_MESH_HANDLE);
    let mesh = p.q(mesh_handle)?;
    let head = p.bytes(mesh, 0x120)?;
    if u64_at(&head, 0) != base + MESH_VTABLE_RVA || u64_at(&head, 8) != base + MESH_TYPE_RVA || u64_at(&head, 16) != mesh_handle {
        return Err("candidate is not a validated NavMeshRuntime".into());
    }
    let m: [f32; 16] = std::array::from_fn(|i| f32_at(&data, 0xA0 + i * 4));
    if !m.iter().all(|x| x.is_finite() && x.abs() < 1e6) { return Err("invalid level transform".into()); }
    Ok((mesh, head, m))
}

fn read_mesh(p: &Process, head: &[u8], m: &[f32; 16]) -> R<(crate::nav::RawMesh, crate::cache::TilePlacement)> {
    let vb = mesh_array(p, head, 0x38, 12)?;
    let eb = mesh_array(p, head, 0x48, 10)?;
    let tile_id = crate::cache::hash_local_tile(&vb, &eb);
    // shortcut: disk tile cache disabled, re-enable once 3D orientation stabilizes
    let local_verts: Vec<[f32; 3]> = vb.chunks_exact(12).map(|c| {
        [f32_at(c, 0), f32_at(c, 4), f32_at(c, 8)]
    }).collect();
    if !local_verts.iter().all(|v| finite(v) && v.iter().all(|x| x.abs() < 1e6)) {
        return Err("invalid mesh vertex".into());
    }
    let edges: Vec<[u16; 4]> = eb.chunks_exact(10).map(|c| {
        let w = |i: usize| u16::from_le_bytes([c[i], c[i + 1]]);
        [w(0), w(2), w(4), w(6)]
    }).collect();
    let local = crate::nav::RawMesh { verts: local_verts, edges };
    let (mut world_lo, mut world_hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    let verts: Vec<[f32; 3]> = local.verts.iter().map(|&lv| {
        let w = crate::cache::mul_row_mat4(m, lv);
        for k in 0..3 {
            world_lo[k] = world_lo[k].min(w[k]);
            world_hi[k] = world_hi[k].max(w[k]);
        }
        w
    }).collect();
    if !verts.iter().all(|v| finite(v) && v.iter().all(|x| x.abs() < 1e6)) {
        return Err("invalid world mesh vertex".into());
    }
    let inv_matrix = crate::cache::invert_affine_mat4(m).unwrap_or([
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);
    let placement = crate::cache::TilePlacement {
        tile_id,
        matrix: *m,
        inv_matrix,
        world_lo,
        world_hi,
        verts_n: verts.len() as u32,
        edges_n: local.edges.len() as u32,
    };
    Ok((crate::nav::RawMesh { verts, edges: local.edges }, placement))
}

/// Коробка триггера сущности-связи: границы в мировых координатах по смещениям +0x100 (min) и +0x110 (max).
fn read_link_box(p: &Process, address: u64, handle: u64, kind: LinkKind) -> R<LinkBox> {
    if p.q(handle)? != address { return Err("link handle changed".into()); }
    let b = p.bytes(address + 0x100, 28)?; // min на +0x100 (12 байт), 4 байта выравнивания, max на +0x110
    let lo: [f32; 3] = std::array::from_fn(|i| f32_at(&b, i * 4));
    let hi: [f32; 3] = std::array::from_fn(|i| f32_at(&b, 16 + i * 4));
    let sane = lo.iter().chain(&hi).all(|v| v.is_finite() && v.abs() < 5000.0) && (0..3).all(|i| lo[i] <= hi[i]);
    if sane { Ok(LinkBox { kind, lo, hi }) } else { Err("invalid link box".into()) }
}

/// Навмеш уровня статичен: массивы перечитываются, если изменился набор комнат, связей или загрузилась коллизия PhysX.
fn refresh_nav(p: &Process, base: u64, levels: &[(u64, u64)], links: &[(u64, u64, LinkKind)],
               coll: Option<&crate::geometry::Geometry>, key: &mut Vec<[u64; 4]>) {
    let mut heads: Vec<_> = levels.iter().filter_map(|&(a, h)| mesh_head(p, base, a, h).ok().map(|x| (a, x))).collect();
    heads.sort_by_key(|h| h.0);
    heads.dedup_by_key(|h| h.0);
    // Ключуем `refresh_nav` только по статическим комнатам (`LevelInfo`) и факту загрузки PhysX (`coll_ready`: 0 -> 1).
    // Потоковые сущности-связи (`links`) читаются при сборке, но не триггерят повторные пересборки `Nav` в ходе миссии.
    let mut new_key: Vec<[u64; 4]> = heads.iter().map(|(a, (mesh, head, _))| [*a, *mesh,
        u32::from_le_bytes(head[0x40..0x44].try_into().unwrap()) as u64, u32::from_le_bytes(head[0x50..0x54].try_into().unwrap()) as u64]).collect();
    let coll_ready = coll.is_some_and(|c| c.shapes() > 100) as u64;
    new_key.push([u64::MAX, 0, 0, coll_ready]);
    if new_key == *key { return; }
    // Защита от транзиентных пропусков 1–2 комнат при `ReadProcessMemory` внутри той же миссии:
    // если PhysX уже загружен и >= 80% комнат совпадают по адресу с текущим `key`, не перестраиваем `Nav`.
    if coll_ready == 1 && key.last().is_some_and(|k| k[0] == u64::MAX && k[3] == 1) && key.len() >= 3 && new_key.len() >= 3 {
        let prev_addrs: HashSet<u64> = key.iter().filter(|k| k[0] != u64::MAX).map(|k| k[0]).collect();
        let cur_n = new_key.len() - 1;
        let overlap = new_key.iter().filter(|k| k[0] != u64::MAX && prev_addrs.contains(&k[0])).count();
        if overlap * 5 >= cur_n.max(prev_addrs.len()) * 4 {
            return;
        }
    }
    let boxes: Vec<LinkBox> = links.iter().filter_map(|&(a, h, k)| read_link_box(p, a, h, k).ok()).collect();
    let loaded: Vec<_> = heads.par_iter().filter_map(|(_, (_, head, m))| read_mesh(p, head, m).ok()).collect();
    if loaded.is_empty() { return; }
    let (raws, placements): (Vec<_>, Vec<_>) = loaded.into_iter().unzip();
    *key = new_key;
    crate::cache::set_active_tiles(placements.clone());
    let warm_surfaces = if let Some(coll_arc) = crate::router::COLLISION.read().unwrap().clone() {
        let local_verts: Vec<Vec<[f32; 3]>> = raws.iter().zip(placements.iter())
            .map(|(raw, tp)| raw.verts.iter().step_by(3).map(|&v| tp.world_to_local(v)).collect())
            .collect();
        crate::cache::build_world_clearance(placements.clone(), local_verts.clone(), coll_arc.clone(), |wc| {
            *crate::router::CLEARANCE.write().unwrap() = Some(wc);
        });
        let raws_bg = raws.clone();
        let boxes_bg = boxes.clone();
        let coll_bg = coll_arc.clone();
        crate::cache::build_world_surfaces(placements, local_verts, coll_arc, move |all_surfaces| {
            let upgraded = Arc::new(crate::nav::Nav::build_linked_geom_surfaces(&raws_bg, &boxes_bg, Some(&coll_bg), &all_surfaces));
            *crate::router::NAV.write().unwrap() = Some(upgraded);
            crate::router::notify_dirty();
        })
    } else {
        Vec::new()
    };
    *crate::router::NAV.write().unwrap() = Some(Arc::new(crate::nav::Nav::build_linked_geom_surfaces(&raws, &boxes, coll, &warm_surfaces)));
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

/// Геометрия уровня из PhysX: `GEOM` для видимости наводки (`VIEW_BITS`) и `COLLISION` для паркура и связей навмеша.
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
    let mut nav_key = Vec::new();
    let (mut physx, mut geom_watch, mut meshes) = (None, crate::geometry::StaticWatch::default(), HashMap::new());
    while !stop.load(Ordering::Relaxed) {
        let result = build_frame_with(p, base, rvas, &mut cache);
        let mut found = None;
        let mut r = registry.write().unwrap();
        match result {
            Ok(frame) => { found = Some((frame.levels.clone(), frame.links.clone())); r.frame = Some(Arc::new(frame)); r.error = None; }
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
                let door_boxes: Vec<([f32; 3], [f32; 3])> = found.as_ref().map_or_else(Vec::new, |(_, links)| {
                    links.iter()
                        .filter(|&&(_, _, k)| k == LinkKind::Door)
                        .filter_map(|&(a, h, k)| read_link_box(p, a, h, k).ok())
                        .map(|lb| (lb.lo, lb.hi))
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
        if let Some((levels, links)) = found {
            let coll = crate::router::COLLISION.read().unwrap().clone();
            refresh_nav(p, base, &levels, &links, coll.as_deref(), &mut nav_key);
        }
        sleep_unless(stop, Duration::from_secs(1));
    }
}

/// Бит флагов в заголовке объекта (+0x24): у игрока, оператора и живых врагов он есть, а у неактивных врагов-заготовок
/// нет. Заготовки стоят на месте, в игре не видны, но наследуют LotusNpcAvatar (проверено на живой игре: 4 из 17
/// врагов с флагами 0x08120000 против 0x081A0000/0x091A0000). Такие враги пропускаются каждый тик: флаг может появиться позже.
const ACTIVE_FLAG: u32 = 0x80000;
const HEAD_OFFSET: u64 = 0x4B0;
/// Байт смерти: бит 0 встаёт в момент убийства (до падения тела); ACTIVE_FLAG снимается только через 1–3 с.
/// Проверено на живой игре: 4 из 6 убийств — бит раньше падения головы на 0,5–1,5 с, у живых 1 ложный замер из 1009.
const DEAD_OFFSET: u64 = 0x518;

#[derive(Default)]
struct AvatarTracker {
    active_addr: u64,
    prev_pos: HashMap<u64, [f32; 3]>,
    last_moved: HashMap<u64, Instant>,
}

static AVATAR_TRACKER: OnceLock<Mutex<AvatarTracker>> = OnceLock::new();

fn tick(p: &Process, hwnd: isize, pid: u32, registry: &RwLock<Registry>) -> R<Snapshot> {
    let (frame, watch_error) = { let r = registry.read().unwrap(); (r.frame.clone(), r.error.clone()) };
    let frame = frame.filter(|f| f.captured.elapsed() <= Duration::from_secs(5))
        .ok_or_else(|| watch_error.clone().unwrap_or_else(|| "Поиск объектов…".into()))?;
    if p.q(frame.camera_handle)? != frame.camera || p.q(frame.player_handle)? != frame.player {
        return Err("Camera or player changed; refreshing".into());
    }
    let (mut rect, mut origin) = (Rect { left: 0, top: 0, right: 0, bottom: 0 }, Point { x: 0, y: 0 });
    if unsafe { GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 } {
        return Err("Не удалось получить размер окна игры".into());
    }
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
                            .is_some_and(|t| now.duration_since(*t) <= Duration::from_millis(300));
                        live_av.push((addr, pos, is_op, recently_moved));
                    }
                }
                // В Warframe скрытый Оператор (пока активен Варфрейм) привязан точно к
                // `(wf.x, wf.y + 1.50, wf.z)` и движется вместе с Варфреймом; исключаем его
                // детерминированно, чтобы `[5]` выход и стены никогда не зацикливали `in_operator`.
                let is_tucked_op = |pos: [f32; 3], is_op: bool| -> bool {
                    is_op && live_av.iter().any(|&(_, wp, w_op, _)| {
                        !w_op
                            && (pos[0] - wp[0]).hypot(pos[2] - wp[2]) < 0.90
                            && (pos[1] - wp[1]) > 0.95
                            && (pos[1] - wp[1]) < 2.25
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
                    let move_bonus = if moved_cnt == 1 && recently_moved { -3.0 } else { 0.0 };
                    let hyst_bonus = if tr.active_addr == addr { -0.5 } else { 0.0 };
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
    // Каждый тик читаем только то, что рисуется, наводится или идёт в маршрут: сущностей на миссии десятки тысяч.
    let sel = crate::router::SELECTION.lock().unwrap().clone();
    let live = |e: &&Entry| !e.info.categories.is_empty() || sel.as_ref().is_some_and(|s|
        s.exact.contains(&e.info.names[0]) || e.info.names.iter().any(|n| s.hierarchy.contains(n)));
    let objects: Vec<Object> = frame.objects.par_iter().filter(live).filter_map(|e| {
        if p.q(e.handle).ok()? != e.address { return None; }
        let enemy = e.info.categories.iter().any(|c| c == "enemies");
        let need_active = enemy || e.info.categories.iter().any(|c| c == "objectives" || c == "extraction_unlocked");
        if need_active {
            let mut flags = [0u8; 4];
            p.read_into(e.address + 0x24, &mut flags).ok()?;
            if u32::from_le_bytes(flags) & ACTIVE_FLAG == 0 { return None; }
        }
        if enemy {
            let mut dead = [0u8; 1];
            p.read_into(e.address + DEAD_OFFSET, &mut dead).ok()?;
            if dead[0] & 1 != 0 { return None; }
        }
        let pos = p.pos(e.address + 0x70).ok()?;
        if !finite(&pos) { return None; }
        // Голова (+0x4B0, вектор x,y,z,1 в мире): у рядовых Гринир на 1,8–1,9 м над ступнями, у командира 2,0, у игрока ровно 1,6;
        // следует за анимацией. Отбрасываем, если точка не над персонажем (другой тип NPC с иной раскладкой).
        let head = enemy.then(|| p.pos(e.address + HEAD_OFFSET).ok()).flatten()
            .filter(|h| finite(h) && (0.3..4.0).contains(&(h[1] - pos[1])) && (h[0] - pos[0]).hypot(h[2] - pos[2]) < 1.5);
        let distance = (0..3).map(|i| (pos[i] - player[i]).powi(2)).sum::<f32>().sqrt();
        Some(Object { pos, kind: e.info.names[0].clone(), hierarchy: e.info.names.clone(),
                      categories: e.info.categories.clone(), projected: project(&matrix, &pos),
                      distance, rarity: rarity(&e.info.names[0]), head, service: e.info.service })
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
                pos,
                kind: e.info.names[0].clone(),
                hierarchy: e.info.names.clone(),
                categories: e.info.categories.clone(),
                projected: None,
                distance,
                rarity: rarity(&e.info.names[0]),
                head: None,
                service: e.info.service,
            })
        })
        .collect();
    let energy = crate::LIVE_VITALS.read().unwrap().energy.unwrap_or(150.0);
    let live_cap = crate::capability_reader::sense_capabilities_with_suit(
        &cap_objects,
        &frame.suit_hierarchy,
        player,
        in_operator,
        energy,
    );
    let live_markers = crate::capability_reader::sense_interactive_markers(&cap_objects, player);
    crate::capability_reader::publish_live_capabilities(live_cap, live_markers);
    let live_hud_wp = crate::hud_waypoint::extract_hud_waypoint_from_objects(&objects, player, Instant::now());
    crate::hud_waypoint::publish_live_hud_waypoint(live_hud_wp);
    Ok(Snapshot { pid, rect: [origin.x, origin.y, rect.right, rect.bottom], objects: Arc::new(objects),
                  catalog: frame.catalog.clone(), names: frame.names.clone(), partial: frame.partial || watch_error.is_some(),
                  hidden: unsafe { IsIconic(hwnd) != 0 }, updated: Instant::now(),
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
            *crate::LIVE_PLAYER.write().unwrap() = None;
            crate::hud_waypoint::publish_live_hud_waypoint(None);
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
            // Быстрый поток: матрица камеры (64 байта) и позиция игрока (12 байт), ~500–1000 Гц.
            s.spawn(|| {
                let mut fill = EyeFill::default();
                while !stop.load(Ordering::Relaxed) {
                    let addrs = shared.read().unwrap().snapshot.as_ref().map(|s| (s.camera, s.avatar, s.player));
                    if let Some((camera, avatar, snap_player)) = addrs {
                        // Если быстрое чтение позиции не удалось — берём позицию последнего тика, чтобы не застыть.
                        let player = process.pos(avatar + 0x70).ok().filter(|v| finite(v)).or(Some(snap_player));
                        let matrix = process.bytes(camera + 0x4F0, 64).ok()
                            .map(|raw| std::array::from_fn::<f32, 16, _>(|i| f32_at(&raw, i * 4)))
                            .filter(|m| finite(m));
                        if let Some(m) = matrix { *crate::LIVE.write().unwrap() = Some(m); }
                        if let Some(p) = player {
                            let p = matrix.map_or(p, |m| fill.filter(p, &m, Instant::now()));
                            *crate::LIVE_PLAYER.write().unwrap() = Some(p);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            while unsafe { IsWindow(hwnd) } != 0 {
                let started = Instant::now();
                let res = tick(&process, hwnd, pid, &registry);
                if let Ok(ref snap) = res {
                    // Stage 3A: подтверждённые цепочки (HP, щит, энергия, reserve_ammo); экспериментальные
                    // поля (ammo_in_clip, channel slot, TennoAvatar+0x518) выключены до живой проверки.
                    let (v, w) = crate::vitals::read_vitals_and_weapon(&process, base, snap.avatar, None, false);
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
        // Маркер цели остаётся в внутренней категории `objectives` для маршрутизатора, но в списке считается служебным.
        let mark = h(&["CaptureTargetObjectiveMarker", "AttackMarkerInfo", "ObjectiveMarkerInfo", "MarkerInfo", "BaseMarkerInfo", "Entity"]);
        assert_eq!(categories(&mark[0], &mark), ["objectives"]);
        assert!(service(&mark, &categories(&mark[0], &mark)));
    }

    #[test]
    fn resolves_shifted_rip_relative_signatures_in_text_section() {
        let shift = 0x1480u64;
        let text_rva = 0x1000u64;
        let mut text = vec![0x90u8; 0x6000];
        let mut cur = 0x1480usize;

        let mut place = |prefix: &[u8], target: u64, suffix: &[u8]| {
            let next_rip = text_rva + (cur + prefix.len() + 4) as u64;
            let disp = (target as i64 - next_rip as i64) as i32;
            text[cur..cur + prefix.len()].copy_from_slice(prefix);
            text[cur + prefix.len()..cur + prefix.len() + 4].copy_from_slice(&disp.to_le_bytes());
            text[cur + prefix.len() + 4..cur + prefix.len() + 4 + suffix.len()].copy_from_slice(suffix);
            cur += prefix.len() + 4 + suffix.len() + 0x40;
        };

        place(&[0x48, 0x8B, 0x05], CONTEXT_HANDLE_RVA + shift, &[0x48, 0x85, 0xC0, 0x74, 0x0C, 0x48, 0x8B, 0x08, 0x48, 0x8B, 0x81, 0x90, 0x00, 0x00, 0x00]);
        place(&[0x48, 0x8D, 0x05], CONTEXT_VTABLE_RVA + shift, &[0x48, 0x89, 0x01, 0x48, 0x89, 0x91, 0x90, 0x00, 0x00, 0x00]);
        place(&[0x48, 0x8D, 0x05], REGION_VTABLE_RVA + shift, &[0x48, 0x89, 0x01, 0x48, 0x89, 0x91, 0x00, 0x02, 0x00, 0x00]);
        place(&[0x48, 0x8B, 0x05], INTERN_TABLE_RVA + shift, &[0x8B, 0x49, 0x2C, 0x0F, 0xB7, 0xD1, 0x48, 0xC1, 0xE2, 0x04]);
        place(&[0x48, 0x8D, 0x0D], ENTITY_TYPE_RVA + shift, &[0x48, 0x3B, 0xD1, 0x74, 0x08, 0x48, 0x8B, 0x52, 0x18]);
        place(&[0x48, 0x8D, 0x0D], CAMERA_VTABLE_RVA + shift, &[0x48, 0x8B, 0x80, 0x08, 0x03, 0x00, 0x00, 0x48, 0x8B, 0x00, 0x48, 0x39, 0x08]);

        let (resolved, matched) = resolve_rvas_from_text(&text, text_rva);
        assert_eq!(matched, 6);
        assert_eq!(resolved.context_handle, CONTEXT_HANDLE_RVA + shift);
        assert_eq!(resolved.context_vtable, CONTEXT_VTABLE_RVA + shift);
        assert_eq!(resolved.region_vtable, REGION_VTABLE_RVA + shift);
        assert_eq!(resolved.intern_table, INTERN_TABLE_RVA + shift);
        assert_eq!(resolved.entity_type, ENTITY_TYPE_RVA + shift);
        assert_eq!(resolved.camera_vtable, CAMERA_VTABLE_RVA + shift);

        // Minimal PE32+ wrapper with `.text` at raw offset 0x200 and VA 0x1000.
        let mut pe = vec![0u8; 0x200 + text.len()];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes()); // NumberOfSections = 1
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes()); // SizeOfOptionalHeader
        let sec = 0x80 + 24 + 0xF0;
        pe[sec..sec + 5].copy_from_slice(b".text");
        pe[sec + 8..sec + 12].copy_from_slice(&(text.len() as u32).to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&(text_rva as u32).to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&(text.len() as u32).to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        pe[0x200..].copy_from_slice(&text);

        let (pe_resolved, pe_matched) = resolve_rvas_from_pe_bytes(&pe);
        assert_eq!(pe_matched, 6);
        assert_eq!(pe_resolved, resolved);
    }

    #[test]
    fn refines_vtables_via_self_handle_cross_ref_when_unmatched() {
        struct MapMem(HashMap<u64, u8>);
        impl MapMem {
            fn put_u64(&mut self, addr: u64, val: u64) {
                for (i, b) in val.to_le_bytes().into_iter().enumerate() {
                    self.0.insert(addr + i as u64, b);
                }
            }
        }
        impl crate::geometry::Memory for MapMem {
            fn read(&self, addr: u64, out: &mut [u8]) -> bool {
                for (i, slot) in out.iter_mut().enumerate() {
                    let Some(&b) = self.0.get(&(addr + i as u64)) else { return false };
                    *slot = b;
                }
                true
            }
        }

        let base = 0x1_4000_0000u64;
        let mod_size = 0x0400_0000u64;
        let mut rvas = RuntimeRvas::static_known();
        rvas.context_handle = 0x279_9CF0;
        let (ctx_cell, ctx) = (0x200_0000_1000u64, 0x200_0000_2000u64);
        let (reg_cell, reg) = (0x200_0000_1010u64, 0x200_0000_3000u64);
        let (cam_cell, cam) = (0x200_0000_1020u64, 0x200_0000_4000u64);

        let mut mem = MapMem(HashMap::new());
        mem.put_u64(base + rvas.context_handle, ctx_cell);
        mem.put_u64(ctx_cell, ctx);
        mem.put_u64(ctx, base + 0x219_E180);
        mem.put_u64(ctx + 0x10, ctx_cell);
        mem.put_u64(ctx + 0x90, reg_cell);
        mem.put_u64(reg_cell, reg);
        mem.put_u64(reg, base + 0x21A_1EA8);
        mem.put_u64(reg + 0x10, reg_cell);
        mem.put_u64(reg + 0x308, cam_cell);
        mem.put_u64(cam_cell, cam);
        mem.put_u64(cam, base + 0x20B_A2A8);
        mem.put_u64(cam + 0x10, cam_cell);

        refine_vtables_from_memory(&mem, base, mod_size, &mut rvas, 1 << 0);
        assert_eq!(rvas.context_vtable, 0x219_E180);
        assert_eq!(rvas.region_vtable, 0x21A_1EA8);
        assert_eq!(rvas.camera_vtable, 0x20B_A2A8);
    }

    #[test]
    #[ignore]
    fn live_enemies() {
        let (hwnd, pid) = game_window(None).unwrap();
        let p = Process::open(pid).unwrap();
        let base = p.module_base(pid).unwrap();
        let mut cache = HashMap::new();
        let frame = build_frame(&p, base, &mut cache).unwrap();
        let registry = RwLock::new(Registry { frame: Some(Arc::new(frame)), error: None });
        let snap = tick(&p, hwnd, pid, &registry).unwrap();
        println!("player={:?}", snap.player);
        {
            let (levels, links) = { let r = registry.read().unwrap(); let f = r.frame.as_ref().unwrap(); (f.levels.clone(), f.links.clone()) };
            refresh_nav(&p, base, &levels, &links, None, &mut Vec::new());
            let nav = crate::router::NAV.read().unwrap().clone().unwrap();
            let t0 = nav.locate_player(snap.player).unwrap();
            let t = Instant::now();
            for _ in 0..20 { std::hint::black_box(nav.search(t0, snap.player)); }
            println!("search x20: {:?} per call: {:?}, triangles={}", t.elapsed(), t.elapsed() / 20, nav.triangles());
        }
        let mut v: Vec<_> = snap.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).collect();
        v.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        for o in v.iter().take(30) {
            let nav = crate::router::NAV.read().unwrap().clone().unwrap();
            println!("d={:.1} dy={:.1} visible={} {}", o.distance, o.pos[1] - snap.player[1], nav.visible([snap.player[0], snap.player[1] + crate::aim::HEAD, snap.player[2]], o.head.unwrap_or([o.pos[0], o.pos[1] + crate::aim::HEAD, o.pos[2]])), o.kind);
        }
    }

    /// Геометрия PhysX: время чтения, число форм и лучи от глаз игрока по кругу и вниз для двух наборов форм —
    /// «видимые» меши (aim::VIEW_BITS) и коллизия движения (без этих битов). Нужна запущенная игра.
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
        let snap = tick(&p, hwnd, pid, &registry).unwrap();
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
        let nav = crate::router::NAV.read().unwrap().clone();
        for o in snap.objects.iter().filter(|o| o.categories.iter().any(|c| c == "enemies")).take(15) {
            let head = o.head.unwrap_or([o.pos[0], o.pos[1] + crate::aim::HEAD, o.pos[2]]);
            println!("  enemy d={:.1} dy={:.1} geom_visible={} nav_visible={:?} {}", o.distance, o.pos[1] - snap.player[1], !geom.blocked(eye, head), nav.as_ref().map(|n| n.visible(eye, head)), o.kind);
        }
    }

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
        let snap = tick(&p, hwnd, pid, &registry).unwrap();
        println!("tick {:?}: objects={} visible={} rect={:?}", t.elapsed(), snap.objects.len(),
                 snap.objects.iter().filter(|o| o.projected.is_some()).count(), snap.rect);
        // Радар по матрице камеры должен согласоваться с экранной проекцией игры.
        let basis = crate::route::radar_basis(&snap.matrix).expect("camera basis");
        let (mut ok, mut total) = (0, 0);
        for o in snap.objects.iter().filter(|o| o.projected.is_some()) {
            let [sx, _] = o.projected.unwrap();
            let r = crate::route::to_radar(basis, o.pos[0] - snap.player[0], o.pos[2] - snap.player[2]);
            total += 1;
            if r[1] > 0.0 && (sx - 0.5).abs() < 0.05 || (r[0] > 0.0) == (sx > 0.5) && r[1] > 0.0 { ok += 1; }
            println!("  screen x={sx:.2} radar=({:.1},{:.1})", r[0], r[1]);
        }
        println!("radar/projection agreement: {ok}/{total}");
        assert!(total - ok <= 1 + total / 30, "radar basis disagrees with projection"); // total == 0 допустим: в хабе объектов нет

        // Навмеш: чтение из игры, покрытие точек, полный маршрут.
        let (levels, links) = { let r = registry.read().unwrap(); let f = r.frame.as_ref().unwrap(); (f.levels.clone(), f.links.clone()) };
        {
            let boxes: Vec<_> = links.iter().filter_map(|&(a, h, k)| read_link_box(&p, a, h, k).ok()).collect();
            println!("link boxes read: {}/{} ; first: {:?}", boxes.len(), links.len(), boxes.first());
            let mut by_kind = std::collections::BTreeMap::new();
            for (_, _, k) in &links { *by_kind.entry(format!("{k:?}")).or_insert(0) += 1; }
            println!("by kind: {by_kind:?}");
        }
        let t = Instant::now();
        refresh_nav(&p, base, &levels, &links, None, &mut Vec::new());
        let nav = crate::router::NAV.read().unwrap().clone().expect("navmesh was not built");
        println!("navmesh: levels={} triangles={} gap_links={} level_links={} drop_links={} (from {} entities) built in {:?}", levels.len(), nav.triangles(), nav.links, nav.entity_links, nav.drop_links, links.len(), t.elapsed());
        let on = snap.objects.iter().filter(|o| nav.locate(o.pos).is_some()).count();
        println!("player {:?} nearest triangle (dxz, dy, inside): {:?}", snap.player, nav.nearest_debug(snap.player));
        println!("objects snapped to navmesh: {on}/{} ; player on navmesh: {}", snap.objects.len(), nav.locate(snap.player).is_some());
        {
            let pc = nav.locate_player(snap.player).map(|t| nav.component(t));
            let mut rows: Vec<String> = Vec::new();
            for o in snap.objects.iter() {
                match nav.locate(o.pos) {
                    None => rows.push(format!("{} off-mesh y={:.1}", o.kind, o.pos[1])),
                    Some(t) if Some(nav.component(t)) != pc => rows.push(format!("{} comp_size={} dy_to_player={:.1}", o.kind, nav.component_size(t), o.pos[1] - snap.player[1])),
                    _ => {}
                }
            }
            if let Some(t) = snap.objects.iter().filter_map(|o| nav.locate(o.pos)).find(|&t| nav.component_size(t) == 587) {
                { println!("isolated comp (size {}): nearest other comps (horiz, dy self-other, 3d, size): {:?}", nav.component_size(t), nav.nearest_other(t, 5)); }
            }
            println!("unreachable ({}):", rows.len());
            for r in rows.iter().take(25) { println!("   {r}"); }
        }
        let sel = crate::router::Selection { exact: Default::default(), hierarchy: ["SyndicateObjectPickup".to_owned()].into(),
            categories: ["caches", "containers", "pickups", "syndicate"].map(String::from).into(), rarity: [true; 4] };
        let ps = nav.locate_player(snap.player).map(|t| nav.search(t, snap.player));
        let reach = snap.objects.iter().filter(|o| ps.as_ref().zip(nav.locate(o.pos)).is_some_and(|(s, t)| nav.cost(s, t, o.pos).is_some())).count();
        println!("objects reachable from player by navmesh: {reach}/{} ; components(top5)={:?}", snap.objects.len(), &nav.component_sizes()[..5]);
        let mut cache = crate::router::State::default();
        for pass in 0..3 {
            crate::router::FULL_CHAIN.store(pass < 2, std::sync::atomic::Ordering::Relaxed);
            let t = Instant::now();
            let route = crate::router::compute_for_test(&snap, &sel, Some(&nav), &mut cache);
            println!("route pass {pass}: stops={} legs={} unreachable={} skipped={} crossings={} off_mesh={} total={:.0} m in {:?}", route.stops.len(), route.legs.len(), route.unreachable, route.skipped, route.crossings, route.player_off_mesh, route.total, t.elapsed());
        }
        crate::router::FULL_CHAIN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
#[cfg(test)] mod tmp_probe { // TEMPPROBE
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
