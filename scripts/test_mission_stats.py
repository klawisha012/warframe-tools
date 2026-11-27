"""Tests for scripts/mission_stats.py."""
import json
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import mission_stats as ms  # noqa: E402


class MissionStatsTests(unittest.TestCase):
    def test_extract_inventory_json_handles_nul_replaced_leading_brace(self) -> None:
        payload = {
            "SubscribedToEmails": 0,
            "RegularCredits": 123456,
            "FusionPoints": 4200,
            "PremiumCredits": 50,
            "MiscItems": [
                {"ItemType": "/Lotus/Types/Items/MiscItems/Rubedo", "ItemCount": 500},
                {"ItemType": "/Lotus/Types/Items/MiscItems/ArgonCrystal", "ItemCount": 2},
            ],
        }
        raw = json.dumps(payload, separators=(",", ":")).encode("utf-8")
        # Warframe's in-place buffer replaces leading '{' with NUL
        buf = b"\x00\x00noise\x00" + raw[1:] + b"\x00trailing\x00"
        parsed = ms.extract_inventory_json_from_buffer(buf)
        self.assertIsNotNone(parsed)
        assert parsed is not None
        self.assertEqual(parsed["RegularCredits"], 123456)
        self.assertEqual(len(parsed["MiscItems"]), 2)

    def test_diff_inventories_computes_resources_relics_mods_and_currencies(self) -> None:
        before = ms.parse_inventory_payload({
            "RegularCredits": 10000,
            "FusionPoints": 500,
            "MiscItems": [
                {"ItemType": "/Lotus/Types/Items/MiscItems/Rubedo", "ItemCount": 100},
                {"ItemType": "/Lotus/Types/Game/Projections/T2VoidProjectionProteaPrimeDBronze", "ItemCount": 1},
            ],
            "RawUpgrades": [
                {"ItemType": "/Lotus/Upgrades/Mods/Warframe/AvatarShieldMaxMod", "ItemCount": 5},
            ],
            "FusionTreasures": [
                {"ItemType": "/Lotus/Types/Items/FusionTreasures/OroFusexD", "ItemCount": 1, "Sockets": 0},
            ],
        })
        after = ms.parse_inventory_payload({
            "RegularCredits": 17800,
            "FusionPoints": 750,
            "MiscItems": [
                {"ItemType": "/Lotus/Types/Items/MiscItems/Rubedo", "ItemCount": 420},
                {"ItemType": "/Lotus/Types/Items/MiscItems/ArgonCrystal", "ItemCount": 2},
                {"ItemType": "/Lotus/Types/Game/Projections/T2VoidProjectionProteaPrimeDBronze", "ItemCount": 2},
            ],
            "RawUpgrades": [
                {"ItemType": "/Lotus/Upgrades/Mods/Warframe/AvatarShieldMaxMod", "ItemCount": 6},
            ],
            "FusionTreasures": [
                {"ItemType": "/Lotus/Types/Items/FusionTreasures/OroFusexD", "ItemCount": 1, "Sockets": 0},
                {"ItemType": "/Lotus/Types/Items/FusionTreasures/OroFusexD", "ItemCount": 1, "Sockets": 1},
            ],
        })
        diff = ms.diff_inventories(before, after)
        self.assertEqual(diff["credits"], 7800)
        self.assertEqual(diff["endo"], 250)
        by_type = {d["item_type"]: d for d in diff["items"]}
        self.assertEqual(by_type["/Lotus/Types/Items/MiscItems/Rubedo"]["delta"], 320)
        self.assertEqual(by_type["/Lotus/Types/Items/MiscItems/ArgonCrystal"]["delta"], 2)
        self.assertEqual(by_type["/Lotus/Types/Items/MiscItems/ArgonCrystal"]["name"], "Argon Crystal")
        self.assertEqual(
            by_type["/Lotus/Types/Game/Projections/T2VoidProjectionProteaPrimeDBronze"]["category"],
            "relic",
        )
        self.assertIn(
            "Meso",
            by_type["/Lotus/Types/Game/Projections/T2VoidProjectionProteaPrimeDBronze"]["name"],
        )
        self.assertEqual(by_type["/Lotus/Upgrades/Mods/Warframe/AvatarShieldMaxMod"]["category"], "mod")
        self.assertEqual(by_type["/Lotus/Types/Items/FusionTreasures/OroFusexD"]["delta"], 1)

    def test_ee_log_parser_tracks_mission_lifecycle(self) -> None:
        parser = ms.EELogParser()
        lines = [
            '2409.602 Script [Info]: ThemedSquadOverlay.lua: Host loading {"difficulty":1,"name":"SolNode406"} with MissionInfo:',
            "2414.443 Script [Info]: MissionIntro.lua: MissionName: UKKO",
            "2480.000 Script [Info]: EndOfMatch.lua: Mission Succeeded",
            "2480.010 Sys [Info]: SyndicateXP base for mission: 2133",
            "2481.200 Script [Info]: EndOfMatch.lua: NotifyTagMultiple(MISSION_REWARD_CREDITS): 7800",
            "2485.500 Sys [Info]: OnInventoryResults completed in 19ms",
        ]
        events = [ev for line in lines if (ev := parser.feed_line(line)) is not None]
        self.assertEqual([e[0] for e in events], ["mission_start", "mission_complete"])
        m = events[1][1]
        self.assertEqual(m.name, "UKKO")
        self.assertEqual(m.node, "SolNode406")
        self.assertEqual(m.result, "succeeded")
        self.assertEqual(m.reward_credits_tag, 7800)
        self.assertEqual(m.syndicate_xp, 2133)
        self.assertAlmostEqual((m.end_log_ts or 0) - m.start_log_ts, 70.398, places=2)

    def test_store_dedup_query_and_delete(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            p = Path(td) / "stats.jsonl"
            store = ms.MissionStatsStore(p)
            rec = {
                "id": "run-1",
                "dedup_key": "ee:1:100.000",
                "ts": 1_800_000_000.0,
                "iso_time": "2026-11-27T02:00:00+03:00",
                "mission": "UKKO",
                "node": "SolNode406",
                "result": "succeeded",
                "duration_s": 60.0,
                "credits": 7800,
                "endo": 250,
                "items": [
                    {"item_type": "/Lotus/Types/Items/MiscItems/Rubedo", "name": "Rubedo", "category": "resource", "delta": 300},
                ],
                "resources_tracked": True,
            }
            self.assertTrue(store.add(rec))
            self.assertFalse(store.add(rec))  # deduplicated

            q = store.query(mission_filter="UKKO")
            self.assertEqual(q["summary"]["total_missions"], 1)
            self.assertEqual(q["summary"]["total_credits"], 7800)
            self.assertEqual(q["resources"][0]["total"], 300)
            self.assertEqual(q["resources"][0]["per_hour"], 18000.0)

            self.assertTrue(store.delete("run-1"))
            self.assertEqual(store.query()["summary"]["total_missions"], 0)


if __name__ == "__main__":
    unittest.main()
