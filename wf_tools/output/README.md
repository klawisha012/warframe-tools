# Warframe dump

Build SHA-256: `dae100202115919c89440c9ef320f691113ee8dcaf01205cbd180072c35aabdb`
Snapshot complete: `true`

`offsets.*` contains module-relative RVAs. `warframe_x64_exe.*` contains structure-relative field offsets and class names observed in this snapshot. JSON preserves observed inheritance; fields are analyst-assigned labels and only a small verified subset is known. The game uses no CS2 schema or enums here.

The offsets are a version-pinned, previously verified profile, not rediscovered by scanning this run. The executable hash is checked before export. Runtime classes depend on the current level; if `info.json` reports an incomplete snapshot, some classes may be missing. Live object addresses and coordinates are not offsets; use `--entities-output` for the separate entity snapshot.

Pointer and decode rules:

- `context = **(module_base + contextHandle)`; `region = **(context + ContextImpl.regionManagerHandle)`; `camera = **(region + RegionMgrImpl.cameraHandle)`.
- `Entity.position` is a float3. For encrypted int32: `rol32(raw,19) ^ u32(field_address >> 3) ^ 0xAC7E8740`. For encrypted float32: reinterpret `rol32(raw,17) ^ u32(field_address >> 3) ^ 0x8637D1B6` as float. Shift the full 64-bit address before truncation.
- The energy getter may delegate to another suit. Ammo reserve is a type-indexed inventory pool, not the weapon capacity field. See `Warframe_anticheat_analysis.md` for the validated chains and limits.
- Type names: `TypeDescriptor.nameId` → `*(internTable + (id & 0xFFFF) * 16) + (id >> 16)` is a NUL-terminated name; walk `parentDescriptor` for the hierarchy. A type is an entity when `typeEntity` is in the chain.
- `Entity.objectFlags` bit `0x80000` is set on active avatars; inactive pooled NPCs lack it. `Avatar.deadFlag` bit 0 is set at the moment of death, 1–3 s before the active bit clears. `Avatar.headPosition` is a world-space float4 (x, y, z, 1).
- Navmesh: `mesh = *(LevelInfo + navMeshHandle)`, validated by `vtableNavMeshRuntime` at +0 and `typeNavMeshRuntime` at +8. Arrays are `{ptr u64, sizeBytes u32, capacity u32}`; vertices are local float3 (world = v · `LevelInfo.levelTransform`), edges are 5×u16 `(vA, vB, polyA, polyB, 0xFFFF)`, `polyB = 0xFFFF` on boundary edges.
- PhysX (`physx_dll.*`): `NpPhysics = *(PhysX.dll + npPhysicsInstance)` → `NpScene*` array → `NpScene.rigidActors` → `NpRigidActor.shapes` (a single pointer when `shapeCount == 1`, else a pointer list) → `NpShape.geometry`. Object kind is `PxBase.concreteType`: 1 height field, 2 convex mesh, 3/4 triangle mesh, 5 dynamic actor, 6 static actor, 7 shape. `shapeFlags`: 2 scene query, 4 trigger; `queryFilterData` word0 `0x22` marks character collision used for line of sight.

Inferred fields (`layout_infer.py`, listed per class in `inferred_fields` in the JSON) come from this snapshot, not from analysis: a field is kept only if it holds in every sampled instance of the class, before the detected end of the instance (the next object header). Names are `<kind>_<offset>`: `<target>Handle` (handle cell of an engine object, whose self-handle at +0x10 points back), `<target>Ptr` (object address), `modulePtr` (same pointer into the module in every instance: subobject vtable or static object), `string`, `rotation` (unit quaternion), `rotationMatrix` (orthonormal 3x3 in 16-byte rows), `nearPosition` (float3 within 4 m of the position), `boundsMin`/`boundsMax`. References are accepted from one instance; float kinds need two differing instances. A field shared by at least two analysed subclasses and contradicted by none is placed on their base type, so it is a hypothesis for subclasses that were not observed. Fields depend on the level and on which objects are alive.
