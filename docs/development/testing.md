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

Tests cover search tokenization and ranking, visibility/hide behavior, CLI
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

## Gate Eval

```bash
cargo run -- eval --set no-skill --gate
```

Adoption metrics come from the query and load logs:

```bash
cargo run -- stats
cargo run -- stats --json
```

`stats` reports query counts, the zero-result rate, average top1 score, top
picks, and `loads` (how many skills were opened).

Current baseline (2026-12-08):

| Set | Injected | Target |
|---|---:|---:|
| `no-skill` (100) | 0% | < 5% |
| `real-negative` (20) | 0% | 0% |
| `real-positive` (20) | 55% | ≥ 50% (precision-first) |

## Rules

- Do not edit `heldout-*` to make a result pass.
- Do not copy held-out queries into `cases`; create new phrasings.
- Keep `cases ∩ heldout` empty. A regression test should enforce this.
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
