"""Fetch active Plains of Eidolon (Cetus) main & tent bounties without running Warframe.

- Main (Konzu) bounties + current rotation `Seed` come from DE's official CDN:
  `https://api.warframe.com/cdn/worldState.php` (`SyndicateMissions[Tag=CetusSyndicate]`).
- Field tent bounties (`TentA`, `TentB`, `TentC`, 3 jobs each; their level tier
  matches whichever bounty tier you enter the Plains with, e.g. 40-60) are
  deterministically derived from `Seed` via:
  `https://oracle.browse.wf/location-bounties?<Seed>`.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import json
import time
import urllib.request

WORLDSTATE_URL = "https://api.warframe.com/cdn/worldState.php"
LOCATION_BOUNTIES_URL = "https://oracle.browse.wf/location-bounties"
CETUS_TAG = "CetusSyndicate"
DEFAULT_FILTER = "разыскать и спасти"

TENT_LABELS: dict[str, str] = {
    "TentA": "Палатка A (TentA)",
    "TentB": "Палатка B (TentB)",
    "TentC": "Палатка C (TentC)",
}

# Maps the trailing Eidolon job slug to (Russian title, English title).
EIDOLON_JOB_TITLES: dict[str, tuple[str, str]] = {
    "RescueBountyResc": ("Разыскать и спасти", "Search and Rescue"),
    "RescueBountyCap": ("Разыскать и спасти", "Search and Rescue"),
    "ReclamationBountyTheft": ("Вернуть украденный артефакт", "Reclaim the Stolen Artifact"),
    "ReclamationBountyCap": ("Вернуть украденный артефакт", "Reclaim the Stolen Artifact"),
    "ReclamationBountyCache": ("Найти потерянный артефакт", "Find the Hidden Artifact"),
    "AttritionBountyExt": ("Зачистка", "Cull the Enemy"),
    "AttritionBountySab": ("Диверсия на линиях снабжения", "Sabotage the Enemy Supply Lines"),
    "AttritionBountyCap": ("Ослабить опору Гринир", "Weaken the Grineer Foothold"),
    "AttritionBountyLib": ("Освободить лагерь", "Liberate the Camp"),
    "AssassinateBountyCap": ("Захват нового командира Гринир", "Capture the New Grineer Commander"),
    "AssassinateBountyAss": ("Убить командира", "Assassinate the Commander"),
    "CaptureBountyCapOne": ("Захват командира Гринир", "Capture the Grineer Commander"),
    "CaptureBountyCapTwo": ("Охотник на шпионов", "Spy Catcher"),
    "CaptureBountyCap": ("Захват цели", "Capture the Grineer Agent"),
    "SabotageBountySab": ("Диверсия", "Sabotage Bounty"),
    "SabotageBountyIntel": ("Уничтожить прототип", "Sabotage the Prototype"),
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
    min_level: int = 0
    max_level: int = 0
    is_narmer: bool = False
    is_steel_path: bool = False
    rewards: str = ""

    @property
    def level_label(self) -> str:
        if self.min_level == 0 and self.max_level == 0:
            return ""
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
            q in text.casefold()
            for text in (self.title_ru, self.title_en, self.slug, self.job_type)
        )


@dataclass(frozen=True)
class CetusBounties:
    expiry_ms: int
    seed: int
    jobs: tuple[BountyJob, ...]
    tents: dict[str, tuple[BountyJob, ...]] = field(default_factory=dict)

    def remaining_seconds(self, now_ms: int | None = None) -> int:
        if now_ms is None:
            now_ms = int(time.time() * 1000)
        return max(0, (self.expiry_ms - now_ms) // 1000)

    def filter_jobs(self, query: str) -> list[BountyJob]:
        return [job for job in self.jobs if job.matches(query)]

    def filter_tent_jobs(self, query: str) -> list[tuple[str, BountyJob]]:
        matches: list[tuple[str, BountyJob]] = []
        for tent_name, tent_jobs in self.tents.items():
            for job in tent_jobs:
                if job.matches(query):
                    matches.append((tent_name, job))
        return matches


def _job_from_type(
    job_type: str,
    *,
    min_level: int = 0,
    max_level: int = 0,
    rewards: str = "",
) -> BountyJob:
    slug = job_type.rsplit("/", 1)[-1] if "/" in job_type else job_type
    is_narmer = "/Narmer/" in job_type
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
        rewards=rewards,
    )


def _parse_job(raw: dict) -> BountyJob:
    return _job_from_type(
        str(raw.get("jobType", "")),
        min_level=int(raw.get("minEnemyLevel", 0)),
        max_level=int(raw.get("maxEnemyLevel", 0)),
        rewards=str(raw.get("rewards", "")),
    )


def parse_tent_bounties(location_payload: dict) -> dict[str, tuple[BountyJob, ...]]:
    """Parse `CetusSyndicate` TentA/TentB/TentC jobs from location-bounties JSON."""
    cetus = location_payload.get(CETUS_TAG)
    if not isinstance(cetus, dict):
        raise ValueError(f"location-bounties payload missing {CETUS_TAG} object")
    tents: dict[str, tuple[BountyJob, ...]] = {}
    for tent_name, job_types in cetus.items():
        if isinstance(job_types, list):
            tents[str(tent_name)] = tuple(_job_from_type(str(jt)) for jt in job_types)
    return tents


def parse_cetus_bounties(
    worldstate: dict,
    location_payload: dict | None = None,
) -> CetusBounties:
    """Extract active Cetus main & optional tent bounties from parsed JSON payloads."""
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
            tents = parse_tent_bounties(location_payload) if location_payload else {}
            return CetusBounties(expiry_ms=expiry_ms, seed=seed, jobs=jobs, tents=tents)

    raise LookupError(f"{CETUS_TAG} not found in SyndicateMissions")


def _get_json(url: str, timeout: float) -> dict:
    req = urllib.request.Request(
        url,
        headers={"User-Agent": "warframe-tools/1.0", "Accept": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def fetch_cetus_bounties(
    url: str = WORLDSTATE_URL,
    location_url: str = LOCATION_BOUNTIES_URL,
    timeout: float = 15.0,
) -> CetusBounties:
    """Download worldState.php + location-bounties?<Seed> for main and tent bounties."""
    worldstate = _get_json(url, timeout=timeout)
    base = parse_cetus_bounties(worldstate)
    location_payload = _get_json(f"{location_url}?{base.seed}", timeout=timeout)
    return CetusBounties(
        expiry_ms=base.expiry_ms,
        seed=base.seed,
        jobs=base.jobs,
        tents=parse_tent_bounties(location_payload),
    )
