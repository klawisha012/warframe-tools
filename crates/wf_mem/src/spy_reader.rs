//! Read-only Fornax Spy vault console order reader (`GameRules::mMissionVars` + `FornaxSpyHackNodeA..E`
//! + `PortCounter(HackTotal)` + `Objective{A,B,C}MarkerInfo`).
//!
//! Strictly read-only via [`crate::geometry::Memory`]; zero Win32 calls, zero writes.

use std::sync::{OnceLock, RwLock};

use crate::geometry::Memory;
use crate::type_info::{read_intern_name, verify_type_inherits};
use crate::vitals::{CipherOp, StatCipher16, StatCipher32};

const MIN_HEAP_PTR: u64 = 0x0000_0001_0000_0000;
const MAX_USER_PTR: u64 = 0x0000_7FFF_FFFF_FFFF;

const CLIENT_REGION_ENTRY_BYTES: usize = 16;
const CLIENT_REGION_MAX_ENTRIES: usize = 256;

const GAMERULES_MISSION_VARS_FAST_OFF: u64 = 0xDB8;
const MISSION_VAR_STRIDE: usize = 32;
const MISSION_VAR_MAX_BYTES: usize = 8192;

// shortcut: fixed Entity script tag offset (+0x214) and PortCounter mCount offset (+0x4AA);
// resolve via PortCounter::Increment xref if a Warframe patch shifts Entity layout.
const ENTITY_TAG_SYM_OFF: u64 = 0x214;
const PORT_COUNTER_COUNT_OFF: u64 = 0x4AA;

const VAULT_CONSOLE_RADIUS_SQ: f32 = 40.0 * 40.0;
const VAULT_COUNTER_RADIUS_SQ: f32 = 25.0 * 25.0;
const NODE_HEAD_PAIR_RADIUS_SQ: f32 = 3.5 * 3.5;

/// Live marker for a Fornax Spy console that still needs to be hacked in the current vault sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct SpyConsoleMarker {
    /// Vault letter (`"A"`, `"B"`, or `"C"`).
    pub vault: String,
    /// Physical console index `1..=5` (`FornaxSpyHackNodeA..E`).
    pub node_index: u8,
    /// Remaining 1-based steps to hack this console (e.g. `[1]`, or `[2, 3]` for repeated digits like `155`).
    pub steps: Vec<u8>,
    /// `true` when this console is the immediate next step to press.
    pub is_next: bool,
    /// World 3D position of the console interaction head (`FornaxNodeHack`, or `FornaxSpyHackNode` + 1.3 m Y).
    pub pos: [f32; 3],
}

/// Lightweight borrowed entity view passed from `wf_mem::reader::tick`.
pub struct RawSpyEntity<'a> {
    pub address: u64,
    pub hierarchy: &'a [String],
    pub pos: [f32; 3],
}

static LIVE_SPY_CONSOLES: OnceLock<RwLock<Vec<SpyConsoleMarker>>> = OnceLock::new();

fn spy_cell() -> &'static RwLock<Vec<SpyConsoleMarker>> {
    LIVE_SPY_CONSOLES.get_or_init(|| RwLock::new(Vec::new()))
}

pub fn publish_live_spy_consoles(markers: Vec<SpyConsoleMarker>) {
    if let Ok(mut g) = spy_cell().write() {
        *g = markers;
    }
}

pub fn latest_spy_consoles() -> Vec<SpyConsoleMarker> {
    spy_cell().read().map(|g| g.clone()).unwrap_or_default()
}

#[inline]
fn is_heap_ptr(p: u64) -> bool {
    (MIN_HEAP_PTR..=MAX_USER_PTR).contains(&p) && (p & 7) == 0
}

#[inline]
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn read_u16<M: Memory>(mem: &M, addr: u64) -> Option<u16> {
    let mut b = [0u8; 2];
    mem.read(addr, &mut b).then(|| u16::from_le_bytes(b))
}

fn read_u32<M: Memory>(mem: &M, addr: u64) -> Option<u32> {
    let mut b = [0u8; 4];
    mem.read(addr, &mut b).then(|| u32::from_le_bytes(b))
}

