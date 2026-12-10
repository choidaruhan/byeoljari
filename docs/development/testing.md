---
title: Testing and Evaluation
type: guide
status: approved
updated: 2026-12-10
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

Metrics are precision@1, recall@3, recall@5, MRR, and nDCG@5.

## Reports

`eval --save` writes a self-contained report that pins the catalog it measured:

```bash
cargo run -- eval --set real-en-40 --save eval/reports/2026-12-10-real-en-40.json --force
cargo run -- eval --set real-en-40 --save /tmp/byeol-report.json   # scratch copy
```

A report contains `tool.version`, `evaluated_at`, `catalog {skill_count,total,hidden,hash}`,
`dataset {name,version,status,frozen}`, metrics, and per-case results. Every report
records the catalog hash, so two reports are comparable only when their hashes match
**and** no hidden skill changed. The catalog hash covers the visible catalog only;
hidden skills still affect BM25 `df`/IDF and are not captured, so a separate
`scoring_hash` is tracked for 0.7.2. `byeol status --json` exposes the current hash. A hash
mismatch means the catalog changed, not that the query set is wrong.

`eval/manifest.json` classifies each set:

| Status | Meaning |
|---|---|
| `historical` | Frozen baseline from an earlier catalog; never edited or tuned against |
| `working` | Dev/validation sets used for tuning |
| `candidate` | New real-usage cases, not yet promoted or compared |
| `official` | Promoted set used for release claims |
| `unknown` | Not in the manifest (typo, `--file` stem, broken manifest); report shows `status: unknown`, not a silent default |

Only historical and official baselines are committed to `eval/reports/`. Candidate
reports stay local until a human promotes the set.

## Labeling

Real searches are labeled locally, then promoted into eval sets only when the
group is ready:

```bash
byeol label --list             # unlabeled search groups ready to judge
byeol label --stats            # coverage: ready / unlabeled / conflicted
byeol label <event_id> --verdict good --skills <id>
byeol label --export           # write promotable eval cases to eval/labels-YYYY-MM-DD.json
byeol label --export --include-duplicates   # keep queries already covered by an eval set
byeol eval --file eval/live-2026-12-10.json
```

`labels.jsonl` is append-only, and the unit of analysis is the `query_key`
group; a group with conflicting labels is `conflicted` and never exported
automatically. Export dedupes normalized queries against the embedded eval sets
**and** `eval/*.json` in the current working directory, so labeling and export
must run from the repo root. Labels live locally in `labels.jsonl`; only
promoted `eval/*.json` files are committed.

## Promotion Checklist

A candidate set becomes official only after a human checks all of:

- At least 30 unique query groups.
- `conflicted: 0` in `byeol label --stats`.
- `invalid_labels: 0`.
- No duplicate query across eval sets (`byeol label --export` skips them; check manually).
- Every `expected` skill ID is installed in the target catalog.
- A saved report with the catalog hash for the run being promoted.
- Explicit human review of the cases and the numbers.

The tool never promotes a set automatically, and a passing eval is not approval.

## Adoption Logs

```bash
cargo run -- stats
cargo run -- stats --json
```

`stats` reports query counts, the zero-result rate, average top1 score, top
picks, and `loads` (how many skills were opened).

Current baseline (2026-12-10, 3,132 skills):

| Set | p@1 | r@3 | r@5 |
|---|---:|---:|---:|
| `real-en-40` | 47.5% | 67.5% | 82.5% |
| `heldout-en-30` | 80.0% | — | 96.7% |
| `fresh3-en` | 40.0% | — | 70.0% |
| `dev-en` | 74.0% | — | 94.0% |

The 2026-12-08 baseline measured `real-en-40` at 72.5 / 95.0 / 97.5 on a
**380-skill** catalog. Do not compare numbers across catalog sizes; record the
skill count with every measurement. At 3,132 skills, BM25 recall@20 on the same
set is 97.5% (see `docs/benchmarks/2026-12-09-retrieval.md`), so the drop is
concentrated in top-rank ordering, not candidate recall.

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
