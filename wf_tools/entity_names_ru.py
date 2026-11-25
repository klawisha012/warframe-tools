"""Human-readable descriptions of runtime classes, with conservative fallbacks.

Run ``python entity_names_ru.py entities.json`` to export a snapshot mapping.
The identifiers are runtime classes, not necessarily public-export item paths.
"""
import argparse
import json
from collections import defaultdict
from pathlib import Path


# Descriptions based on class names and locally observed object behaviour. They
# are not asserted to be the official in-game names of individual items.
NAMES = {
    "SyndicateObjectPickup": "Жетон синдиката",
    "BaseDogTagPickup": "Жетон синдиката",
    "BaseDogTagPickupScript": "Жетон синдиката",
    "NewLokaDogTagPickup": "Жетон Новой Локи",
    "NewLokaDogTagUncommonPickup": "Необычный жетон Новой Локи",
    "NewLokaDogTagRarePickup": "Редкий жетон Новой Локи",
    "DogTagBaseDecoration": "Модель жетона синдиката",
    "DogTagNewLokaDecoration": "Модель жетона Новой Локи",
    "DogTagNewLokaUncommonDecoration": "Модель необычного жетона Новой Локи",
    "DogTagNewLokaRareDecoration": "Модель редкого жетона Новой Локи",
    "SyndicatePickupGlow": "Подсветка жетона синдиката",
    "SyndicatePickupBeam": "Луч жетона синдиката",
    "SyndicatePickupRings": "Эффект жетона синдиката",
    "BaseMediumLootCrate": "Контейнер с добычей",
    "CorpusLootCrateCommon": "Обычный контейнер Корпуса",
    "CorpusLootCrateUncommon": "Необычный контейнер Корпуса",
    "MediumLootCrateGrnA": "Контейнер Гринир",
    "CorpusStorageLocker": "Шкафчик Корпуса",
    "OrokinStorageLocker": "Шкафчик Орокин",
    "OrokinStorageLockerCache": "Тайник Орокин",
    "LASxSafeDepositCaseMergedDeco": "Сейф",
    "SafeDepositKeyPickup": "Ключ от сейфа",
    "LoreFragmentScanDeco": "Фрагмент для сканирования",
    "SongFragmentScanDeco": "Фрагмент песни для сканирования",
    "RareLootCrateWaypoint": "Точка редкого контейнера",
    "UltraRareLootCrateWaypoint": "Точка очень редкого контейнера",
    "LootMarkerInfo": "Маркер добычи",
    "ObjectiveMarkerInfo": "Маркер цели",
    "ExitMarkerInfo": "Маркер выхода",
    "LoreFragmentMarkerInfo": "Маркер фрагмента",
    "SongFragmentMarkerInfo": "Маркер фрагмента песни",
    "CephalonFragmentLoopSeq": "Эффект фрагмента Цефалона",
    "NanoSporesContainer": "Контейнер наноспор",
    "PlastidsContainer": "Контейнер пластид",
    "CreditsSmallPickup": "Кредиты",
    "EnergyIncreaseSmall": "Энергия",
    "AmmoAutoPickUp": "Подбор патронов",
    "PistolAmmoPickup": "Пистолетные патроны",
    "RifleAmmoPickup": "Патроны для винтовки",
    "HeavyAmmoLargePickup": "Тяжёлые патроны",
    "EnergyAutoPickUp": "Подбор энергии",
    "TennoAvatar": "Варфрейм игрока",
    "CombatOperatorAvatar": "Оператор",
    "SentinelAvatar": "Страж",
    # Exact runtime-name matches to ExportEnemies avatar paths and their
    # localization keys; basename matching is an inference, not proof of path.
    "EliteSpacemanAvatar": "Элитный солдат Корпуса",
    "ShotgunSpacemanAvatar": "Солдат с Детройном",
    "NewLokaAllyAvatarA": "Оперативник Новой Локи",
    "NewLokaAllyAvatarB": "Оперативник Новой Локи",
    "NpcSpawnPoint": "Точка появления NPC",
    "PlayerSpawn": "Точка появления игрока",
    "Camera": "Камера",
    "PickupGlow": "Подсветка предмета",
    "AmmoPickupGlow": "Подсветка патронов",
    "Decoration": "Декорация",
    "Entity": "Игровой объект",
    "BaseEntity": "Базовый игровой объект",
    "Object": "Объект",
    "Waypoint": "Путевая точка",
    "MarkerInfo": "Маркер",
    "BaseMarkerInfo": "Маркер",
    "LotusPickUp": "Подбираемый предмет",
    "PickUp": "Подбираемый предмет",
    "LootMarkerInfoGoldenInstinct": "Маркер добычи Золотого инстинкта",
    "ParticleSys": "Эффект частиц",
    "Sequencer": "Последовательность эффектов",
    "WeaponAttachment": "Элемент оружия",
    "WeaponAttachmentEx": "Элемент оружия",
    "HitProxy": "Область попадания",
    "NpcSpawnControl": "Управление появлением NPC",
    "Trigger": "Триггер",
    "ScriptTrigger": "Скриптовый триггер",
    "VolumeEntity": "Область уровня",
    "BlockingVolume": "Область столкновения",
    "DynamicNavMeshVolume": "Область навигации",
    "SoundSysVolume": "Звуковая область",
    "WeatherVolume": "Область погоды",
    "Light": "Источник света",
    "LensFlare": "Блик",
    "Effect": "Эффект",
    "ContextAction": "Контекстное действие",
    "Mover": "Движущийся объект",
    "MoverKey": "Ключ движения",
    "Avatar": "Персонаж",
    "LotusNpcAvatar": "NPC",
    "Terrain": "Поверхность уровня",
    "LevelInfo": "Данные уровня",
    "ZoneAttribs": "Параметры зоны",
    "Zone": "Зона уровня",
    "Spawner": "Создатель объектов",
    "Cinematic": "Кат-сцена",
}

