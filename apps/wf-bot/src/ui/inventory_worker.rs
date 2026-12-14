//! AlecaFrame-compatible Warframe Inventory worker (`lastData.dat` AES-128-CBC + `cachedData/json`).
//!
//! Reads the local AlecaFrame Warframe inventory snapshot (`%LOCALAPPDATA%\AlecaFrame\lastData.dat`),
//! resolves item metadata (names, ducats, vaulted status, sets, mod/arcane max ranks) from
//! `%LOCALAPPDATA%\AlecaFrame\cachedData\json\*.json`, and enriches every item with live Warframe
//! Market prices and active sell-order quantities from `MarketRuntime`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use wf_proto::market::{InventoryItemDto, InventoryResponse, InventorySummaryDto};

// Exact AES-128-CBC key & IV from AlecaFrameClientLib.StaticData (`lastDataKey` / `lastDataIV`).
const ALECA_KEY: [u8; 16] = [
    76, 69, 79, 45, 65, 76, 69, 67, 9, 69, 79, 45, 65, 76, 69, 67,
];
const ALECA_IV: [u8; 16] = [
    49, 50, 70, 71, 66, 51, 54, 45, 76, 69, 51, 45, 113, 61, 57, 0,
];

// ── Minimal FIPS-197 AES-128-CBC Decryptor (zero extra crates) ──────────────────────────────

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(a: u8) -> u8 {
    (a << 1) ^ if (a & 0x80) != 0 { 0x1b } else { 0 }
}

#[inline]
fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

fn aes128_expand_key(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    for round in 1..=10 {
        let prev = rk[round - 1];
        let mut next = [0u8; 16];
        // RotWord + SubWord + Rcon on last word of prev
        next[0] = prev[0] ^ SBOX[prev[13] as usize] ^ RCON[round - 1];
        next[1] = prev[1] ^ SBOX[prev[14] as usize];
        next[2] = prev[2] ^ SBOX[prev[15] as usize];
        next[3] = prev[3] ^ SBOX[prev[12] as usize];
        for i in 4..16 {
            next[i] = prev[i] ^ next[i - 4];
        }
        rk[round] = next;
    }
    rk
}

fn aes128_decrypt_block(block: &[u8; 16], rk: &[[u8; 16]; 11]) -> [u8; 16] {
    let mut s = *block;
    for i in 0..16 {
        s[i] ^= rk[10][i];
    }
    for round in (1..10).rev() {
        // InvShiftRows
        let t = s;
        s[1] = t[13];
        s[5] = t[1];
        s[9] = t[5];
        s[13] = t[9];
        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];
        s[3] = t[7];
        s[7] = t[11];
        s[11] = t[15];
        s[15] = t[3];
        // InvSubBytes
        for b in &mut s {
            *b = INV_SBOX[*b as usize];
        }
        // AddRoundKey
        for i in 0..16 {
            s[i] ^= rk[round][i];
        }
        // InvMixColumns
        for c in 0..4 {
            let idx = c * 4;
            let (a0, a1, a2, a3) = (s[idx], s[idx + 1], s[idx + 2], s[idx + 3]);
            s[idx] = gmul(a0, 14) ^ gmul(a1, 11) ^ gmul(a2, 13) ^ gmul(a3, 9);
            s[idx + 1] = gmul(a0, 9) ^ gmul(a1, 14) ^ gmul(a2, 11) ^ gmul(a3, 13);
            s[idx + 2] = gmul(a0, 13) ^ gmul(a1, 9) ^ gmul(a2, 14) ^ gmul(a3, 11);
            s[idx + 3] = gmul(a0, 11) ^ gmul(a1, 13) ^ gmul(a2, 9) ^ gmul(a3, 14);
        }
    }
    // Final round (no InvMixColumns)
    let t = s;
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
    for b in &mut s {
        *b = INV_SBOX[*b as usize];
    }
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    s
}

pub fn decrypt_aes128_cbc_pkcs7(
    ciphertext: &[u8],
    key: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Vec<u8>, String> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(format!("invalid ciphertext length: {}", ciphertext.len()));
    }
    let rk = aes128_expand_key(key);
    let mut out = Vec::with_capacity(ciphertext.len());
    let mut prev = *iv;
    for chunk in ciphertext.chunks_exact(16) {
        let mut blk = [0u8; 16];
        blk.copy_from_slice(chunk);
        let mut dec = aes128_decrypt_block(&blk, &rk);
        for i in 0..16 {
            dec[i] ^= prev[i];
        }
        out.extend_from_slice(&dec);
        prev = blk;
    }
    let pad = *out.last().ok_or("empty decrypted output")? as usize;
    if pad == 0 || pad > 16 || pad > out.len() {
        return Err(format!("invalid PKCS#7 padding byte: {pad}"));
    }
    if !out[out.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err("corrupted PKCS#7 padding".to_owned());
    }
    out.truncate(out.len() - pad);
    Ok(out)
}

