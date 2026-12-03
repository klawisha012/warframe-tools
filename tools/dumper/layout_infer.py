"""Infer structure fields of registry classes from a live snapshot (read-only).

A field is reported only when it holds in every sampled instance of a class, at an offset before the detected
end of each instance. References to live registry objects, strings and module pointers are self-checking and are
accepted from a single instance; float kinds need at least FLOAT_INSTANCES instances that differ. Kinds:

- ``<target>Handle``: qword is a registry handle cell; target = closest common type of the referenced objects;
- ``<target>Ptr``: qword is the address of a registry object;
- ``modulePtr``: the same qword in every instance, pointing into the module at a table whose first entry also
  points into the module (vtable of a multiply-inherited subobject, or a static object);
- ``string``: qword points to a printable NUL-terminated ASCII string;
- ``rotation``: four floats with unit length that differ between instances (quaternion);
- ``nearPosition``: float3 within NEAR_M of Entity.position, not equal to it, differing between instances;
- ``boundsMin``/``boundsMax``: float3 pair 16 bytes apart with min <= max and the position inside.

The end of an instance is the first offset where another registry object header starts (its vtable, a known
descriptor and a handle that points back to that offset), so data of a neighbouring allocation is not taken
for a field. A field common to all analysed subclasses of a type is hoisted to that type. Names are analyst
labels with the offset appended; they are not recovered source names.
"""
import math
import re
import string
import struct
from collections import defaultdict

FLOAT_INSTANCES = 2
MAX_INSTANCES = 24
READ_SIZES = (0x1000, 0x800, 0x400, 0x200)
NEAR_M = 4.0
PRINTABLE = set(string.printable.encode()) - set(b"\t\n\r\x0b\x0c")
WIDTH = {"rotationMatrix": 48, "rotation": 16, "nearPosition": 12, "boundsMin": 12, "boundsMax": 12}


def _read(p, address, size):
    data = p.read(address, size)
    return data if data and len(data) == size else None


def _q(data, off):
    return struct.unpack_from("<Q", data, off)[0]


def _f(data, off, n):
    return struct.unpack_from(f"<{n}f", data, off)


def _lower_first(name):
    return name[:1].lower() + name[1:]


def common_type(hierarchies):
    """Most derived type shared by every hierarchy (each listed most-derived first)."""
    shared = set(hierarchies[0])
    for h in hierarchies[1:]:
        shared &= set(h)
    return next((n for n in hierarchies[0] if n in shared), "Object")


def _plausible(v):
    return 0x10000 < v < 0x7FFFFFFFFFFF and v % 8 == 0


