"""Unit tests for Plains of Eidolon main & tent bounty parser and Telegram notifier."""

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

SAMPLE_TENTS = {
    "CetusSyndicate": {
        "TentA": [
            "/Lotus/Types/Gameplay/Eidolon/Jobs/AttritionBountySab",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/CaptureBountyCapOne",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/CaptureBountyCapTwo",
        ],
        "TentB": [
            "/Lotus/Types/Gameplay/Eidolon/Jobs/RescueBountyResc",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/CaptureBountyCapTwo",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/SabotageBountySab",
        ],
        "TentC": [
            "/Lotus/Types/Gameplay/Eidolon/Jobs/CaptureBountyCapOne",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/CaptureBountyCapTwo",
            "/Lotus/Types/Gameplay/Eidolon/Jobs/SabotageBountySab",
        ],
    }
}


def test_parse_cetus_bounties_and_tents():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE, SAMPLE_TENTS)
    assert bounties.seed == 20784
    assert bounties.expiry_ms == 1796924018112
    assert len(bounties.jobs) == 4
    assert list(bounties.tents.keys()) == ["TentA", "TentB", "TentC"]
    assert all(len(jobs) == 3 for jobs in bounties.tents.values())

    tent_matches = bounties.filter_tent_jobs("разыскать и спасти")
    assert len(tent_matches) == 1
    assert tent_matches[0][0] == "TentB"
    assert tent_matches[0][1].slug == "RescueBountyResc"

    assert bounties.filter_tent_jobs("Search and Rescue") == tent_matches

    steel_path = bounties.jobs[2]
    assert steel_path.is_steel_path is True
    assert steel_path.level_label == "100"
    assert "Стальной путь" in steel_path.tags

    narmer = bounties.jobs[3]
    assert narmer.is_narmer is True
    assert "Нармер" in narmer.tags


def test_format_bounties_html_includes_tents_and_highlights_match():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE, SAMPLE_TENTS)
    msg = format_bounties_html(
        bounties,
        filter_query="разыскать и спасти",
        now_ms=1796924018112 - 3900_000,
    )
    assert "✅ В палатках найден заказ «разыскать и спасти»: <b>Палатка B (TentB)</b>" in msg
    assert "<b>Палатка A (TentA):</b>" in msg
    assert "<b>Палатка B (TentB):</b>" in msg
    assert "<b>Палатка C (TentC):</b>" in msg
    assert "🎯 <b>Разыскать и спасти</b>" in msg
    assert "1 ч 05 мин" in msg


def test_watch_deduplication_and_tent_trigger():
    bounties = parse_cetus_bounties(SAMPLE_WORLDSTATE, SAMPLE_TENTS)
    ok, key = _should_notify(bounties, "разыскать и спасти", True, None)
    assert ok is True
    assert key == (1796924018112, ("TentB:/Lotus/Types/Gameplay/Eidolon/Jobs/RescueBountyResc",))

    # Same rotation must not re-notify.
    ok2, key2 = _should_notify(bounties, "разыскать и спасти", True, key)
    assert ok2 is False
    assert key2 == key

    # If RescueBountyResc is only in Konzu main board and NOT in tents, do not notify.
    no_rescue_tents = {
        "CetusSyndicate": {
            "TentA": ["/Lotus/Types/Gameplay/Eidolon/Jobs/AttritionBountySab"],
        }
    }
    bounties_no_tent = parse_cetus_bounties(SAMPLE_WORLDSTATE, no_rescue_tents)
    ok3, _ = _should_notify(bounties_no_tent, "разыскать и спасти", True, None)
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
