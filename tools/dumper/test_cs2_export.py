import json
import tempfile
import unittest
from pathlib import Path

import cs2_export


class ExportTests(unittest.TestCase):
    def snapshot(self, complete=True):
        return {
            "objects": [{"type_hierarchy": ["TennoAvatar", "LotusAvatar", "Avatar", "Entity", "BaseEntity", "Object"]},
                        {"type_hierarchy": ["SyndicateObjectPickup", "Entity", "BaseEntity", "Object"]}],
            "captured_at_utc": "2026-11-11T00:00:00+00:00", "executable_sha256": "example",
            "complete": complete, "registry_stable": complete, "errors": [] if complete else [{"slot": 4}],
        }

    def test_formats_have_matching_offsets_and_class_layout(self):
        with tempfile.TemporaryDirectory() as temp:
            cs2_export.export(self.snapshot(), temp)
            output = Path(temp)
            offsets = json.loads((output / "offsets.json").read_text())[cs2_export.MODULE]
            classes = json.loads((output / "warframe_x64_exe.json").read_text())[cs2_export.MODULE]["classes"]
            self.assertEqual(offsets["contextHandle"], 0x27B8010)
            self.assertEqual(classes["Entity"]["fields"]["position"], 0x70)
            self.assertEqual(classes["TennoAvatar"]["parent"], "LotusAvatar")
            self.assertIn("SyndicateObjectPickup", classes)
            for extension in ("hpp", "cs", "rs", "zig"):
                self.assertIn("contextHandle", (output / f"offsets.{extension}").read_text())
                schema = (output / f"warframe_x64_exe.{extension}").read_text()
                self.assertIn("SyndicateObjectPickup", schema)
                self.assertRegex(schema, r"\bposition\b[^\n]*0x70\b")

    def test_overlay_fields_and_physx_module_are_exported(self):
        with tempfile.TemporaryDirectory() as temp:
            cs2_export.export(self.snapshot(), temp)
            output = Path(temp)
            offsets = json.loads((output / "offsets.json").read_text())
            self.assertEqual(offsets[cs2_export.MODULE]["vtableNavMeshRuntime"], 0x210CAF0)
            self.assertEqual(offsets[cs2_export.PHYSX_MODULE]["npPhysicsInstance"], 0x25C038)
            classes = json.loads((output / "warframe_x64_exe.json").read_text())[cs2_export.MODULE]["classes"]
            self.assertEqual(classes["Avatar"]["fields"]["headPosition"], 0x4B0)
            self.assertEqual(classes["Entity"]["fields"]["objectFlags"], 0x24)
            self.assertEqual(classes["NpcDoorHint"]["fields"]["triggerBoundsMax"], 0x110)
            physx = json.loads((output / "physx_dll.json").read_text())[cs2_export.PHYSX_MODULE]["classes"]
            self.assertEqual(physx["NpShape"]["fields"]["geometry"], 0x98)
            for extension in ("hpp", "cs", "rs", "zig"):
                self.assertRegex((output / f"physx_dll.{extension}").read_text(), r"\bgeometry\b[^\n]*0x98\b")
                self.assertIn("npPhysicsInstance", (output / f"offsets.{extension}").read_text())
                self.assertRegex((output / f"warframe_x64_exe.{extension}").read_text(), r"\bheadPosition\b[^\n]*0x4B0\b")

    def test_inferred_fields_are_merged_marked_and_never_replace_verified(self):
        snapshot = self.snapshot()
        snapshot["inferred_fields"] = {"SyndicateObjectPickup": {"levelInfoHandle_430": 0x430},
                                       "Entity": {"nearPosition_70": 0x70}}
        classes = cs2_export.classes_from_snapshot(snapshot)
        self.assertEqual(classes["SyndicateObjectPickup"]["fields"], {"levelInfoHandle_430": 0x430})
        self.assertEqual(classes["SyndicateObjectPickup"]["inferred_fields"], ["levelInfoHandle_430"])
        self.assertIn({"name": "inferred_from_snapshot", "type": "Unknown"}, classes["SyndicateObjectPickup"]["metadata"])
        self.assertNotIn("nearPosition_70", classes["Entity"]["fields"])
        self.assertEqual(classes["Entity"]["fields"]["position"], 0x70)

    def test_partial_snapshot_is_marked(self):
        with tempfile.TemporaryDirectory() as temp:
            cs2_export.export(self.snapshot(False), temp)
            info = json.loads((Path(temp) / "info.json").read_text())
            self.assertFalse(info["snapshot_complete"])
            self.assertFalse(info["snapshot_registry_stable"])
            self.assertEqual(info["snapshot_read_errors"], 1)

    def test_existing_outputs_are_overwritten(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "offsets.json"
            path.write_text("old", encoding="utf-8")
            cs2_export.export(self.snapshot(), temp)
            self.assertEqual(json.loads(path.read_text())[cs2_export.MODULE]["contextHandle"], 0x27B8010)

    def test_ambiguous_parent_is_not_guessed(self):
        snapshot = self.snapshot()
        snapshot["objects"].append({"type_hierarchy": ["TennoAvatar", "OtherParent"]})
        classes = cs2_export.classes_from_snapshot(snapshot)
        self.assertIsNone(classes["TennoAvatar"]["parent"])
        self.assertIn({"name": "ambiguous_parent", "type": "Unknown"}, classes["TennoAvatar"]["metadata"])

    def test_reserved_class_name_stays_in_json_but_not_code(self):
        snapshot = self.snapshot()
        snapshot["objects"].append({"type_hierarchy": ["match", "Object"]})
        with tempfile.TemporaryDirectory() as temp:
            cs2_export.export(snapshot, temp)
            output = Path(temp)
            schema = json.loads((output / "warframe_x64_exe.json").read_text())[cs2_export.MODULE]
            info = json.loads((output / "info.json").read_text())
            self.assertIn("match", schema["classes"])
            self.assertIn("match", info["classes_omitted_from_code"])
            self.assertNotIn("pub mod match {", (output / "warframe_x64_exe.rs").read_text())


if __name__ == "__main__":
    unittest.main()
