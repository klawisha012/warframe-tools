"""Telegram Bot API notification module for Warframe Plains of Eidolon bounties."""

from __future__ import annotations

from dataclasses import dataclass
import html
import json
import os
from pathlib import Path
import tomllib
import urllib.error
import urllib.request

from .cetus import BountyJob, CetusBounties

DEFAULT_CONFIG_PATH = Path("config/telegram.toml")
TELEGRAM_API_BASE = "https://api.telegram.org"


@dataclass(frozen=True)
class TelegramConfig:
    bot_token: str
    chat_id: str


def load_telegram_config(config_path: Path | None = None) -> TelegramConfig:
    """Load Telegram credentials from env vars or `config/telegram.toml`.

    Environment variables (`TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID`) take
    precedence over the TOML file.
    """
    bot_token = os.environ.get("TELEGRAM_BOT_TOKEN", "").strip()
    chat_id = os.environ.get("TELEGRAM_CHAT_ID", "").strip()

    path = config_path or DEFAULT_CONFIG_PATH
    if (not bot_token or not chat_id) and path.is_file():
        with path.open("rb") as f:
            data = tomllib.load(f)
        section = data.get("telegram", data)
        if not bot_token:
            bot_token = str(section.get("bot_token", "")).strip()
        if not chat_id:
            chat_id = str(section.get("chat_id", "")).strip()

    if not bot_token or not chat_id:
        raise ValueError(
            "Telegram credentials missing: set TELEGRAM_BOT_TOKEN and "
            f"TELEGRAM_CHAT_ID env vars, or create {path} with bot_token and chat_id."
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
    return f"{prefix}{body} (ур. {job.level_label}{html.escape(tags)})"


def format_bounties_html(
    bounties: CetusBounties,
    filter_query: str | None = None,
    now_ms: int | None = None,
) -> str:
    """Format Cetus bounties into an HTML message for Telegram."""
    matched = bounties.filter_jobs(filter_query) if filter_query else []
    matched_ids = {(j.job_type, j.min_level, j.max_level) for j in matched}
    rem = _format_duration(bounties.remaining_seconds(now_ms))

    lines: list[str] = ["<b>Равнины Эйдолона — заказы (Цетус)</b>"]
    if filter_query:
        if matched:
            lines.append(
                f"✅ Найден заказ «{html.escape(filter_query)}» ({len(matched)}):"
            )
            for job in matched:
                lines.append(_format_job_line(job, highlight=True))
        else:
            lines.append(f"❌ Заказ «{html.escape(filter_query)}» сейчас отсутствует.")

    lines.append(f"\n⏱ До смены ротации: <b>{rem}</b>\n")
    lines.append("<b>Все текущие заказы:</b>")
    for job in bounties.jobs:
        is_hit = (job.job_type, job.min_level, job.max_level) in matched_ids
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
