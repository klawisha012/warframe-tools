import math
import struct
import unittest

import hud_waypoint_probe as probe


class FakeMem:
    def __init__(self):
        self.mem: dict[int, bytes] = {}

    def put_bytes(self, addr: int, data: bytes):
        for i, b in enumerate(data):
            self.mem[addr + i] = bytes([b])

    def put_u32(self, addr: int, val: int):
        self.put_bytes(addr, struct.pack("<I", val))

    def put_u64(self, addr: int, val: int):
        self.put_bytes(addr, struct.pack("<Q", val))

    def put_vec3(self, addr: int, pos: tuple[float, float, float]):
        self.put_bytes(addr, struct.pack("<3f", *pos))

    def read(self, addr: int, size: int) -> bytes | None:
        out = bytearray()
        for i in range(size):
            b = self.mem.get(addr + i)
            if b is None:
                return None
            out.extend(b)
        return bytes(out)


class HudWaypointProbeTests(unittest.TestCase):
    def test_valid_active_objective_and_linked_effect_pos(self):
        mem = FakeMem()
        marker = 0x2000_0000
        fx_handle = 0x2000_1000
        fx_obj = 0x2000_2000
        mem.put_u32(marker + probe.FLAGS_OFFSET, probe.ACTIVE_FLAG)
        mem.put_u64(marker + probe.MARKER_EFFECT_OFFSET, fx_handle)
        mem.put_u64(fx_handle, fx_obj)
        mem.put_vec3(fx_obj + probe.POS_OFFSET, (12.5, 3.0, -44.25))

        snap = {
            "pid": 1234,
            "objects": [
                {
                    "address": hex(0x1000_0000),
                    "type": "TennoAvatar",
                    "type_hierarchy": ["TennoAvatar", "Entity"],
                    "position": [1.0, 0.0, 0.0],
                },
                {
                    "address": hex(marker),
                    "type": "ObjectiveMarkerInfo",
                    "type_hierarchy": ["ObjectiveMarkerInfo", "MarkerInfo", "BaseMarkerInfo", "Entity"],
                    "position": [100.0, 5.0, -200.0],
                },
            ],
        }
        res = probe.extract_hud_waypoints(mem, snap)
        wp = res["active_waypoint"]
        self.assertIsNotNone(wp)
        self.assertEqual(wp["kind"], "objective")
        self.assertEqual(wp["source"], "ObjectiveMarkerInfo+0x7D0")
        self.assertEqual(wp["pos"], [12.5, 3.0, -44.25])
        self.assertTrue(wp["valid"])

    def test_extraction_unlocked_takes_priority_over_objective(self):
        mem = FakeMem()
        obj_marker = 0x3000_0000
        exit_marker = 0x3000_1000
        unlock_fx = 0x3000_2000
        mem.put_u32(obj_marker + probe.FLAGS_OFFSET, probe.ACTIVE_FLAG)
        mem.put_u32(exit_marker + probe.FLAGS_OFFSET, 0x00020000)  # ExitMarkerInfo lacks ACTIVE_FLAG
        mem.put_u32(unlock_fx + probe.FLAGS_OFFSET, probe.ACTIVE_FLAG)

        snap = {
            "pid": 1234,
            "objects": [
                {
                    "address": hex(obj_marker),
                    "type": "ObjectiveMarkerInfo",
                    "type_hierarchy": ["ObjectiveMarkerInfo", "MarkerInfo", "Entity"],
                    "position": [10.0, 1.0, 2.0],
                },
                {
                    "address": hex(exit_marker),
                    "type": "ExitMarkerInfo",
                    "type_hierarchy": ["ExitMarkerInfo", "MarkerInfo", "Entity"],
                    "position": [80.0, 4.0, -30.0],
                },
                {
                    "address": hex(unlock_fx),
                    "type": "NewExtractionMarker",
                    "type_hierarchy": ["NewExtractionMarker", "ParticleSys", "Entity"],
                    "position": [0.0, 0.0, 0.0],
                },
            ],
        }
        res = probe.extract_hud_waypoints(mem, snap)
        self.assertTrue(res["extraction_unlocked"])
        self.assertIsNotNone(res["active_waypoint"])
        self.assertEqual(res["active_waypoint"]["kind"], "extraction")
        self.assertEqual(res["active_waypoint"]["pos"], [80.0, 4.0, -30.0])

    def test_missing_or_inactive_orbiter_markers_return_none(self):
        mem = FakeMem()
        marker = 0x4000_0000
        mem.put_u32(marker + probe.FLAGS_OFFSET, 0x00020000)  # inactive
        snap = {
            "pid": 1234,
            "objects": [
                {
                    "address": hex(marker),
                    "type": "ObjectiveMarkerInfo",
                    "type_hierarchy": ["ObjectiveMarkerInfo", "MarkerInfo", "Entity"],
                    "position": [1.0, 10.65, 36.45],
                },
                {
                    "address": hex(0x4000_1000),
                    "type": "ShipFeatureMarkerInfo",
                    "type_hierarchy": ["ShipFeatureMarkerInfo", "MarkerInfo", "Entity"],
                    "position": [3.0, 11.0, 31.0],
                },
            ],
        }
        res = probe.extract_hud_waypoints(mem, snap)
        self.assertTrue(res["in_orbiter"])
        self.assertIsNone(res["active_waypoint"])

    def test_corrupt_nan_inf_zero_and_out_of_range_coords_rejected(self):
        bad_positions = [
            None,
            [0.0, 0.0, 0.0],
            [math.nan, 1.0, 2.0],
            [math.inf, 1.0, 2.0],
            [-math.inf, 0.0, 0.0],
            [10_000.1, 0.0, 0.0],
            [0.0, -25_000.0, 0.0],
        ]
        for bad in bad_positions:
            self.assertFalse(probe.is_valid_world_pos(bad), f"expected invalid: {bad}")

        mem = FakeMem()
        marker = 0x5000_0000
        mem.put_u32(marker + probe.FLAGS_OFFSET, probe.ACTIVE_FLAG)
        snap = {
            "pid": 1234,
            "objects": [
                {
                    "address": hex(marker),
                    "type": "ObjectiveMarkerInfo",
                    "type_hierarchy": ["ObjectiveMarkerInfo", "MarkerInfo", "Entity"],
                    "position": [15_000.0, 0.0, 0.0],
                },
            ],
        }
        res = probe.extract_hud_waypoints(mem, snap)
        self.assertIsNone(res["active_waypoint"])


if __name__ == "__main__":
    unittest.main()
