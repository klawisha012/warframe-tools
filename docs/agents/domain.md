# Domain Docs

How zwarder skills consume repository domain documentation before designing or implementing changes.

## Before exploring, read these

- Root glossary (`GLOSSARY.md`) for canonical subsystem and algorithm terminology.
- System architecture and inline ADR index (`ARCHITECTURE.md`) plus visual blueprint (`docs/architecture/warframe-tools-architecture.excalidraw`).
- Architecture Decision Records under `docs/adr/` touching the target area.

If any optional ADR file is absent, continue silently.

## Layout

Single-context repo:

```text
warframe-tools/
├── ARCHITECTURE.md
├── GLOSSARY.md
├── docs/
│   ├── adr/
│   ├── agents/
│   └── architecture/warframe-tools-architecture.excalidraw
├── crates/
└── apps/
```

## Vocabulary and ADR alignment

- Use domain terms exactly as defined in `GLOSSARY.md` across specs, ticket titles, contracts, and tests.
- Surface any contradiction with an existing ADR explicitly: `Contradicts ADR-NNNN (<topic>); reopening because ...`.
