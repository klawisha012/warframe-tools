//! Read-only Lua VM memory reader for Warframe's **Portau** (`TauPoker` / `TauPokerCore`)
//! minigame state (zero hardcoded RVAs; auto-discovers `lua_State` from PE writable sections).

use std::sync::{Mutex, OnceLock};

use crate::geometry::Memory;
use crate::reader::Process;

const LUA_TBOOL: u8 = 1;
const LUA_TNUMBER: u8 = 3;
const LUA_TSTRING_HDR: u8 = 4;
const LUA_TSTRING_TV: u8 = 6;
const LUA_TTABLE: u8 = 7;
const LUA_TFUNC: u8 = 8;
const LUA_TTHREAD: u8 = 10;

const MIN_HEAP_PTR: u64 = 0x0000_0001_0000_0000;
const MAX_USER_PTR: u64 = 0x0000_7FFF_FFFF_FFFF;

/// Raw snapshot of the live `TauPokerCore` match state read directly from Warframe's Lua VM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortauMemSnapshot {
    /// `true` while a match is actively dealt and not yet finished (`state < 4`).
    pub active: bool,
    /// `TauPokerCore.state` (`1` = playing, `4` = match finished).
    pub state: i32,
    /// 13 board slots (`A..K`): `0 = empty`, `1 = normal`, `2 = joker`.
    pub board: [u8; 13],
    /// Local player's 4 hand cards: `0 = empty`, `1..=13 = A..K`, `14 = joker`.
    pub my_hand: [u8; 4],
    /// Opponent's 4 hand cards: `0 = empty`, `1..=13 = A..K`, `14 = joker`.
    pub opp_hand: [u8; 4],
    pub my_score: i16,
    pub opp_score: i16,
    pub my_turn: bool,
    pub my_swaps_left: u8,
    pub opp_swaps_left: u8,
    /// Bitmask of `my_hand[0..4]` slots already drawn/swapped this turn (`drawnThisTurn`),
    /// which cannot be swapped again on the same turn.
    pub fresh_mask: u8,
    /// Remaining deck cards in exact draw order (`index 0` = next card popped by `TakeTopCard`):
    /// `1..=13 = A..K`, `14 = joker`.
    pub deck_order: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
struct CachedLua {
    pid: u32,
    registry_table: u64,
    env_slot_hint: Option<usize>,
}

static CACHE: OnceLock<Mutex<Option<CachedLua>>> = OnceLock::new();

#[inline]
fn is_heap_ptr(p: u64) -> bool {
    (MIN_HEAP_PTR..=MAX_USER_PTR).contains(&p) && (p & 7) == 0
}

#[inline]
fn tv_type(meta: u64) -> u8 {
    ((meta >> 32) & 0x0F) as u8
}

#[inline]
fn tv_num(val: u64, meta: u64) -> Option<f32> {
    (tv_type(meta) == LUA_TNUMBER).then(|| f32::from_bits(val as u32))
}

#[inline]
fn decode_card_id(id: i32) -> u8 {
    if id <= 0 {
        0
    } else if id >= 53 {
        14 // Joker (53..=56)
    } else {
        (((id - 1) % 13) + 1) as u8 // 1..=13 = A..K
    }
}