PUBLIC_INFERRED = {"EliteSpacemanAvatar", "LASxSafeDepositCaseMergedDeco", "SafeDepositKeyPickup", "ShotgunSpacemanAvatar",
                   "NewLokaAllyAvatarA", "NewLokaAllyAvatarB"}


def describe(name, hierarchy=()):
    """Return (label, kind, basis); only exact descriptions lack the ≈ mark."""
    if name in NAMES:
        return NAMES[name], "inferred" if name in PUBLIC_INFERRED else "description", name
    for parent in hierarchy:
        # Generic roots carry no useful information about the object's role.
        if parent != name and parent in NAMES and parent not in {"Entity", "BaseEntity", "Object"}:
            return NAMES[parent], "category", parent
    return "Неизвестный объект", "unknown", None


def visible_label(name, hierarchy=()):
    label, kind, _ = describe(name, hierarchy)
    return label if kind == "description" else f"≈ {label}"


def snapshot_mapping(objects):
    # A class may occur with inconsistent ancestry in a partial snapshot. Only
    # use parents shared by every occurrence to avoid guessing a category.
    chains = defaultdict(list)
    for obj in objects:
        chain = obj.get("type_hierarchy") or [obj["type"]]
        for index, name in enumerate(chain):
            chains[name].append(chain[index:])
        if obj["type"] not in chain:
            chains[obj["type"]].append([obj["type"]])
    result = {}
    for name, variants in sorted(chains.items()):
        common = set.intersection(*(set(chain) for chain in variants))
        hierarchy = [parent for parent in variants[0] if parent in common]
        label, kind, basis = describe(name, hierarchy)
        result[name] = {"name_ru": label, "kind": kind, "basis": basis}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="entity_dump JSON snapshot")
    parser.add_argument("--output", type=Path, default=Path("entity_names_ru.json"))
    args = parser.parse_args()
    data = json.loads(args.input.read_text(encoding="utf-8-sig"))
    result = {"description": "description — описание класса; inferred — вероятное игровое название; category — приблизительная категория; unknown — неизвестно.",
              "source_snapshot": str(args.input), "types": snapshot_mapping(data["objects"])}
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Mapped {len(result['types'])} classes to {args.output}")


if __name__ == "__main__":
    main()
