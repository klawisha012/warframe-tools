"""Export verified Warframe layout and observed classes in cs2-dumper-style formats."""
import datetime
import json
import re
from pathlib import Path

MODULE = "Warframe.x64.exe"
FORMATS = ("json", "hpp", "cs", "rs", "zig")

# Module-relative addresses only. Structure-relative fields belong in CLASSES.
OFFSETS = {
    "contextHandle": 0x2798870,
    "internTable": 0x288E610,
    "vtableContextImpl": 0x219CD00,
    "vtableRegionMgrImpl": 0x21A0A28,
    "vtableCamera": 0x20B8E28,
    "vtableTennoAvatar": 0x22F5230,
    "vtableDamageController": 0x23D1880,
    "vtableLotusInventoryController": 0x2331A78,
    "vtablePowerSuit": 0x2392E10,
    "vtableLotusWeapon": 0x22FE958,
    "typeEntity": 0x28BFB20,
    "vtableNavMeshRuntime": 0x20F5230,
    "typeNavMeshRuntime": 0x28C3C50,
}

# Names are analyst labels, not recovered source field names.
FIELDS = {
    # Header of every registry object: the dumper resolves each type through +0x08 and each handle points back via +0x10.
    "Object": {"typeDescriptor": 0x08, "selfHandle": 0x10},
    "Entity": {"entityId": 0x18, "objectFlags": 0x24, "position": 0x70},
    # Type descriptor (not a registry class): name = intern_table[nameId & 0xFFFF].ptr + (nameId >> 16).
    "TypeDescriptor": {"parentDescriptor": 0x18, "nameId": 0x2C},
    # Shared by the player and NPC avatars (verified live on the player and Grineer NPCs).
    "Avatar": {"headPosition": 0x4B0, "deadFlag": 0x518},
    "LevelInfo": {"levelTransform": 0xA0, "navMeshHandle": 0x4D8},
    "NavMeshRuntime": {"typeDescriptor": 0x08, "selfHandle": 0x10, "vertices": 0x38, "verticesSizeBytes": 0x40,
                       "edges": 0x48, "edgesSizeBytes": 0x50},
    "ContextImpl": {"regionManagerHandle": 0x90},
    "RegionMgrImpl": {"entityHandles": 0x200, "entityHandlesSizeBytes": 0x208, "cameraHandle": 0x308},
    "Camera": {"worldTransform": 0xA0, "viewMatrix": 0x480, "projectionMatrix": 0x4B0, "viewProjectionMatrix": 0x4F0},
    "TennoAvatar": {"baseMaxHealthShadow": 0x4D0, "baseMaxHealthEncrypted": 0x4D4,
                    "healthShadow": 0x508, "healthEncrypted": 0x50C, "deadFlag": 0x518,
                    "damageControllerHandle": 0x8D0, "inventoryControllerHandle": 0x8E8},
    "DamageController": {"avatar": 0x28, "shieldShadow": 0x1E50, "shieldEncrypted": 0x1E54,
                         "baseMaxShieldEncrypted": 0x1E6C},
    "LotusInventoryController": {"weaponSlotHandles": 0x618, "weaponHandleMirrors": 0x8E8,
                                 "powerSuitHandle": 0xD00, "ammoTypes": 0xC40, "ammoTypesSizeBytes": 0xC48,
                                 "ammoValues": 0xC50, "ammoValuesSizeBytes": 0xC58, "ammoDelegationFlag": 0x1A4B},
    "PowerSuit": {"ownerHandle": 0xF8, "energyShadow": 0x39F4, "energyEncrypted": 0x39F8,
                  "baseMaxEnergyEncrypted": 0x3A10, "energyDelegationFlag": 0x3F10,
                  "energyDelegationHandle": 0x3F18},
    "LotusWeapon": {"ownerHandle": 0xF8, "ammoCapacity": 0x600, "ammoClipSize": 0x610,
                    "ammoInClip": 0x630, "ammoInClipShadow": 0x660, "ammoInClipEncrypted": 0x662,
                    "fireModes": 0x7D0, "fireModesSizeBytes": 0x7D8},
    "CombatOperatorAvatar": {"headPosition": 0x4B0, "healthShadow": 0x508, "healthEncrypted": 0x50C, "deadFlag": 0x518},
    "FlightJetPack": {"ownerHandle": 0xF8},
    "LotusVehicleAvatar": {"headPosition": 0x4B0, "deadFlag": 0x518},
    "PickUpAction": {"triggerBoundsMin": 0x100, "triggerBoundsMax": 0x110},
    "CipherAction": {"triggerBoundsMin": 0x100, "triggerBoundsMax": 0x110},
    "ConversationAction": {"triggerBoundsMin": 0x100, "triggerBoundsMax": 0x110},
    "TacticalHackMarkerInfo": {"entityId": 0x18, "objectFlags": 0x24, "position": 0x70},
    "ElevatorUpMarkerInfo": {"entityId": 0x18, "objectFlags": 0x24, "position": 0x70},
    "ElevatorDownMarkerInfo": {"entityId": 0x18, "objectFlags": 0x24, "position": 0x70},
    "PanicButtonMarkerInfo": {"entityId": 0x18, "objectFlags": 0x24, "position": 0x70},
}