// ── AlecaFrame Catalog & WarframeRootObject Serde Types ─────────────────────────────────────

#[derive(Deserialize)]
struct RawComponentMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    ducats: u32,
    #[serde(rename = "itemCount", default)]
    item_count: u32,
    #[serde(default)]
    tradable: bool,
}

#[derive(Deserialize)]
struct RawBigItemMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    vaulted: bool,
    #[serde(rename = "isPrime", default)]
    is_prime: bool,
    #[serde(default)]
    components: Vec<RawComponentMeta>,
}

#[derive(Deserialize)]
struct RawRelicMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    vaulted: bool,
}

#[derive(Deserialize)]
struct RawModMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "fusionLimit", default)]
    fusion_limit: Option<u32>,
    #[serde(default)]
    tradable: bool,
}

#[derive(Deserialize)]
struct RawArcaneMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "levelStats", default)]
    level_stats: Vec<serde_json::Value>,
    #[serde(default)]
    tradable: bool,
}

#[derive(Deserialize)]
struct RawMiscMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tradable: bool,
}

#[derive(Clone)]
struct PartMeta {
    name_en: String,
    slug: String,
    ducats: u32,
    vaulted: bool,
    is_prime: bool,
    tradable: bool,
}

#[derive(Clone)]
struct SetComponentMeta {
    unique_name: String,
    required: u32,
}

#[derive(Clone)]
struct SetMeta {
    unique_name: String,
    name_en: String,
    slug: String,
    vaulted: bool,
    is_prime: bool,
    components: Vec<SetComponentMeta>,
}

#[derive(Clone)]
struct RelicMeta {
    name_en: String,
    slug: String,
    subtype: String,
    vaulted: bool,
}

#[derive(Clone)]
struct ModMeta {
    name_en: String,
    slug: String,
    max_rank: Option<u32>,
    tradable: bool,
}

#[derive(Clone)]
struct ArcaneMeta {
    name_en: String,
    slug: String,
    max_rank: u32,
    tradable: bool,
}

#[derive(Clone)]
struct MiscMeta {
    name_en: String,
    slug: String,
    tradable: bool,
}

#[derive(Default)]
struct StaticCatalog {
    loaded: bool,
    parts: HashMap<String, PartMeta>,
    sets: Vec<SetMeta>,
    relics: HashMap<String, RelicMeta>,
    mods: HashMap<String, ModMeta>,
    arcanes: HashMap<String, ArcaneMeta>,
    misc: HashMap<String, MiscMeta>,
}

#[derive(Deserialize, Default)]
struct RawWfCountItem {
    #[serde(rename = "ItemType", default)]
    item_type: String,
    #[serde(rename = "ItemCount", default)]
    item_count: i64,
}

#[derive(Deserialize, Default)]
struct RawWfUpgradeItem {
    #[serde(rename = "ItemType", default)]
    item_type: String,
    #[serde(rename = "UpgradeFingerprint", default)]
    upgrade_fingerprint: String,
}

#[derive(Deserialize, Default)]
struct RawWfRoot {
    #[serde(rename = "InventoryJSON", default)]
    inventory_json: String,
    #[serde(rename = "MiscItems", default)]
    misc_items: Vec<RawWfCountItem>,
    #[serde(rename = "Recipes", default)]
    recipes: Vec<RawWfCountItem>,
    #[serde(rename = "RawUpgrades", default)]
    raw_upgrades: Vec<RawWfCountItem>,
    #[serde(rename = "Upgrades", default)]
    upgrades: Vec<RawWfUpgradeItem>,
    #[serde(rename = "FusionTreasures", default)]
    fusion_treasures: Vec<RawWfCountItem>,
    #[serde(rename = "RegularCredits", default)]
    regular_credits: u64,
    #[serde(rename = "PremiumCredits", default)]
    premium_credits: u32,
    #[serde(rename = "FusionPoints", default)]
    fusion_points: u64,
    #[serde(rename = "TradesRemaining", default)]
    trades_remaining: u32,
    #[serde(rename = "PlayerLevel", default)]
    player_level: u32,
}

#[derive(Deserialize)]
struct UpgradeFingerprintLvl {
    #[serde(default)]
    lvl: u32,
}

// ── AlecaFrame Slug & Name Normalization ────────────────────────────────────────────────────

