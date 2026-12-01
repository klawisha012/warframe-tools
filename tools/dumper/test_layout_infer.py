import struct
import unittest

import layout_infer

BASE, MODULE_SIZE = 0x140000000, 0x1000000


class FakeProcess:
    def __init__(self):
        self.regions = []  # (address, bytearray)

    def region(self, address, size=0x1000):
        buf = bytearray(size)
        self.regions.append((address, buf))
        return buf

    def put(self, address, fmt, *values):
        for start, buf in self.regions:
            if start <= address and address + struct.calcsize(fmt) <= start + len(buf):
                struct.pack_into(fmt, buf, address - start, *values)
                return
        raise AssertionError(f"no region for {address:#x}")

    def read(self, address, size):
        for start, buf in self.regions:
            if start <= address and address + size <= start + len(buf):
                return bytes(buf[address - start:address - start + size])
        return None


class InferTests(unittest.TestCase):
    def setUp(self):
        p = self.p = FakeProcess()
        p.region(BASE, 0x3000)
        p.put(BASE + 0x1000, "<Q", BASE + 0x2000)  # table whose first entry points into the module
        p.region(0x50000, 0x1000)  # handle cells
        p.region(0x60000, 0x100)
        p.put(0x60000, "<6s", b"hello\0")
        self.objects, cell = [], 0x50000

        def obj(address, hierarchy, position, region=True):
            nonlocal cell
            if region:
                p.region(address)
            p.put(cell, "<Q", address)
            p.put(address + 0x10, "<Q", cell)
            self.objects.append({"address": hex(address), "handle": hex(cell), "type": hierarchy[0],
                                 "type_hierarchy": hierarchy, "position": position})
            cell += 8
            return cell - 8

        t1 = obj(0x100000, ["T", "Entity", "Object"], [50.0, 0.0, 0.0])
        for i, address in enumerate((0x200000, 0x210000)):
            obj(address, ["A", "Base", "Entity", "Object"], [10.0 * i, 0.0, 0.0])
            p.put(address + 0x30, "<Q", t1)
            p.put(address + 0x40, "<Q", BASE + 0x1000)
            p.put(address + 0x48, "<Q", 0x60000)
            p.put(address + 0x50, "<3f", 10.0 * i + 1.0, 0.5 * i, 0.0)
            p.put(address + 0x120, "<Q", t1)  # past the neighbour header in the first instance
        obj(0x200100, ["C", "Entity", "Object"], [0.0, 0.0, 0.0], region=False)  # header right after A#1
        for address in (0x300000, 0x310000):
            obj(address, ["B", "Base", "Entity", "Object"], [5.0, 0.0, 0.0])
            p.put(address + 0x30, "<Q", t1)

    def test_kinds_hoisting_neighbour_cut_and_verified_exclusion(self):
        out = layout_infer.infer(self.p, BASE, MODULE_SIZE, {"objects": self.objects}, {"A": {"label": 0x48}})
        self.assertEqual(out["Base"], {"tHandle_30": 0x30})
        self.assertEqual(out["A"], {"modulePtr_40": 0x40, "nearPosition_50": 0x50})
        self.assertNotIn("B", out)

    def test_handle_may_be_null_in_some_instances(self):
        self.p.put(0x210030, "<Q", 0)
        out = layout_infer.infer(self.p, BASE, MODULE_SIZE, {"objects": self.objects})
        self.assertNotIn("tHandle_30", out.get("A", {}))  # one set value is not enough with two instances
        self.assertIn("tHandle_30", out["B"])

    def test_runs_merge_and_contradicted_fields_are_dropped(self):
        hub = {"A": {"hierarchy": ["A", "Base", "Object"], "rows": 2, "limit": 0x100,
                     "fields": [[0x30, "Handle", ["T", "Entity", "Object"]], [0x50, "nearPosition", None],
                                [0x400, "string", None]]}}
        mission = {"A": {"hierarchy": ["A", "Base", "Object"], "rows": 1, "limit": 0x800,
                         "fields": [[0x30, "Handle", ["U", "Entity", "Object"]], [0x48, "string", None]]},
                   "B": {"hierarchy": ["B", "Base", "Object"], "rows": 3, "limit": 0x100,
                         "fields": [[0x30, "Handle", ["T", "Entity", "Object"]]]}}
        merged = layout_infer.merge(hub, mission)
        # 0x48 string: hub sampled it and saw none; 0x50 float: one mission instance cannot refute it;
        # 0x400: beyond the hub's sampled range, refuted by the mission.
        self.assertEqual(merged["A"]["fields"], [[0x30, "Handle", ["Entity", "Object"]], [0x50, "nearPosition", None]])
        self.assertEqual((merged["A"]["rows"], merged["A"]["limit"]), (2, 0x800))
        self.assertEqual(layout_infer.layout(merged), {"Object": {"entityHandle_30": 0x30}, "A": {"nearPosition_50": 0x50}})

    def test_zero_memory_does_not_refute(self):
        seen = {"A": {"hierarchy": ["A", "Object"], "rows": 1, "limit": 0, "fields": [[0x30, "Handle", ["T", "Object"]]]}}
        zero = {"A": {"hierarchy": ["A", "Object"], "rows": 1, "limit": 0x100, "fields": [], "nulls": [0x30]}}
        junk = {"A": {"hierarchy": ["A", "Object"], "rows": 1, "limit": 0x100, "fields": [], "nulls": []}}
        self.assertEqual(layout_infer.merge(seen, zero)["A"]["fields"], [[0x30, "Handle", ["T", "Object"]]])
        self.assertEqual(layout_infer.merge(seen, junk)["A"]["fields"], [])
        live = layout_infer.analyse(self.p, BASE, MODULE_SIZE, {"objects": self.objects})
        self.assertIn(0x38, live["A"]["nulls"])
        self.assertNotIn(0x30, live["A"]["nulls"])


if __name__ == "__main__":
    unittest.main()
