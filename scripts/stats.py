"""Read-only stats for Warframe SHA-256 dae1002...35aabdb.

Example: python stats.py <pid> --avatar 0x... --weapon-slot 1 --watch 180
Offsets are build-specific. No process writes, debugger, or injected calls.
"""
import argparse
import json
import struct
import time

from wfmem import Process


def read(p, address, length):
    data = p.read(address, length)
    if data is None or len(data) != length:
        raise RuntimeError(f"Cannot read {length} bytes at {address:#x}")
    return data


def u64(p, address):
    return struct.unpack("<Q", read(p, address, 8))[0]


def link(p, owner, offset):
    cell = u64(p, owner + offset)
    return u64(p, cell) if cell else 0


def decode(p, address, floating=False):
    shadow, raw = struct.unpack("<II", read(p, address - 4, 8))
    rotation, key, shadow_key = (
        (17, 0x8637D1B6, 0x2C67B217)
        if floating else (19, 0xAC7E8740, 0x9C084A47)
    )
    if shadow ^ raw != shadow_key:
        raise RuntimeError(f"Inconsistent stat wrapper at {address:#x}; retry the read")
    rotated = ((raw << rotation) | (raw >> (32 - rotation))) & 0xFFFFFFFF
    bits = rotated ^ ((address >> 3) & 0xFFFFFFFF) ^ key
    return struct.unpack("<f" if floating else "<i", struct.pack("<I", bits))[0]


def require_vtable(p, address, expected, name):
    if not address or u64(p, address) != expected:
        raise RuntimeError(f"{name} is absent or has another vtable; resolve again")


def reserve_ammo(p, base, avatar, inventory, slot):
    weapon = link(p, inventory, 0x8E8 + slot * 8)
    require_vtable(p, weapon, base + 0x22FE958, "LotusWeapon")
    if link(p, weapon, 0xF8) != avatar:
        raise RuntimeError("Weapon belongs to another avatar")
    if read(p, inventory + 0x1A4B, 1)[0]:
        raise RuntimeError("Ammo getter may delegate to another inventory; base pool is insufficient")
    records = u64(p, weapon + 0x7D0)
    record_bytes = struct.unpack("<I", read(p, weapon + 0x7D8, 4))[0]
    if not records or record_bytes < 0x60:
        raise RuntimeError("Weapon has no first fire-mode record for ammo type")
    mode = u64(p, records + 0x18)
    if not mode:
        raise RuntimeError("Weapon fire-mode descriptor is absent")
    ammo_type = u64(p, mode + 0x38)
    types = u64(p, inventory + 0xC40)
    type_bytes = struct.unpack("<I", read(p, inventory + 0xC48, 4))[0]
    if type_bytes % 0x20 or type_bytes > 0x20000:
        raise RuntimeError("Unexpected ammo-type vector extent")
    table = read(p, types, type_bytes) if type_bytes else b""
    for index in range(type_bytes // 0x20):
        if struct.unpack_from("<Q", table, index * 0x20)[0] != ammo_type:
            continue
        values = u64(p, inventory + 0xC50)
        value_bytes = struct.unpack("<I", read(p, inventory + 0xC58, 4))[0]
        if value_bytes < (index + 1) * 0x10:
            raise RuntimeError("Ammo value vector is shorter than type vector")
        address = values + index * 0x10 + 0xA
        shadow, raw = struct.unpack("<HH", read(p, address - 2, 4))
        if shadow ^ raw != 0xE85E:
            raise RuntimeError("Inconsistent ammo shadow; retry the read")
        count = (((raw << 1) | (raw >> 15)) & 0xFFFF) ^ ((address >> 3) & 0xFFFF) ^ 0x810B
        return {"weapon_slot": slot, "weapon": hex(weapon), "ammo_type": hex(ammo_type),
                "ammo_reserve_address": hex(address), "ammo_reserve": count}
    raise RuntimeError("Weapon ammo type is absent from this inventory pool")


def snapshot(p, base, avatar, weapon_slot=None):
    require_vtable(p, avatar, base + 0x22F5230, "Avatar")
    entity_id = struct.unpack("<i", read(p, avatar + 0x18, 4))[0]
    if entity_id < 0:
        raise RuntimeError("Avatar is inactive; resolve again after respawn")
    dc = link(p, avatar, 0x8D0)
    inventory = link(p, avatar, 0x8E8)
    require_vtable(p, dc, base + 0x23D1880, "DamageController")
    require_vtable(p, inventory, base + 0x2331A78, "InventoryController")
    if u64(p, dc + 0x28) != avatar:
        raise RuntimeError("DamageController belongs to another avatar")
    suit = link(p, inventory, 0xD00)
    require_vtable(p, suit, base + 0x2392E10, "PowerSuit")
    if link(p, suit, 0xF8) != avatar:
        raise RuntimeError("PowerSuit belongs to another avatar")
    if read(p, suit + 0x3F10, 1)[0] and link(p, suit, 0x3F18):
        raise RuntimeError("Energy getter delegates to another suit; direct field is insufficient")
    result = {
        "pid": p.pid, "module_base": hex(base), "avatar": hex(avatar),
        "entity_id": entity_id,
        "position": list(struct.unpack("<3f", read(p, avatar + 0x70, 12))),
        "hp": decode(p, avatar + 0x50C),
        "base_max_hp": decode(p, avatar + 0x4D4),
        "damage_controller": hex(dc),
        "shield": decode(p, dc + 0x1E54),
        "base_max_shield": decode(p, dc + 0x1E6C),
        "inventory_controller": hex(inventory), "power_suit": hex(suit),
        "energy": decode(p, suit + 0x39F8, True),
        "base_max_energy": decode(p, suit + 0x3A10, True),
    }
    if weapon_slot is not None:
        result.update(reserve_ammo(p, base, avatar, inventory, weapon_slot))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("--avatar", type=lambda s: int(s, 0))
    parser.add_argument("--weapon-slot", type=int, choices=range(15), metavar="0..14",
                        help="Explicit inventory slot for reserve ammo; Paris is slot 1 in this session")
    parser.add_argument("--watch", type=float, default=0, metavar="SECONDS")
    args = parser.parse_args()
    p = Process(args.pid)
    try:
        base, _ = p.module_base()
        avatar = args.avatar
        if avatar is None:
            candidates = []
            for address in p.scan_qword(base + 0x22F5230):
                try:
                    row = snapshot(p, base, address)
                except (RuntimeError, OSError):
                    continue
                if 0 <= row["hp"] <= 100000:
                    candidates.append(address)
            if len(candidates) != 1:
                raise RuntimeError(f"Avatar candidates: {[hex(a) for a in candidates]}; select --avatar")
            avatar = candidates[0]
        start, previous = time.monotonic(), None
        while True:
            row = snapshot(p, base, avatar, args.weapon_slot)
            signature = (row["hp"], row["shield"], row["energy"], row.get("ammo_reserve"))
            if signature != previous:
                print(json.dumps({"elapsed": round(time.monotonic() - start, 3), **row}), flush=True)
                previous = signature
            if time.monotonic() - start >= args.watch:
                break
            time.sleep(0.025)
    finally:
        p.close()


if __name__ == "__main__":
    main()