pub fn wfm_slug_from_name(human_name: &str) -> String {
    let mut s = human_name.to_lowercase();
    let is_relic = s.contains(" radiant")
        || s.contains(" intact")
        || s.contains(" exceptional")
        || s.contains(" flawless");
    if is_relic {
        s = s
            .replace(" radiant", "")
            .replace(" intact", "")
            .replace(" exceptional", "")
            .replace(" flawless", "");
        s.push_str(" relic");
    }
    let mut slug = s
        .trim()
        .replace('&', "and")
        .replace('\'', "")
        .replace('-', "_")
        .replace(' ', "_");
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    slug = slug.replace("prisma_dual_decurions", "prisma_dual_decurion");
    if slug == "dark_split_sword" {
        slug = "dark_split_sword_(dual_swords)".to_owned();
    }
    slug
}

fn relic_subtype_from_name(name: &str) -> (&'static str, String) {
    let lower = name.to_lowercase();
    for (suffix, sub) in [
        (" radiant", "radiant"),
        (" flawless", "flawless"),
        (" exceptional", "exceptional"),
        (" intact", "intact"),
    ] {
        if lower.ends_with(suffix) {
            let trimmed = name[..name.len() - suffix.len()].trim().to_owned();
            return (sub, trimmed);
        }
    }
    ("intact", name.trim().to_owned())
}

fn aleca_base_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("AlecaFrame"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share/AlecaFrame"))
    }
}

fn file_mtime_unix(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_static_catalog(json_dir: &Path) -> StaticCatalog {
    let mut cat = StaticCatalog::default();
    if !json_dir.is_dir() {
        return cat;
    }

    let big_files = [
        "Warframes.json",
        "Primary.json",
        "Secondary.json",
        "Melee.json",
        "Archwing.json",
        "Arch-Gun.json",
        "Arch-Melee.json",
        "Sentinels.json",
        "Pets.json",
    ];
    for fname in big_files {
        let p = json_dir.join(fname);
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(list) = serde_json::from_str::<Vec<RawBigItemMeta>>(&raw) else {
            continue;
        };
        for item in list {
            let is_prime = item.is_prime || item.name.contains("Prime");
            let mut set_parts = Vec::new();
            for comp in item.components {
                if comp.unique_name.is_empty() {
                    continue;
                }
                let is_generic_resource = !comp.unique_name.contains("/Recipes/")
                    && !comp.unique_name.contains("/WeaponParts/")
                    && !comp.unique_name.contains("/WarframeRecipes/")
                    && comp.ducats == 0
                    && !comp.tradable;
                if is_generic_resource {
                    continue;
                }
                let full_name = if comp.name == "Blueprint" {
                    format!("{} Blueprint", item.name)
                } else if comp.name.starts_with(&item.name) {
                    comp.name.clone()
                } else {
                    format!("{} {}", item.name, comp.name)
                };
                let slug_base = if is_prime
                    && (comp.name == "Chassis"
                        || comp.name == "Neuroptics"
                        || comp.name == "Systems"
                        || comp.name == "Harness"
                        || comp.name == "Wings")
                {
                    format!("{full_name} Blueprint")
                } else {
                    full_name.clone()
                };
                let tradable = comp.tradable || comp.ducats > 0 || is_prime;
                cat.parts.entry(comp.unique_name.clone()).or_insert(PartMeta {
                    name_en: full_name,
                    slug: wfm_slug_from_name(&slug_base),
                    ducats: comp.ducats,
                    vaulted: item.vaulted,
                    is_prime,
                    tradable,
                });
                if tradable {
                    set_parts.push(SetComponentMeta {
                        unique_name: comp.unique_name,
                        required: comp.item_count.max(1),
                    });
                }
            }
            if is_prime && !set_parts.is_empty() {
                let set_name = format!("{} Set", item.name);
                cat.sets.push(SetMeta {
                    unique_name: item.unique_name,
                    slug: wfm_slug_from_name(&set_name),
                    name_en: set_name,
                    vaulted: item.vaulted,
                    is_prime,
                    components: set_parts,
                });
            }
        }
    }

    if let Ok(raw) = std::fs::read_to_string(json_dir.join("Relics.json")) {
        if let Ok(list) = serde_json::from_str::<Vec<RawRelicMeta>>(&raw) {
            for r in list {
                if r.unique_name.is_empty() {
                    continue;
                }
                let (sub, base_name) = relic_subtype_from_name(&r.name);
                let slug = wfm_slug_from_name(&r.name);
                cat.relics.insert(
                    r.unique_name,
                    RelicMeta {
                        name_en: base_name,
                        slug,
                        subtype: sub.to_owned(),
                        vaulted: r.vaulted,
                    },
                );
            }
        }
    }

    if let Ok(raw) = std::fs::read_to_string(json_dir.join("Mods.json")) {
        if let Ok(list) = serde_json::from_str::<Vec<RawModMeta>>(&raw) {
            for m in list {
                if m.unique_name.is_empty() {
                    continue;
                }
                cat.mods.insert(
                    m.unique_name,
                    ModMeta {
                        slug: wfm_slug_from_name(&m.name),
                        name_en: m.name,
                        max_rank: m.fusion_limit,
                        tradable: m.tradable,
                    },
                );
            }
        }
    }

    if let Ok(raw) = std::fs::read_to_string(json_dir.join("Arcanes.json")) {
        if let Ok(list) = serde_json::from_str::<Vec<RawArcaneMeta>>(&raw) {
            for a in list {
                if a.unique_name.is_empty() {
                    continue;
                }
                let max_rank = a.level_stats.len().saturating_sub(1) as u32;
                cat.arcanes.insert(
                    a.unique_name,
                    ArcaneMeta {
                        slug: wfm_slug_from_name(&a.name),
                        name_en: a.name,
                        max_rank,
                        tradable: a.tradable,
                    },
                );
            }
        }
    }

    if let Ok(raw) = std::fs::read_to_string(json_dir.join("Misc.json")) {
        if let Ok(list) = serde_json::from_str::<Vec<RawMiscMeta>>(&raw) {
            for m in list {
                if m.unique_name.is_empty() || !m.tradable {
                    continue;
                }
                cat.misc.insert(
                    m.unique_name,
                    MiscMeta {
                        slug: wfm_slug_from_name(&m.name),
                        name_en: m.name,
                        tradable: m.tradable,
                    },
                );
            }
        }
    }

    cat.loaded = true;
    cat
}

// ── Query Parameters & Runtime Singleton ────────────────────────────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct InventoryQuery {
    pub category: String,
    pub q: String,
    pub sort: String,
    pub desc: bool,
    pub vaulted: String,
    pub listed: String,
    pub min_plat: u32,
    pub complete_only: bool,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Default)]
