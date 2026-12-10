# First live labels — 2026-12-10

Question this answers: does the 0.7.0 labeling loop produce usable data on real
searches, and what does the first real failure look like?

## Setup

| | |
|---|---|
| Binary | `byeol` 0.7.0, installed from source to `~/.local/bin` |
| Catalog | 3,132 skills (3,085 visible) |
| Log fields | `event_id`, `query_key`, `query_norm` present on new lines |
| Label store | local `labels.jsonl` (not committed) |

## First labels

| Query | Verdict | Issue | Expected | Observed top 1 |
|---|---|---|---|---|
| `write acceptance criteria before we code the feature` | `good` | — | `spec-driven-workflow` | `spec-driven-workflow` (18.0) |
| `review jwt` | `bad` | `retrieval_failure` | `security-and-hardening` | `exploiting-jwt-algorithm-confusion-attack` (11.4) |

For `review jwt`, the expected review/hardening skill is **not in the top 20**.
The top results are JWT attack/implementation skills that match the token `jwt`
but not the review intent. This is a retrieval failure, not a top-5 ranking miss.

`write acceptance criteria...` is a clean success: the top result matches the
intent at 18.0.

## Conflict check

Run in a temporary `XDG_DATA_HOME` so real labels stay clean:

- Two runs of one query, labeled `good` and `bad` → `conflicted: 1`.
- A later `--scope group` label on the same group → `ready: 1, conflicted: 0`.

## Context: rank, not recall

At the same catalog size, `real-en-40` BM25 recall@20 is 97.5%
(`docs/benchmarks/2026-12-09-retrieval.md`). On 2026-12-10 the same set measures
p@1 47.5%, r@3 67.5%, r@5 82.5%. Most eval failures are therefore **top-rank
ordering**, not candidate generation. `review jwt` is the stricter case: the
expected skill is absent from the top 20 entirely.

## Why this matters for 0.8.0

The first live label is a concrete example of a domain-specific query where
generic review/hardening skills lose to token-matching attack skills. Any
retrieval change (field weights, specificity, generic-skill suppression) should
be judged against this case plus the ranked eval failures, not against a single
aggregate score.
