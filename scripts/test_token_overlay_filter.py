import unittest

from token_overlay import count_types, is_interactive, matches_selection, object_categories


def obj(name, *parents):
    return {"type": name, "type_hierarchy": [name, *parents, "Entity", "Object"]}


class InteractiveFilterTest(unittest.TestCase):
    def test_pickups_containers_and_locker_are_included(self):
        objects = [obj("NewLokaDogTagPickup", "SyndicateObjectPickup", "LotusPickUp", "PickUp"),
                   obj("CorpusLootCrateCommon", "BaseMediumLootCrate", "Decoration"),
                   obj("CorpusStorageLocker", "Decoration")]
        self.assertTrue(all(is_interactive(item) for item in objects))
        _, hierarchy = count_types(objects)
        self.assertIn("SyndicateObjectPickup", hierarchy)
        self.assertNotIn("Decoration", hierarchy)
        self.assertNotIn("Entity", hierarchy)
        self.assertTrue(matches_selection(objects[0], set(), {"SyndicateObjectPickup"}))

    def test_effects_markers_and_pickup_action_helpers_are_excluded(self):
        objects = [obj("SyndicatePickupGlow", "PickupGlow", "Effect"),
                   obj("RareLootCrateWaypoint", "Waypoint"),
                   obj("AmmoAutoPickUp", "PickUp", "PickUpAction", "ContextAction")]
        self.assertFalse(any(is_interactive(item) for item in objects))

    def test_cache_is_a_container_without_including_helper_objects(self):
        cache = obj("OrokinStorageLockerCache", "Decoration")
        self.assertEqual(object_categories(cache), {"caches", "containers"})
        self.assertEqual(object_categories(obj("CacheLockerReplicatedHitSwitchOrokin", "ContextAction")), set())
        self.assertEqual(object_categories(obj("OrokinStorageLockerCollision", "Decoration")), set())

    def test_scan_models_are_included_without_their_duplicate_effects(self):
        self.assertEqual(object_categories(obj("LoreFragmentScanDeco", "Decoration")), {"scan"})
        self.assertEqual(object_categories(obj("SongFragmentScanDeco", "Decoration")), {"scan"})
        self.assertEqual(object_categories(obj("CephalonFragmentLoopSeq", "Sequencer")), set())
        self.assertEqual(object_categories(obj("LoreFragmentHitProxy", "HitProxy")), set())


if __name__ == "__main__":
    unittest.main()
