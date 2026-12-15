//! AlecaFrame-compatible Warframe Inventory worker (`lastData.dat` AES-128-CBC + `cachedData/json`).
//!
//! Reads the local AlecaFrame Warframe inventory snapshot (`%LOCALAPPDATA%\AlecaFrame\lastData.dat`),
//! resolves item metadata (names, ducats, vaulted status, sets, mod/arcane max ranks) from
//! `%LOCALAPPDATA%\AlecaFrame\cachedData\json\*.json`, and enriches every item with live Warframe
//! Market prices and active sell-order quantities from `MarketRuntime`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use wf_proto::market::{
    BaroStateDto, FoundryComponentDto, FoundryItemDto, FoundryResponse, InventoryItemDto,
    InventoryResponse, InventorySummaryDto, MasteryCategoryStatDto, MasteryHelperResponse,
    MasteryItemDto, RelicPlannerItemDto, RelicPlannerResponse, RelicRewardDto,
    RivenExplorerResponse, RivenItemDto, RivenStatDto, SortieDto, SortieMissionDto,
    VoidFissureDto, WorldCycleDto, WorldTimersResponse,
};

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
    #[serde(rename = "imageName", default)]
    image_name: String,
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
    #[serde(rename = "imageName", default)]
    image_name: String,
    #[serde(default)]
    vaulted: bool,
    #[serde(rename = "isPrime", default)]
    is_prime: bool,
    #[serde(default)]
    masterable: bool,
    #[serde(rename = "masteryReq", default)]
    mastery_req: u32,
    #[serde(default)]
    components: Vec<RawComponentMeta>,
}

#[derive(Deserialize)]
struct RawRelicRewardWfm {
    #[serde(rename = "urlName", default)]
    url_name: String,
}

#[derive(Deserialize)]
struct RawRelicRewardItem {
    #[serde(default)]
    name: String,
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(rename = "warframeMarket", default)]
    warframe_market: Option<RawRelicRewardWfm>,
}

#[derive(Deserialize)]
struct RawRelicRewardMeta {
    #[serde(default)]
    chance: f32,
    #[serde(default)]
    rarity: String,
    #[serde(default)]
    item: Option<RawRelicRewardItem>,
}

#[derive(Deserialize)]
struct RawRelicMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "imageName", default)]
    image_name: String,
    #[serde(default)]
    vaulted: bool,
    #[serde(default)]
    rewards: Vec<RawRelicRewardMeta>,
}

#[derive(Deserialize)]
struct RawModMeta {
    #[serde(rename = "uniqueName", default)]
    unique_name: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "imageName", default)]
    image_name: String,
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
    #[serde(rename = "imageName", default)]
    image_name: String,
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
    #[serde(rename = "imageName", default)]
    image_name: String,
    #[serde(default)]
    tradable: bool,
}

#[derive(Clone)]
struct PartMeta {
    name_en: String,
    image_url: String,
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
    image_url: String,
    slug: String,
    vaulted: bool,
    is_prime: bool,
    components: Vec<SetComponentMeta>,
}

#[derive(Clone)]
struct RelicRewardMeta {
    unique_name: String,
    name_en: String,
    image_url: String,
    slug: String,
    rarity: String,
    chance: f32,
    ducats: u32,
}

#[derive(Clone)]
struct RelicMeta {
    name_en: String,
    image_url: String,
    slug: String,
    tier: String,
    subtype: String,
    vaulted: bool,
    rewards: Vec<RelicRewardMeta>,
}

#[derive(Clone)]
struct FoundryCompMeta {
    unique_name: String,
    name_en: String,
    slug: String,
    needed: u32,
    tradable: bool,
}

#[derive(Clone)]
struct FoundryMeta {
    unique_name: String,
    name: String,
    image_url: String,
    slug: String,
    category: String,
    is_prime: bool,
    vaulted: bool,
    masterable: bool,
    mastery_req: u32,
    max_mastery_xp: u32,
    xp_threshold: u64,
    components: Vec<FoundryCompMeta>,
}

#[derive(Clone)]
struct ModMeta {
    name_en: String,
    image_url: String,
    slug: String,
    max_rank: Option<u32>,
    tradable: bool,
}

#[derive(Clone)]
struct ArcaneMeta {
    name_en: String,
    image_url: String,
    slug: String,
    max_rank: u32,
    tradable: bool,
}

#[derive(Clone)]
struct MiscMeta {
    name_en: String,
    image_url: String,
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
    foundry: Vec<FoundryMeta>,
    weapon_names: HashMap<String, String>,
}

#[derive(Deserialize, Default)]
struct RawWfCountItem {
    #[serde(rename = "ItemType", default)]
    item_type: String,
    #[serde(rename = "ItemCount", default)]
    item_count: i64,
}

#[derive(Deserialize, Default)]
struct RawWfOwnedEntry {
    #[serde(rename = "ItemType", default)]
    item_type: String,
}

#[derive(Deserialize, Default)]
struct RawWfXpInfo {
    #[serde(rename = "ItemType", default)]
    item_type: String,
    #[serde(rename = "XP", default)]
    xp: u64,
}

