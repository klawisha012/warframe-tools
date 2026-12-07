# Issue tracker: GitHub

Specs and parallel tickets live as GitHub Issues for `klawisha012/warframe-tools` managed through the `gh` CLI.

## Conventions

- **Verify target repo**: before the first `gh issue create` in a session, run `gh repo view --json nameWithOwner` and confirm it returns `klawisha012/warframe-tools` (not an upstream fork parent).
- **Create an issue**: `gh issue create --title "..." --body "..."` (use a heredoc for multi-line bodies).
- **Link ticket to spec**: `gh issue create --parent <spec-number> ...` or `gh issue edit <spec-number> --add-sub-issue <ticket-number>` (`gh` 2.94+). On older `gh`, post to `repos/klawisha012/warframe-tools/issues/<spec-number>/sub_issues` with `-F sub_issue_id=<ticket-db-id>` (from `gh api repos/klawisha012/warframe-tools/issues/<n> --jq .id`). If sub-issues are disabled, put `Parent: #<spec-number>` at the top of the ticket body.
- **Read / list**: `gh issue view <number> --json number,title,body,comments` and `gh issue list --state open --json number,title,body,comments`.
- **Comment / fallback close**: `gh issue comment <number> --body "..."` and `gh issue close <number>`.

## Publishing via `gh`

1. Verify the target repo with `gh repo view --json nameWithOwner`.
2. Run `gh issue create` for the parent spec and capture `<spec-number>`.
3. Run `gh issue create --parent <spec-number>` for each parallel ticket so every child links back to the spec with zero blocking edges.

## Fetch

Read the spec and every linked child issue with `gh issue view <number> --json number,title,body,comments`.

## Delete after completion

Once all parallel tickets are merged, wired, passing the full test suite, and clean after code review:

> **Warning (irreversible):** Deleting GitHub issues permanently destroys their descriptions, comments, and history with no recovery option.

1. List every child ticket number and the parent spec number to be deleted, warn the user about permanent data loss, and wait for explicit confirmation before executing any delete command.
2. After confirmation, delete each listed child ticket (`gh issue delete <ticket-number>`) and then the parent spec (`gh issue delete <spec-number>`), passing `--yes` only after the user has explicitly confirmed the exact list.
3. If `gh issue delete` fails due to missing repository permissions, close each remaining issue with `gh issue close <number>` and report every undeleted issue number to the user.
