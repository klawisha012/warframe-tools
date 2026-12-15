//! Read-only Lua VM memory reader for Warframe's **Mining Laser** minigame
//! (`/Lotus/Interface/SpecialReticles/MiningLaserReticle.lua`).
//!
//! Zero hardcoded RVAs: reuses `portau_reader::discover_lua_registry` and walks
//! `MiningLaserReticle.Update`'s upvalues to read live `nodes` (`progression`,
//! `completed`, `sweetSpot { START, END }`, `gemSpot { START, END }`).

use std::sync::{Mutex, OnceLock};

use crate::geometry::Memory;
use crate::portau_reader::discover_lua_registry;
use crate::reader::Process;

const LUA_TBOOL: u8 = 1;
const LUA_TNUMBER: u8 = 3;
const LUA_TSTRING_HDR: u8 = 4;
const LUA_TSTRING_TV: u8 = 6;
const LUA_TTABLE: u8 = 7;
const LUA_TFUNC: u8 = 8;
const LUA_TUPVAL_TAG: u8 = 0x10;

const MIN_HEAP_PTR: u64 = 0x0000_0001_0000_0000;
const MAX_USER_PTR: u64 = 0x0000_7FFF_FFFF_FFFF;

/// Inclusive `[start, end]` interval of a mining target bracket (`sweetSpot` or `gemSpot`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningSpot {
    pub start: f32,
    pub end: f32,
}

impl MiningSpot {
    #[inline]
    pub fn center(self) -> f32 {
        0.5 * (self.start + self.end)
    }

    #[inline]
    pub fn width(self) -> f32 {
        (self.end - self.start).max(0.0)
    }
}

/// Live state of a single mining node from `MiningLaserReticle.lua`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningNodeMem {
    pub progression: f32,
    pub completed: bool,
    pub sweet_spot: Option<MiningSpot>,
    pub gem_spot: Option<MiningSpot>,
}

/// Snapshot of the live mining laser reticle state read directly from Warframe's Lua VM.
#[derive(Clone, Debug, PartialEq)]
pub struct MiningMemSnapshot {
    /// Currently cutting node (`!completed && progression > 0.0`), if any.
    pub active_node: Option<MiningNodeMem>,
    /// Total valid nodes discovered across nearby deposits.
    pub total_nodes: usize,
}

#[derive(Clone, Copy, Debug)]
struct CachedMiningLua {
    pid: u32,
    registry_table: u64,
    env_slot_hint: Option<usize>,
    defense_slot_hint: Option<usize>,
}

static CACHE: OnceLock<Mutex<Option<CachedMiningLua>>> = OnceLock::new();

#[inline]
fn is_heap_ptr(p: u64) -> bool {
    (MIN_HEAP_PTR..=MAX_USER_PTR).contains(&p) && (p & 7) == 0
}

#[inline]
fn tv_type_low(meta: u64) -> u8 {
    ((meta >> 32) & 0x0F) as u8
}

#[inline]
fn tv_type_byte(meta: u64) -> u8 {
    ((meta >> 32) & 0xFF) as u8
}

#[inline]
fn tv_num(val: u64, meta: u64) -> Option<f32> {
    if tv_type_low(meta) != LUA_TNUMBER {
        return None;
    }
    let f = f32::from_bits(val as u32);
    f.is_finite().then_some(f)
}

#[inline]
fn tv_bool(val: u64, meta: u64) -> Option<bool> {
    (tv_type_low(meta) == LUA_TBOOL).then_some((val & 1) != 0)
}

fn read_tstring(mem: &dyn Memory, addr: u64) -> Option<String> {
    if !is_heap_ptr(addr) {
        return None;
    }
    let mut hdr = [0u8; 24];
    if !mem.read(addr, &mut hdr) || hdr[1] != LUA_TSTRING_HDR {
        return None;
    }
    let len = u32::from_le_bytes(hdr[20..24].try_into().ok()?) as usize;
    if len == 0 || len > 256 {
        return None;
    }
    let mut raw = vec![0u8; len];
    if !mem.read(addr + 24, &mut raw) {
        return None;
    }
    String::from_utf8(raw).ok()
}