#[derive(Deserialize, Default)]
struct RawWfUpgradeItem {
    #[serde(rename = "ItemId", default)]
    item_id: Option<serde_json::Value>,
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
    #[serde(rename = "PendingRecipes", default)]
    pending_recipes: Vec<RawWfOwnedEntry>,
    #[serde(rename = "RawUpgrades", default)]
    raw_upgrades: Vec<RawWfCountItem>,
    #[serde(rename = "Upgrades", default)]
    upgrades: Vec<RawWfUpgradeItem>,
    #[serde(rename = "FusionTreasures", default)]
    fusion_treasures: Vec<RawWfCountItem>,
    #[serde(rename = "Suits", default)]
    suits: Vec<RawWfOwnedEntry>,
    #[serde(rename = "LongGuns", default)]
    long_guns: Vec<RawWfOwnedEntry>,
    #[serde(rename = "Pistols", default)]
    pistols: Vec<RawWfOwnedEntry>,
    #[serde(rename = "Melee", default)]
    melee: Vec<RawWfOwnedEntry>,
    #[serde(rename = "SpaceSuits", default)]
    space_suits: Vec<RawWfOwnedEntry>,
    #[serde(rename = "SpaceGuns", default)]
    space_guns: Vec<RawWfOwnedEntry>,
    #[serde(rename = "SpaceMelee", default)]
    space_melee: Vec<RawWfOwnedEntry>,
    #[serde(rename = "Sentinels", default)]
    sentinels: Vec<RawWfOwnedEntry>,
    #[serde(rename = "KubrowPets", default)]
    kubrow_pets: Vec<RawWfOwnedEntry>,
    #[serde(rename = "MoaPets", default)]
    moa_pets: Vec<RawWfOwnedEntry>,
    #[serde(rename = "XPInfo", default)]
    xp_info: Vec<RawWfXpInfo>,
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

/// Exact image URL resolver from AlecaFrameClientLib.Utils.Misc.GetFullImagePath.
pub fn aleca_image_url(image_name: &str) -> String {
    let s = image_name.trim();
    if s.is_empty() {
        return String::new();
    }
    if let Some(rest) = s.strip_prefix("afRemoteImg://") {
        return format!("https://cdn.alecaframe.com/warframeData/custom/img/{rest}");
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        if s.starts_with("https://static.wikia.") {
            return s.replace("static.wikia.nocookie.net", "modimg.alecaframe.com");
        }
        return s.to_owned();
    }
    if s == "stock.png" {
        return "https://cdn.alecaframe.com/warframeData/custom/imgRemote/Stock.png".to_owned();
    }
    if s == "blueprint.png" {
        return "https://cdn.alecaframe.com/warframeData/custom/imgRemote/Blueprint.png".to_owned();
    }
    format!("https://cdn.alecaframe.com/warframeData/img/{s}")
}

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