LAYOUT_OFFSETS = {
    "entityId": 0x18,
    "objectFlags": 0x24,
    "activeEntityFlag": 0x80000,
    "entityPosition": 0x70,
    "suitOwnerHandle": 0xF8,
    "triggerBoundsMin": 0x100,
    "triggerBoundsMax": 0x110,
    "inventoryControllerHandle": 0x8E8,
    "powerSuitHandle": 0xD00,
    "powerSuitEnergyShadow": 0x39F4,
    "powerSuitEnergyEncrypted": 0x39F8,
    "powerSuitEnergyDelegationFlag": 0x3F10,
}

ENTITY_CATALOG = {
    "scalars": {
        "POWERSUIT_CLASS": "PowerSuit",
        "FLIGHT_JETPACK_CLASS": "FlightJetPack",
        "LOTUS_VEHICLE_AVATAR_CLASS": "LotusVehicleAvatar",
        "COMBAT_OPERATOR_AVATAR_CLASS": "CombatOperatorAvatar",
        "PICKUP_ACTION_CLASS": "PickUpAction",
        "CIPHER_ACTION_CLASS": "CipherAction",
        "TACTICAL_HACK_MARKER_CLASS": "TacticalHackMarkerInfo",
        "ELEVATOR_UP_MARKER_CLASS": "ElevatorUpMarkerInfo",
        "ELEVATOR_DOWN_MARKER_CLASS": "ElevatorDownMarkerInfo",
        "PANIC_BUTTON_MARKER_CLASS": "PanicButtonMarkerInfo",
        "CONVERSATION_ACTION_CLASS": "ConversationAction",
    },
    "slices": {
        "FRAME_TITANIA": ("Titania", "FairyPowerSuit", "FairyPrimePowerSuit"),
        "FRAME_WUKONG": ("Wukong", "MonkeyKingPowerSuit", "MonkeyKingPrimePowerSuit"),
        "FRAME_VOLT": ("Volt", "VoltPowerSuit", "VoltPrimePowerSuit"),
        "FRAME_GAUSS": ("Gauss", "RunnerPowerSuit", "GaussPrimePowerSuit"),
        "FRAME_NOVA": ("Nova", "AntiMatterPowerSuit", "NovaPrimePowerSuit"),
        "FRAME_ZEPHYR": ("Zephyr", "TenguPowerSuit", "TenguPrimePowerSuit", "ZephyrPrimePowerSuit"),
        "VEHICLE_ARCHWING": ("FlightJetPack", "ArchwingSuit", "LotusArchwing", "Odonata", "Amesha", "Itzal", "Elytron"),
        "VEHICLE_KDRIVE": ("LotusVehicleAvatar", "KDrive", "Hoverboard", "Kaithe", "EquestrianAvatar", "DuviriSteed", "Atomicycle", "MotorcycleAvatar"),
        "OPERATOR_AVATARS": ("CombatOperatorAvatar", "OperatorAvatar", "DrifterAvatar"),
        "CARRYABLE_ITEMS": ("PowerCell", "PowerCore", "DataMass", "MobileDefenseKey", "VoidKey", "ConduitKey", "DisruptionKey", "FuelCell", "CoolantCanister", "AlchemyAmphora"),
        "CIPHER_CONSOLES": ("CipherAction", "TacticalHackMarkerInfo", "IntelHackAction", "HackAction"),
        "ELEVATOR_MARKERS": ("ElevatorUpMarkerInfo", "ElevatorDownMarkerInfo", "PanicButtonMarkerInfo", "PanicButton", "ElevatorButton", "ElevatorPanel"),
        "BOUNTY_NPCS": ("ConversationAction", "BountyBoardAction", "HubBountyNpc"),
        "NULLIFIER_BUBBLES": ("NullifierBubble", "NullifierField", "NullifierShield", "NullifierDome"),
    },
}