class Sampler:
    """`type_names(descriptor) -> [type, parent, ...] | None` resolves objects outside the registry (optional)."""

    def __init__(self, p, base, module_size, snapshot, type_names=None):
        self.p, self.base, self.end = p, base, base + module_size
        self.objects = snapshot["objects"]
        self.by_handle = {int(o["handle"], 16): o["type_hierarchy"] for o in self.objects}
        self.by_address = {int(o["address"], 16): o["type_hierarchy"] for o in self.objects}
        self.type_names = type_names
        self._string_cache, self._vtable_cache, self._handle_cache, self._ptr_cache = {}, {}, {}, {}

    def in_module(self, v):
        return self.base <= v < self.end

    def _names_at(self, obj, expect_cell):
        """Hierarchy of the engine object at `obj` if its self-handle (+0x10) is `expect_cell` (None = any cell
        that points back to obj)."""
        head = _read(self.p, obj, 0x18) if _plausible(obj) else None
        if not head:
            return None
        cell = _q(head, 0x10)
        if expect_cell is not None and cell != expect_cell:
            return None
        if expect_cell is None:
            back = _read(self.p, cell, 8) if _plausible(cell) else None
            if not back or _q(back, 0) != obj:
                return None
        return self.type_names(_q(head, 8)) if self.type_names else None

    def handle_target(self, v):
        """Type hierarchy of the object whose handle cell is `v` (engine objects keep their own handle at +0x10)."""
        if v in self.by_handle:
            return self.by_handle[v]
        if v not in self._handle_cache:
            cell = _read(self.p, v, 8) if self.type_names and _plausible(v) else None
            self._handle_cache[v] = self._names_at(_q(cell, 0), v) if cell else None
        return self._handle_cache[v]

    def ptr_target(self, v):
        """Type hierarchy of the engine object at address `v`."""
        if v in self.by_address:
            return self.by_address[v]
        if v not in self._ptr_cache:
            self._ptr_cache[v] = self._names_at(v, None) if self.type_names else None
        return self._ptr_cache[v]

    def is_vtable(self, v):
        if v not in self._vtable_cache:
            first = _read(self.p, v, 8) if self.in_module(v) and v % 8 == 0 else None
            self._vtable_cache[v] = bool(first) and self.in_module(_q(first, 0))
        return self._vtable_cache[v]

    def is_string(self, v):
        if v in self._string_cache:
            return self._string_cache[v]
        ok = False
        if 0x10000 < v < 0x7FFFFFFFFFFF:
            data = _read(self.p, v, 64) or _read(self.p, v, 16)
            if data and 0 in data:
                text = data[:data.index(0)]
                ok = len(text) >= 2 and all(c in PRINTABLE for c in text)
        self._string_cache[v] = ok
        return ok

    def instance_end(self, obj, data):
        """First offset where the header of another engine object starts: a handle cell at +0x10 that points
        back to that offset (or len(data))."""
        for off in range(0x20, len(data) - 0x18, 8):
            cell = _q(data, off + 0x10)
            if not _plausible(cell):
                continue
            back = _read(self.p, cell, 8)
            if back and _q(back, 0) == obj + off:
                return off
        return len(data)


def sample(sampler, instances):
    """Raw memory of up to MAX_INSTANCES instances, each cut at its detected end."""
    rows = []
    for o in instances[:MAX_INSTANCES]:
        obj = int(o["address"], 16)
        data = next((d for d in (_read(sampler.p, obj, n) for n in READ_SIZES) if d), None)
        if data:
            rows.append((o, data[:sampler.instance_end(obj, data)]))
    return rows