fn read_u64<M: Memory>(mem: &M, addr: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    mem.read(addr, &mut b).then(|| u64::from_le_bytes(b))
}

/// Parses a 3-digit Fornax Spy vault code (`111..=555`, each digit in `1..=5`) into `[step1, step2, step3]`.
pub fn decode_vault_code(code: u32) -> Option<[u8; 3]> {
    if !(111..=555).contains(&code) {
        return None;
    }
    let d1 = (code / 100) as u8;
    let d2 = ((code / 10) % 10) as u8;
    let d3 = (code % 10) as u8;
    if (1..=5).contains(&d1) && (1..=5).contains(&d2) && (1..=5).contains(&d3) {
        Some([d1, d2, d3])
    } else {
        None
    }
}

fn node_index_from_class_name(name: &str) -> Option<u8> {
    let suffix = name.strip_prefix("FornaxSpyHackNode")?;
    match suffix {
        "A" => Some(1),
        "B" => Some(2),
        "C" => Some(3),
        "D" => Some(4),
        "E" => Some(5),
        _ => None,
    }
}

fn vault_slot_from_marker_class(name: &str) -> Option<(usize, &'static str)> {
    match name {
        "ObjectiveAMarkerInfo" => Some((0, "A")),
        "ObjectiveBMarkerInfo" => Some((1, "B")),
        "ObjectiveCMarkerInfo" => Some((2, "C")),
        _ => None,
    }
}

/// Decodes a `PortCounter` `Obfuscated<u16>` count, tolerating `Add`/`Sub`/`Xor` shadow masks.
fn read_port_counter_count<M: Memory>(mem: &M, addr: u64, cipher: StatCipher16) -> Option<u16> {
    if !cipher.is_valid() {
        return None;
    }
    let field_addr = addr.checked_add(PORT_COUNTER_COUNT_OFF)?;
    let shadow = read_u16(mem, field_addr.checked_sub(2)?)?;
    let raw = read_u16(mem, field_addr)?;
    let shadow_ok = cipher.shadow_matches(raw, shadow)
        || raw.wrapping_sub(shadow) == cipher.shadow_mask
        || raw.wrapping_add(cipher.shadow_mask) == shadow;
    if !shadow_ok {
        return None;
    }
    let rot = raw.rotate_left(cipher.rot_left as u32);
    let addr_part = (field_addr >> cipher.addr_shift) as u16;
    let val = match cipher.value_op {
        CipherOp::Xor => rot ^ addr_part ^ cipher.key,
        CipherOp::Add => rot.wrapping_add(cipher.key.wrapping_sub(addr_part)),
        CipherOp::SubXor => rot.wrapping_sub(addr_part) ^ cipher.key,
        CipherOp::XorSub => (rot ^ addr_part).wrapping_sub(cipher.key),
    };
    (val <= 10).then_some(val)
}

fn find_game_rules_object<M: Memory>(
    mem: &M,
    base: u64,
    client_region_array_rva: u64,
    intern_table_rva: u64,
) -> Option<u64> {
    if client_region_array_rva == 0 || intern_table_rva == 0 {
        return None;
    }
    let mut hdr = [0u8; 12];
    if !mem.read(base.checked_add(client_region_array_rva)?, &mut hdr) {
        return None;
    }
    let array_ptr = u64::from_le_bytes(hdr[0..8].try_into().ok()?);
    let byte_len = u32::from_le_bytes(hdr[8..12].try_into().ok()?) as usize;
    if !is_heap_ptr(array_ptr)
        || byte_len < CLIENT_REGION_ENTRY_BYTES
        || byte_len % CLIENT_REGION_ENTRY_BYTES != 0
    {
        return None;
    }
    let count = (byte_len / CLIENT_REGION_ENTRY_BYTES).min(CLIENT_REGION_MAX_ENTRIES);
    let mut entries = vec![0u8; count * CLIENT_REGION_ENTRY_BYTES];
    if !mem.read(array_ptr, &mut entries) {
        return None;
    }
    for chunk in entries.chunks_exact(CLIENT_REGION_ENTRY_BYTES) {
        let cell = u64::from_le_bytes(chunk[8..16].try_into().ok()?);
        if !is_heap_ptr(cell) {
            continue;
        }
        let Some(obj) = read_u64(mem, cell).filter(|&p| is_heap_ptr(p)) else {
            continue;
        };
        if verify_type_inherits(mem, base, intern_table_rva, obj, "GameRules") {
            return Some(obj);
        }
    }
    None
}