# Navmesh link entities: world-space trigger box, min at +0x100 and max at +0x110 (float3 each, 4 bytes padding).
for _link in ("DynamicNavmeshBridge", "NpcDoorHint", "ZarimanBreakableHatchDoorA", "JumpAcross", "JumpDown",
              "JumpAction", "WallJumpAction", "TeleportAction"):
    FIELDS[_link] = {"triggerBoundsMin": 0x100, "triggerBoundsMax": 0x110}

# PhysX 4.1.1 shipped with the game (Tools/PhysX/x64/PhysX.dll). RVAs are for that dll build; code resolves the
# singleton through the PxGetPhysics export. Struct offsets come from the PhysX 4.1 source layout, checked live.
PHYSX_MODULE = "PhysX.dll"
PHYSX_OFFSETS = {"PxGetPhysics": 0x33F00, "npPhysicsInstance": 0x25C038}
PHYSX_FIELDS = {
    "PxBase": {"concreteType": 0x08, "baseFlags": 0x0A},
    "NpPhysics": {"sceneArray": 0x08, "sceneCount": 0x10},
    "NpScene": {"rigidActors": 0x23E8, "rigidActorCount": 0x23F0},
    "NpRigidActor": {"shapes": 0x28, "shapeCount": 0x30, "globalPose": 0x90},
    "NpShape": {"actor": 0x28, "queryFilterData": 0x50, "simulationFilterData": 0x60, "localPose": 0x70,
                "shapeFlags": 0x90, "materialIndex": 0x92, "geometry": 0x98},
    # Offsets inside PxGeometryHolder (NpShape.geometry).
    "PxGeometry": {"geometryType": 0x00, "sphereRadius": 0x04, "capsuleRadius": 0x04, "capsuleHalfHeight": 0x08,
                   "boxHalfExtents": 0x04, "meshScale": 0x04, "meshScaleRotation": 0x10, "convexMesh": 0x20,
                   "triangleMeshFlags": 0x20, "triangleMesh": 0x28, "heightField": 0x08, "heightScale": 0x10,
                   "rowScale": 0x14, "columnScale": 0x18},
    "TriangleMesh": {"nbVertices": 0x20, "nbTriangles": 0x24, "vertices": 0x28, "triangles": 0x30,
                     "aabbCenterExtents": 0x38, "extraTrigData": 0x50, "flags": 0x5C},
    "ConvexMesh": {"aabbCenterExtents": 0x20, "centerOfMass": 0x38, "nbEdges": 0x44, "nbHullVertices": 0x46,
                   "nbPolygons": 0x47, "polygons": 0x48},
    "HeightField": {"aabbCenterExtents": 0x20, "rows": 0x38, "columns": 0x3C, "samples": 0x50},
}


def classes_from_snapshot(snapshot):
    parents = {}
    # Hierarchies of classes observed on earlier levels (layout samples) are kept with their fields.
    for hierarchy in [obj.get("type_hierarchy", []) for obj in snapshot["objects"]] + snapshot.get("known_hierarchies", []):
        for index, name in enumerate(hierarchy):
            parent = hierarchy[index + 1] if index + 1 < len(hierarchy) else None
            parents.setdefault(name, set()).add(parent)
    inferred = snapshot.get("inferred_fields", {})
    result = {}
    for name in sorted(set(parents) | set(FIELDS)):
        possibilities = parents.get(name, set())
        parent = next(iter(possibilities)) if len(possibilities) == 1 else None
        metadata = []
        if not possibilities:
            metadata.append({"name": "parent_unverified", "type": "Unknown"})
        elif len(possibilities) > 1:
            metadata.append({"name": "ambiguous_parent", "type": "Unknown"})
        if name in FIELDS:
            metadata.append({"name": "analyst_assigned_field_names", "type": "Unknown"})
        fields = dict(FIELDS.get(name, {}))
        taken = set(fields.values())
        extra = {k: v for k, v in inferred.get(name, {}).items() if k not in fields and v not in taken}
        if extra:
            metadata.append({"name": "inferred_from_snapshot", "type": "Unknown"})
        fields.update(sorted(extra.items(), key=lambda kv: kv[1]))
        result[name] = {"fields": dict(sorted(fields.items(), key=lambda kv: kv[1])), "metadata": metadata,
                        "parent": parent, "inferred_fields": sorted(extra)}
    return result