#[inline]
fn decode_board_slot(id: i32) -> u8 {
    if id <= 0 {
        0 // Empty (-1)
    } else if id >= 53 {
        2 // Joker
    } else {
        1 // Normal
    }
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
    if len == 0 || len > 128 {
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
    let lsizenode = th[6];
    let sizearray = u32::from_le_bytes(th[8..12].try_into().ok()?) as usize;
    let array_ptr = u64::from_le_bytes(th[24..32].try_into().ok()?);
    let node_ptr = u64::from_le_bytes(th[32..40].try_into().ok()?);
    Some(LuaTableHeader {
        lsizenode,
        sizearray,
        array_ptr,
        node_ptr,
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
        if tv_type(km) != LUA_TSTRING_TV {
            continue;
        }
        let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().ok()?);
        if tv_type(vm) == 0 {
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

fn table_has_truthy_num_key(mem: &dyn Memory, table_addr: u64, key_id: i32) -> bool {
    if key_id <= 0 {
        return false;
    }
    let Some(hdr) = read_table_header(mem, table_addr) else {
        return false;
    };
    if hdr.lsizenode > 10 || !is_heap_ptr(hdr.node_ptr) {
        return false;
    }
    let n = 1usize << hdr.lsizenode;
    let mut nbuf = vec![0u8; n * 32];
    if !mem.read(hdr.node_ptr, &mut nbuf) {
        return false;
    }
    for i in 0..n {
        let off = i * 32;
        let km = u64::from_le_bytes(nbuf[off + 24..off + 32].try_into().unwrap());
        if tv_type(km) != LUA_TNUMBER {
            continue;
        }
        let kq = u64::from_le_bytes(nbuf[off + 16..off + 24].try_into().unwrap());
        let kf = f32::from_bits(kq as u32);
        if kf.round() as i32 != key_id {
            continue;
        }
        let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().unwrap());
        let vtt = tv_type(vm);
        if vtt == 0 {
            return false;
        }
        if vtt == LUA_TBOOL {
            let vq = u64::from_le_bytes(nbuf[off..off + 8].try_into().unwrap());
            return (vq & 1) != 0;
        }
        return true;
    }
    false
}

fn read_array_tvalues(mem: &dyn Memory, table_addr: u64, limit: usize) -> Option<Vec<(u64, u64)>> {
    let hdr = read_table_header(mem, table_addr)?;
    let n = hdr.sizearray.min(limit);
    if n == 0 || !is_heap_ptr(hdr.array_ptr) {
        return Some(Vec::new());
    }
    let mut abuf = vec![0u8; n * 16];
    if !mem.read(hdr.array_ptr, &mut abuf) {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let vq = u64::from_le_bytes(abuf[i * 16..i * 16 + 8].try_into().ok()?);
        let mq = u64::from_le_bytes(abuf[i * 16 + 8..i * 16 + 16].try_into().ok()?);
        out.push((vq, mq));
    }
    Some(out)
}

/// Locate `l_registry` inside `global_State` (`g_ptr`).
///
/// In Warframe's Evolution Lua VM, `g + 0x610` holds `TValue l_gt` (`_G`, matching `L + 0x58`)
/// immediately followed by `TValue l_registry` at `g + 0x620`. Avoid relying on `g + 0x30`,
/// which is a volatile GC list pointer that fluctuates across GC cycles.
fn read_registry_from_global_state(mem: &dyn Memory, g_ptr: u64, gt_ptr: u64) -> Option<u64> {
    let valid_reg = |reg_ptr: u64| -> Option<u64> {
        let rth = read_table_header(mem, reg_ptr)?;
        (rth.sizearray >= 256 && rth.lsizenode >= 8).then_some(reg_ptr)
    };

    // Fast path: fixed pair `(l_gt, l_registry)` at `g + 0x610 / + 0x620`.
    let mut pair = [0u8; 32];
    if mem.read(g_ptr + 0x610, &mut pair) {
        let gt_val = u64::from_le_bytes(pair[0..8].try_into().ok()?);
        let gt_meta = u64::from_le_bytes(pair[8..16].try_into().ok()?);
        let reg_val = u64::from_le_bytes(pair[16..24].try_into().ok()?);
        let reg_meta = u64::from_le_bytes(pair[24..32].try_into().ok()?);
        if gt_val == gt_ptr && tv_type(gt_meta) == LUA_TTABLE && tv_type(reg_meta) == LUA_TTABLE {
            if let Some(reg) = valid_reg(reg_val) {
                return Some(reg);
            }
        }
    }

    // Layout-resilient scan: locate `TValue(gt_ptr, LUA_TTABLE)` inside `global_State` and read the adjacent `l_registry`.
    let mut gbuf = [0u8; 0x800];
    if mem.read(g_ptr, &mut gbuf) {
        for off in (0..gbuf.len() - 32).step_by(8) {
            let v = u64::from_le_bytes(gbuf[off..off + 8].try_into().ok()?);
            if v != gt_ptr {
                continue;
            }
            let m = u64::from_le_bytes(gbuf[off + 8..off + 16].try_into().ok()?);
            if tv_type(m) != LUA_TTABLE {
                continue;
            }
            let reg_val = u64::from_le_bytes(gbuf[off + 16..off + 24].try_into().ok()?);
            let reg_meta = u64::from_le_bytes(gbuf[off + 24..off + 32].try_into().ok()?);
            if tv_type(reg_meta) == LUA_TTABLE {
                if let Some(reg) = valid_reg(reg_val) {
                    return Some(reg);
                }
            }
        }
    }

    None
}

/// Auto-discovers Lua's `l_registry` table by scanning writable PE sections of `Warframe.x64.exe`
/// for the main `lua_State*` (`tt == 10`, `G = *(L + 0x18)`, `_G = *(L + 0x58)`).
pub fn discover_lua_registry(mem: &dyn Memory, mod_base: u64) -> Option<u64> {
    let mut pe = [0u8; 0x1000];
    if !mem.read(mod_base, &mut pe) || &pe[0..2] != b"MZ" {
        return None;
    }
    let e_lfanew = u32::from_le_bytes(pe[0x3C..0x40].try_into().ok()?) as usize;
    if e_lfanew + 24 > pe.len() || &pe[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return None;
    }
    let nsec = u16::from_le_bytes(pe[e_lfanew + 6..e_lfanew + 8].try_into().ok()?) as usize;
    let opt_sz = u16::from_le_bytes(pe[e_lfanew + 20..e_lfanew + 22].try_into().ok()?) as usize;
    let sec_off = e_lfanew + 24 + opt_sz;

    let mut chunk = vec![0u8; 512 * 1024];
    for s in 0..nsec {
        let off = sec_off + s * 40;
        if off + 40 > pe.len() {
            break;
        }
        let chars = u32::from_le_bytes(pe[off + 36..off + 40].try_into().ok()?);
        // IMAGE_SCN_MEM_WRITE = 0x8000_0000
        if (chars & 0x8000_0000) == 0 {
            continue;
        }
        let vsize = u32::from_le_bytes(pe[off + 8..off + 12].try_into().ok()?) as usize;
        let vrva = u32::from_le_bytes(pe[off + 12..off + 16].try_into().ok()?) as u64;
        let sec_len = vsize.min(64 * 1024 * 1024);

        let mut pos = 0usize;
        while pos < sec_len {
            let take = (sec_len - pos).min(chunk.len());
            if mem.read(mod_base + vrva + pos as u64, &mut chunk[..take]) {
                for i in (0..take.saturating_sub(7)).step_by(8) {
                    let p = u64::from_le_bytes(chunk[i..i + 8].try_into().ok()?);
                    if !is_heap_ptr(p) {
                        continue;
                    }
                    let mut lh = [0u8; 0x60];
                    if !mem.read(p, &mut lh) || (lh[0] & 0x0F) != LUA_TTHREAD {
                        continue;
                    }
                    let g_ptr = u64::from_le_bytes(lh[0x18..0x20].try_into().ok()?);
                    let gt_ptr = u64::from_le_bytes(lh[0x58..0x60].try_into().ok()?);
                    if !is_heap_ptr(g_ptr) || !is_heap_ptr(gt_ptr) {
                        continue;
                    }
                    let Some(gth) = read_table_header(mem, gt_ptr) else {
                        continue;
                    };
                    if gth.lsizenode < 9 {
                        continue;
                    }
                    if let Some(reg_ptr) = read_registry_from_global_state(mem, g_ptr, gt_ptr) {
                        return Some(reg_ptr);
                    }
                }
            }
            pos += take;
        }
    }
    None
}

fn extract_core_from_env(mem: &dyn Memory, env_table: u64) -> Option<u64> {
    // TauPoker.swf Lua environment exposes both `DiscardHand` and `Update`.
    table_get_field(mem, env_table, "DiscardHand")?;
    let (upd_ptr, upd_meta) = table_get_field(mem, env_table, "Update")?;
    if tv_type(upd_meta) != LUA_TFUNC || !is_heap_ptr(upd_ptr) {
        return None;
    }
    let mut cbuf = [0u8; 128];
    if !mem.read(upd_ptr, &mut cbuf) {
        return None;
    }
    let nup = (cbuf[4] as usize).min(6);
    for u in 0..nup {
        let uv = u64::from_le_bytes(cbuf[32 + u * 16..40 + u * 16].try_into().ok()?);
        let um = u64::from_le_bytes(cbuf[40 + u * 16..48 + u * 16].try_into().ok()?);
        if tv_type(um) == LUA_TTABLE
            && table_get_field(mem, uv, "board").is_some()
            && table_get_field(mem, uv, "players").is_some()
        {
            return Some(uv);
        }
    }
    None
}

fn read_core_snapshot(mem: &dyn Memory, core_table: u64) -> Option<PortauMemSnapshot> {
    let (dealt_v, dealt_m) = table_get_field(mem, core_table, "dealt")?;
    if tv_type(dealt_m) != LUA_TBOOL || (dealt_v & 1) == 0 {
        return None;
    }
    let (st_v, st_m) = table_get_field(mem, core_table, "state")?;
    let state = tv_num(st_v, st_m)?.round() as i32;
    if state < 0 {
        return None;
    }

    // Prefer `lastView` (already normalized to the local player's perspective).
    let (lv_ptr, lv_m) = table_get_field(mem, core_table, "lastView")?;
    if tv_type(lv_m) != LUA_TTABLE {
        return None;
    }

    let (bd_ptr, bd_m) = table_get_field(mem, lv_ptr, "board")?;
    if tv_type(bd_m) != LUA_TTABLE {
        return None;
    }
    let bd_arr = read_array_tvalues(mem, bd_ptr, 13)?;
    let mut board = [0u8; 13];
    for (i, &(v, m)) in bd_arr.iter().enumerate().take(13) {
        if let Some(f) = tv_num(v, m) {
            board[i] = decode_board_slot(f.round() as i32);
        }
    }

    let (hs_ptr, hs_m) = table_get_field(mem, lv_ptr, "hands")?;
    if tv_type(hs_m) != LUA_TTABLE {
        return None;
    }
    let hs_arr = read_array_tvalues(mem, hs_ptr, 2)?;
    if hs_arr.len() < 2 {
        return None;
    }
    let mut hands = [[0u8; 4]; 2];
    let mut my_raw_ids = [0i32; 4];
    for p in 0..2 {
        if tv_type(hs_arr[p].1) != LUA_TTABLE {
            return None;
        }
        let h_arr = read_array_tvalues(mem, hs_arr[p].0, 4)?;
        for (c_idx, &(v, m)) in h_arr.iter().enumerate().take(4) {
            if let Some(f) = tv_num(v, m) {
                let raw_id = f.round() as i32;
                if p == 0 {
                    my_raw_ids[c_idx] = raw_id;
                }
                hands[p][c_idx] = decode_card_id(raw_id);
            }
        }
    }

    let mut fresh_mask = 0u8;
    if let Some((dtt_ptr, dtt_m)) = table_get_field(mem, lv_ptr, "drawnThisTurn") {
        if tv_type(dtt_m) == LUA_TTABLE {
            for (c_idx, &raw_id) in my_raw_ids.iter().enumerate() {
                if table_has_truthy_num_key(mem, dtt_ptr, raw_id) {
                    fresh_mask |= 1 << c_idx;
                }
            }
        }
    }

    // `TakeTopCard` pops from the end of `lastView.deck` (LIFO), so reverse to put next draw at index 0.
    let mut deck_order = Vec::new();
    if let Some((dk_ptr, dk_m)) = table_get_field(mem, lv_ptr, "deck") {
        if tv_type(dk_m) == LUA_TTABLE {
            if let Some(dk_arr) = read_array_tvalues(mem, dk_ptr, 56) {
                for &(v, m) in dk_arr.iter().rev() {
                    if let Some(f) = tv_num(v, m) {
                        let c = decode_card_id(f.round() as i32);
                        if c != 0 {
                            deck_order.push(c);
                        }
                    }
                }
            }
        }
    }

    let (sc_ptr, sc_m) = table_get_field(mem, lv_ptr, "scores")?;
    if tv_type(sc_m) != LUA_TTABLE {
        return None;
    }
    let sc_arr = read_array_tvalues(mem, sc_ptr, 2)?;
    if sc_arr.len() < 2 {
        return None;
    }
    let my_score = tv_num(sc_arr[0].0, sc_arr[0].1)?.round() as i16;
    let opp_score = tv_num(sc_arr[1].0, sc_arr[1].1)?.round() as i16;

    let (mt_v, mt_m) = table_get_field(mem, lv_ptr, "myTurn")?;
    let my_turn = tv_type(mt_m) == LUA_TBOOL && (mt_v & 1) != 0;

    let my_drawn = table_get_field(mem, lv_ptr, "cardsDrawn")
        .and_then(|(v, m)| tv_num(v, m))
        .map(|f| f.round().clamp(0.0, 4.0) as u8)
        .unwrap_or(0);
    let my_swaps_left = 4u8.saturating_sub(my_drawn);

    // Opponent's swaps left from `core.players[2].cardsDrawn` when available.
    let mut opp_swaps_left = 4u8;
    if let Some((pl_ptr, pl_m)) = table_get_field(mem, core_table, "players") {
        if tv_type(pl_m) == LUA_TTABLE {
            if let Some(pl_arr) = read_array_tvalues(mem, pl_ptr, 2) {
                if pl_arr.len() >= 2 && tv_type(pl_arr[1].1) == LUA_TTABLE {
                    if let Some((od_v, od_m)) = table_get_field(mem, pl_arr[1].0, "cardsDrawn") {
                        if let Some(f) = tv_num(od_v, od_m) {
                            opp_swaps_left = 4u8.saturating_sub(f.round().clamp(0.0, 4.0) as u8);
                        }
                    }
                }
            }
        }
    }

    Some(PortauMemSnapshot {
        active: state < 4,
        state,
        board,
        my_hand: hands[0],
        opp_hand: hands[1],
        my_score,
        opp_score,
        my_turn,
        my_swaps_left,
        opp_swaps_left,
        fresh_mask,
        deck_order,
    })
}

/// Reads the live Portau match snapshot from a Lua `l_registry` table.
pub fn read_portau_from_registry(
    mem: &dyn Memory,
    registry_table: u64,
    slot_hint: Option<usize>,
) -> (Option<PortauMemSnapshot>, Option<usize>) {
    let Some(rth) = read_table_header(mem, registry_table) else {
        return (None, None);
    };
    let arr_sz = rth.sizearray.min(8192);
    if arr_sz == 0 || !is_heap_ptr(rth.array_ptr) {
        return (None, None);
    }

    // Fast path: check cached registry slot first (O(1) reads!).
    if let Some(idx) = slot_hint.filter(|&i| i < arr_sz) {
        let mut tv = [0u8; 16];
        if mem.read(rth.array_ptr + (idx * 16) as u64, &mut tv) {
            let vq = u64::from_le_bytes(tv[0..8].try_into().unwrap());
            let mq = u64::from_le_bytes(tv[8..16].try_into().unwrap());
            if tv_type(mq) == LUA_TTABLE {
                if let Some(core) = extract_core_from_env(mem, vq) {
                    if let Some(snap) = read_core_snapshot(mem, core) {
                        if snap.active {
                            return (Some(snap), Some(idx));
                        }
                    }
                }
            }
        }
    }

    // Full registry array scan (64 KB read, < 1 ms). Prefer active match (`state < 4`).
    let mut abuf = vec![0u8; arr_sz * 16];
    if !mem.read(rth.array_ptr, &mut abuf) {
        return (None, None);
    }
    let mut fallback_finished: Option<(PortauMemSnapshot, usize)> = None;
    for i in 0..arr_sz {
        let vq = u64::from_le_bytes(abuf[i * 16..i * 16 + 8].try_into().unwrap());
        let mq = u64::from_le_bytes(abuf[i * 16 + 8..i * 16 + 16].try_into().unwrap());
        if tv_type(mq) != LUA_TTABLE {
            continue;
        }
        let Some(core) = extract_core_from_env(mem, vq) else {
            continue;
        };
        if let Some(snap) = read_core_snapshot(mem, core) {
            if snap.active {
                return (Some(snap), Some(i));
            }
            fallback_finished = Some((snap, i));
        }
    }
    match fallback_finished {
        Some((snap, idx)) => (Some(snap), Some(idx)),
        None => (None, None),
    }
}

/// Reads the live Portau match state directly from `Warframe.x64.exe` process memory.
///
/// Returns `Ok(None)` when no active/dealt `TauPoker` match is open in the game.
pub fn read_live_portau(pid: u32) -> Result<Option<PortauMemSnapshot>, String> {
    let proc = Process::open(pid)?;
    let cache_lock = CACHE.get_or_init(|| Mutex::new(None));
    let mut cached = {
        let g = cache_lock.lock().unwrap_or_else(|e| e.into_inner());
        g.filter(|c| c.pid == pid)
    };

    if cached.is_none() {
        let (mod_base, _) = proc.module_info(pid, "Warframe.x64.exe")?;
        if let Some(reg) = discover_lua_registry(&proc, mod_base) {
            let entry = CachedLua {
                pid,
                registry_table: reg,
                env_slot_hint: None,
            };
            *cache_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
            cached = Some(entry);
        } else {
            return Err("Lua VM registry not found in Warframe.x64.exe".to_owned());
        }
    }

    let c = cached.unwrap();
    let (snap, new_hint) = read_portau_from_registry(&proc, c.registry_table, c.env_slot_hint);
    if new_hint != c.env_slot_hint {
        let mut g = cache_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut cur) = *g {
            if cur.pid == pid {
                cur.env_slot_hint = new_hint;
            }
        }
    }
    Ok(snap)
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

    fn node(k_str_ptr: u64, val: [u8; 16]) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0..16].copy_from_slice(&val);
        b[16..32].copy_from_slice(&tv(k_str_ptr, LUA_TSTRING_TV));
        b
    }

    #[test]
    fn card_and_board_decoding_matches_taupoker_ids() {
        assert_eq!(decode_card_id(-1), 0);
        assert_eq!(decode_card_id(1), 1); // A
        assert_eq!(decode_card_id(13), 13); // K
        assert_eq!(decode_card_id(25), 12); // Q
        assert_eq!(decode_card_id(53), 14); // Joker
        assert_eq!(decode_card_id(56), 14); // Joker
        assert_eq!(decode_board_slot(-1), 0);
        assert_eq!(decode_board_slot(19), 1);
        assert_eq!(decode_board_slot(54), 2);
    }

    #[test]
    fn reads_portau_snapshot_from_fake_lua_registry() {
        let mut mem = FakeMem::new();
        let base = 0x0000_0159_0000_0000u64;

        // Strings
        let s_discard = base + 0x100;
        let s_update = base + 0x140;
        let s_board = base + 0x180;
        let s_players = base + 0x1C0;
        let s_dealt = base + 0x200;
        let s_state = base + 0x240;
        let s_lastview = base + 0x280;
        let s_hands = base + 0x2C0;
        let s_scores = base + 0x300;
        let s_myturn = base + 0x340;
        let s_cards_drawn = base + 0x380;
        let s_drawn_this_turn = base + 0x3C0;
        let s_deck = base + 0x400;
        mem.alloc_tstring(s_discard, "DiscardHand");
        mem.alloc_tstring(s_update, "Update");
        mem.alloc_tstring(s_board, "board");
        mem.alloc_tstring(s_players, "players");
        mem.alloc_tstring(s_dealt, "dealt");
        mem.alloc_tstring(s_state, "state");
        mem.alloc_tstring(s_lastview, "lastView");
        mem.alloc_tstring(s_hands, "hands");
        mem.alloc_tstring(s_scores, "scores");
        mem.alloc_tstring(s_myturn, "myTurn");
        mem.alloc_tstring(s_cards_drawn, "cardsDrawn");
        mem.alloc_tstring(s_drawn_this_turn, "drawnThisTurn");
        mem.alloc_tstring(s_deck, "deck");

        // Board array: slot 5 (6) normal (19), slot 6 (7) joker (54)
        let bd_arr = base + 0x1000;
        let mut bd_bytes = Vec::new();
        for i in 0..13 {
            let v = if i == 5 {
                19.0
            } else if i == 6 {
                54.0
            } else {
                -1.0
            };
            bd_bytes.extend_from_slice(&tv_f32(v));
        }
        mem.write(bd_arr, &bd_bytes);
        let bd_tbl = base + 0x1200;
        mem.write_table(bd_tbl, 13, bd_arr, 0, 0);

        // Hands: my=[Q(25), 9(9), J(37), JK(55)], opp=[8(8), 4(43), 6(32), A(1)]
        let h0_arr = base + 0x1300;
        let mut b0 = Vec::new();
        for v in [25.0, 9.0, 37.0, 55.0] {
            b0.extend_from_slice(&tv_f32(v));
        }
        mem.write(h0_arr, &b0);
        let h0_tbl = base + 0x1380;
        mem.write_table(h0_tbl, 4, h0_arr, 0, 0);

        let h1_arr = base + 0x1400;
        let mut b1 = Vec::new();
        for v in [8.0, 43.0, 32.0, 1.0] {
            b1.extend_from_slice(&tv_f32(v));
        }
        mem.write(h1_arr, &b1);
        let h1_tbl = base + 0x1480;
        mem.write_table(h1_tbl, 4, h1_arr, 0, 0);

        let hs_arr = base + 0x1500;
        let mut bhs = Vec::new();
        bhs.extend_from_slice(&tv(h0_tbl, LUA_TTABLE));
        bhs.extend_from_slice(&tv(h1_tbl, LUA_TTABLE));
        mem.write(hs_arr, &bhs);
        let hs_tbl = base + 0x1580;
        mem.write_table(hs_tbl, 2, hs_arr, 0, 0);

        // Scores [4, 7]
        let sc_arr = base + 0x1600;
        let mut bsc = Vec::new();
        bsc.extend_from_slice(&tv_f32(4.0));
        bsc.extend_from_slice(&tv_f32(7.0));
        mem.write(sc_arr, &bsc);
        let sc_tbl = base + 0x1680;
        mem.write_table(sc_tbl, 2, sc_arr, 0, 0);

        // drawnThisTurn: { [37.0] = true } -> marks my_hand[2] (id 37 = J) as fresh!
        let dtt_nodes = base + 0x1700;
        let mut dtt_node = [0u8; 32];
        dtt_node[0..16].copy_from_slice(&tv(1, LUA_TBOOL));
        dtt_node[16..32].copy_from_slice(&tv_f32(37.0));
        mem.write(dtt_nodes, &dtt_node);
        let dtt_tbl = base + 0x1780;
        mem.write_table(dtt_tbl, 0, 0, 0, dtt_nodes);

        // deck: [2 (2), 55 (JK), 13 (K), nil] -> LIFO pop order = [K(13), JK(14), 2(2)]
        let dk_arr = base + 0x1800;
        let mut bdk = Vec::new();
        bdk.extend_from_slice(&tv_f32(2.0));
        bdk.extend_from_slice(&tv_f32(55.0));
        bdk.extend_from_slice(&tv_f32(13.0));
        bdk.extend_from_slice(&tv(0, 0));
        mem.write(dk_arr, &bdk);
        let dk_tbl = base + 0x1880;
        mem.write_table(dk_tbl, 4, dk_arr, 0, 0);

        // lastView table (lsn = 3 -> 8 nodes)
        let lv_nodes = base + 0x2000;
        let mut blv = vec![0u8; 8 * 32];
        blv[0..32].copy_from_slice(&node(s_board, tv(bd_tbl, LUA_TTABLE)));
        blv[32..64].copy_from_slice(&node(s_hands, tv(hs_tbl, LUA_TTABLE)));
        blv[64..96].copy_from_slice(&node(s_scores, tv(sc_tbl, LUA_TTABLE)));
        blv[96..128].copy_from_slice(&node(s_myturn, tv(1, LUA_TBOOL)));
        blv[128..160].copy_from_slice(&node(s_cards_drawn, tv_f32(1.0)));
        blv[160..192].copy_from_slice(&node(s_drawn_this_turn, tv(dtt_tbl, LUA_TTABLE)));
        blv[192..224].copy_from_slice(&node(s_deck, tv(dk_tbl, LUA_TTABLE)));
        mem.write(lv_nodes, &blv);
        let lv_tbl = base + 0x2200;
        mem.write_table(lv_tbl, 0, 0, 3, lv_nodes);

        // players[2] with opp cardsDrawn = 2
        let p1_nodes = base + 0x2300;
        mem.write(p1_nodes, &node(s_cards_drawn, tv_f32(2.0)));
        let p1_tbl = base + 0x2380;
        mem.write_table(p1_tbl, 0, 0, 0, p1_nodes);
        let pl_arr = base + 0x2400;
        let mut bpl = Vec::new();
        bpl.extend_from_slice(&tv(p1_tbl, LUA_TTABLE));
        bpl.extend_from_slice(&tv(p1_tbl, LUA_TTABLE));
        mem.write(pl_arr, &bpl);
        let pl_tbl = base + 0x2480;
        mem.write_table(pl_tbl, 2, pl_arr, 0, 0);

        // core table (lsn = 3 -> 8 nodes)
        let core_nodes = base + 0x2600;
        let mut bcore = vec![0u8; 8 * 32];
        bcore[0..32].copy_from_slice(&node(s_board, tv(bd_tbl, LUA_TTABLE)));
        bcore[32..64].copy_from_slice(&node(s_players, tv(pl_tbl, LUA_TTABLE)));
        bcore[64..96].copy_from_slice(&node(s_dealt, tv(1, LUA_TBOOL)));
        bcore[96..128].copy_from_slice(&node(s_state, tv_f32(1.0)));
        bcore[128..160].copy_from_slice(&node(s_lastview, tv(lv_tbl, LUA_TTABLE)));
        mem.write(core_nodes, &bcore);
        let core_tbl = base + 0x2800;
        mem.write_table(core_tbl, 0, 0, 3, core_nodes);

        // Update closure with core_tbl at up[2]
        let upd_closure = base + 0x2900;
        let mut cbuf = [0u8; 128];
        cbuf[4] = 3;
        cbuf[32 + 2 * 16..32 + 3 * 16].copy_from_slice(&tv(core_tbl, LUA_TTABLE));
        mem.write(upd_closure, &cbuf);

        // TauPoker env table
        let env_nodes = base + 0x2A00;
        let mut benv = vec![0u8; 2 * 32];
        benv[0..32].copy_from_slice(&node(s_discard, tv(upd_closure, LUA_TFUNC)));
        benv[32..64].copy_from_slice(&node(s_update, tv(upd_closure, LUA_TFUNC)));
        mem.write(env_nodes, &benv);
        let env_tbl = base + 0x2B00;
        mem.write_table(env_tbl, 0, 0, 1, env_nodes);

        // Registry table pointing to env_tbl at slot 3
        let reg_arr = base + 0x3000;
        let mut breg = vec![0u8; 8 * 16];
        breg[3 * 16..4 * 16].copy_from_slice(&tv(env_tbl, LUA_TTABLE));
        mem.write(reg_arr, &breg);
        let reg_tbl = base + 0x3200;
        mem.write_table(reg_tbl, 8, reg_arr, 0, 0);

        let (snap, hint) = read_portau_from_registry(&mem, reg_tbl, None);
        assert_eq!(hint, Some(3));
        let snap = snap.expect("must read PortauMemSnapshot");
        assert!(snap.active);
        assert_eq!(snap.board[5], 1);
        assert_eq!(snap.board[6], 2);
        assert_eq!(snap.my_hand, [12, 9, 11, 14]);
        assert_eq!(snap.opp_hand, [8, 4, 6, 1]);
        assert_eq!(snap.my_score, 4);
        assert_eq!(snap.opp_score, 7);
        assert!(snap.my_turn);
        assert_eq!(snap.my_swaps_left, 3);
        assert_eq!(snap.opp_swaps_left, 2);
        assert_eq!(snap.fresh_mask, 1 << 2);
        assert_eq!(snap.deck_order, vec![13, 14, 2]);
    }

    #[test]
    fn locates_registry_from_global_state_adjacent_to_l_gt_when_gc_slot_is_null() {
        let mut mem = FakeMem::new();
        let base = 0x0000_0159_2000_0000u64;
        let g_ptr = base + 0x1000;
        let gt_ptr = base + 0x2000;
        let reg_ptr = base + 0x2040;

        mem.write_table(gt_ptr, 0, 0, 11, base + 0x3000);
        mem.write_table(reg_ptr, 4096, base + 0x4000, 11, base + 0x5000);

        // global_State with g+0x30 = 0 (volatile GC slot empty), l_gt at +0x610, l_registry at +0x620.
        let mut gbuf = vec![0u8; 0x800];
        gbuf[0x610..0x620].copy_from_slice(&tv(gt_ptr, LUA_TTABLE));
        gbuf[0x620..0x630].copy_from_slice(&tv(reg_ptr, LUA_TTABLE));
        mem.write(g_ptr, &gbuf);

        assert_eq!(read_registry_from_global_state(&mem, g_ptr, gt_ptr), Some(reg_ptr));
    }
}