def infer_class(sampler, rows):
    """({(offset, kind): target_or_None}, sampled_length) for checks holding in every row.

    Handle and pointer fields may be null in some instances, but at least min(2, rows) must be set."""
    limit = min(len(d) for _, d in rows)
    found = {}
    for off in range(0x20, limit - 7, 8):
        values = [_q(d, off) for _, d in rows]
        nonnull = [v for v in values if v]
        need = min(2, len(rows))
        if len(nonnull) >= need:
            targets = [sampler.handle_target(v) for v in nonnull]
            if all(targets):
                found[(off, "Handle")] = common_type(targets)
                continue
            targets = [sampler.ptr_target(v) for v in nonnull]
            if all(targets):
                found[(off, "Ptr")] = common_type(targets)
                continue
        if len(set(values)) == 1 and sampler.is_vtable(values[0]):
            found[(off, "modulePtr")] = None
            continue
        if all(sampler.is_string(v) for v in values):
            found[(off, "string")] = None
    if len(rows) < FLOAT_INSTANCES:
        return found, limit
    positions = [o.get("position") for o, _ in rows]
    finite = lambda v: all(math.isfinite(x) for x in v)
    varies = lambda vs: len({tuple(round(x, 4) for x in v) for v in vs}) > 1
    unit = lambda v: abs(math.sqrt(sum(x * x for x in v)) - 1) < 1e-3
    # Rotation matrix: three 16-byte rows whose xyz parts are orthonormal; windows inside it are not re-tested.
    covered = set()
    for off in range(0x20, limit - 43, 16):
        mats = [[_f(d, off + 16 * r, 3) for r in range(3)] for _, d in rows]
        if all(finite(sum(m, ())) and all(unit(r) for r in m) and
               all(abs(sum(a * b for a, b in zip(m[i], m[j]))) < 1e-3 for i, j in ((0, 1), (0, 2), (1, 2))) for m in mats) \
                and varies([sum(m, ()) for m in mats]):
            found[(off, "rotationMatrix")] = None
            covered.update(range(off, off + 48))
    for off in range(0x20, limit - 15, 16):
        quats = [_f(d, off, 4) for _, d in rows]
        if off not in covered and all(finite(q) and unit(q) for q in quats) and varies(quats) \
                and not all(q[3] == 0.0 for q in quats):
            found[(off, "rotation")] = None
            covered.update(range(off, off + 16))
    if all(positions):
        last = -16
        for off in range(0x20, limit - 11, 4):
            if off == 0x70 or off in covered or off - last < 12:
                continue
            pts = [_f(d, off, 3) for _, d in rows]
            if not all(finite(v) for v in pts):
                continue
            dist = [math.dist(v, pos) for v, pos in zip(pts, positions)]
            if all(0.01 < x < NEAR_M for x in dist) and varies(pts):
                found[(off, "nearPosition")] = None
                last = off
        for off in range(0x20, limit - 27, 16):
            pairs = [(_f(d, off, 3), _f(d, off + 16, 3)) for _, d in rows]
            if not all(all(math.isfinite(x) for x in lo + hi) for lo, hi in pairs):
                continue
            if all(all(lo[k] <= pos[k] + 0.5 and pos[k] - 0.5 <= hi[k] and lo[k] <= hi[k] for k in range(3))
                   for (lo, hi), pos in zip(pairs, positions)) and any(max(hi[k] - lo[k] for k in range(3)) > 0.1 for lo, hi in pairs):
                found[(off, "boundsMin")] = None
                found[(off + 16, "boundsMax")] = None
    return found, limit


def field_name(off, kind, target):
    """`<label>_<OFFSET>`; type names may contain characters that are not valid in identifiers."""
    label = f"{_lower_first(target)}{kind}" if kind in ("Handle", "Ptr") and target else kind
    name = re.sub(r"\W", "_", f"{label}_{off:X}", flags=re.ASCII)
    return "t" + name if name[0].isdigit() else name  # resource types such as "0.epd"


REFERENCE_KINDS = {"Handle", "Ptr", "modulePtr", "string"}


def analyse(p, base, module_size, snapshot, type_names=None):
    """Live per-class observations: {class: {"hierarchy", "rows", "limit", "fields": [[off, kind, target], ...]}},
    target being the referenced type hierarchy (Handle/Ptr) or None. JSON-serialisable, so runs can be merged."""
    sampler = Sampler(p, base, module_size, snapshot, type_names)
    by_type = defaultdict(list)
    for o in snapshot["objects"]:
        by_type[o["type"]].append(o)
    records = {}
    for name, objs in by_type.items():
        rows = sample(sampler, objs)
        if not rows:
            continue
        fields, limit = infer_class(sampler, rows)
        records[name] = {"hierarchy": objs[0]["type_hierarchy"], "rows": len(rows), "limit": limit,
                         "nulls": [o for o in range(0x20, limit - 7, 8) if not any(_q(d, o) for _, d in rows)],
                         "fields": [[off, kind, _target_hierarchy(sampler, rows, off, kind) if target else None]
                                    for (off, kind), target in sorted(fields.items())]}
    return records


def _target_hierarchy(sampler, rows, off, kind):
    resolve = sampler.handle_target if kind == "Handle" else sampler.ptr_target
    return shared_hierarchy([resolve(v) for v in (_q(d, off) for _, d in rows) if v])


def shared_hierarchy(hierarchies):
    """Hierarchy of the most derived type shared by all (each listed most-derived first)."""
    name = common_type(hierarchies)
    return hierarchies[0][hierarchies[0].index(name):] if name in hierarchies[0] else [name]


