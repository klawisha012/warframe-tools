"""Unit tests for Plains of Eidolon bounty parser and Telegram notifier."""

from __future__ import annotations

import json
from pathlib import Path
from unittest import mock

import pytest

from tools.bounties.__main__ import _should_notify
from tools.bounties.cetus import parse_cetus_bounties
from tools.bounties.telegram import (
    TelegramConfig,
    format_bounties_html,
    load_telegram_config,
    send_telegram_message,
)

SAMPLE_WORLDSTATE = {
    "SyndicateMissions": [
        {"Tag": "SolarisSyndicate", "Jobs": []},
        {
            "Tag": "CetusSyndicate",
            "Seed": 20784,
            "Expiry": {"$date": {"$numberLong": "1796924018112"}},
            "Jobs": [
                {
                    "jobType": "/Lotus/Types/Gameplay/Eidolon/Jobs/ReclamationBountyTheft",
                    "minEnemyLevel": 5,
                    "maxEnemyLevel": 15,
                    "rewards": "/Lotus/Types/Game/MissionDecks/EidolonJobMissionRewards/TierATableBRewards",
                },
                {
                    "jobType": "/Lotus/Types/Gameplay/Eidolon/Jobs/RescueBountyResc",
                    "minEnemyLevel": 10,
                    "maxEnemyLevel": 30,
                    "rewards": "/Lotus/Types/Game/MissionDecks/EidolonJobMissionRewards/TierBTableBRewards",
                },
                {
                    "jobType": "/Lotus/Types/Gameplay/Eidolon/Jobs/SabotageBountySab",
                    "minEnemyLevel": 100,
                    "maxEnemyLevel": 100,
                    "rewards": "/Lotus/Types/Game/MissionDecks/EidolonJobMissionRewards/TierETableBRewards",
                },
                {
                    "jobType": "/Lotus/Types/Gameplay/Eidolon/Jobs/Narmer/AttritionBountyExt",
                    "minEnemyLevel": 50,
                    "maxEnemyLevel": 70,
                    "rewards": "/Lotus/Types/Game/MissionDecks/EidolonJobMissionRewards/NarmerTableBRewards",
                },
            ],
        },
    ]
}


def test_parse_cetus_bounties_and_filter():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE)
    assert bounties.seed == 20784
    assert bounties.expiry_ms == 1796924018112
    assert len(bounties.jobs) == 4

    ru_matches = bounties.filter_jobs("разыскать и спасти")
    assert len(ru_matches) == 1
    assert ru_matches[0].slug == "RescueBountyResc"
    assert ru_matches[0].level_label == "10–30"

    en_matches = bounties.filter_jobs("Search and Rescue")
    assert en_matches == ru_matches

    steel_path = bounties.jobs[2]
    assert steel_path.is_steel_path is True
    assert steel_path.level_label == "100"
    assert "Стальной путь" in steel_path.tags

    narmer = bounties.jobs[3]
    assert narmer.is_narmer is True
    assert "Нармер" in narmer.tags


def test_format_bounties_html_highlights_match():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE)
    msg = format_bounties_html(
        bounties,
        filter_query="разыскать и спасти",
        now_ms=1796924018112 - 3900_000,
    )
    assert "✅ Найден заказ «разыскать и спасти» (1):" in msg
    assert "🎯 <b>Разыскать и спасти</b> (ур. 10–30)" in msg
    assert "1 ч 05 мин" in msg


def test_watch_deduplication():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE)
    ok, key = _should_notify(bounties, "разыскать и спасти", True, None)
    assert ok is True

    # Same rotation must not re-notify.
    ok2, key2 = _should_notify(bounties, "разыскать и спасти", True, key)
    assert ok2 is False
    assert key2 == key

    # Non-matching filter with only_match=True must not notify.
    ok3, _ = _should_notify(bounties, "несуществующий заказ", True, None)
    assert ok3 is False


def test_load_telegram_config_from_dotenv_and_env(tmp_path: Path, monkeypatch):
    monkeypatch.delenv("TELEGRAM_BOT_TOKEN", raising=False)
    monkeypatch.delenv("TELEGRAM_CHAT_ID", raising=False)

    env_file = tmp_path / ".env"
    env_file.write_text(
        '# comment\nTELEGRAM_BOT_TOKEN="123:abc"\nTELEGRAM_CHAT_ID=999\n',
        encoding="utf-8",
    )
    cfg = load_telegram_config(env_file)
    assert cfg == TelegramConfig(bot_token="123:abc", chat_id="999")

    # Process env var overrides .env.
    monkeypatch.setenv("TELEGRAM_CHAT_ID", "777")
    cfg2 = load_telegram_config(env_file)
    assert cfg2 == TelegramConfig(bot_token="123:abc", chat_id="777")

    # Missing credentials fail cleanly.
    monkeypatch.delenv("TELEGRAM_CHAT_ID", raising=False)
    with pytest.raises(ValueError, match="Telegram credentials missing"):
        load_telegram_config(tmp_path / "missing.env")


def test_send_telegram_message_posts_json():
    captured = {}

    class _FakeResp:
        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

        def read(self):
            return b'{"ok": true, "result": {"message_id": 42}}'

    def _fake_urlopen(req, timeout=15.0):
        captured["url"] = req.full_url
        captured["method"] = req.get_method()
        captured["body"] = json.loads(req.data.decode("utf-8"))
        return _FakeResp()

    cfg = TelegramConfig(bot_token="123:SECRET", chat_id="456")
    with mock.patch("urllib.request.urlopen", side_effect=_fake_urlopen):
        res = send_telegram_message(cfg, "<b>hi</b>")

    assert res["ok"] is True
    assert captured["url"] == "https://api.telegram.org/bot123:SECRET/sendMessage"
    assert captured["method"] == "POST"
    assert captured["body"] == {
        "chat_id": "456",
        "text": "<b>hi</b>",
        "parse_mode": "HTML",
        "disable_notification": False,
    }