struct LuaTableHeader {
    lsizenode: u8,
    sizearray: usize,
    array_ptr: u64,
    node_ptr: u64,
}

fn read_table_header(mem: &dyn Memory, addr: u64) -> Option<LuaTableHeader> {
    if !is_heap_ptr(addr) {
        return None;
    }
    let mut th = [0u8; 48];
    if !mem.read(addr, &mut th) || (th[0] & 0x0F) != LUA_TTABLE {
        return None;
    }
    Some(LuaTableHeader {
        lsizenode: th[6],
        sizearray: u32::from_le_bytes(th[8..12].try_into().ok()?) as usize,
        array_ptr: u64::from_le_bytes(th[24..32].try_into().ok()?),
        node_ptr: u64::from_le_bytes(th[32..40].try_into().ok()?),
    })
}

fn table_get_field(mem: &dyn Memory, table_addr: u64, key: &str) -> Option<(u64, u64)> {
    let hdr = read_table_header(mem, table_addr)?;
    if hdr.lsizenode > 10 || !is_heap_ptr(hdr.node_ptr) {
        return None;
    }
    let n = 1usize << hdr.lsizenode;
    let mut nbuf = vec![0u8; n * 32];
    if !mem.read(hdr.node_ptr, &mut nbuf) {
        return None;
    }
    for i in 0..n {
        let off = i * 32;
        let km = u64::from_le_bytes(nbuf[off + 24..off + 32].try_into().ok()?);
        if tv_type_low(km) != LUA_TSTRING_TV {
            continue;
        }
        let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().ok()?);
        if tv_type_low(vm) == 0 {
            continue;
        }
        let kq = u64::from_le_bytes(nbuf[off + 16..off + 24].try_into().ok()?);
        if read_tstring(mem, kq).as_deref() == Some(key) {
            let vq = u64::from_le_bytes(nbuf[off..off + 8].try_into().ok()?);
            return Some((vq, vm));
        }
    }
    None
}

fn read_array_tvalues(mem: &dyn Memory, table_addr: u64, limit: usize) -> Vec<(u64, u64)> {
    let Some(hdr) = read_table_header(mem, table_addr) else {
        return Vec::new();
    };
    let n = hdr.sizearray.min(limit);
    if n == 0 || !is_heap_ptr(hdr.array_ptr) {
        return Vec::new();
    }
    let mut abuf = vec![0u8; n * 16];
    if !mem.read(hdr.array_ptr, &mut abuf) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let vq = u64::from_le_bytes(abuf[i * 16..i * 16 + 8].try_into().unwrap());
        let mq = u64::from_le_bytes(abuf[i * 16 + 8..i * 16 + 16].try_into().unwrap());
        out.push((vq, mq));
    }
    out
}

fn read_child_tables(mem: &dyn Memory, table_addr: u64) -> Vec<u64> {
    let Some(hdr) = read_table_header(mem, table_addr) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (vq, vm) in read_array_tvalues(mem, table_addr, 32) {
        if tv_type_low(vm) == LUA_TTABLE && is_heap_ptr(vq) {
            out.push(vq);
        }
    }
    if hdr.lsizenode <= 8 && is_heap_ptr(hdr.node_ptr) {
        let n = (1usize << hdr.lsizenode).min(64);
        let mut nbuf = vec![0u8; n * 32];
        if mem.read(hdr.node_ptr, &mut nbuf) {
            for i in 0..n {
                let off = i * 32;
                let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().unwrap());
                if tv_type_low(vm) == LUA_TTABLE {
                    let vq = u64::from_le_bytes(nbuf[off..off + 8].try_into().unwrap());
                    if is_heap_ptr(vq) {
                        out.push(vq);
                    }
                }
            }
        }
    }
    out
}