fn parse_mission_vars_table<M: Memory>(
    mem: &M,
    intern_table: u64,
    table_ptr: u64,
    byte_len: usize,
    cipher_u32: StatCipher32,
) -> Option<[Option<[u8; 3]>; 3]> {
    if !is_heap_ptr(table_ptr)
        || byte_len == 0
        || byte_len > MISSION_VAR_MAX_BYTES
        || byte_len % MISSION_VAR_STRIDE != 0
    {
        return None;
    }
    let mut buf = vec![0u8; byte_len];
    if !mem.read(table_ptr, &mut buf) {
        return None;
    }
    let mut codes: [Option<[u8; 3]>; 3] = [None, None, None];
    let mut matched_any = false;
    for (idx, chunk) in buf.chunks_exact(MISSION_VAR_STRIDE).enumerate() {
        let sym = u32::from_le_bytes(chunk[0x0C..0x10].try_into().ok()?);
        let Some(name) = read_intern_name(mem, intern_table, sym) else {
            continue;
        };
        let slot = match name.as_str() {
            "VaultCodeOne" => 0,
            "VaultCodeTwo" => 1,
            "VaultCodeThree" => 2,
            _ => continue,
        };
        let shadow = u32::from_le_bytes(chunk[0x18..0x1C].try_into().ok()?);
        let raw = u32::from_le_bytes(chunk[0x1C..0x20].try_into().ok()?);
        let field_addr = table_ptr.wrapping_add((idx * MISSION_VAR_STRIDE + 0x1C) as u64);
        if let Some(val) = cipher_u32.decode_u32(raw, shadow, field_addr) {
            if let Some(digits) = decode_vault_code(val) {
                codes[slot] = Some(digits);
                matched_any = true;
            }
        }
    }
    matched_any.then_some(codes)
}

fn read_vault_codes_from_game_rules<M: Memory>(
    mem: &M,
    base: u64,
    client_region_array_rva: u64,
    intern_table_rva: u64,
    intern_table: u64,
    cipher_u32: StatCipher32,
) -> Option<[Option<[u8; 3]>; 3]> {
    if !cipher_u32.is_valid() {
        return None;
    }
    let game_rules = find_game_rules_object(mem, base, client_region_array_rva, intern_table_rva)?;

    // Fast path: verified mMissionVars vector offset (+0xDB8).
    let mut fast_hdr = [0u8; 12];
    if mem.read(game_rules.wrapping_add(GAMERULES_MISSION_VARS_FAST_OFF), &mut fast_hdr) {
        let ptr = u64::from_le_bytes(fast_hdr[0..8].try_into().ok()?);
        let len = u32::from_le_bytes(fast_hdr[8..12].try_into().ok()?) as usize;
        if let Some(codes) = parse_mission_vars_table(mem, intern_table, ptr, len, cipher_u32) {
            return Some(codes);
        }
    }

    // Fallback scan across GameRules (+0xB00..+0x1000) in case an update shifts mMissionVars.
    let mut scan = [0u8; 0x500];
    if !mem.read(game_rules.wrapping_add(0xB00), &mut scan) {
        return None;
    }
    for off in (0..scan.len().saturating_sub(12)).step_by(8) {
        if 0xB00 + off as u64 == GAMERULES_MISSION_VARS_FAST_OFF {
            continue;
        }
        let ptr = u64::from_le_bytes(scan[off..off + 8].try_into().ok()?);
        let len = u32::from_le_bytes(scan[off + 8..off + 12].try_into().ok()?) as usize;
        if let Some(codes) = parse_mission_vars_table(mem, intern_table, ptr, len, cipher_u32) {
            return Some(codes);
        }
    }
    None
}