def code(fmt, category, modules, timestamp, parents=None):
    """modules: {module_namespace: {group: {name: value}}}; schema groups become nested namespaces, each
    annotated with its parent class (fields of the parent apply too)."""
    parents = parents or {}
    lines = ["// Generated by wf_tools; format inspired by a2x/cs2-dumper", f"// {timestamp}"]
    nested = category == "schemas"
    if fmt == "hpp":
        lines += ["#pragma once", "#include <cstddef>", "namespace warframe_dumper {", f"namespace {category} {{"]
        for module, groups in modules.items():
            lines.append(f"namespace {module} {{")
            for name, fields in groups.items():
                if nested:
                    lines.append(f"namespace {name} {{")
                    if parents.get(name):
                        lines.append(f"// Parent: {parents[name]}")
                lines += [f"constexpr std::ptrdiff_t {k} = 0x{v:X};" for k, v in fields.items()]
                if nested:
                    lines.append("}")
            lines.append("}")
        lines += ["}", "}"]
    elif fmt == "cs":
        lines += [f"namespace WarframeDumper.{category.capitalize()} {{"]
        for module, groups in modules.items():
            lines.append(f"public static class {''.join(w.capitalize() for w in module.split('_'))} {{")
            for name, fields in groups.items():
                if nested:
                    lines.append(f"public static class {name} {{")
                    if parents.get(name):
                        lines.append(f"// Parent: {parents[name]}")
                lines += [f"public const nint {k} = 0x{v:X};" for k, v in fields.items()]
                if nested:
                    lines.append("}")
            lines.append("}")
        lines += ["}"]
    elif fmt == "rs":
        lines += ["#![allow(non_snake_case, non_upper_case_globals, unused)]", "pub mod warframe_dumper {", f"pub mod {category} {{"]
        for module, groups in modules.items():
            lines.append(f"pub mod {module} {{")
            for name, fields in groups.items():
                if nested:
                    lines.append(f"pub mod {name} {{")
                    if parents.get(name):
                        lines.append(f"// Parent: {parents[name]}")
                lines += [f"pub const {k}: usize = 0x{v:X};" for k, v in fields.items()]
                if nested:
                    lines.append("}")
            lines.append("}")
        lines += ["}", "}"]
    elif fmt == "zig":
        lines += ["pub const warframe_dumper = struct {", f"pub const {category} = struct {{"]
        for module, groups in modules.items():
            lines.append(f"pub const {module} = struct {{")
            for name, fields in groups.items():
                if nested:
                    lines.append(f"pub const {name} = struct {{")
                    if parents.get(name):
                        lines.append(f"// Parent: {parents[name]}")
                lines += [f"pub const {k}: usize = 0x{v:X};" for k, v in fields.items()]
                if nested:
                    lines.append("};")
            lines.append("};")
        lines += ["};", "};"]
    return "\n".join(lines) + "\n"


def rust_offsets_code(active_offsets, physx_offsets, timestamp):
    lines = [
        "// Generated by wf_tools; format inspired by a2x/cs2-dumper",
        f"// {timestamp}",
        "#![allow(non_snake_case, non_upper_case_globals, unused)]",
        "pub mod warframe_dumper {",
        "pub mod offsets {",
        "pub mod warframe_x64_exe {",
    ]
    lines += [f"pub const {k}: usize = 0x{v:X};" for k, v in active_offsets.items()]
    lines += ["}", "pub mod physx_dll {"]
    lines += [f"pub const {k}: usize = 0x{v:X};" for k, v in physx_offsets.items()]
    lines += ["}", "pub mod layout {"]
    for k, v in LAYOUT_OFFSETS.items():
        ty = "u32" if k == "activeEntityFlag" else "usize"
        lines.append(f"pub const {k}: {ty} = 0x{v:X};")
    lines += ["}", "pub mod entity_catalog {"]
    for k, val in ENTITY_CATALOG["scalars"].items():
        lines.append(f'pub const {k}: &str = "{val}";')
    for k, vals in ENTITY_CATALOG["slices"].items():
        items = ", ".join(f'"{item}"' for item in vals)
        lines.append(f"pub const {k}: &[&str] = &[{items}];")
    lines += ["}", "}", "}"]
    return "\n".join(lines) + "\n"