fn read_spot(mem: &dyn Memory, node_table: u64, field: &str) -> Option<MiningSpot> {
    let (sp_ptr, sp_meta) = table_get_field(mem, node_table, field)?;
    let tt = tv_type_low(sp_meta);
    if tt == LUA_TNUMBER {
        let center = tv_num(sp_ptr, sp_meta)?;
        if center > 0.0 && center <= 1.0 {
            return Some(MiningSpot {
                start: center,
                end: center,
            });
        }
        return None;
    }
    if tt != LUA_TTABLE || !is_heap_ptr(sp_ptr) {
        return None;
    }
    let (sv, sm) = table_get_field(mem, sp_ptr, "START")?;
    let (ev, em) = table_get_field(mem, sp_ptr, "END")?;
    let a = tv_num(sv, sm)?;
    let b = tv_num(ev, em)?;
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if end - start <= 1e-4 {
        return None;
    }
    Some(MiningSpot { start, end })
}

fn parse_node_table(mem: &dyn Memory, node_table: u64) -> Option<MiningNodeMem> {
    let (pv, pm) = table_get_field(mem, node_table, "progression")?;
    let progression = tv_num(pv, pm)?;
    let completed = table_get_field(mem, node_table, "completed")
        .and_then(|(cv, cm)| tv_bool(cv, cm))
        .unwrap_or(false);
    let sweet_spot = read_spot(mem, node_table, "sweetSpot");
    let gem_spot = read_spot(mem, node_table, "gemSpot");
    if sweet_spot.is_none() && gem_spot.is_none() {
        return None;
    }
    Some(MiningNodeMem {
        progression,
        completed,
        sweet_spot,
        gem_spot,
    })
}

fn collect_nodes_from_table(
    mem: &dyn Memory,
    table_addr: u64,
    depth: u8,
    visited: &mut Vec<u64>,
    out: &mut Vec<MiningNodeMem>,
) {
    if visited.len() >= 128 || visited.contains(&table_addr) {
        return;
    }
    visited.push(table_addr);

    if let Some((nv, nm)) = table_get_field(mem, table_addr, "nodes") {
        if tv_type_low(nm) == LUA_TTABLE && is_heap_ptr(nv) {
            for child in read_child_tables(mem, nv) {
                if let Some(node) = parse_node_table(mem, child) {
                    out.push(node);
                }
            }
            return;
        }
    }

    if depth == 0 {
        return;
    }
    for child in read_child_tables(mem, table_addr) {
        collect_nodes_from_table(mem, child, depth - 1, visited, out);
    }
}

fn closure_source_contains(mem: &dyn Memory, fn_addr: u64, needle: &str) -> bool {
    if !is_heap_ptr(fn_addr) {
        return false;
    }
    let mut cbuf = [0u8; 32];
    if !mem.read(fn_addr, &mut cbuf) || (cbuf[0] & 0x0F) != LUA_TFUNC {
        return false;
    }
    let proto_ptr = u64::from_le_bytes(cbuf[0x18..0x20].try_into().unwrap());
    if !is_heap_ptr(proto_ptr) {
        return false;
    }
    let mut pbuf = [0u8; 0x60];
    if !mem.read(proto_ptr, &mut pbuf) {
        return false;
    }
    let src_ptr = u64::from_le_bytes(pbuf[0x58..0x60].try_into().unwrap());
    read_tstring(mem, src_ptr).is_some_and(|s| s.contains(needle))
}

fn closure_source_is_mining_reticle(mem: &dyn Memory, fn_addr: u64) -> bool {
    closure_source_contains(mem, fn_addr, "MiningLaserReticle")
}

fn table_has_lua_script(mem: &dyn Memory, table_addr: u64, needle: &str) -> bool {
    let Some(hdr) = read_table_header(mem, table_addr) else {
        return false;
    };
    if hdr.lsizenode > 8 || !is_heap_ptr(hdr.node_ptr) {
        return false;
    }
    let n = (1usize << hdr.lsizenode).min(128);
    let mut nbuf = vec![0u8; n * 32];
    if !mem.read(hdr.node_ptr, &mut nbuf) {
        return false;
    }
    let mut checked = 0usize;
    for i in 0..n {
        let off = i * 32;
        let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().unwrap());
        if tv_type_low(vm) != LUA_TFUNC {
            continue;
        }
        let vq = u64::from_le_bytes(nbuf[off..off + 8].try_into().unwrap());
        if closure_source_contains(mem, vq, needle) {
            return true;
        }
        checked += 1;
        if checked >= 4 {
            break;
        }
    }
    false
}

