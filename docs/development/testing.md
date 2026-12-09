---
title: Testing and Evaluation
type: guide
status: approved
updated: 2026-12-08
---

# Testing and Evaluation

## Unit and Integration Tests

```bash
cargo test
```

Tests cover search tokenization and ranking, catalog status, CLI
argument validation and eval loading.

## Eval Sets

| Set | Purpose |
|---|---|
| `dev-en` / `val-en` | Tuning half / sealed half |
| `heldout-en` | English held-out (100) |
| `heldout-en-30` | Smaller held-out slice |
| `fresh-en`, `fresh2-*`, `fresh3-*` | Blind phrasings and label A/B |

Korean and negative sets live in `eval/archive/`; the engine rejects non-English
queries, so they are no longer part of the suite.

## Retrieval Eval

```bash
cargo run -- eval --set dev-en
cargo run -- eval --set heldout-en-30
```

Metrics are precision@1, recall@3, and recall@5.

## Labeling and Promotion

Real searches are labeled locally, then promoted into eval sets only when the
group is ready:

```bash
byeol label --list             # unlabeled search groups ready to judge
byeol label --stats            # coverage: ready / unlabeled / conflicted
byeol label <event_id> --verdict good --skills <id>
byeol label --export           # write promotable eval cases to eval/labels-YYYY-MM-DD.json
byeol eval --file eval/fresh4-en.json
```

`labels.jsonl` is append-only, and the unit of analysis is the `query_key`
group; a group with conflicting labels is `conflicted` and never exported
automatically. Labels live locally in `labels.jsonl`; only promoted
`eval/*.json` files are committed.

## Adoption Logs

```bash
cargo run -- stats
cargo run -- stats --json
```

`stats` reports query counts, the zero-result rate, average top1 score, top
picks, and `loads` (how many skills were opened).

Current baseline (2026-12-08):

| Set | p@1 | r@3 | r@5 |
|---|---:|---:|---:|
| `real-en-40` | 72.5% | 95.0% | 97.5% |

## Rules

- Do not edit `heldout-*` to make a result pass.
- Do not copy held-out queries into `dev-en`; create new phrasings.
- Keep `dev-en ∩ heldout-en` empty. A regression test should enforce this.
- Treat `stats`/gate rates as directional until sample sizes grow.

## Adding a Case

1. Add a new object to the appropriate `eval/*.json`.
2. Use `expect: []` only for gate-only sets.
3. Run the relevant eval and record the before/after numbers.
4. Update this page if the baseline changes materially.

## Related Documents

- [Development setup](setup.md)
- [M0 plan](../plans/m0-invisible-router/README.md)
- [Rules](../rules.md)