def export(snapshot, directory, offsets=None, profile="verified_static_build_profile"):
    directory = Path(directory)
    active_offsets = dict(OFFSETS if offsets is None else offsets)
    classes = classes_from_snapshot(snapshot)
    timestamp = datetime.datetime.now(datetime.timezone.utc).isoformat()
    schema = {MODULE: {"classes": classes, "enums": {}}, "entity_catalog": ENTITY_CATALOG}
    reserved = set("""alignas alignof and and_eq asm atomic_cancel atomic_commit atomic_noexcept auto bitand bitor bool break case catch char char8_t char16_t char32_t class co_await co_return co_yield compl concept const consteval constexpr constinit const_cast continue decltype default delete do double dynamic_cast else enum explicit export extern false float for friend goto if inline int long mutable namespace new noexcept not not_eq nullptr operator or or_eq private protected public reflexpr register reinterpret_cast requires return short signed sizeof static static_assert static_cast struct switch synchronized template this thread_local throw true try typedef typeid typename union unsigned using virtual void volatile wchar_t while xor xor_eq abstract as base by checked decimal delegate event finally fixed foreach implicit in interface internal is lock null object out override params readonly ref sbyte sealed stackalloc string typeof uint ulong unchecked unsafe ushort var virtual when where add alias ascending async await descending dynamic equals from get global group init into join let managed nameof nint notnull nuint on or orderby partial record remove required scoped select set unmanaged value with yield crate dyn fn impl let loop match mod move mut pub self Self super trait type unsafe use where async await dyn abstract become box do final macro override priv try typeof unsized virtual yield comptime defer errdefer error export noalias nosuspend opaque orelse packed resume suspend test threadlocal undefined unreachable anyframe anytype callconv linksection addrspace allowzero and or catch else false true null u0 u1 usize isize f16 f32 f64 f80 f128 bool c_char c_short c_int c_long c_longlong c_ushort c_uint c_ulong c_ulonglong anyerror noreturn type void""".split())
    groups = {name: entry["fields"] for name, entry in classes.items()
              if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) and name not in reserved}
    physx_classes = {name: {"fields": fields, "metadata": [{"name": "physx_4_1_source_layout", "type": "Unknown"}], "parent": None}
                     for name, fields in PHYSX_FIELDS.items()}
    files = {"offsets.json": json.dumps({MODULE: active_offsets, PHYSX_MODULE: PHYSX_OFFSETS}, indent=2) + "\n",
             "warframe_x64_exe.json": json.dumps(schema, ensure_ascii=False, indent=2) + "\n",
             "physx_dll.json": json.dumps({PHYSX_MODULE: {"classes": physx_classes, "enums": {}}}, indent=2) + "\n",
             "info.json": json.dumps({"timestamp": timestamp, "executable_sha256": snapshot["executable_sha256"],
                                      "profile": profile, "schema_coverage": "observed_runtime_types_and_selected_verified_fields",
                                      "snapshot_captured_at_utc": snapshot["captured_at_utc"],
                                      "snapshot_complete": snapshot["complete"], "snapshot_registry_stable": snapshot["registry_stable"],
                                      "snapshot_read_errors": len(snapshot["errors"]),
                                      "verified_fields": sum(len(v) for v in FIELDS.values()),
                                      "inferred_fields": sum(len(c["inferred_fields"]) for c in classes.values()),
                                      "classes_with_fields": sum(1 for c in classes.values() if c["fields"]),
                                      "inferred_from_runs": snapshot.get("inferred_runs", 1),
                                      "classes_omitted_from_code": sorted(set(classes) - set(groups))}, indent=2) + "\n"}
    files["README.md"] = """# Warframe dump\n\n""" + f"""Build SHA-256: `{snapshot['executable_sha256']}`\nSnapshot complete: `{str(snapshot['complete']).lower()}`\n\n""" + """`offsets.*` contains module-relative RVAs. `warframe_x64_exe.*` contains structure-relative field offsets and class names observed in this snapshot. JSON preserves observed inheritance; fields are analyst-assigned labels and only a small verified subset is known. The game uses no CS2 schema or enums here.\n\nThe offsets come from a verified static profile or PE `.text` RIP-relative signature scan when a minor hotfix changes the executable hash. Runtime classes depend on the current level; if `info.json` reports an incomplete snapshot, some classes may be missing. Live object addresses and coordinates are not offsets; use `--entities-output` for the separate entity snapshot.\n\nPointer and decode rules:\n\n- `context = **(module_base + contextHandle)`; `region = **(context + ContextImpl.regionManagerHandle)`; `camera = **(region + RegionMgrImpl.cameraHandle)`.\n- `Entity.position` is a float3. For encrypted int32: `rol32(raw,19) ^ u32(field_address >> 3) ^ 0xAC7E8740`. For encrypted float32: reinterpret `rol32(raw,17) ^ u32(field_address >> 3) ^ 0x8637D1B6` as float. Shift the full 64-bit address before truncation.\n- The energy getter may delegate to another suit. Ammo reserve is a type-indexed inventory pool, not the weapon capacity field. See `Warframe_anticheat_analysis.md` for the validated chains and limits.\n- Type names: `TypeDescriptor.nameId` → `*(internTable + (id & 0xFFFF) * 16) + (id >> 16)` is a NUL-terminated name; walk `parentDescriptor` for the hierarchy. A type is an entity when `typeEntity` is in the chain.\n- `Entity.objectFlags` bit `0x80000` is set on active avatars; inactive pooled NPCs lack it. `Avatar.deadFlag` bit 0 is set at the moment of death, 1–3 s before the active bit clears. `Avatar.headPosition` is a world-space float4 (x, y, z, 1).\n- Navmesh: `mesh = *(LevelInfo + navMeshHandle)`, validated by `vtableNavMeshRuntime` at +0 and `typeNavMeshRuntime` at +8. Arrays are `{ptr u64, sizeBytes u32, capacity u32}`; vertices are local float3 (world = v · `LevelInfo.levelTransform`), edges are 5×u16 `(vA, vB, polyA, polyB, 0xFFFF)`, `polyB = 0xFFFF` on boundary edges.\n- PhysX (`physx_dll.*`): `NpPhysics = *(PhysX.dll + npPhysicsInstance)` → `NpScene*` array → `NpScene.rigidActors` → `NpRigidActor.shapes` (a single pointer when `shapeCount == 1`, else a pointer list) → `NpShape.geometry`. Object kind is `PxBase.concreteType`: 1 height field, 2 convex mesh, 3/4 triangle mesh, 5 dynamic actor, 6 static actor, 7 shape. `shapeFlags`: 2 scene query, 4 trigger; `queryFilterData` word0 `0x22` marks character collision used for line of sight.\n\nInferred fields (`layout_infer.py`, listed per class in `inferred_fields` in the JSON) come from this snapshot, not from analysis: a field is kept only if it holds in every sampled instance of the class, before the detected end of the instance (the next object header). Names are `<kind>_<offset>`: `<target>Handle` (handle cell of an engine object, whose self-handle at +0x10 points back), `<target>Ptr` (object address), `modulePtr` (same pointer into the module in every instance: subobject vtable or static object), `string`, `rotation` (unit quaternion), `rotationMatrix` (orthonormal 3x3 in 16-byte rows), `nearPosition` (float3 within 4 m of the position), `boundsMin`/`boundsMax`. References are accepted from one instance; float kinds need two differing instances. A field shared by at least two analysed subclasses and contradicted by none is placed on their base type, so it is a hypothesis for subclasses that were not observed. Fields depend on the level and on which objects are alive, so observations of every run of the same build are merged (`layout_samples.json`, run count in `info.json`): a field found on one level is dropped when another level sampled the same class there and did not find it; classes seen on any level are listed. A namespace without own fields inherits them from its `// Parent:`.\n"""
    for fmt in FORMATS[1:]:
        if fmt == "rs":
            files["offsets.rs"] = rust_offsets_code(active_offsets, PHYSX_OFFSETS, timestamp)
        else:
            files[f"offsets.{fmt}"] = code(fmt, "offsets", {"warframe_x64_exe": {"offsets": active_offsets},
                                                            "physx_dll": {"offsets": PHYSX_OFFSETS}}, timestamp)
        files[f"warframe_x64_exe.{fmt}"] = code(fmt, "schemas", {"warframe_x64_exe": groups}, timestamp,
                                                {n: c["parent"] for n, c in classes.items()})
        files[f"physx_dll.{fmt}"] = code(fmt, "schemas", {"physx_dll": PHYSX_FIELDS}, timestamp)
    directory.mkdir(parents=True, exist_ok=True)
    for name, text in files.items():
        with (directory / name).open("w", encoding="utf-8", newline="\n") as output:
            output.write(text)
    return len(classes), len(files)