/// Checks whether a live Lua UI script env table whose Proto `source` contains `needle`
/// (e.g. `"DefenseReward"`) is currently mounted in the Lua VM registry.
pub fn has_lua_script_in_registry(
    mem: &dyn Memory,
    registry_table: u64,
    slot_hint: Option<usize>,
    needle: &str,
) -> (bool, Option<usize>) {
    let arr = read_array_tvalues(mem, registry_table, 8192);
    if arr.is_empty() {
        return (false, None);
    }
    if let Some(idx) = slot_hint {
        if let Some(&(vq, vm)) = arr.get(idx) {
            if tv_type_low(vm) == LUA_TTABLE && table_has_lua_script(mem, vq, needle) {
                return (true, Some(idx));
            }
        }
    }
    for (i, &(vq, vm)) in arr.iter().enumerate() {
        if Some(i) == slot_hint || tv_type_low(vm) != LUA_TTABLE {
            continue;
        }
        if table_has_lua_script(mem, vq, needle) {
            return (true, Some(i));
        }
    }
    (false, None)
}

fn read_mining_from_env(mem: &dyn Memory, env_table: u64) -> Option<MiningMemSnapshot> {
    table_get_field(mem, env_table, "UpdateRangeFinder")?;
    let (upd_ptr, upd_meta) = table_get_field(mem, env_table, "Update")?;
    if tv_type_low(upd_meta) != LUA_TFUNC || !closure_source_is_mining_reticle(mem, upd_ptr) {
        return None;
    }

    let mut hdr = [0u8; 32];
    if !mem.read(upd_ptr, &mut hdr) {
        return None;
    }
    let nup = (hdr[4] as usize).min(64);
    if nup == 0 {
        return Some(MiningMemSnapshot {
            active_node: None,
            total_nodes: 0,
        });
    }
    let mut ubuf = vec![0u8; nup * 16];
    if !mem.read(upd_ptr + 32, &mut ubuf) {
        return None;
    }

    let mut visited = Vec::with_capacity(32);
    let mut nodes = Vec::new();
    for u in 0..nup {
        let vq = u64::from_le_bytes(ubuf[u * 16..u * 16 + 8].try_into().unwrap());
        let vm = u64::from_le_bytes(ubuf[u * 16 + 8..u * 16 + 16].try_into().unwrap());
        let (tv_v, tv_m) = if tv_type_byte(vm) == LUA_TUPVAL_TAG && is_heap_ptr(vq) {
            let mut uv_cell = [0u8; 32];
            if !mem.read(vq, &mut uv_cell) {
                continue;
            }
            (
                u64::from_le_bytes(uv_cell[16..24].try_into().unwrap()),
                u64::from_le_bytes(uv_cell[24..32].try_into().unwrap()),
            )
        } else {
            (vq, vm)
        };
        if tv_type_low(tv_m) == LUA_TTABLE && is_heap_ptr(tv_v) {
            collect_nodes_from_table(mem, tv_v, 2, &mut visited, &mut nodes);
        }
    }

    let active_node = nodes
        .iter()
        .copied()
        .filter(|n| !n.completed && n.progression > 0.0)
        .max_by(|a, b| a.progression.total_cmp(&b.progression));

    Some(MiningMemSnapshot {
        active_node,
        total_nodes: nodes.len(),
    })
}

