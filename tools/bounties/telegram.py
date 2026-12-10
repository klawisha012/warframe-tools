"""Telegram Bot API notification module for Warframe Plains of Eidolon bounties."""

from __future__ import annotations

from dataclasses import dataclass
import html
import json
import os
from pathlib import Path
import urllib.error
import urllib.request

from .cetus import BountyJob, CetusBounties, TENT_LABELS

DEFAULT_ENV_PATH = Path(".env")
TELEGRAM_API_BASE = "https://api.telegram.org"


@dataclass(frozen=True)
class TelegramConfig:
    bot_token: str
    chat_id: str


def _parse_dotenv(path: Path) -> dict[str, str]:
    values: dict[str, str] = {}
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        key, val = line.split("=", 1)
        key = key.strip()
        if key.startswith("export "):
            key = key[7:].strip()
        val = val.strip()
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
            val = val[1:-1]
        if key:
            values[key] = val
    return values


def load_telegram_config(env_path: Path | None = None) -> TelegramConfig:
    """Load Telegram credentials from environment variables or a `.env` file.

    Real environment variables (`TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID`) take
    precedence over values in `.env`.
    """
    path = env_path or DEFAULT_ENV_PATH
    dotenv = _parse_dotenv(path) if path.is_file() else {}

    bot_token = (
        os.environ.get("TELEGRAM_BOT_TOKEN") or dotenv.get("TELEGRAM_BOT_TOKEN") or ""
    ).strip()
    chat_id = (
        os.environ.get("TELEGRAM_CHAT_ID") or dotenv.get("TELEGRAM_CHAT_ID") or ""
    ).strip()

    if not bot_token or not chat_id:
        raise ValueError(
            "Telegram credentials missing: set TELEGRAM_BOT_TOKEN and "
            f"TELEGRAM_CHAT_ID in environment or in {path}."
        )
    return TelegramConfig(bot_token=bot_token, chat_id=chat_id)


def _format_duration(seconds: int) -> str:
    if seconds <= 0:
        return "обновляется..."
    hours, rem = divmod(seconds, 3600)
    minutes = rem // 60
    if hours > 0:
        return f"{hours} ч {minutes:02d} мин"
    return f"{minutes} мин"


def _format_job_line(job: BountyJob, highlight: bool = False) -> str:
    title = html.escape(job.title_ru)
    tags = f" [{', '.join(job.tags)}]" if job.tags else ""
    prefix = "🎯 " if highlight else "• "
    body = f"<b>{title}</b>" if highlight else title
    if job.level_label:
        return f"{prefix}{body} (ур. {job.level_label}{html.escape(tags)})"
    return f"{prefix}{body}{html.escape(tags)}"


def format_bounties_html(
    bounties: CetusBounties,
    filter_query: str | None = None,
    now_ms: int | None = None,
) -> str:
    """Format Cetus tent & main bounties into an HTML message for Telegram."""
    tent_matches = bounties.filter_tent_jobs(filter_query) if filter_query else []
    main_matches = bounties.filter_jobs(filter_query) if filter_query else []
    matched_main_ids = {(j.job_type, j.min_level, j.max_level) for j in main_matches}
    rem = _format_duration(bounties.remaining_seconds(now_ms))

    lines: list[str] = ["<b>Равнины Эйдолона — заказы (Цетус)</b>"]
    if filter_query:
        if tent_matches:
            tent_names = ", ".join(
                html.escape(TENT_LABELS.get(t, t)) for t, _ in tent_matches
            )
            lines.append(
                f"✅ В палатках найден заказ «{html.escape(filter_query)}»: <b>{tent_names}</b>"
            )
        else:
            lines.append(
                f"❌ В палатках заказа «{html.escape(filter_query)}» сейчас нет."
            )

    lines.append(f"\n⏱ До смены ротации: <b>{rem}</b>")

    if bounties.tents:
        lines.append("\n<b>Палатки на Равнинах (уровень = ваш заказ, напр. 40–60):</b>")
        for tent_name, tent_jobs in bounties.tents.items():
            label = html.escape(TENT_LABELS.get(tent_name, tent_name))
            lines.append(f"\n<b>{label}:</b>")
            for job in tent_jobs:
                is_hit = bool(filter_query and job.matches(filter_query))
                lines.append(_format_job_line(job, highlight=is_hit))

    lines.append("\n<b>Основные заказы (Конзу):</b>")
    for job in bounties.jobs:
        is_hit = (job.job_type, job.min_level, job.max_level) in matched_main_ids
        lines.append(_format_job_line(job, highlight=is_hit))

    return "\n".join(lines)


def send_telegram_message(
    config: TelegramConfig,
    text: str,
    *,
    parse_mode: str = "HTML",
    disable_notification: bool = False,
    api_base: str = TELEGRAM_API_BASE,
    timeout: float = 15.0,
) -> dict:
    """Send a text message via Telegram Bot API `sendMessage`."""
    url = f"{api_base.rstrip('/')}/bot{config.bot_token}/sendMessage"
    payload = json.dumps(
        {
            "chat_id": config.chat_id,
            "text": text,
            "parse_mode": parse_mode,
            "disable_notification": disable_notification,
        }
    ).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=payload,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            body = json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"Telegram API HTTP {exc.code}: {detail}") from exc

    if not body.get("ok"):
        raise RuntimeError(f"Telegram API error: {body}")
    return body
