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
argument validation, eval loading, and hook gate decisions.

## Eval Sets

| Set | Purpose |
|---|---|
| `cases` | Development/tuning set |
| `heldout` / `heldout-en` | Korean/English held-out |
| `dev-en` / `val-en` | Tuning half / sealed half |
| `fresh-en`, `fresh2-*`, `fresh3-*` | Blind phrasings and label A/B |
| `heldout-ko-30` / `heldout-en-30` | Same 30 cases in both languages |
| `no-skill` | 100 hard negatives for the prompt gate |
| `real-positive` / `real-negative` | Seed set derived from real prompts |

## Retrieval Eval

```bash
cargo run -- eval --set cases
cargo run -- eval --set heldout-ko-30
cargo run -- eval --set heldout-en-30
```

Metrics are precision@1, recall@3, and recall@5.

## Gate Eval

```bash
cargo run -- eval --set no-skill --gate
cargo run -- eval --set real-negative --gate
cargo run -- eval --set real-positive --gate
```

`--gate` reports how many prompts would inject a recommendation and the skip
reason distribution. It does not measure retrieval quality.

Adoption metrics come from the hook/load logs:

```bash
cargo run -- stats
cargo run -- stats --json
```

`stats` reports `hooks` (total/injected/rate/reasons) and `loads`
(total/afterHook/inTop5). A load counts as `afterHook` when the last hook was
within 10 minutes; `inTop5` means the loaded skill was in that recommendation.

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