/// Extracts live ordered console markers for all active Fornax Spy vaults.
/// Returns empty immediately with zero memory reads outside Fornax Spy missions.
pub fn extract_spy_consoles_with_mem<M: Memory>(
    mem: &M,
    base: u64,
    client_region_array_rva: u64,
    intern_table_rva: u64,
    cipher_u32: StatCipher32,
    cipher_u16: StatCipher16,
    entities: &[RawSpyEntity<'_>],
) -> Vec<SpyConsoleMarker> {
    if intern_table_rva == 0 {
        return Vec::new();
    }
    // Fast-exit when no Fornax Spy hack nodes exist in the current mission.
    let has_nodes = entities.iter().any(|e| {
        e.hierarchy
            .first()
            .is_some_and(|n| node_index_from_class_name(n).is_some())
    });
    if !has_nodes {
        return Vec::new();
    }
    let Some(intern_table) = read_u64(mem, base.wrapping_add(intern_table_rva)).filter(|&p| is_heap_ptr(p)) else {
        return Vec::new();
    };
    let Some(vault_codes) = read_vault_codes_from_game_rules(
        mem,
        base,
        client_region_array_rva,
        intern_table_rva,
        intern_table,
        cipher_u32,
    ) else {
        return Vec::new();
    };

    let mut vaults: Vec<(usize, &'static str, [f32; 3])> = Vec::new();
    let mut nodes: Vec<(u8, [f32; 3])> = Vec::new();
    let mut action_heads: Vec<[f32; 3]> = Vec::new();
    let mut counters: Vec<([f32; 3], u16)> = Vec::new();

    for e in entities {
        let Some(cls) = e.hierarchy.first().map(String::as_str) else {
            continue;
        };
        if let Some((slot, letter)) = vault_slot_from_marker_class(cls) {
            vaults.push((slot, letter, e.pos));
        } else if let Some(fallback_idx) = node_index_from_class_name(cls) {
            let tag_idx = read_u32(mem, e.address.wrapping_add(ENTITY_TAG_SYM_OFF))
                .and_then(|sym| read_intern_name(mem, intern_table, sym))
                .and_then(|s| s.parse::<u8>().ok())
                .filter(|&n| (1..=5).contains(&n));
            nodes.push((tag_idx.unwrap_or(fallback_idx), e.pos));
        } else if cls == "FornaxNodeHack" {
            action_heads.push(e.pos);
        } else if cls == "PortCounter" {
            let is_hack_total = read_u32(mem, e.address.wrapping_add(ENTITY_TAG_SYM_OFF))
                .and_then(|sym| read_intern_name(mem, intern_table, sym))
                .is_some_and(|s| s == "HackTotal");
            if is_hack_total {
                if let Some(count) = read_port_counter_count(mem, e.address, cipher_u16) {
                    counters.push((e.pos, count));
                }
            }
        }
    }

    if vaults.is_empty() || nodes.is_empty() {
        return Vec::new();
    }

    // Resolve hacked count per vault from the nearest HackTotal PortCounter.
    let vault_hacked: Vec<u8> = vaults
        .iter()
        .map(|&(_, _, vpos)| {
            counters
                .iter()
                .filter_map(|&(cpos, count)| {
                    let d2 = dist_sq(vpos, cpos);
                    (d2 <= VAULT_COUNTER_RADIUS_SQ).then_some((d2, count))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, c)| c.min(3) as u8)
                .unwrap_or(0)
        })
        .collect();

    let mut out = Vec::new();
    for &(node_index, base_pos) in &nodes {
        // Assign console to the nearest active vault marker within 40 m.
        let Some((vi, &(slot, letter, _))) = vaults
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let d2 = dist_sq(base_pos, v.2);
                (d2 <= VAULT_CONSOLE_RADIUS_SQ).then_some((d2, i, v))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i, v)| (i, v))
        else {
            continue;
        };
        let Some(code) = vault_codes[slot] else {
            continue;
        };
        let hacked = vault_hacked[vi];
        if hacked >= 3 {
            continue;
        }
        let steps: Vec<u8> = ((hacked as usize)..3)
            .filter(|&step_idx| code[step_idx] == node_index)
            .map(|step_idx| (step_idx + 1) as u8)
            .collect();
        if steps.is_empty() {
            continue;
        }
        let pos = action_heads
            .iter()
            .copied()
            .filter_map(|hp| {
                let d2 = dist_sq(base_pos, hp);
                (d2 <= NODE_HEAD_PAIR_RADIUS_SQ).then_some((d2, hp))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, hp)| hp)
            .unwrap_or([base_pos[0], base_pos[1] + 1.3, base_pos[2]]);
        out.push(SpyConsoleMarker {
            vault: letter.to_owned(),
            node_index,
            is_next: steps[0] == hacked + 1,
            steps,
            pos,
        });
    }

    out.sort_by(|a, b| {
        a.vault
            .cmp(&b.vault)
            .then_with(|| a.steps[0].cmp(&b.steps[0]))
            .then_with(|| a.node_index.cmp(&b.node_index))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vitals::ShadowOp;
    use std::collections::HashMap;

    struct FakeMem {
        bytes: HashMap<u64, u8>,
    }

    impl FakeMem {
        fn new() -> Self {
            Self {
                bytes: HashMap::new(),
            }
        }
        fn write(&mut self, addr: u64, data: &[u8]) {
            for (i, &b) in data.iter().enumerate() {
                self.bytes.insert(addr + i as u64, b);
            }
        }
        fn write_u16(&mut self, addr: u64, v: u16) {
            self.write(addr, &v.to_le_bytes());
        }
        fn write_u32(&mut self, addr: u64, v: u32) {
            self.write(addr, &v.to_le_bytes());
        }
        fn write_u64(&mut self, addr: u64, v: u64) {
            self.write(addr, &v.to_le_bytes());
        }
        fn intern(&mut self, table: u64, bucket_base: u64, bucket: u16, off: u16, s: &str) -> u32 {
            let bptr = bucket_base + (bucket as u64) * 0x400;
            self.write_u64(table + (bucket as u64) * 16, bptr);
            self.write(bptr + off as u64, s.as_bytes());
            self.write(bptr + off as u64 + s.len() as u64, &[0]);
            ((off as u32) << 16) | (bucket as u32)
        }
    }

    impl Memory for FakeMem {
        fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
            for (i, slot) in buf.iter_mut().enumerate() {
                let Some(&b) = self.bytes.get(&(addr + i as u64)) else {
                    return false;
                };
                *slot = b;
            }
            true
        }
    }

    #[test]
    fn decodes_valid_fornax_vault_codes_and_rejects_invalid() {
        assert_eq!(decode_vault_code(155), Some([1, 5, 5]));
        assert_eq!(decode_vault_code(142), Some([1, 4, 2]));
        assert_eq!(decode_vault_code(235), Some([2, 3, 5]));
        assert_eq!(decode_vault_code(0), None);
        assert_eq!(decode_vault_code(105), None);
        assert_eq!(decode_vault_code(162), None);
        assert_eq!(decode_vault_code(1234), None);
    }

    #[test]
    fn extracts_ordered_consoles_handles_repeated_digits_and_advances_progress() {
        let mut mem = FakeMem::new();
        let base = 0x0000_7FF7_0000_0000_u64;
        let intern_rva = 0x2000_u64;
        let client_rva = 0x3000_u64;
        let intern_table = 0x0000_012E_0010_0000_u64;
        let bucket_base = 0x0000_012E_0020_0000_u64;
        mem.write_u64(base + intern_rva, intern_table);

        let sym_gr = mem.intern(intern_table, bucket_base, 1, 0, "GameRules");
        let sym_vc1 = mem.intern(intern_table, bucket_base, 2, 0, "VaultCodeOne");
        let sym_vc2 = mem.intern(intern_table, bucket_base, 2, 32, "VaultCodeTwo");
        let sym_hack_total = mem.intern(intern_table, bucket_base, 2, 64, "HackTotal");
        let sym_1 = mem.intern(intern_table, bucket_base, 3, 0, "1");
        let sym_2 = mem.intern(intern_table, bucket_base, 3, 8, "2");
        let sym_3 = mem.intern(intern_table, bucket_base, 3, 16, "3");
        let sym_4 = mem.intern(intern_table, bucket_base, 3, 24, "4");
        let sym_5 = mem.intern(intern_table, bucket_base, 3, 32, "5");

        let ti_gr = 0x0000_012E_0030_0000_u64;
        mem.write(ti_gr, &[0u8; 0x30]);
        mem.write_u64(ti_gr + 0x18, 0);
        mem.write_u32(ti_gr + 0x2C, sym_gr);

        let client_arr = 0x0000_012E_0040_0000_u64;
        let gr_cell = 0x0000_012E_0041_0000_u64;
        let gr_obj = 0x0000_012E_0042_0000_u64;
        let vars_tbl = 0x0000_012E_0043_0000_u64;
        mem.write(vars_tbl, &[0u8; 64]);

        mem.write_u64(base + client_rva, client_arr);
        mem.write_u32(base + client_rva + 8, 16);
        mem.write_u64(client_arr, 1);
        mem.write_u64(client_arr + 8, gr_cell);
        mem.write_u64(gr_cell, gr_obj);
        mem.write_u64(gr_obj + 0x08, ti_gr);
        mem.write_u64(gr_obj + GAMERULES_MISSION_VARS_FAST_OFF, vars_tbl);
        mem.write_u32(gr_obj + GAMERULES_MISSION_VARS_FAST_OFF + 8, 64);

        let cipher_u32 = StatCipher32 {
            addr_shift: 4,
            rot_left: 12,
            value_op: CipherOp::Xor,
            key: 0x15B6_B0C1,
            shadow_op: ShadowOp::Add,
            shadow_mask: 0xE1BD_33B4,
        };
        let cipher_u16 = StatCipher16 {
            addr_shift: 5,
            rot_left: 12,
            value_op: CipherOp::Xor,
            key: 0x7E36,
            shadow_op: ShadowOp::Xor, // intentionally mismatched to test Sub/Add tolerance
            shadow_mask: 0x48C6,
        };

        // Vault A = 155 (repeated 5!), Vault B = 142
        let (raw1, sh1) = cipher_u32.encode_u32(155, vars_tbl + 0x1C);
        mem.write_u32(vars_tbl + 0x0C, sym_vc1);
        mem.write_u32(vars_tbl + 0x18, sh1);
        mem.write_u32(vars_tbl + 0x1C, raw1);

        let (raw2, sh2) = cipher_u32.encode_u32(142, vars_tbl + 0x20 + 0x1C);
        mem.write_u32(vars_tbl + 0x20 + 0x0C, sym_vc2);
        mem.write_u32(vars_tbl + 0x20 + 0x18, sh2);
        mem.write_u32(vars_tbl + 0x20 + 0x1C, raw2);

        let pc_a = 0x0000_012E_0050_0000_u64;
        mem.write_u32(pc_a + ENTITY_TAG_SYM_OFF, sym_hack_total);
        let write_pc = |m: &mut FakeMem, addr: u64, count: u16| {
            let fa = addr + PORT_COUNTER_COUNT_OFF;
            let pre = count ^ ((fa >> 5) as u16) ^ 0x7E36;
            let raw = pre.rotate_right(12);
            let sh = raw.wrapping_sub(0x48C6);
            m.write_u16(fa - 2, sh);
            m.write_u16(fa, raw);
        };
        write_pc(&mut mem, pc_a, 0);

        let node_addrs = [
            0x0000_012E_0060_0000_u64,
            0x0000_012E_0060_1000_u64,
            0x0000_012E_0060_2000_u64,
            0x0000_012E_0060_3000_u64,
            0x0000_012E_0060_4000_u64,
        ];
        for (a, s) in node_addrs.iter().zip([sym_1, sym_2, sym_3, sym_4, sym_5]) {
            mem.write_u32(a + ENTITY_TAG_SYM_OFF, s);
        }

        let h_va = vec!["ObjectiveAMarkerInfo".to_owned()];
        let h_na = vec!["FornaxSpyHackNodeA".to_owned()];
        let h_nb = vec!["FornaxSpyHackNodeB".to_owned()];
        let h_nc = vec!["FornaxSpyHackNodeC".to_owned()];
        let h_nd = vec!["FornaxSpyHackNodeD".to_owned()];
        let h_ne = vec!["FornaxSpyHackNodeE".to_owned()];
        let h_act = vec!["FornaxNodeHack".to_owned()];
        let h_pc = vec!["PortCounter".to_owned()];

        let entities = vec![
            RawSpyEntity { address: 0x100, hierarchy: &h_va, pos: [100.0, 10.0, 0.0] },
            RawSpyEntity { address: pc_a, hierarchy: &h_pc, pos: [101.0, 14.0, 0.0] },
            RawSpyEntity { address: node_addrs[0], hierarchy: &h_na, pos: [100.0, 10.0, 4.0] },
            RawSpyEntity { address: node_addrs[1], hierarchy: &h_nb, pos: [102.5, 10.0, 4.0] },
            RawSpyEntity { address: node_addrs[2], hierarchy: &h_nc, pos: [105.0, 10.0, 4.0] },
            RawSpyEntity { address: node_addrs[3], hierarchy: &h_nd, pos: [107.5, 10.0, 4.0] },
            RawSpyEntity { address: node_addrs[4], hierarchy: &h_ne, pos: [110.0, 10.0, 4.0] },
            RawSpyEntity { address: 0x200, hierarchy: &h_act, pos: [100.0, 11.3, 4.2] },
            RawSpyEntity { address: 0x201, hierarchy: &h_act, pos: [110.0, 11.3, 4.2] },
        ];

        // Hacked = 0 -> console 1 is step [1] (next), console 5 is steps [2, 3].
        let m0 = extract_spy_consoles_with_mem(&mem, base, client_rva, intern_rva, cipher_u32, cipher_u16, &entities);
        assert_eq!(m0.len(), 2);
        assert_eq!(m0[0].node_index, 1);
        assert_eq!(m0[0].steps, vec![1]);
        assert!(m0[0].is_next);
        assert_eq!(m0[0].pos, [100.0, 11.3, 4.2]);
        assert_eq!(m0[1].node_index, 5);
        assert_eq!(m0[1].steps, vec![2, 3]);
        assert!(!m0[1].is_next);

        // Hacked = 1 -> only console 5 remains with steps [2, 3] and is_next = true.
        write_pc(&mut mem, pc_a, 1);
        let m1 = extract_spy_consoles_with_mem(&mem, base, client_rva, intern_rva, cipher_u32, cipher_u16, &entities);
        assert_eq!(m1.len(), 1);
        assert_eq!(m1[0].node_index, 5);
        assert_eq!(m1[0].steps, vec![2, 3]);
        assert!(m1[0].is_next);

        // Hacked = 3 -> vault complete, zero markers.
        write_pc(&mut mem, pc_a, 3);
        let m3 = extract_spy_consoles_with_mem(&mem, base, client_rva, intern_rva, cipher_u32, cipher_u16, &entities);
        assert!(m3.is_empty());
    }

    #[test]
    #[ignore]
    fn resolves_u32_cipher_from_real_warframe_exe() {
        let pe = std::fs::read(r"A:\SteamLibrary\steamapps\common\Warframe\Warframe.x64.exe")
            .expect("Warframe.x64.exe must exist locally");
        let c = crate::vitals::resolve_u32_cipher_from_pe_bytes(&pe)
            .expect("cipher_u32 must resolve from Warframe.x64.exe");
        assert!(c.is_valid(), "cipher={c:?}");
        eprintln!("Resolved live cipher_u32: {c:?}");
    }
}
