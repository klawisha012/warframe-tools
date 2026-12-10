"""CLI for checking Plains of Eidolon bounties and sending Telegram notifications.

Usage:
    python -m tools.bounties check [--filter "разыскать и спасти"]
    python -m tools.bounties notify [--filter "разыскать и спасти"] [--only-match]
    python -m tools.bounties watch [--filter "разыскать и спасти"] [--interval 120] [--all]
"""

from __future__ import annotations

import argparse
from pathlib import Path
import sys
import time

from .cetus import CetusBounties, DEFAULT_FILTER, TENT_LABELS, fetch_cetus_bounties
from .telegram import (
    DEFAULT_ENV_PATH,
    format_bounties_html,
    load_telegram_config,
    send_telegram_message,
)


def _print_bounties(bounties: CetusBounties, filter_query: str | None) -> None:
    tent_matches = bounties.filter_tent_jobs(filter_query) if filter_query else []
    main_matches = bounties.filter_jobs(filter_query) if filter_query else []
    matched_keys = {(j.job_type, j.min_level, j.max_level) for j in main_matches}
    rem = bounties.remaining_seconds()
    hours, rem_s = divmod(rem, 3600)
    mins = rem_s // 60
    print(f"Cetus / Plains of Eidolon bounties (rotation ends in {hours}h {mins:02d}m, seed={bounties.seed}):")

    if bounties.tents:
        print("\nTents (level = your active bounty tier, e.g. 40-60):")
        for tent_name, tent_jobs in bounties.tents.items():
            print(f"  {TENT_LABELS.get(tent_name, tent_name)}:")
            for idx, job in enumerate(tent_jobs, 1):
                mark = "*" if filter_query and job.matches(filter_query) else " "
                print(f"   {mark} {idx}. {job.title_ru} / {job.title_en} [{job.slug}]")

    print("\nMain board (Konzu):")
    for idx, job in enumerate(bounties.jobs, 1):
        mark = "*" if (job.job_type, job.min_level, job.max_level) in matched_keys else " "
        tags = f" [{', '.join(job.tags)}]" if job.tags else ""
        print(f" {mark} {idx}. {job.title_ru} / {job.title_en} (lvl {job.level_label}{tags}) [{job.slug}]")

    if filter_query:
        print(f"\nFilter '{filter_query}': {len(tent_matches)} match(es) in tents, {len(main_matches)} in main board.")


def _should_notify(
    bounties: CetusBounties,
    filter_query: str | None,
    only_match: bool,
    last_notified_key: tuple[int, tuple[str, ...]] | None,
) -> tuple[bool, tuple[int, tuple[str, ...]]]:
    if filter_query:
        matched_ids = tuple(
            f"{tent}:{job.job_type}"
            for tent, job in bounties.filter_tent_jobs(filter_query)
        )
    else:
        matched_ids = tuple(
            f"{tent}:{job.job_type}"
            for tent, jobs in bounties.tents.items()
            for job in jobs
        )
    if only_match and not matched_ids:
        return False, last_notified_key or (0, ())
    key = (bounties.expiry_ms, matched_ids)
    if last_notified_key == key:
        return False, key
    return True, key


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="python -m tools.bounties",
        description="Check Plains of Eidolon (Cetus) bounties and notify Telegram.",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    for name in ("check", "notify", "watch"):
        p = sub.add_parser(name)
        p.add_argument(
            "--filter",
            default=DEFAULT_FILTER,
            help=f"Substring to match bounty title/slug (default: '{DEFAULT_FILTER}').",
        )
        p.add_argument(
            "--all",
            action="store_true",
            help="Disable bounty filter (match all rotations).",
        )
        if name in ("notify", "watch"):
            p.add_argument(
                "--env",
                type=Path,
                default=DEFAULT_ENV_PATH,
                help=f"Path to .env file with TELEGRAM_BOT_TOKEN/TELEGRAM_CHAT_ID (default: {DEFAULT_ENV_PATH}).",
            )
            p.add_argument(
                "--silent",
                action="store_true",
                help="Send Telegram message without sound.",
            )
        if name == "notify":
            p.add_argument(
                "--only-match",
                action="store_true",
                help="Skip sending if no bounty matches --filter.",
            )
        if name == "watch":
            p.add_argument(
                "--interval",
                type=int,
                default=120,
                help="Polling interval in seconds (default: 120).",
            )
    return parser


def main(argv: list[str] | None = None) -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")

    args = build_parser().parse_args(argv)
    filter_query = None if args.all else args.filter

    if args.command == "check":
        bounties = fetch_cetus_bounties()
        _print_bounties(bounties, filter_query)
        return 0

    config = load_telegram_config(args.env)

    if args.command == "notify":
        bounties = fetch_cetus_bounties()
        _print_bounties(bounties, filter_query)
        if args.only_match and filter_query and not bounties.filter_tent_jobs(filter_query):
            print("No matching tent bounty; skipping Telegram notification (--only-match).")
            return 0
        msg = format_bounties_html(bounties, filter_query=filter_query)
        send_telegram_message(config, msg, disable_notification=args.silent)
        print("Telegram notification sent.")
        return 0

    # watch mode: poll worldState and notify once per rotation on match
    last_key: tuple[int, tuple[str, ...]] | None = None
    only_match = not args.all
    print(
        f"Watching Plains of Eidolon bounties every {args.interval}s "
        f"(filter={filter_query or 'ALL'}). Press Ctrl+C to stop."
    )
    try:
        while True:
            try:
                bounties = fetch_cetus_bounties()
                should_send, new_key = _should_notify(
                    bounties, filter_query, only_match, last_key
                )
                if should_send:
                    msg = format_bounties_html(bounties, filter_query=filter_query)
                    send_telegram_message(
                        config, msg, disable_notification=args.silent
                    )
                    last_key = new_key
                    print(
                        f"[{time.strftime('%H:%M:%S')}] Notified Telegram "
                        f"(expiry={bounties.expiry_ms}, matches={len(new_key[1])})."
                    )
            except Exception as exc:
                print(f"[{time.strftime('%H:%M:%S')}] Poll/notify error: {exc}", file=sys.stderr)
            time.sleep(max(10, args.interval))
    except KeyboardInterrupt:
        print("Stopped.")
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
