import unittest

from entity_names_ru import describe, snapshot_mapping, visible_label


class EntityNamesTest(unittest.TestCase):
    def test_observed_token_has_specific_label(self):
        self.assertEqual(visible_label("NewLokaDogTagPickup"), "Жетон Новой Локи")

    def test_unknown_subclass_uses_nearest_known_parent(self):
        chain = ["NewCrate", "BaseMediumLootCrate", "Decoration", "Entity"]
        self.assertEqual(describe("NewCrate", chain), ("Контейнер с добычей", "category", "BaseMediumLootCrate"))
        self.assertEqual(visible_label("NewCrate", chain), "≈ Контейнер с добычей")

    def test_conflicting_ancestry_only_uses_common_parent(self):
        objects = [
            {"type": "Unknown", "type_hierarchy": ["Unknown", "BaseMediumLootCrate", "Decoration", "Entity"]},
            {"type": "Unknown", "type_hierarchy": ["Unknown", "Decoration", "Entity"]},
        ]
        self.assertEqual(snapshot_mapping(objects)["Unknown"]["basis"], "Decoration")

    def test_generic_root_is_not_a_specific_category(self):
        self.assertEqual(describe("Unknown", ["Unknown", "Entity"])[1], "unknown")

    def test_public_export_basename_is_marked_as_inference(self):
        self.assertEqual(describe("EliteSpacemanAvatar")[1], "inferred")
        self.assertTrue(visible_label("EliteSpacemanAvatar").startswith("≈ "))


if __name__ == "__main__":
    unittest.main()