def _contradicts(record, off, kind, zero_refutes=False):
    """`record` sampled the offset with enough instances for `kind` and did not find it there. Between runs zero
    memory refutes nothing (unset in that run); for hoisting it does (the subclass lacks the field)."""
    enough = record["rows"] >= (1 if kind in REFERENCE_KINDS else FLOAT_INSTANCES)
    width = WIDTH.get(kind, 8)
    unset = not zero_refutes and all(o in record.get("nulls", ()) for o in range(off - off % 8, off + width, 8))
    return enough and not unset and record["limit"] >= off + width and \
        not any(f[0] == off and f[1] == kind for f in record["fields"])


def merge(old, new):
    """Observations of two runs (e.g. different levels): a field of one run is kept unless the other run sampled
    the same class there and did not find it. Classes seen in one run only are kept as they are."""
    out = dict(old)
    for name, rec in new.items():
        prev = old.get(name)
        if prev is None:
            out[name] = rec
            continue
        fields = {}
        for a, b in ((prev, rec), (rec, prev)):
            for off, kind, target in a["fields"]:
                if _contradicts(b, off, kind):
                    continue
                other = fields.get((off, kind))
                fields[(off, kind)] = shared_hierarchy([target, other]) if target and other else target
        # shortcut: rows/limit are the maxima of both runs, so a later run is checked against the larger sample.
        out[name] = {"hierarchy": rec["hierarchy"], "rows": max(prev["rows"], rec["rows"]),
                     "limit": max(prev["limit"], rec["limit"]),
                     # shortcut: union keeps a field when either run saw zeros there; intersect if fields go stale.
                     "nulls": sorted(set(prev.get("nulls", ())) | set(rec.get("nulls", ()))),
                     "fields": [[o, k, t] for (o, k), t in sorted(fields.items())]}
    return out


def layout(records, verified=None):
    """{class: {field_name: offset}} from observations, excluding offsets already in `verified`.

    A field is hoisted to a base type when at least two observed subclasses have it and no observed subclass whose
    sampled range covers the offset contradicts it. Most general types first."""
    verified = verified or {}
    hierarchy_of = {n: r["hierarchy"] for n, r in records.items()}
    ancestors_of = {}
    for h in hierarchy_of.values():
        for i, n in enumerate(h):
            ancestors_of.setdefault(n, h[i:])
    per_class = {n: {(o, k): t for o, k, t in r["fields"]} for n, r in records.items()}
    result = defaultdict(dict)
    bases = {a for h in hierarchy_of.values() for a in h[1:]}
    for ancestor in sorted(bases, key=lambda n: len(ancestors_of[n])):
        subs = [n for n in records if ancestor in hierarchy_of[n][1:]]
        having = defaultdict(list)
        for n in subs:
            for key in per_class[n]:
                having[key].append(n)
        for key, names in having.items():
            off, kind = key
            if len(names) < 2 or any(key not in per_class[n] and _contradicts(records[n], off, kind, True) for n in subs):
                continue
            targets = [per_class[n][key] for n in names]
            result[ancestor][key] = shared_hierarchy(targets) if targets[0] else None
            for n in names:
                per_class[n].pop(key)
    for name, fields in per_class.items():
        result[name].update(fields)

    out = {}
    for name, fields in result.items():
        taken = set()
        for cls in ancestors_of.get(name, [name]):
            taken |= set(verified.get(cls, {}).values())
        named = {field_name(off, kind, target[0] if target else None): off
                 for (off, kind), target in sorted(fields.items()) if off not in taken}
        if named:
            out[name] = named
    return out


def infer(p, base, module_size, snapshot, verified=None, type_names=None):
    """layout(analyse(...)): fields of one live snapshot."""
    return layout(analyse(p, base, module_size, snapshot, type_names), verified)