struct InventoryStore {
    catalog: StaticCatalog,
    summary: InventorySummaryDto,
    items: Vec<InventoryItemDto>,
    /// Fast owned-quantity lookup keyed by `(slug, rank, subtype)`.
    owned_by_key: HashMap<(String, Option<u32>, Option<String>), u32>,
    /// Fallback owned-quantity lookup keyed by `slug` only.
    owned_by_slug: HashMap<String, u32>,
    last_mtime_unix: u64,
}

pub struct InventoryRuntime {
    store: RwLock<InventoryStore>,
}

static INVENTORY_RUNTIME: OnceLock<InventoryRuntime> = OnceLock::new();

impl InventoryRuntime {
    pub fn global() -> &'static Self {
        INVENTORY_RUNTIME.get_or_init(|| Self {
            store: RwLock::new(InventoryStore::default()),
        })
    }

    pub fn reload_if_needed(&self, force: bool) {
        let Some(base_dir) = aleca_base_dir() else {
            return;
        };
        let dat_path = base_dir.join("lastData.dat");
        if !dat_path.is_file() {
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.summary.available = false;
            st.summary.last_error = Some(format!(
                "Файл инвентаря не найден: {}",
                dat_path.display()
            ));
            return;
        }
        let mtime = file_mtime_unix(&dat_path);
        {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            if !force && st.summary.available && st.last_mtime_unix == mtime && mtime > 0 {
                return;
            }
        }
        self.load_from_disk(&base_dir, &dat_path, mtime);
    }

    fn load_from_disk(&self, base_dir: &Path, dat_path: &Path, mtime: u64) {
        let enc = match std::fs::read(dat_path) {
            Ok(b) => b,
            Err(e) => {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.summary.last_error = Some(format!("Ошибка чтения lastData.dat: {e}"));
                return;
            }
        };
        let dec = match decrypt_aes128_cbc_pkcs7(&enc, &ALECA_KEY, &ALECA_IV) {
            Ok(b) => b,
            Err(e) => {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.summary.last_error = Some(format!("Ошибка расшифровки lastData.dat: {e}"));
                return;
            }
        };
        let json_str = match String::from_utf8(dec) {
            Ok(s) => s,
            Err(e) => {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.summary.last_error = Some(format!("Некорректный UTF-8 в lastData.dat: {e}"));
                return;
            }
        };
        let mut root: RawWfRoot = match serde_json::from_str(&json_str) {
            Ok(r) => r,
            Err(e) => {
                let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
                st.summary.last_error = Some(format!("Ошибка парсинга JSON инвентаря: {e}"));
                return;
            }
        };
        if !root.inventory_json.is_empty() {
            if let Ok(inner) = serde_json::from_str::<RawWfRoot>(&root.inventory_json) {
                root = inner;
            }
        }

        let need_catalog = {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            !st.catalog.loaded
        };
        if need_catalog {
            let cat = load_static_catalog(&base_dir.join("cachedData").join("json"));
            let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
            st.catalog = cat;
        }

        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        let (items, owned_by_key, owned_by_slug) = parse_inventory_items(&root, &st.catalog);
        st.summary = InventorySummaryDto {
            available: true,
            source_path: Some(dat_path.display().to_string()),
            updated_at_unix: if mtime > 0 { mtime } else { now_unix() },
            player_level: root.player_level,
            credits: root.regular_credits,
            platinum: root.premium_credits,
            endo: root.fusion_points,
            trades_remaining: root.trades_remaining,
            total_items: items.len(),
            total_sell_plat: 0,
            total_ducats: 0,
            last_error: None,
        };
        st.items = items;
        st.owned_by_key = owned_by_key;
        st.owned_by_slug = owned_by_slug;
        st.last_mtime_unix = mtime;
    }

    pub fn owned_count_by_slug(
        &self,
        slug: &str,
        rank: Option<u32>,
        subtype: Option<&str>,
    ) -> Option<u32> {
        self.reload_if_needed(false);
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        if !st.summary.available {
            return None;
        }
        let key = (slug.to_owned(), rank, subtype.map(str::to_owned));
        if let Some(&cnt) = st.owned_by_key.get(&key) {
            return Some(cnt);
        }
        Some(st.owned_by_slug.get(slug).copied().unwrap_or(0))
    }

    pub fn query_inventory(&self, query: &InventoryQuery) -> InventoryResponse {
        self.reload_if_needed(false);
        let market = crate::ui::market_worker::MarketRuntime::global();
        let price_map = market.price_lookup_map();
        let listed_map = market.listed_sell_qty_map();

        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let mut summary = st.summary.clone();

        let mut total_sell_plat = 0u64;
        let mut total_ducats = 0u64;
        let mut enriched: Vec<InventoryItemDto> = Vec::with_capacity(st.items.len());

        for raw in &st.items {
            let mut item = raw.clone();
            if let Some((name_ru, sell_min, buy_max)) = price_map.get(&item.slug) {
                if !name_ru.is_empty() {
                    item.name_ru = name_ru.clone();
                }
                item.sell_price = *sell_min;
                item.buy_price = *buy_max;
            }
            item.listed_for_sale = listed_map.get(&item.slug).copied().unwrap_or(0);
            if item.category != "sets" {
                if let Some(sp) = item.sell_price {
                    total_sell_plat =
                        total_sell_plat.saturating_add(sp as u64 * item.quantity as u64);
                }
                total_ducats =
                    total_ducats.saturating_add(item.ducats as u64 * item.quantity as u64);
            }
            enriched.push(item);
        }

        summary.total_sell_plat = total_sell_plat;
        summary.total_ducats = total_ducats;

        let cat = if query.category.is_empty() {
            "parts"
        } else {
            query.category.as_str()
        };
        let q_lower = query.q.trim().to_lowercase();

        let mut matched: Vec<InventoryItemDto> = enriched
            .into_iter()
            .filter(|it| {
                if cat != "all" && it.category != cat {
                    return false;
                }
                if !q_lower.is_empty()
                    && !it.name_en.to_lowercase().contains(&q_lower)
                    && !it.name_ru.to_lowercase().contains(&q_lower)
                    && !it.slug.contains(&q_lower)
                {
                    return false;
                }
                if query.vaulted == "yes" && !it.vaulted {
                    return false;
                }
                if query.vaulted == "no" && it.vaulted {
                    return false;
                }
                if query.listed == "yes" && it.listed_for_sale == 0 {
                    return false;
                }
                if query.listed == "no" && it.listed_for_sale > 0 {
                    return false;
                }
                if query.min_plat > 0 && it.sell_price.unwrap_or(0) < query.min_plat {
                    return false;
                }
                if query.complete_only
                    && it.category == "sets"
                    && (it.set_total_parts == 0 || it.set_owned_parts < it.set_total_parts)
                {
                    return false;
                }
                true
            })
            .collect();

        let mut filtered_sell_plat = 0u64;
        let mut filtered_ducats = 0u64;
        for it in &matched {
            let qty = if it.category == "sets" {
                it.quantity.max(1) as u64
            } else {
                it.quantity as u64
            };
            if let Some(sp) = it.sell_price {
                filtered_sell_plat = filtered_sell_plat.saturating_add(sp as u64 * qty);
            }
            filtered_ducats = filtered_ducats.saturating_add(it.ducats as u64 * qty);
        }

        let sort_key = if query.sort.is_empty() {
            "plat"
        } else {
            query.sort.as_str()
        };
        matched.sort_by(|a, b| {
            let ord = match sort_key {
                "name" => a.name_ru.to_lowercase().cmp(&b.name_ru.to_lowercase()),
                "amount" => a.quantity.cmp(&b.quantity),
                "ducats" => a.ducats.cmp(&b.ducats),
                "ducanator" => {
                    let da = ducanator_x100(a.ducats, a.sell_price);
                    let db = ducanator_x100(b.ducats, b.sell_price);
                    da.cmp(&db)
                }
                "complete" => {
                    let pa = set_pct_x100(a.set_owned_parts, a.set_total_parts);
                    let pb = set_pct_x100(b.set_owned_parts, b.set_total_parts);
                    pa.cmp(&pb).then_with(|| a.quantity.cmp(&b.quantity))
                }
                _ => a
                    .sell_price
                    .unwrap_or(0)
                    .cmp(&b.sell_price.unwrap_or(0)),
            };
            let directed = if query.desc { ord.reverse() } else { ord };
            directed.then_with(|| a.name_en.cmp(&b.name_en))
        });

        let total_matched = matched.len();
        let limit = query.limit.clamp(1, 500);
        let items = matched
            .into_iter()
            .skip(query.offset)
            .take(limit)
            .collect();

        InventoryResponse {
            summary,
            total_matched,
            filtered_sell_plat,
            filtered_ducats,
            items,
        }
    }
}

