"""Fetch active Plains of Eidolon (Cetus) bounties from Warframe WorldState CDN.

Works without running Warframe or visiting the Plains: the game's tent/Konzu
bounty board is populated from the same `SyndicateMissions[Tag=CetusSyndicate]`
JSON object served by `https://api.warframe.com/cdn/worldState.php`.
"""

from __future__ import annotations

from dataclasses import dataclass
import json
import time
import urllib.request

WORLDSTATE_URL = "https://api.warframe.com/cdn/worldState.php"
CETUS_TAG = "CetusSyndicate"
DEFAULT_FILTER = "разыскать и спасти"

# Maps the trailing Eidolon job slug to (Russian title, English title).
EIDOLON_JOB_TITLES: dict[str, tuple[str, str]] = {
    "RescueBountyResc": ("Разыскать и спасти", "Search and Rescue"),
    "RescueBountyCap": ("Разыскать и спасти", "Search and Rescue"),
    "ReclamationBountyTheft": ("Вернуть украденный артефакт", "Reclaim the Stolen Artifact"),
    "ReclamationBountyCache": ("Найти потерянный артефакт", "Find the Hidden Artifact"),
    "AttritionBountyExt": ("Зачистка", "Cull the Enemy"),
    "AttritionBountySab": ("Диверсия на линиях снабжения", "Sabotage the Enemy Supply Lines"),
    "AttritionBountyCap": ("Ослабить опору Гринир", "Weaken the Grineer Foothold"),
    "AssassinateBountyCap": ("Захват нового командира Гринир", "Capture the New Grineer Commander"),
    "AssassinateBountyAss": ("Убить командира", "Assassinate the Commander"),
    "SabotageBountySab": ("Диверсия", "Sabotage Bounty"),
    "SabotageBountyIntel": ("Уничтожить прототип", "Sabotage the Prototype"),
    "CaptureBountyCap": ("Захват цели", "Capture the Grineer Agent"),
    "SpyBountySpy": ("Шпионаж", "Spy Bounty"),
    "LiberationBountyLib": ("Освободить лагерь", "Liberate the Camp"),
    "DefenseBountyDef": ("Оборона", "Defense Bounty"),
}


@dataclass(frozen=True)
class BountyJob:
    job_type: str
    slug: str
    title_ru: str
    title_en: str
    min_level: int
    max_level: int
    is_narmer: bool
    is_steel_path: bool
    rewards: str

    @property
    def level_label(self) -> str:
        if self.min_level == self.max_level:
            return f"{self.min_level}"
        return f"{self.min_level}–{self.max_level}"

    @property
    def tags(self) -> list[str]:
        out: list[str] = []
        if self.is_steel_path:
            out.append("Стальной путь")
        if self.is_narmer:
            out.append("Нармер")
        return out

    def matches(self, query: str) -> bool:
        q = query.strip().casefold()
        if not q:
            return True
        return any(
            q in field.casefold()
            for field in (self.title_ru, self.title_en, self.slug, self.job_type)
        )


@dataclass(frozen=True)
class CetusBounties:
    expiry_ms: int
    seed: int
    jobs: tuple[BountyJob, ...]

    def remaining_seconds(self, now_ms: int | None = None) -> int:
        if now_ms is None:
            now_ms = int(time.time() * 1000)
        return max(0, (self.expiry_ms - now_ms) // 1000)

    def filter_jobs(self, query: str) -> list[BountyJob]:
        return [job for job in self.jobs if job.matches(query)]


def _parse_job(raw: dict) -> BountyJob:
    job_type = str(raw.get("jobType", ""))
    slug = job_type.rsplit("/", 1)[-1] if "/" in job_type else job_type
    is_narmer = "/Narmer/" in job_type
    min_level = int(raw.get("minEnemyLevel", 0))
    max_level = int(raw.get("maxEnemyLevel", 0))
    is_steel_path = min_level >= 100

    title_ru, title_en = EIDOLON_JOB_TITLES.get(slug, (slug, slug))
    if is_narmer:
        title_ru = f"Во имя Унум ({title_ru})"
        title_en = f"For the Unum ({title_en})"

    return BountyJob(
        job_type=job_type,
        slug=slug,
        title_ru=title_ru,
        title_en=title_en,
        min_level=min_level,
        max_level=max_level,
        is_narmer=is_narmer,
        is_steel_path=is_steel_path,
        rewards=str(raw.get("rewards", "")),
    )


def parse_cetus_bounties(worldstate: dict) -> CetusBounties:
    """Extract active Cetus / Plains of Eidolon bounties from parsed worldState.php JSON."""
    missions = worldstate.get("SyndicateMissions")
    if not isinstance(missions, list):
        raise ValueError("worldState payload missing SyndicateMissions list")

    for syndicate in missions:
        if syndicate.get("Tag") == CETUS_TAG:
            expiry_raw = (
                syndicate.get("Expiry", {})
                .get("$date", {})
                .get("$numberLong", "0")
            )
            expiry_ms = int(expiry_raw)
            seed = int(syndicate.get("Seed", 0))
            jobs = tuple(_parse_job(j) for j in syndicate.get("Jobs", []))
            return CetusBounties(expiry_ms=expiry_ms, seed=seed, jobs=jobs)

    raise LookupError(f"{CETUS_TAG} not found in SyndicateMissions")


def fetch_cetus_bounties(
    url: str = WORLDSTATE_URL, timeout: float = 15.0
) -> CetusBounties:
    """Download worldState.php and parse current Plains of Eidolon bounties."""
    req = urllib.request.Request(
        url,
        headers={"User-Agent": "warframe-tools/1.0", "Accept": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        payload = json.loads(resp.read().decode("utf-8"))
    return parse_cetus_bounties(payload)