pub fn read_mining_from_registry(
    mem: &dyn Memory,
    registry_table: u64,
    env_slot_hint: Option<usize>,
) -> (Option<MiningMemSnapshot>, Option<usize>) {
    let arr = read_array_tvalues(mem, registry_table, 8192);
    if arr.is_empty() {
        return (None, None);
    }

    if let Some(idx) = env_slot_hint {
        if let Some(&(vq, vm)) = arr.get(idx) {
            if tv_type_low(vm) == LUA_TTABLE {
                if let Some(snap) = read_mining_from_env(mem, vq) {
                    return (Some(snap), Some(idx));
                }
            }
        }
    }

    for (i, &(vq, vm)) in arr.iter().enumerate() {
        if Some(i) == env_slot_hint || tv_type_low(vm) != LUA_TTABLE {
            continue;
        }
        if let Some(snap) = read_mining_from_env(mem, vq) {
            return (Some(snap), Some(i));
        }
    }
    (None, None)
}

fn cached_registry_for_pid(proc: &Process, pid: u32) -> Result<CachedMiningLua, String> {
    let cache_lock = CACHE.get_or_init(|| Mutex::new(None));
    if let Some(c) = cache_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .filter(|c| c.pid == pid)
    {
        return Ok(c);
    }
    let (mod_base, _) = proc.module_info(pid, "Warframe.x64.exe")?;
    let reg = discover_lua_registry(proc, mod_base)
        .ok_or_else(|| "Lua VM registry not found in Warframe.x64.exe".to_owned())?;
    let entry = CachedMiningLua {
        pid,
        registry_table: reg,
        env_slot_hint: None,
        defense_slot_hint: None,
    };
    *cache_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
    Ok(entry)
}

/// Reads the live mining laser reticle state directly from `Warframe.x64.exe` Lua VM memory.
///
/// Returns `Ok(None)` when the mining laser reticle (`MiningLaserReticle.lua`) is not equipped.
pub fn read_live_mining(pid: u32) -> Result<Option<MiningMemSnapshot>, String> {
    let proc = Process::open(pid)?;
    let c = cached_registry_for_pid(&proc, pid)?;
    let (snap, new_hint) = read_mining_from_registry(&proc, c.registry_table, c.env_slot_hint);
    if new_hint != c.env_slot_hint {
        let mut g = CACHE.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cur) = *g {
            if cur.pid == pid {
                cur.env_slot_hint = new_hint;
            }
        }
    }
    Ok(snap)
}