    let big_files: [(&str, &str, u32, u64); 9] = [
        ("Warframes.json", "warframes", 6000, 900_000),
        ("Primary.json", "primary", 3000, 450_000),
        ("Secondary.json", "secondary", 3000, 450_000),
        ("Melee.json", "melee", 3000, 450_000),
        ("Archwing.json", "archwing", 6000, 900_000),
        ("Arch-Gun.json", "archwing", 3000, 450_000),
        ("Arch-Melee.json", "archwing", 3000, 450_000),
        ("Sentinels.json", "companions", 6000, 900_000),
        ("Pets.json", "companions", 6000, 900_000),
    ];
    for (fname, fcat, max_mr_xp, xp_thresh) in big_files {
        let p = json_dir.join(fname);
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(list) = serde_json::from_str::<Vec<RawBigItemMeta>>(&raw) else {
            continue;
        };
        for item in list {
            if item.unique_name.is_empty() || item.name.is_empty() {
                continue;
            }
            cat.weapon_names
                .insert(item.unique_name.clone(), item.name.clone());
            let is_prime = item.is_prime || item.name.contains("Prime");
            let mut set_parts = Vec::new();
            let mut foundry_comps = Vec::new();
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
                let comp_slug = wfm_slug_from_name(&slug_base);
                let tradable = comp.tradable || comp.ducats > 0 || is_prime;
                let comp_img = if !comp.image_name.is_empty() {
                    aleca_image_url(&comp.image_name)
                } else {
                    aleca_image_url(&item.image_name)
                };
                cat.parts.entry(comp.unique_name.clone()).or_insert(PartMeta {
                    name_en: full_name.clone(),
                    image_url: comp_img,
                    slug: comp_slug.clone(),
                    ducats: comp.ducats,
                    vaulted: item.vaulted,
                    is_prime,
                    tradable,
                });
                foundry_comps.push(FoundryCompMeta {
                    unique_name: comp.unique_name.clone(),
                    name_en: full_name,
                    slug: comp_slug,
                    needed: comp.item_count.max(1),
                    tradable,
                });
                if tradable {
                    set_parts.push(SetComponentMeta {
                        unique_name: comp.unique_name,
                        required: comp.item_count.max(1),
                    });
                }
            }
            let item_img = aleca_image_url(&item.image_name);
            let item_slug = if is_prime {
                wfm_slug_from_name(&format!("{} Set", item.name))
            } else {
                wfm_slug_from_name(&item.name)
            };
            cat.foundry.push(FoundryMeta {
                unique_name: item.unique_name.clone(),
                name: item.name.clone(),
                image_url: item_img.clone(),
                slug: item_slug,
                category: fcat.to_owned(),
                is_prime,
                vaulted: item.vaulted,
                masterable: item.masterable,
                mastery_req: item.mastery_req,
                max_mastery_xp: max_mr_xp,
                xp_threshold: xp_thresh,
                components: foundry_comps,
            });
            if is_prime && !set_parts.is_empty() {
                let set_name = format!("{} Set", item.name);
                cat.sets.push(SetMeta {
                    unique_name: item.unique_name,
                    slug: wfm_slug_from_name(&set_name),
                    name_en: set_name,
                    image_url: item_img,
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
                let tier = base_name
                    .split_whitespace()
                    .next()
                    .unwrap_or("lith")
                    .to_lowercase();
                let mut rewards = Vec::with_capacity(r.rewards.len());
                for rw in r.rewards {
                    let Some(ri) = rw.item else { continue };
                    let r_slug = ri
                        .warframe_market
                        .as_ref()
                        .map(|w| w.url_name.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| wfm_slug_from_name(&ri.name));
                    let part_meta = cat.parts.get(&ri.unique_name);
                    let ducats = part_meta
                        .map(|p| p.ducats)
                        .unwrap_or_else(|| default_ducats_for_rarity(&rw.rarity, &ri.name));
                    let rw_img = part_meta.map(|p| p.image_url.clone()).unwrap_or_default();
                    rewards.push(RelicRewardMeta {
                        unique_name: ri.unique_name,
                        name_en: ri.name,
                        image_url: rw_img,
                        slug: r_slug,
                        rarity: rw.rarity,
                        chance: rw.chance,
                        ducats,
                    });
                }
                cat.relics.insert(
                    r.unique_name,
                    RelicMeta {
                        name_en: base_name,
                        image_url: aleca_image_url(&r.image_name),
                        slug,
                        tier,
                        subtype: sub.to_owned(),
                        vaulted: r.vaulted,
                        rewards,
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
                        image_url: aleca_image_url(&m.image_name),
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
                        image_url: aleca_image_url(&a.image_name),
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
                        image_url: aleca_image_url(&m.image_name),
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
    count_by_unique: HashMap<String, u32>,
    owned_gear: HashSet<String>,
    pending_recipes: HashSet<String>,
    xp_by_unique: HashMap<String, u64>,
    rivens: Vec<RivenItemDto>,
    owned_warframes: usize,
    owned_weapons: usize,
    owned_companions: usize,
    /// Fast owned-quantity lookup keyed by `(slug, rank, subtype)`.
    owned_by_key: HashMap<(String, Option<u32>, Option<String>), u32>,
    /// Fallback owned-quantity lookup keyed by `slug` only.
    owned_by_slug: HashMap<String, u32>,
    last_mtime_unix: u64,
    world_cache: Option<WorldTimersResponse>,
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
        let (items, owned_by_key, owned_by_slug, count_by_unique) =
            parse_inventory_items(&root, &st.catalog);
        let mut owned_gear: HashSet<String> = HashSet::new();
        for list in [
            &root.suits,
            &root.long_guns,
            &root.pistols,
            &root.melee,
            &root.space_suits,
            &root.space_guns,
            &root.space_melee,
            &root.sentinels,
            &root.kubrow_pets,
            &root.moa_pets,
        ] {
            for entry in list {
                if !entry.item_type.is_empty() {
                    owned_gear.insert(entry.item_type.clone());
                }
            }
        }
        let pending_recipes: HashSet<String> = root
            .pending_recipes
            .iter()
            .filter(|p| !p.item_type.is_empty())
            .map(|p| p.item_type.clone())
            .collect();
        let xp_by_unique: HashMap<String, u64> = root
            .xp_info
            .iter()
            .filter(|x| !x.item_type.is_empty())
            .map(|x| (x.item_type.clone(), x.xp))
            .collect();
        let rivens = parse_rivens(&root.upgrades, &st.catalog.weapon_names);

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
        st.count_by_unique = count_by_unique;
        st.owned_gear = owned_gear;
        st.pending_recipes = pending_recipes;
        st.xp_by_unique = xp_by_unique;
        st.rivens = rivens;
        st.owned_warframes = root.suits.len();
        st.owned_weapons =
            root.long_guns.len() + root.pistols.len() + root.melee.len() + root.space_guns.len() + root.space_melee.len();
        st.owned_companions =
            root.sentinels.len() + root.kubrow_pets.len() + root.moa_pets.len();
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

    pub fn query_relics(
        &self,
        tier: &str,
        q: &str,
        sort: &str,
        desc: bool,
        owned_only: bool,
        vaulted: &str,
        limit: usize,
    ) -> RelicPlannerResponse {
        self.reload_if_needed(false);
        let market = crate::ui::market_worker::MarketRuntime::global();
        let price_map = market.price_lookup_map();
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let q_lower = q.trim().to_lowercase();
        let tier_lower = tier.trim().to_lowercase();

        let mut total_owned_relics = 0u32;
        let mut items: Vec<RelicPlannerItemDto> = Vec::new();

        for (unique_name, r) in &st.catalog.relics {
            let qty = st.count_by_unique.get(unique_name).copied().unwrap_or(0);
            total_owned_relics = total_owned_relics.saturating_add(qty);
            if owned_only && qty == 0 {
                continue;
            }
            if tier_lower != "all" && !tier_lower.is_empty() && r.tier != tier_lower {
                continue;
            }
            if vaulted == "yes" && !r.vaulted {
                continue;
            }
            if vaulted == "no" && r.vaulted {
                continue;
            }
            let mut rewards: Vec<RelicRewardDto> = Vec::with_capacity(r.rewards.len());
            let mut matches_q = q_lower.is_empty() || r.name_en.to_lowercase().contains(&q_lower);
            for rw in &r.rewards {
                let (name_ru, sell_price) = price_map
                    .get(&rw.slug)
                    .map(|(ru, sp, _)| (if ru.is_empty() { rw.name_en.clone() } else { ru.clone() }, *sp))
                    .unwrap_or_else(|| (rw.name_en.clone(), None));
                if !matches_q
                    && (rw.name_en.to_lowercase().contains(&q_lower)
                        || name_ru.to_lowercase().contains(&q_lower))
                {
                    matches_q = true;
                }
                let owned_qty = st.count_by_unique.get(&rw.unique_name).copied().unwrap_or(0);
                rewards.push(RelicRewardDto {
                    name_en: rw.name_en.clone(),
                    name_ru,
                    image_url: rw.image_url.clone(),
                    slug: rw.slug.clone(),
                    rarity: rw.rarity.clone(),
                    chance: rw.chance,
                    ducats: rw.ducats,
                    sell_price,
                    owned_qty,
                });
            }
            if !matches_q {
                continue;
            }
            let (ev_plat_solo, ev_plat_squad4, ev_ducats_solo) = compute_relic_ev(&rewards);
            let relic_price = price_map.get(&r.slug).and_then(|(_, sp, _)| *sp);
            items.push(RelicPlannerItemDto {
                unique_name: unique_name.clone(),
                slug: r.slug.clone(),
                name: r.name_en.clone(),
                tier: r.tier.clone(),
                refinement: r.subtype.clone(),
                quantity: qty,
                vaulted: r.vaulted,
                ev_plat_solo,
                ev_plat_squad4,
                ev_ducats_solo,
                relic_price,
                rewards,
            });
        }

        items.sort_by(|a, b| {
            let ord = match sort {
                "squad" => a
                    .ev_plat_squad4
                    .partial_cmp(&b.ev_plat_squad4)
                    .unwrap_or(std::cmp::Ordering::Equal),
                "ducats" => a
                    .ev_ducats_solo
                    .partial_cmp(&b.ev_ducats_solo)
                    .unwrap_or(std::cmp::Ordering::Equal),
                "amount" => a.quantity.cmp(&b.quantity),
                "name" => a.name.cmp(&b.name),
                _ => a
                    .ev_plat_solo
                    .partial_cmp(&b.ev_plat_solo)
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            let directed = if desc { ord.reverse() } else { ord };
            directed.then_with(|| a.name.cmp(&b.name))
        });

        let total_matched = items.len();
        items.truncate(limit.clamp(1, 200));

        RelicPlannerResponse {
            available: st.summary.available,
            total_matched,
            total_owned_relics,
            items,
        }
    }

    pub fn query_foundry(
        &self,
        category: &str,
        status: &str,
        q: &str,
        limit: usize,
    ) -> FoundryResponse {
        self.reload_if_needed(false);
        let market = crate::ui::market_worker::MarketRuntime::global();
        let price_map = market.price_lookup_map();
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let q_lower = q.trim().to_lowercase();
        let cat_lower = category.trim().to_lowercase();

        let mut ready_count = 0usize;
        let mut crafting_count = 0usize;
        let mut owned_count = 0usize;
        let mut mastered_count = 0usize;
        let mut items: Vec<FoundryItemDto> = Vec::new();

        for f in &st.catalog.foundry {
            let owned = st.owned_gear.contains(&f.unique_name);
            let xp = st.xp_by_unique.get(&f.unique_name).copied().unwrap_or(0);
            let mastered = xp >= f.xp_threshold;
            let crafting = st
                .pending_recipes
                .iter()
                .any(|p| p.contains(&f.name.replace(' ', "")) || p == &f.unique_name);

            let mut owned_parts = 0u32;
            let mut comps: Vec<FoundryComponentDto> = Vec::with_capacity(f.components.len());
            for c in &f.components {
                let have = st.count_by_unique.get(&c.unique_name).copied().unwrap_or(0);
                if have >= c.needed {
                    owned_parts += 1;
                }
                let (name_ru, sell_price) = price_map
                    .get(&c.slug)
                    .map(|(ru, sp, _)| (if ru.is_empty() { c.name_en.clone() } else { ru.clone() }, *sp))
                    .unwrap_or_else(|| (c.name_en.clone(), None));
                comps.push(FoundryComponentDto {
                    unique_name: c.unique_name.clone(),
                    name_en: c.name_en.clone(),
                    name_ru,
                    slug: c.slug.clone(),
                    needed: c.needed,
                    owned: have,
                    tradable: c.tradable,
                    sell_price,
                });
            }
            let total_parts = comps.len() as u32;
            let ready_to_build = !owned && !crafting && total_parts > 0 && owned_parts >= total_parts;

            if owned {
                owned_count += 1;
            }
            if mastered {
                mastered_count += 1;
            }
            if crafting {
                crafting_count += 1;
            }
            if ready_to_build {
                ready_count += 1;
            }

            if cat_lower != "all" && !cat_lower.is_empty() && f.category != cat_lower {
                continue;
            }
            let status_ok = match status {
                "ready" => ready_to_build,
                "crafting" => crafting,
                "owned" => owned,
                "mastered" => mastered,
                "unmastered" => !mastered,
                "missing" => !owned && !ready_to_build && total_parts > 0,
                _ => true,
            };
            if !status_ok {
                continue;
            }
            if !q_lower.is_empty() && !f.name.to_lowercase().contains(&q_lower) {
                continue;
            }

            items.push(FoundryItemDto {
                unique_name: f.unique_name.clone(),
                name: f.name.clone(),
                image_url: f.image_url.clone(),
                slug: f.slug.clone(),
                category: f.category.clone(),
                is_prime: f.is_prime,
                vaulted: f.vaulted,
                mastery_req: f.mastery_req,
                owned,
                mastered,
                crafting,
                ready_to_build,
                owned_parts,
                total_parts,
                components: comps,
            });
        }

        items.sort_by(|a, b| {
            b.ready_to_build
                .cmp(&a.ready_to_build)
                .then_with(|| b.crafting.cmp(&a.crafting))
                .then_with(|| b.owned_parts.cmp(&a.owned_parts))
                .then_with(|| a.name.cmp(&b.name))
        });

        let total_matched = items.len();
        items.truncate(limit.clamp(1, 200));

        FoundryResponse {
            available: st.summary.available,
            total_matched,
            ready_count,
            crafting_count,
            owned_count,
            mastered_count,
            items,
        }
    }

    pub fn query_rivens(&self, filter: &str, q: &str) -> RivenExplorerResponse {
        self.reload_if_needed(false);
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let q_lower = q.trim().to_lowercase();
        let total_rivens = st.rivens.len();
        let veiled_count = st.rivens.iter().filter(|r| r.veiled).count();
        let unveiled_count = total_rivens.saturating_sub(veiled_count);

        let items: Vec<RivenItemDto> = st
            .rivens
            .iter()
            .filter(|r| {
                if filter == "veiled" && !r.veiled {
                    return false;
                }
                if filter == "unveiled" && r.veiled {
                    return false;
                }
                if !q_lower.is_empty()
                    && !r.weapon_name.to_lowercase().contains(&q_lower)
                    && !r.riven_type.to_lowercase().contains(&q_lower)
                    && !r
                        .stats
                        .iter()
                        .any(|s| s.label.to_lowercase().contains(&q_lower))
                {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        RivenExplorerResponse {
            available: st.summary.available,
            total_rivens,
            veiled_count,
            unveiled_count,
            items,
        }
    }

    pub fn query_mastery(&self, category: &str, q: &str, limit: usize) -> MasteryHelperResponse {
        self.reload_if_needed(false);
        let st = self.store.read().unwrap_or_else(|e| e.into_inner());
        let q_lower = q.trim().to_lowercase();
        let cat_lower = category.trim().to_lowercase();

        let mut cat_map: HashMap<&str, (usize, usize, u64, u64)> = HashMap::new();
        let mut mastered_items = 0usize;
        let mut total_masterable = 0usize;
        let mut total_mastery_xp = 0u64;
        let mut unmastered: Vec<MasteryItemDto> = Vec::new();

        for f in &st.catalog.foundry {
            if !f.masterable {
                continue;
            }
            total_masterable += 1;
            let xp = st.xp_by_unique.get(&f.unique_name).copied().unwrap_or(0);
            let rank_ratio = (xp as f64 / f.xp_threshold.max(1) as f64).min(1.0);
            let earned = (rank_ratio * f.max_mastery_xp as f64).round() as u64;
            let mastered = xp >= f.xp_threshold;
            total_mastery_xp = total_mastery_xp.saturating_add(earned);
            if mastered {
                mastered_items += 1;
            }
            let entry = cat_map.entry(f.category.as_str()).or_insert((0, 0, 0, 0));
            if mastered {
                entry.0 += 1;
            }
            entry.1 += 1;
            entry.2 += earned;
            entry.3 += f.max_mastery_xp as u64;

            if mastered {
                continue;
            }
            if cat_lower != "all" && !cat_lower.is_empty() && f.category != cat_lower {
                continue;
            }
            if !q_lower.is_empty() && !f.name.to_lowercase().contains(&q_lower) {
                continue;
            }
            let owned = st.owned_gear.contains(&f.unique_name);
            let owned_parts = f
                .components
                .iter()
                .filter(|c| st.count_by_unique.get(&c.unique_name).copied().unwrap_or(0) >= c.needed)
                .count();
            let ready_to_build = !owned && !f.components.is_empty() && owned_parts == f.components.len();
            unmastered.push(MasteryItemDto {
                unique_name: f.unique_name.clone(),
                name: f.name.clone(),
                image_url: f.image_url.clone(),
                slug: f.slug.clone(),
                category: f.category.clone(),
                is_prime: f.is_prime,
                vaulted: f.vaulted,
                mastery_req: f.mastery_req,
                owned,
                ready_to_build,
                current_xp: xp,
                potential_mastery_xp: f.max_mastery_xp.saturating_sub(earned as u32),
            });
        }

        unmastered.sort_by(|a, b| {
            b.owned
                .cmp(&a.owned)
                .then_with(|| b.ready_to_build.cmp(&a.ready_to_build))
                .then_with(|| b.potential_mastery_xp.cmp(&a.potential_mastery_xp))
                .then_with(|| a.name.cmp(&b.name))
        });
        unmastered.truncate(limit.clamp(1, 200));

        let cat_order = ["warframes", "primary", "secondary", "melee", "archwing", "companions"];
        let categories: Vec<MasteryCategoryStatDto> = cat_order
            .iter()
            .filter_map(|&c| {
                cat_map.get(c).map(|&(m, t, ex, mx)| MasteryCategoryStatDto {
                    category: c.to_owned(),
                    mastered: m,
                    total: t,
                    earned_xp: ex,
                    max_xp: mx,
                })
            })
            .collect();

        let mr = st.summary.player_level;
        let cur_floor = mastery_rank_total_xp(mr);
        let next_floor = mastery_rank_total_xp(mr + 1);
        let current_rank_xp = total_mastery_xp.saturating_sub(cur_floor);
        let next_rank_xp = next_floor.saturating_sub(cur_floor).max(1);

        MasteryHelperResponse {
            available: st.summary.available,
            player_level: mr,
            total_mastery_xp,
            current_rank_xp,
            next_rank_xp,
            mastered_items,
            total_masterable,
            categories,
            unmastered,
        }
    }

    pub fn query_world_timers(&self, force: bool) -> WorldTimersResponse {
        self.reload_if_needed(false);
        let now = now_unix();
        {
            let st = self.store.read().unwrap_or_else(|e| e.into_inner());
            if !force {
                if let Some(cached) = &st.world_cache {
                    if now.saturating_sub(cached.fetched_at_unix) < 60 {
                        let mut out = cached.clone();
                        out.summary = st.summary.clone();
                        out.owned_warframes = st.owned_warframes;
                        out.owned_weapons = st.owned_weapons;
                        out.owned_companions = st.owned_companions;
                        out.owned_rivens = st.rivens.len();
                        return out;
                    }
                }
            }
        }

        let fetched = fetch_warframestat_pc();
        let mut st = self.store.write().unwrap_or_else(|e| e.into_inner());
        let mut resp = match fetched {
            Ok(w) => w,
            Err(err) => {
                let mut fallback = st.world_cache.clone().unwrap_or_default();
                fallback.last_error = Some(err);
                fallback
            }
        };
        resp.summary = st.summary.clone();
        resp.owned_warframes = st.owned_warframes;
        resp.owned_weapons = st.owned_weapons;
        resp.owned_companions = st.owned_companions;
        resp.owned_rivens = st.rivens.len();
        st.world_cache = Some(resp.clone());
        resp
    }
}

fn default_ducats_for_rarity(rarity: &str, name: &str) -> u32 {
    if name.contains("Forma") {
        return 0;
    }
    match rarity.to_lowercase().as_str() {
        "rare" => 100,
        "uncommon" => 45,
        _ => 15,
    }
}

/// Exact solo EV and 4-player radshare EV (`E[max of 4 iid draws]`) in platinum & ducats.
pub fn compute_relic_ev(rewards: &[RelicRewardDto]) -> (f32, f32, f32) {
    if rewards.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let total_w: f64 = rewards.iter().map(|r| r.chance.max(0.0) as f64).sum();
    if total_w <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let mut pairs: Vec<(f64, f64)> = rewards
        .iter()
        .map(|r| (r.sell_price.unwrap_or(0) as f64, r.chance.max(0.0) as f64 / total_w))
        .collect();
    let solo_plat: f64 = pairs.iter().map(|(v, p)| v * p).sum();
    let solo_ducats: f64 = rewards
        .iter()
        .map(|r| r.ducats as f64 * (r.chance.max(0.0) as f64 / total_w))
        .sum();

    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut cdf = 0.0f64;
    let mut squad4 = 0.0f64;
    for (val, prob) in pairs {
        let prev = cdf;
        cdf = (cdf + prob).min(1.0);
        squad4 += val * (cdf.powi(4) - prev.powi(4));
    }
    (
        (solo_plat * 10.0).round() as f32 / 10.0,
        (squad4 * 10.0).round() as f32 / 10.0,
        (solo_ducats * 10.0).round() as f32 / 10.0,
    )
}

pub fn mastery_rank_total_xp(rank: u32) -> u64 {
    if rank <= 30 {
        2500 * (rank as u64) * (rank as u64)
    } else {
        2_250_000 + (rank as u64 - 30) * 147_500
    }
}

#[derive(Deserialize, Default)]
struct RawRivenChallenge {
    #[serde(rename = "Type", default)]
    challenge_type: String,
    #[serde(rename = "Progress", default)]
    progress: u32,
    #[serde(rename = "Required", default)]
    required: u32,
    #[serde(rename = "Complication", default)]
    complication: String,
}

#[derive(Deserialize, Default)]
struct RawRivenStat {
    #[serde(rename = "Tag", default)]
    tag: String,
    #[serde(rename = "Value", default)]
    value: f32,
}

#[derive(Deserialize, Default)]
struct RawRivenFingerprint {
    #[serde(default)]
    compat: String,
    #[serde(default)]
    pol: String,
    #[serde(default)]
    lvl: u32,
    #[serde(default)]
    rerolls: u32,
    #[serde(rename = "lvlReq", default)]
    lvl_req: u32,
    #[serde(default)]
    buffs: Vec<RawRivenStat>,
    #[serde(default)]
    curses: Vec<RawRivenStat>,
    #[serde(default)]
    challenge: Option<RawRivenChallenge>,
}

fn humanize_riven_tag(tag: &str) -> String {
    let tail = tag.rsplit('/').next().unwrap_or(tag);
    match tail {
        "WeaponCritChanceMod" => "Шанс крита".to_owned(),
        "WeaponCritDamageMod" => "Крит. урон".to_owned(),
        "WeaponDamageAmountMod" => "Урон".to_owned(),
        "WeaponFireIterationsMod" => "Мультивыстрел".to_owned(),
        "WeaponStatusChanceMod" => "Шанс статуса".to_owned(),
        "WeaponFireRateMod" => "Скорострельность".to_owned(),
        "WeaponElectricityDamageMod" => "Электричество".to_owned(),
        "WeaponFireDamageMod" => "Огонь".to_owned(),
        "WeaponFreezeDamageMod" => "Холод".to_owned(),
        "WeaponToxinDamageMod" => "Токсин".to_owned(),
        "WeaponMeleeRangeIncMod" => "Дальность".to_owned(),
        "WeaponMeleeDamageMod" => "Урон ближ. боя".to_owned(),
        "WeaponMeleeAttackSpeedMod" => "Скорость атаки".to_owned(),
        "WeaponReloadSpeedMod" => "Скорость перезарядки".to_owned(),
        "WeaponClipMaxMod" => "Размер магазина".to_owned(),
        "WeaponPunctureDepthMod" => "Пронзание навылет".to_owned(),
        "WeaponRecoilReductionMod" => "Отдача".to_owned(),
        "WeaponFactionDamageGrineer" => "Урон Гринир".to_owned(),
        "WeaponFactionDamageCorpus" => "Урон Корпус".to_owned(),
        "WeaponFactionDamageInfested" => "Урон Заражённым".to_owned(),
        other => other
            .trim_start_matches("Weapon")
            .trim_end_matches("Mod")
            .to_owned(),
    }
}

fn riven_category_from_type(item_type: &str) -> &'static str {
    let lower = item_type.to_lowercase();
    if lower.contains("shotgun") {
        "Дробовик"
    } else if lower.contains("pistol") {
        "Пистолет"
    } else if lower.contains("melee") || lower.contains("playermelee") {
        "Ближний бой"
    } else if lower.contains("archgun") {
        "Арч-пушка"
    } else if lower.contains("modularmelee") {
        "Зо"
    } else if lower.contains("modularpistol") {
        "Китган"
    } else {
        "Винтовка"
    }
}

fn parse_rivens(
    upgrades: &[RawWfUpgradeItem],
    weapon_names: &HashMap<String, String>,
) -> Vec<RivenItemDto> {
    let mut out = Vec::new();
    for (idx, u) in upgrades.iter().enumerate() {
        if !u.item_type.contains("RandomMod") && !u.item_type.contains("Riven") {
            continue;
        }
        let fp = serde_json::from_str::<RawRivenFingerprint>(&u.upgrade_fingerprint)
            .unwrap_or_default();
        let veiled = fp.compat.is_empty() || fp.challenge.is_some();
        let riven_type = riven_category_from_type(&u.item_type).to_owned();
        let weapon_name = if veiled {
            format!("Закрытый разлом ({riven_type})")
        } else {
            weapon_names
                .get(&fp.compat)
                .cloned()
                .unwrap_or_else(|| fp.compat.rsplit('/').next().unwrap_or(&fp.compat).to_owned())
        };
        let challenge = fp.challenge.map(|c| {
            let ct = c.challenge_type.rsplit('/').next().unwrap_or(&c.challenge_type);
            let comp = c.complication.rsplit('/').next().unwrap_or("");
            if comp.is_empty() {
                format!("{ct} ({}/{})", c.progress, c.required)
            } else {
                format!("{ct} [{comp}] ({}/{})", c.progress, c.required)
            }
        });
        let mut stats = Vec::new();
        for b in fp.buffs {
            stats.push(RivenStatDto {
                label: humanize_riven_tag(&b.tag),
                tag: b.tag,
                value: b.value,
                is_curse: false,
            });
        }
        for c in fp.curses {
            stats.push(RivenStatDto {
                label: humanize_riven_tag(&c.tag),
                tag: c.tag,
                value: c.value,
                is_curse: true,
            });
        }
        let id = u
            .item_id
            .as_ref()
            .and_then(|v| v.get("$oid").and_then(|s| s.as_str()))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("riven_{idx}"));
        let polarity = match fp.pol.as_str() {
            "AP_ATTACK" => "Madurai (V)".to_owned(),
            "AP_TACTIC" => "Naramon (-)".to_owned(),
            "AP_DEFENSE" => "Vazarin (D)".to_owned(),
            "" => "—".to_owned(),
            other => other.to_owned(),
        };
        out.push(RivenItemDto {
            id,
            riven_type,
            weapon_name,
            veiled,
            challenge,
            polarity,
            rank: fp.lvl,
            rerolls: fp.rerolls,
            mastery_req: fp.lvl_req,
            stats,
        });
    }
    out.sort_by(|a, b| a.veiled.cmp(&b.veiled).then_with(|| a.weapon_name.cmp(&b.weapon_name)));
    out
}

fn fetch_warframestat_pc() -> Result<WorldTimersResponse, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent("wf-bot/0.2.0")
        .build()
        .map_err(|e| format!("http client error: {e}"))?;
    let resp = client
        .get("https://api.warframestat.us/pc")
        .send()
        .map_err(|e| format!("worldstate fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("worldstate HTTP {}", resp.status()));
    }
    let val: serde_json::Value = resp
        .json()
        .map_err(|e| format!("worldstate json parse failed: {e}"))?;

    let mut cycles = Vec::new();
    let cycle_defs = [
        ("cetusCycle", "cetus", "Цетус (Равнины Эйдолона)"),
        ("vallisCycle", "vallis", "Долина Сфер (Венера)"),
        ("cambionCycle", "cambion", "Камбионский Дрейф (Деймос)"),
        ("duviriCycle", "duviri", "Дувири"),
        ("zarimanCycle", "zariman", "Зариман"),
    ];
    for (key, id, name) in cycle_defs {
        if let Some(c) = val.get(key) {
            let state = c
                .get("state")
                .and_then(|s| s.as_str())
                .unwrap_or("—")
                .to_owned();
            let time_left = c
                .get("timeLeft")
                .and_then(|s| s.as_str())
                .unwrap_or("—")
                .to_owned();
            cycles.push(WorldCycleDto {
                id: id.to_owned(),
                name: name.to_owned(),
                state,
                time_left,
            });
        }
    }

    let baro = val
        .get("voidTrader")
        .map(|b| {
            let active = b.get("active").and_then(|v| v.as_bool()).unwrap_or(false);
            let time_left = if active {
                b.get("endString").and_then(|v| v.as_str()).unwrap_or("—")
            } else {
                b.get("startString").and_then(|v| v.as_str()).unwrap_or("—")
            };
            BaroStateDto {
                active,
                location: b
                    .get("location")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Реле")
                    .to_owned(),
                time_left: time_left.to_owned(),
                inventory_count: b
                    .get("inventory")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0),
            }
        })
        .unwrap_or_default();

    let parse_sortie = |key: &str| -> SortieDto {
        val.get(key)
            .map(|s| SortieDto {
                boss: s.get("boss").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
                faction: s
                    .get("faction")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_owned(),
                eta: s.get("eta").and_then(|v| v.as_str()).unwrap_or("—").to_owned(),
                missions: s
                    .get("variants")
                    .or_else(|| s.get("missions"))
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .map(|m| SortieMissionDto {
                                mission_type: m
                                    .get("missionType")
                                    .or_else(|| m.get("type"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_owned(),
                                modifier: m
                                    .get("modifier")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_owned(),
                                node: m
                                    .get("node")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_owned(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .unwrap_or_default()
    };

    let mut fissures: Vec<VoidFissureDto> = val
        .get("fissures")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|f| !f.get("expired").and_then(|v| v.as_bool()).unwrap_or(false))
                .map(|f| VoidFissureDto {
                    id: f.get("id").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
                    node: f.get("node").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
                    mission_type: f
                        .get("missionType")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    enemy: f
                        .get("enemy")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    tier: f
                        .get("tier")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned(),
                    eta: f.get("eta").and_then(|v| v.as_str()).unwrap_or("—").to_owned(),
                    is_hard: f.get("isHard").and_then(|v| v.as_bool()).unwrap_or(false),
                    is_storm: f.get("isStorm").and_then(|v| v.as_bool()).unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    fissures.sort_by(|a, b| a.is_hard.cmp(&b.is_hard).then_with(|| a.tier.cmp(&b.tier)));

    Ok(WorldTimersResponse {
        fetched_at_unix: now_unix(),
        cycles,
        baro,
        sortie: parse_sortie("sortie"),
        archon_hunt: parse_sortie("archonHunt"),
        fissures,
        summary: InventorySummaryDto::default(),
        owned_warframes: 0,
        owned_weapons: 0,
        owned_companions: 0,
        owned_rivens: 0,
        last_error: None,
    })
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
                image_url: r.image_url.clone(),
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
                    image_url: p.image_url.clone(),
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
                    image_url: m.image_url.clone(),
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
                    image_url: a.image_url.clone(),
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
                    image_url: m.image_url.clone(),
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
            image_url: set.image_url.clone(),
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

    (items, owned_by_key, owned_by_slug, count_by_unique)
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
        assert_eq!(
            aleca_image_url("mesa-prime.png"),
            "https://cdn.alecaframe.com/warframeData/img/mesa-prime.png"
        );
        assert_eq!(
            aleca_image_url("blueprint.png"),
            "https://cdn.alecaframe.com/warframeData/custom/imgRemote/Blueprint.png"
        );
    }

    #[test]
    fn parses_parts_relics_mods_arcanes_and_sets_from_root() {
        let mut cat = StaticCatalog::default();
        cat.parts.insert(
            "/Lotus/Types/Recipes/WarframeRecipes/MesaPrimeChassisBlueprint".to_owned(),
            PartMeta {
                name_en: "Mesa Prime Chassis Blueprint".to_owned(),
                image_url: String::new(),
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
                image_url: String::new(),
                slug: "lith_g12_relic".to_owned(),
                tier: "lith".to_owned(),
                subtype: "radiant".to_owned(),
                vaulted: false,
                rewards: Vec::new(),
            },
        );
        cat.arcanes.insert(
            "/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize".to_owned(),
            ArcaneMeta {
                name_en: "Arcane Energize".to_owned(),
                image_url: String::new(),
                slug: "arcane_energize".to_owned(),
                max_rank: 5,
                tradable: true,
            },
        );
        cat.sets.push(SetMeta {
            unique_name: "/Lotus/Powersuits/Cowgirl/MesaPrime".to_owned(),
            name_en: "Mesa Prime Set".to_owned(),
            image_url: String::new(),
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
                item_id: None,
                item_type: "/Lotus/Upgrades/CosmeticEnhancers/Utility/GolemArcaneEnergize"
                    .to_owned(),
                upgrade_fingerprint: r#"{"lvl":5}"#.to_owned(),
            }],
            ..Default::default()
        };

        let (items, by_key, by_slug, _) = parse_inventory_items(&root, &cat);
        assert_eq!(items.len(), 4);
        assert_eq!(
            by_key.get(&("arcane_energize".to_owned(), Some(5), None)),
            Some(&1)
        );
        assert_eq!(by_slug.get("mesa_prime_chassis_blueprint"), Some(&2));
        assert_eq!(by_slug.get("mesa_prime_set"), Some(&2));
    }

    #[test]
    fn computes_solo_and_radshare_relic_ev_and_mastery_xp() {
        let rewards = vec![
            RelicRewardDto {
                name_en: "Common".to_owned(),
                name_ru: "Common".to_owned(),
                image_url: String::new(),
                slug: "c".to_owned(),
                rarity: "Common".to_owned(),
                chance: 90.0,
                ducats: 15,
                sell_price: Some(5),
                owned_qty: 0,
            },
            RelicRewardDto {
                name_en: "Rare".to_owned(),
                name_ru: "Rare".to_owned(),
                image_url: String::new(),
                slug: "r".to_owned(),
                rarity: "Rare".to_owned(),
                chance: 10.0,
                ducats: 100,
                sell_price: Some(100),
                owned_qty: 0,
            },
        ];
        let (solo, squad4, ducats) = compute_relic_ev(&rewards);
        // Solo EV = 0.9*5 + 0.1*100 = 14.5
        assert!((solo - 14.5).abs() < 0.2);
        // 4x Squad EV: P(at least one rare) = 1 - 0.9^4 = 0.3439 -> 0.3439*100 + 0.6561*5 = 37.67
        assert!((squad4 - 37.7).abs() < 0.2);
        assert!((ducats - 23.5).abs() < 0.2);

        assert_eq!(mastery_rank_total_xp(1), 2500);
        assert_eq!(mastery_rank_total_xp(30), 2_250_000);
        assert_eq!(mastery_rank_total_xp(31), 2_397_500);
    }

    #[test]
    fn parses_veiled_and_unveiled_rivens() {
        let mut names = HashMap::new();
        names.insert("/Lotus/Weapons/Tenno/Rifle/Soma".to_owned(), "Soma".to_owned());
        let upgrades = vec![
            RawWfUpgradeItem {
                item_id: None,
                item_type: "/Lotus/Upgrades/Mods/Randomized/LotusShotgunRandomModRare".to_owned(),
                upgrade_fingerprint: r#"{"challenge":{"Type":"/Lotus/Types/Challenges/Headshot","Progress":1,"Required":5}}"#.to_owned(),
            },
            RawWfUpgradeItem {
                item_id: None,
                item_type: "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare".to_owned(),
                upgrade_fingerprint: r#"{"compat":"/Lotus/Weapons/Tenno/Rifle/Soma","pol":"AP_ATTACK","lvl":8,"rerolls":12,"lvlReq":14,"buffs":[{"Tag":"WeaponCritChanceMod","Value":0.8}],"curses":[{"Tag":"WeaponRecoilReductionMod","Value":0.5}]}"#.to_owned(),
            },
        ];
        let rivens = parse_rivens(&upgrades, &names);
        assert_eq!(rivens.len(), 2);
        assert!(!rivens[0].veiled);
        assert_eq!(rivens[0].weapon_name, "Soma");
        assert_eq!(rivens[0].rerolls, 12);
        assert_eq!(rivens[0].stats.len(), 2);
        assert!(rivens[1].veiled);
        assert!(rivens[1].challenge.as_deref().unwrap_or("").contains("Headshot"));
    }
}
