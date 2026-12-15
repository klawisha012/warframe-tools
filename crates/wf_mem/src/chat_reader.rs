//! Read-only Lua VM memory reader for Warframe's in-game chat (`/Lotus/Interface/ChatRedux.lua`).
//!
//! Zero hardcoded RVAs: reuses `portau_reader::discover_lua_registry` and walks `ChatRedux.lua`'s
//! `mWindow` table (`mIsConnected`, `mActivePanelName`, `mUser`, `mPanelList[panel].mLineLog`).

use std::sync::{Mutex, OnceLock};

use crate::geometry::Memory;
use crate::portau_reader::discover_lua_registry;
use crate::reader::Process;

const LUA_TBOOL: u8 = 1;
const LUA_TNUMBER: u8 = 3;
const LUA_TSTRING_TV: u8 = 6;
const LUA_TTABLE: u8 = 7;

const MIN_HEAP_PTR: u64 = 0x0000_0001_0000_0000;
const MAX_USER_PTR: u64 = 0x0000_7FFF_FFFF_FFFF;
const MAX_STRING_LEN: usize = 4096;
const MAX_LINE_LOG: usize = 256;
const MAX_PANELS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatMessageMem {
    pub sender: Option<String>,
    pub timestamp: String,
    pub text: String,
    pub message_type: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatChannelMem {
    pub id: String,
    pub name: String,
    pub channel_type: i32,
    pub active: bool,
    pub messages: Vec<ChatMessageMem>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatMemSnapshot {
    pub connected: bool,
    pub user: String,
    pub active_channel: String,
    pub channels: Vec<ChatChannelMem>,
}

#[derive(Clone, Copy, Debug)]
struct CachedChatLua {
    pid: u32,
    registry_table: u64,
    env_slot_hint: Option<usize>,
}

static CACHE: OnceLock<Mutex<Option<CachedChatLua>>> = OnceLock::new();

#[inline]
fn is_heap_ptr(p: u64) -> bool {
    (MIN_HEAP_PTR..=MAX_USER_PTR).contains(&p) && (p & 7) == 0
}

#[inline]
fn tv_type_low(meta: u64) -> u8 {
    ((meta >> 32) & 0x0F) as u8
}

#[inline]
fn tv_bool(val: u64, meta: u64) -> Option<bool> {
    (tv_type_low(meta) == LUA_TBOOL).then_some((val & 1) != 0)
}

#[inline]
fn tv_num(val: u64, meta: u64) -> Option<f32> {
    if tv_type_low(meta) != LUA_TNUMBER {
        return None;
    }
    let f = f32::from_bits(val as u32);
    f.is_finite().then_some(f)
}

/// Reads an Evolution Lua VM `TString` regardless of GC mark color in `hdr[1]`.
fn read_tstring(mem: &dyn Memory, addr: u64) -> Option<String> {
    if !is_heap_ptr(addr) {
        return None;
    }
    let mut hdr = [0u8; 24];
    if !mem.read(addr, &mut hdr) || (hdr[0] & 0x0F) != LUA_TSTRING_TV {
        return None;
    }
    let len = u32::from_le_bytes(hdr[20..24].try_into().ok()?) as usize;
    if len == 0 {
        return Some(String::new());
    }
    if len > MAX_STRING_LEN {
        return None;
    }
    let mut raw = vec![0u8; len];
    if !mem.read(addr + 24, &mut raw) {
        return None;
    }
    Some(String::from_utf8_lossy(&raw).into_owned())
}

/// Removes Warframe's Private Use Area platform/icon glyphs (`U+E000..=U+F8FF`).
pub fn strip_pua_glyphs(s: &str) -> String {
    s.chars()
        .filter(|&c| !('\u{E000}'..='\u{F8FF}').contains(&c))
        .collect::<String>()
        .trim()
        .to_owned()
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
    if hdr.lsizenode > 12 || !is_heap_ptr(hdr.node_ptr) {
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

fn table_get_string(mem: &dyn Memory, table_addr: u64, key: &str) -> Option<String> {
    let (v, m) = table_get_field(mem, table_addr, key)?;
    (tv_type_low(m) == LUA_TSTRING_TV).then(|| read_tstring(mem, v))?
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

fn read_string_keyed_tables(mem: &dyn Memory, table_addr: u64, max_entries: usize) -> Vec<(String, u64)> {
    let Some(hdr) = read_table_header(mem, table_addr) else {
        return Vec::new();
    };
    if hdr.lsizenode > 10 || !is_heap_ptr(hdr.node_ptr) {
        return Vec::new();
    }
    let n = 1usize << hdr.lsizenode;
    let mut nbuf = vec![0u8; n * 32];
    if !mem.read(hdr.node_ptr, &mut nbuf) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..n {
        let off = i * 32;
        let vm = u64::from_le_bytes(nbuf[off + 8..off + 16].try_into().unwrap());
        if tv_type_low(vm) != LUA_TTABLE {
            continue;
        }
        let km = u64::from_le_bytes(nbuf[off + 24..off + 32].try_into().unwrap());
        if tv_type_low(km) != LUA_TSTRING_TV {
            continue;
        }
        let vq = u64::from_le_bytes(nbuf[off..off + 8].try_into().unwrap());
        let kq = u64::from_le_bytes(nbuf[off + 16..off + 24].try_into().unwrap());
        if !is_heap_ptr(vq) {
            continue;
        }
        if let Some(k) = read_tstring(mem, kq) {
            out.push((k, vq));
            if out.len() >= max_entries {
                break;
            }
        }
    }
    out
}

fn parse_message_table(mem: &dyn Memory, msg_table: u64) -> Option<ChatMessageMem> {
    let raw_text = table_get_string(mem, msg_table, "text")?;
    let sender = table_get_string(mem, msg_table, "sender")
        .map(|s| strip_pua_glyphs(&s))
        .filter(|s| !s.is_empty());
    let timestamp = table_get_string(mem, msg_table, "timeStamp")
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let message_type = table_get_field(mem, msg_table, "messageType")
        .and_then(|(v, m)| tv_num(v, m))
        .map(|f| f.round() as i32)
        .unwrap_or(-1);

    let mut text = strip_pua_glyphs(&raw_text);
    // Warframe stores `"<sender>: <body>"` in `text` for player messages; strip the duplicate prefix.
    if let Some(ref who) = sender {
        if let Some(rest) = text.strip_prefix(who.as_str()) {
            if let Some(body) = rest.strip_prefix(": ") {
                text = body.trim().to_owned();
            }
        }
    }

    Some(ChatMessageMem {
        sender,
        timestamp,
        text,
        message_type,
    })
}

fn parse_panel_table(mem: &dyn Memory, key: &str, panel_table: u64, active_panel: &str) -> ChatChannelMem {
    let raw_id = table_get_string(mem, panel_table, "mChannelName").unwrap_or_else(|| key.to_owned());
    let id = strip_pua_glyphs(&raw_id);
    let friendly = table_get_string(mem, panel_table, "mFriendlyName")
        .map(|s| strip_pua_glyphs(&s))
        .filter(|s| !s.is_empty());
    let name = friendly.unwrap_or_else(|| id.clone());
    let channel_type = table_get_field(mem, panel_table, "mChannelType")
        .and_then(|(v, m)| tv_num(v, m))
        .map(|f| f.round() as i32)
        .unwrap_or(99);
    let active = table_get_field(mem, panel_table, "mIsActive")
        .and_then(|(v, m)| tv_bool(v, m))
        .unwrap_or_else(|| !active_panel.is_empty() && (raw_id == active_panel || id == active_panel));

    let mut messages = Vec::new();
    if let Some((log_ptr, log_meta)) = table_get_field(mem, panel_table, "mLineLog") {
        if tv_type_low(log_meta) == LUA_TTABLE && is_heap_ptr(log_ptr) {
            for (vq, vm) in read_array_tvalues(mem, log_ptr, MAX_LINE_LOG) {
                if tv_type_low(vm) == LUA_TTABLE && is_heap_ptr(vq) {
                    if let Some(msg) = parse_message_table(mem, vq) {
                        messages.push(msg);
                    }
                }
            }
        }
    }

    ChatChannelMem {
        id,
        name,
        channel_type,
        active,
        messages,
    }
}

fn read_chat_from_env(mem: &dyn Memory, env_table: u64) -> Option<ChatMemSnapshot> {
    let (win_ptr, win_meta) = table_get_field(mem, env_table, "mWindow")?;
    if tv_type_low(win_meta) != LUA_TTABLE || !is_heap_ptr(win_ptr) {
        return None;
    }
    let (panels_ptr, panels_meta) = table_get_field(mem, win_ptr, "mPanelList")?;
    if tv_type_low(panels_meta) != LUA_TTABLE || !is_heap_ptr(panels_ptr) {
        return None;
    }
    let connected = table_get_field(mem, win_ptr, "mIsConnected")
        .and_then(|(v, m)| tv_bool(v, m))
        .unwrap_or(false);
    let user = table_get_string(mem, win_ptr, "mUser")
        .map(|s| strip_pua_glyphs(&s))
        .unwrap_or_default();
    let raw_active = table_get_string(mem, win_ptr, "mActivePanelName").unwrap_or_default();
    let active_channel = strip_pua_glyphs(&raw_active);

    let mut channels: Vec<ChatChannelMem> = read_string_keyed_tables(mem, panels_ptr, MAX_PANELS)
        .into_iter()
        .map(|(k, ptr)| parse_panel_table(mem, &k, ptr, &raw_active))
        .collect();
    channels.sort_by(|a, b| {
        a.channel_type
            .cmp(&b.channel_type)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });

    Some(ChatMemSnapshot {
        connected,
        user,
        active_channel,
        channels,
    })
}

pub fn read_chat_from_registry(
    mem: &dyn Memory,
    registry_table: u64,
    env_slot_hint: Option<usize>,
) -> (Option<ChatMemSnapshot>, Option<usize>) {
    let arr = read_array_tvalues(mem, registry_table, 8192);
    if arr.is_empty() {
        return (None, None);
    }
    if let Some(idx) = env_slot_hint {
        if let Some(&(vq, vm)) = arr.get(idx) {
            if tv_type_low(vm) == LUA_TTABLE {
                if let Some(snap) = read_chat_from_env(mem, vq) {
                    return (Some(snap), Some(idx));
                }
            }
        }
    }
    for (i, &(vq, vm)) in arr.iter().enumerate() {
        if Some(i) == env_slot_hint || tv_type_low(vm) != LUA_TTABLE {
            continue;
        }
        if let Some(snap) = read_chat_from_env(mem, vq) {
            return (Some(snap), Some(i));
        }
    }
    (None, None)
}

fn cached_registry_for_pid(proc: &Process, pid: u32) -> Result<CachedChatLua, String> {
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
    let entry = CachedChatLua {
        pid,
        registry_table: reg,
        env_slot_hint: None,
    };
    *cache_lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
    Ok(entry)
}

/// Reads the live Warframe chat tabs and messages from `ChatRedux.lua` in Lua VM memory.
pub fn read_live_chat(pid: u32) -> Result<Option<ChatMemSnapshot>, String> {
    let proc = Process::open(pid)?;
    let c = cached_registry_for_pid(&proc, pid)?;
    let (snap, new_hint) = read_chat_from_registry(&proc, c.registry_table, c.env_slot_hint);
    if new_hint != c.env_slot_hint {
        let mut g = CACHE
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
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
    use std::collections::BTreeMap;

    struct FakeMem {
        alloc_next: u64,
        blocks: BTreeMap<u64, Vec<u8>>,
    }

    impl FakeMem {
        fn new() -> Self {
            Self {
                alloc_next: 0x0000_0100_0000_1000,
                blocks: BTreeMap::new(),
            }
        }

        fn put(&mut self, bytes: Vec<u8>) -> u64 {
            let addr = self.alloc_next;
            let aligned = (bytes.len() as u64 + 15) & !15;
            self.alloc_next += aligned.max(16);
            self.blocks.insert(addr, bytes);
            addr
        }

        fn put_string(&mut self, s: &str, gc_color: u8) -> (u64, u64) {
            let mut b = vec![0u8; 24 + s.len()];
            b[0] = LUA_TSTRING_TV;
            b[1] = gc_color;
            b[20..24].copy_from_slice(&(s.len() as u32).to_le_bytes());
            b[24..].copy_from_slice(s.as_bytes());
            let addr = self.put(b);
            (addr, (LUA_TSTRING_TV as u64) << 32)
        }

        fn put_bool(v: bool) -> (u64, u64) {
            (v as u64, (LUA_TBOOL as u64) << 32)
        }

        fn put_num(v: f32) -> (u64, u64) {
            (v.to_bits() as u64, (LUA_TNUMBER as u64) << 32)
        }

        fn put_table(&mut self, arr: &[(u64, u64)], fields: &[(&str, (u64, u64))]) -> (u64, u64) {
            let array_ptr = if arr.is_empty() {
                0
            } else {
                let mut ab = Vec::with_capacity(arr.len() * 16);
                for &(vq, vm) in arr {
                    ab.extend_from_slice(&vq.to_le_bytes());
                    ab.extend_from_slice(&vm.to_le_bytes());
                }
                self.put(ab)
            };

            let lsizenode = fields.len().max(1).next_power_of_two().trailing_zeros() as u8;
            let n = 1usize << lsizenode;
            let mut nb = vec![0u8; n * 32];
            for (i, (k, (vq, vm))) in fields.iter().enumerate() {
                let (kq, km) = self.put_string(k, 0x02);
                let off = i * 32;
                nb[off..off + 8].copy_from_slice(&vq.to_le_bytes());
                nb[off + 8..off + 16].copy_from_slice(&vm.to_le_bytes());
                nb[off + 16..off + 24].copy_from_slice(&kq.to_le_bytes());
                nb[off + 24..off + 32].copy_from_slice(&km.to_le_bytes());
            }
            let node_ptr = self.put(nb);

            let mut th = vec![0u8; 48];
            th[0] = LUA_TTABLE;
            th[6] = lsizenode;
            th[8..12].copy_from_slice(&(arr.len() as u32).to_le_bytes());
            th[24..32].copy_from_slice(&array_ptr.to_le_bytes());
            th[32..40].copy_from_slice(&node_ptr.to_le_bytes());
            let addr = self.put(th);
            (addr, (LUA_TTABLE as u64) << 32)
        }
    }

    impl Memory for FakeMem {
        fn read(&self, addr: u64, dst: &mut [u8]) -> bool {
            let Some((&base, data)) = self.blocks.range(..=addr).next_back() else {
                return false;
            };
            let off = (addr - base) as usize;
            if off + dst.len() > data.len() {
                return false;
            }
            dst.copy_from_slice(&data[off..off + dst.len()]);
            true
        }
    }

    #[test]
    fn reads_chat_panels_strips_pua_and_deduplicates_sender_prefix() {
        let mut mem = FakeMem::new();

        let s_sender = mem.put_string("Tenno\u{E000}", 0x02);
        let s_ts = mem.put_string("[14:19] ", 0x04);
        let s_text = mem.put_string("Tenno\u{E000}: Продам [Прайм] 40пл", 0x02);
        let msg_player = mem.put_table(
            &[],
            &[
                ("sender", s_sender),
                ("timeStamp", s_ts),
                ("text", s_text),
                ("messageType", FakeMem::put_num(3.0)),
            ],
        );

        let s_sys = mem.put_string("Переподключение успешно.", 0x04);
        let s_empty = mem.put_string("", 0x02);
        let msg_sys = mem.put_table(
            &[],
            &[
                ("timeStamp", s_empty),
                ("text", s_sys),
                ("messageType", FakeMem::put_num(8.0)),
            ],
        );

        let line_log = mem.put_table(&[msg_sys, msg_player], &[]);
        let s_ch_name = mem.put_string("T_RU", 0x02);
        let s_friendly = mem.put_string("Торговля", 0x02);
        let trade_panel = mem.put_table(
            &[],
            &[
                ("mChannelName", s_ch_name),
                ("mFriendlyName", s_friendly),
                ("mChannelType", FakeMem::put_num(8.0)),
                ("mIsActive", FakeMem::put_bool(true)),
                ("mLineLog", line_log),
            ],
        );

        let s_pm_name = mem.put_string("FAlice\u{E002}", 0x02);
        let s_pm_friendly = mem.put_string("Alice\u{E002}", 0x02);
        let empty_log = mem.put_table(&[], &[]);
        let pm_panel = mem.put_table(
            &[],
            &[
                ("mChannelName", s_pm_name),
                ("mFriendlyName", s_pm_friendly),
                ("mChannelType", FakeMem::put_num(13.0)),
                ("mIsActive", FakeMem::put_bool(false)),
                ("mLineLog", empty_log),
            ],
        );

        let panel_list = mem.put_table(&[], &[("FAlice", pm_panel), ("T_RU", trade_panel)]);
        let s_user = mem.put_string("zwarder\u{E000}", 0x02);
        let s_active = mem.put_string("T_RU", 0x02);
        let m_window = mem.put_table(
            &[],
            &[
                ("mIsConnected", FakeMem::put_bool(true)),
                ("mUser", s_user),
                ("mActivePanelName", s_active),
                ("mPanelList", panel_list),
            ],
        );
        let env = mem.put_table(&[], &[("mWindow", m_window)]);
        let (reg, _) = mem.put_table(&[(0, 0), env], &[]);

        let (snap, slot) = read_chat_from_registry(&mem, reg, None);
        assert_eq!(slot, Some(1));
        let snap = snap.expect("chat snapshot must be found");
        assert!(snap.connected);
        assert_eq!(snap.user, "zwarder");
        assert_eq!(snap.active_channel, "T_RU");
        assert_eq!(snap.channels.len(), 2);

        // Sorted by channel_type: Trade (8) before Private (13).
        let trade = &snap.channels[0];
        assert_eq!(trade.id, "T_RU");
        assert_eq!(trade.name, "Торговля");
        assert!(trade.active);
        assert_eq!(trade.messages.len(), 2);
        assert_eq!(trade.messages[0].sender, None);
        assert_eq!(trade.messages[0].text, "Переподключение успешно.");
        assert_eq!(trade.messages[1].sender.as_deref(), Some("Tenno"));
        assert_eq!(trade.messages[1].timestamp, "[14:19]");
        assert_eq!(trade.messages[1].text, "Продам [Прайм] 40пл");

        let pm = &snap.channels[1];
        assert_eq!(pm.name, "Alice");
        assert!(!pm.active);
    }

    #[test]
    #[ignore]
    fn live_warframe_chat_smoke() {
        let pid: u32 = std::env::var("WF_PID")
            .ok()
            .and_then(|v| v.parse().ok())
            .expect("set WF_PID=<Warframe.x64 pid>");
        let snap = read_live_chat(pid)
            .expect("read_live_chat failed")
            .expect("ChatRedux.lua not mounted");
        println!(
            "connected={} user={} active={} channels={}",
            snap.connected,
            snap.user,
            snap.active_channel,
            snap.channels.len()
        );
        for ch in &snap.channels {
            let last = ch.messages.last().map(|m| (&m.timestamp, &m.sender, &m.text));
            println!(
                "  [type={} active={}] {} ({}) msgs={} last={:?}",
                ch.channel_type,
                ch.active,
                ch.name,
                ch.id,
                ch.messages.len(),
                last
            );
        }
        assert!(!snap.channels.is_empty());
    }
}