/// Returns `Ok(true)` immediately while `/Lotus/Interface/DefenseReward.swf` (`DefenseReward.lua`)
/// is mounted in Warframe's live Lua VM — bypassing `EE.log`'s multi-second stdio buffer flush delay.
pub fn is_defense_reward_open(pid: u32) -> Result<bool, String> {
    let proc = Process::open(pid)?;
    let c = cached_registry_for_pid(&proc, pid)?;
    let (open, new_hint) = has_lua_script_in_registry(
        &proc,
        c.registry_table,
        c.defense_slot_hint,
        "DefenseReward",
    );
    if new_hint != c.defense_slot_hint {
        let mut g = CACHE.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cur) = *g {
            if cur.pid == pid {
                cur.defense_slot_hint = new_hint;
            }
        }
    }
    Ok(open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeMem {
        pages: HashMap<u64, Vec<u8>>,
    }

    impl FakeMem {
        fn new() -> Self {
            Self {
                pages: HashMap::new(),
            }
        }
        fn write(&mut self, addr: u64, bytes: &[u8]) {
            self.pages.insert(addr, bytes.to_vec());
        }
        fn alloc_tstring(&mut self, addr: u64, s: &str) {
            let mut b = vec![0u8; 24 + s.len() + 1];
            b[1] = LUA_TSTRING_HDR;
            b[20..24].copy_from_slice(&(s.len() as u32).to_le_bytes());
            b[24..24 + s.len()].copy_from_slice(s.as_bytes());
            self.write(addr, &b);
        }
        fn write_table(&mut self, addr: u64, arr_sz: u32, arr_ptr: u64, lsn: u8, node_ptr: u64) {
            let mut th = [0u8; 48];
            th[0] = LUA_TTABLE;
            th[6] = lsn;
            th[8..12].copy_from_slice(&arr_sz.to_le_bytes());
            th[24..32].copy_from_slice(&arr_ptr.to_le_bytes());
            th[32..40].copy_from_slice(&node_ptr.to_le_bytes());
            self.write(addr, &th);
        }
    }

    impl Memory for FakeMem {
        fn read(&self, addr: u64, out: &mut [u8]) -> bool {
            for (&base, data) in &self.pages {
                if addr >= base && addr + out.len() as u64 <= base + data.len() as u64 {
                    let off = (addr - base) as usize;
                    out.copy_from_slice(&data[off..off + out.len()]);
                    return true;
                }
            }
            false
        }
    }

    fn tv(val: u64, tt: u8) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0..8].copy_from_slice(&val.to_le_bytes());
        b[8..16].copy_from_slice(&((tt as u64) << 32).to_le_bytes());
        b
    }

    fn tv_f32(f: f32) -> [u8; 16] {
        tv(f.to_bits() as u64, LUA_TNUMBER)
    }

    fn node_entry(k_str_ptr: u64, val: [u8; 16]) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..16].copy_from_slice(&val);
        b[16..32].copy_from_slice(&tv(k_str_ptr, LUA_TSTRING_TV));
        b
    }

    #[test]
    fn reads_active_mining_node_with_gem_spot_from_fake_lua_registry() {
        let mut mem = FakeMem::new();
        let base = 0x0000_0159_1000_0000u64;

        let s_urf = base + 0x100;
        let s_upd = base + 0x140;
        let s_src = base + 0x180;
        let s_nodes = base + 0x200;
        let s_prog = base + 0x240;
        let s_comp = base + 0x280;
        let s_sweet = base + 0x2C0;
        let s_gem = base + 0x300;
        let s_start = base + 0x340;
        let s_end = base + 0x380;

        mem.alloc_tstring(s_urf, "UpdateRangeFinder");
        mem.alloc_tstring(s_upd, "Update");
        mem.alloc_tstring(s_src, "/Lotus/Interface/SpecialReticles/MiningLaserReticle.lua");
        mem.alloc_tstring(s_nodes, "nodes");
        mem.alloc_tstring(s_prog, "progression");
        mem.alloc_tstring(s_comp, "completed");
        mem.alloc_tstring(s_sweet, "sweetSpot");
        mem.alloc_tstring(s_gem, "gemSpot");
        mem.alloc_tstring(s_start, "START");
        mem.alloc_tstring(s_end, "END");

        // sweetSpot { START=0.35, END=0.55 }
        let sweet_tbl = base + 0x1000;
        let sweet_nodes = base + 0x1100;
        let mut buf = Vec::new();
        buf.extend_from_slice(&node_entry(s_start, tv_f32(0.35)));
        buf.extend_from_slice(&node_entry(s_end, tv_f32(0.55)));
        mem.write(sweet_nodes, &buf);
        mem.write_table(sweet_tbl, 0, 0, 1, sweet_nodes);

        // gemSpot { START=0.72, END=0.76 }
        let gem_tbl = base + 0x1200;
        let gem_nodes = base + 0x1300;
        let mut buf = Vec::new();
        buf.extend_from_slice(&node_entry(s_start, tv_f32(0.72)));
        buf.extend_from_slice(&node_entry(s_end, tv_f32(0.76)));
        mem.write(gem_nodes, &buf);
        mem.write_table(gem_tbl, 0, 0, 1, gem_nodes);

        // Node table
        let node_tbl = base + 0x1400;
        let node_hash = base + 0x1500;
        let mut buf = Vec::new();
        buf.extend_from_slice(&node_entry(s_prog, tv_f32(0.73)));
        buf.extend_from_slice(&node_entry(s_comp, tv(0, LUA_TBOOL)));
        buf.extend_from_slice(&node_entry(s_sweet, tv(sweet_tbl, LUA_TTABLE)));
        buf.extend_from_slice(&node_entry(s_gem, tv(gem_tbl, LUA_TTABLE)));
        mem.write(node_hash, &buf);
        mem.write_table(node_tbl, 0, 0, 2, node_hash);

        // nodes array table
        let nodes_arr_tbl = base + 0x1600;
        let nodes_arr_data = base + 0x1700;
        mem.write(nodes_arr_data, &tv(node_tbl, LUA_TTABLE));
        mem.write_table(nodes_arr_tbl, 1, nodes_arr_data, 0, 0);

        // Deposit table { nodes = nodes_arr_tbl }
        let dep_tbl = base + 0x1800;
        let dep_hash = base + 0x1900;
        mem.write(dep_hash, &node_entry(s_nodes, tv(nodes_arr_tbl, LUA_TTABLE)));
        mem.write_table(dep_tbl, 0, 0, 0, dep_hash);

        // Closed UpVal pointing to dep_tbl at +0x10
        let upval_cell = base + 0x1A00;
        let mut uv_bytes = [0u8; 32];
        uv_bytes[16..32].copy_from_slice(&tv(dep_tbl, LUA_TTABLE));
        mem.write(upval_cell, &uv_bytes);

        // Proto with source at +0x58
        let proto = base + 0x1B00;
        let mut pbuf = [0u8; 0x60];
        pbuf[0x58..0x60].copy_from_slice(&s_src.to_le_bytes());
        mem.write(proto, &pbuf);

        // Update closure with 1 upvalue (UpVal*)
        let upd_fn = base + 0x1C00;
        let mut cbuf = vec![0u8; 48];
        cbuf[0] = LUA_TFUNC;
        cbuf[4] = 1;
        cbuf[0x18..0x20].copy_from_slice(&proto.to_le_bytes());
        cbuf[32..48].copy_from_slice(&tv(upval_cell, LUA_TUPVAL_TAG));
        mem.write(upd_fn, &cbuf);

        // Env table { UpdateRangeFinder = func, Update = upd_fn }
        let env_tbl = base + 0x1D00;
        let env_hash = base + 0x1E00;
        let mut buf = Vec::new();
        buf.extend_from_slice(&node_entry(s_urf, tv(upd_fn, LUA_TFUNC)));
        buf.extend_from_slice(&node_entry(s_upd, tv(upd_fn, LUA_TFUNC)));
        mem.write(env_hash, &buf);
        mem.write_table(env_tbl, 0, 0, 1, env_hash);

        // Registry table with env_tbl at slot 0
        let reg_tbl = base + 0x1F00;
        let reg_arr = base + 0x2000;
        mem.write(reg_arr, &tv(env_tbl, LUA_TTABLE));
        mem.write_table(reg_tbl, 1, reg_arr, 0, 0);

        let (snap, hint) = read_mining_from_registry(&mem, reg_tbl, None);
        assert_eq!(hint, Some(0));
        let snap = snap.expect("should read mining snapshot");
        assert_eq!(snap.total_nodes, 1);
        let active = snap.active_node.expect("should detect active node");
        assert!((active.progression - 0.73).abs() < 1e-5);
        assert!(!active.completed);
        assert_eq!(active.sweet_spot, Some(MiningSpot { start: 0.35, end: 0.55 }));
        assert_eq!(active.gem_spot, Some(MiningSpot { start: 0.72, end: 0.76 }));

        // Also verify generic script presence detection for DefenseReward.lua.
        assert_eq!(
            has_lua_script_in_registry(&mem, reg_tbl, None, "MiningLaserReticle"),
            (true, Some(0))
        );
        assert_eq!(
            has_lua_script_in_registry(&mem, reg_tbl, Some(0), "DefenseReward"),
            (false, None)
        );
        let s_def = base + 0x2100;
        mem.alloc_tstring(s_def, "/Lotus/Interface/DefenseReward.lua");
        let mut pbuf2 = [0u8; 0x60];
        pbuf2[0x58..0x60].copy_from_slice(&s_def.to_le_bytes());
        mem.write(proto, &pbuf2);
        assert_eq!(
            has_lua_script_in_registry(&mem, reg_tbl, None, "DefenseReward"),
            (true, Some(0))
        );
    }
}