fn ducanator_x100(ducats: u32, sell_price: Option<u32>) -> u64 {
    match sell_price {
        Some(p) if p > 0 && ducats > 0 => (ducats as u64 * 100) / p as u64,
        _ => 0,
    }
}

fn set_pct_x100(owned: u32, total: u32) -> u32 {
    if total == 0 {
        0
    } else {
        ((owned.min(total) as u64 * 100) / total as u64) as u32
    }
}

fn parse_inventory_items(
    root: &RawWfRoot,
    cat: &StaticCatalog,
) -> (
    Vec<InventoryItemDto>,
    HashMap<(String, Option<u32>, Option<String>), u32>,
    HashMap<String, u32>,
) {
    let mut count_by_unique: HashMap<String, u32> = HashMap::new();
    for src in [&root.misc_items, &root.recipes, &root.fusion_treasures] {
        for it in src {
            if it.item_count > 0 && !it.item_type.is_empty() {
                *count_by_unique.entry(it.item_type.clone()).or_insert(0) += it.item_count as u32;
            }
        }
    }

    let mut items: Vec<InventoryItemDto> = Vec::new();
    let mut owned_by_key: HashMap<(String, Option<u32>, Option<String>), u32> = HashMap::new();
    let mut owned_by_slug: HashMap<String, u32> = HashMap::new();

    let mut record_owned = |slug: &str, rank: Option<u32>, subtype: Option<&str>, qty: u32| {
        if slug.is_empty() || qty == 0 {
            return;
        }
        *owned_by_key
            .entry((slug.to_owned(), rank, subtype.map(str::to_owned)))
            .or_insert(0) += qty;
        *owned_by_slug.entry(slug.to_owned()).or_insert(0) += qty;
    };

    // 1. Parts, Relics, Misc from MiscItems + Recipes + FusionTreasures
    for (unique_name, &qty) in &count_by_unique {
        if qty == 0 {
            continue;
        }
        if let Some(r) = cat.relics.get(unique_name) {
            record_owned(&r.slug, None, Some(&r.subtype), qty);
            items.push(InventoryItemDto {
                unique_name: unique_name.clone(),
                slug: r.slug.clone(),
                name_en: r.name_en.clone(),
                name_ru: r.name_en.clone(),
                category: "relics".to_owned(),
                quantity: qty,
                ducats: 0,
                sell_price: None,
                buy_price: None,
                vaulted: r.vaulted,
                is_prime: false,
                rank: None,
                max_rank: None,
                subtype: Some(r.subtype.clone()),
                listed_for_sale: 0,
                set_owned_parts: 0,
                set_total_parts: 0,
            });
            continue;
        }
        if let Some(p) = cat.parts.get(unique_name) {
            if p.tradable {
                record_owned(&p.slug, None, None, qty);
                items.push(InventoryItemDto {
                    unique_name: unique_name.clone(),
                    slug: p.slug.clone(),
                    name_en: p.name_en.clone(),
                    name_ru: p.name_en.clone(),
                    category: "parts".to_owned(),
                    quantity: qty,
                    ducats: p.ducats,
                    sell_price: None,
                    buy_price: None,
                    vaulted: p.vaulted,
                    is_prime: p.is_prime,
                    rank: None,
                    max_rank: None,
                    subtype: None,
                    listed_for_sale: 0,
                    set_owned_parts: 0,
                    set_total_parts: 0,
                });
            }
            continue;
        }
        if let Some(m) = cat.misc.get(unique_name) {
            if m.tradable {
                record_owned(&m.slug, None, None, qty);
                items.push(InventoryItemDto {
                    unique_name: unique_name.clone(),
                    slug: m.slug.clone(),
                    name_en: m.name_en.clone(),
                    name_ru: m.name_en.clone(),
                    category: "misc".to_owned(),
                    quantity: qty,
                    ducats: 0,
                    sell_price: None,
                    buy_price: None,
                    vaulted: false,
                    is_prime: false,
                    rank: None,
                    max_rank: None,
                    subtype: None,
                    listed_for_sale: 0,
                    set_owned_parts: 0,
                    set_total_parts: 0,
                });
            }
        }
    }

    // 2. Mods & Arcanes grouped by (unique_name, rank)
    let mut upgrades_grouped: HashMap<(String, u32), u32> = HashMap::new();
    for raw in &root.raw_upgrades {
        if raw.item_count > 0 && !raw.item_type.is_empty() {
            *upgrades_grouped
                .entry((raw.item_type.clone(), 0))
                .or_insert(0) += raw.item_count as u32;
        }
    }
    for upg in &root.upgrades {
        if upg.item_type.is_empty() {
            continue;
        }
        let lvl = serde_json::from_str::<UpgradeFingerprintLvl>(&upg.upgrade_fingerprint)
            .map(|f| f.lvl)
            .unwrap_or(0);
        *upgrades_grouped
            .entry((upg.item_type.clone(), lvl))
            .or_insert(0) += 1;
    }

    for ((unique_name, rank), qty) in upgrades_grouped {
        if let Some(a) = cat.arcanes.get(&unique_name) {
            if a.tradable {
                record_owned(&a.slug, Some(rank), None, qty);
                items.push(InventoryItemDto {
                    unique_name,
                    slug: a.slug.clone(),
                    name_en: a.name_en.clone(),
                    name_ru: a.name_en.clone(),
                    category: "arcanes".to_owned(),
                    quantity: qty,
                    ducats: 0,
                    sell_price: None,
                    buy_price: None,
                    vaulted: false,
                    is_prime: false,
                    rank: Some(rank),
                    max_rank: Some(a.max_rank),
                    subtype: None,
                    listed_for_sale: 0,
                    set_owned_parts: 0,
                    set_total_parts: 0,
                });
            }
            continue;
        }
        if let Some(m) = cat.mods.get(&unique_name) {
            if m.tradable {
                record_owned(&m.slug, Some(rank), None, qty);
                items.push(InventoryItemDto {
                    unique_name,
                    slug: m.slug.clone(),
                    name_en: m.name_en.clone(),
                    name_ru: m.name_en.clone(),
                    category: "mods".to_owned(),
                    quantity: qty,
                    ducats: 0,
                    sell_price: None,
                    buy_price: None,
                    vaulted: false,
                    is_prime: false,
                    rank: Some(rank),
                    max_rank: m.max_rank,
                    subtype: None,
                    listed_for_sale: 0,
                    set_owned_parts: 0,
                    set_total_parts: 0,
                });
            }
        }
    }

    // 3. Prime Sets completion
    for set in &cat.sets {
        let mut owned_parts = 0u32;
        let mut complete_sets = u32::MAX;
        for c in &set.components {
            let have = count_by_unique.get(&c.unique_name).copied().unwrap_or(0);
            if have >= c.required {
                owned_parts += 1;
            }
            complete_sets = complete_sets.min(have / c.required.max(1));
        }
        if owned_parts == 0 {
            continue;
        }
        let qty = if complete_sets == u32::MAX {
            0
        } else {
            complete_sets
        };
        if qty > 0 {
            record_owned(&set.slug, None, None, qty);
        }
        items.push(InventoryItemDto {
            unique_name: set.unique_name.clone(),
            slug: set.slug.clone(),
            name_en: set.name_en.clone(),
            name_ru: set.name_en.clone(),
            category: "sets".to_owned(),
            quantity: qty,
            ducats: 0,
            sell_price: None,
            buy_price: None,
            vaulted: set.vaulted,
            is_prime: set.is_prime,
            rank: None,
            max_rank: None,
            subtype: None,
            listed_for_sale: 0,
            set_owned_parts: owned_parts,
            set_total_parts: set.components.len() as u32,
        });
    }

    (items, owned_by_key, owned_by_slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_alecaframe_aes128_cbc_test_vector() {
        // Encrypt a known plaintext with AES-128-CBC? Verify NIST FIPS-197 Appendix B block decrypt:
        // Key: 2b7e151628aed2a6abf7158809cf4f3c
        // Plain: 3243f6a8885a308d313198a2e0370734
        // Cipher: 3925841d02dc09fbdc118597196a0b32
        let key: [u8; 16] = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let cipher: [u8; 16] = [
            0x39, 0x25, 0x84, 0x1d, 0x02, 0xdc, 0x09, 0xfb, 0xdc, 0x11, 0x85, 0x97, 0x19, 0x6a,
            0x0b, 0x32,
        ];
        let expected: [u8; 16] = [
            0x32, 0x43, 0xf6, 0xa8, 0x88, 0x5a, 0x30, 0x8d, 0x31, 0x31, 0x98, 0xa2, 0xe0, 0x37,
            0x07, 0x34,
        ];
        let rk = aes128_expand_key(&key);
        assert_eq!(aes128_decrypt_block(&cipher, &rk), expected);
    }

    #[test]
    fn normalizes_wfm_slugs_like_alecaframe() {
        assert_eq!(
            wfm_slug_from_name("Mesa Prime Neuroptics Blueprint"),
            "mesa_prime_neuroptics_blueprint"
        );
        assert_eq!(wfm_slug_from_name("Lith G12 Radiant"), "lith_g12_relic");
        assert_eq!(wfm_slug_from_name("Dark Split-Sword"), "dark_split_sword_(dual_swords)");
    }

    #[test]
    fn parses_parts_relics_mods_arcanes_and_sets_from_root() {
        let mut cat = StaticCatalog::default();
        cat.parts.insert(
            "/Lotus/Types/Recipes/WarframeRecipes/MesaPrimeChassisBlueprint".to_owned(),
            PartMeta {
                name_en: "Mesa Prime Chassis Blueprint".to_owned(),
                slug: "mesa_prime_chassis_blueprint".to_owned(),
                ducats: 45,
                vaulted: true,
                is_prime: true,
                tradable: true,
            },
        );
        cat.relics.insert(
            "/Lotus/Types/Game/Projections/T1VoidProjectionG12Radiant".to_owned(),
            RelicMeta {
                name_en: "Lith G12".to_owned(),
                slug: "lith_g12_relic".to_owned(),
                subtype: "radiant".to_owned(),
                vaulted: false,
            },
        );
        cat.arcanes.insert(
            "/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize".to_owned(),
            ArcaneMeta {
                name_en: "Arcane Energize".to_owned(),
                slug: "arcane_energize".to_owned(),
                max_rank: 5,
                tradable: true,
            },
        );
        cat.sets.push(SetMeta {
            unique_name: "/Lotus/Powersuits/Cowgirl/MesaPrime".to_owned(),
            name_en: "Mesa Prime Set".to_owned(),
            slug: "mesa_prime_set".to_owned(),
            vaulted: true,
            is_prime: true,
            components: vec![SetComponentMeta {
                unique_name: "/Lotus/Types/Recipes/WarframeRecipes/MesaPrimeChassisBlueprint"
                    .to_owned(),
                required: 1,
            }],
        });

        let root = RawWfRoot {
            recipes: vec![RawWfCountItem {
                item_type: "/Lotus/Types/Recipes/WarframeRecipes/MesaPrimeChassisBlueprint"
                    .to_owned(),
                item_count: 2,
            }],
            misc_items: vec![RawWfCountItem {
                item_type: "/Lotus/Types/Game/Projections/T1VoidProjectionG12Radiant".to_owned(),
                item_count: 5,
            }],
            upgrades: vec![RawWfUpgradeItem {
                item_type: "/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize"
                    .to_owned(),
                upgrade_fingerprint: r#"{"lvl":5}"#.to_owned(),
            }],
            ..Default::default()
        };

        let (items, by_key, by_slug) = parse_inventory_items(&root, &cat);
        assert_eq!(items.len(), 4);
        assert_eq!(
            by_key.get(&("arcane_energize".to_owned(), Some(5), None)),
            Some(&1)
        );
        assert_eq!(by_slug.get("mesa_prime_chassis_blueprint"), Some(&2));
        assert_eq!(by_slug.get("mesa_prime_set"), Some(&2));
    }
}
