# Retrieval benchmark — 2026-12-09

Question this answers: should a dense retriever join BM25 as a second candidate
generator, or is BM25 enough?

Short answer: **BM25 is enough at this scale.** A dense index is built, measured
and kept as an option, but not wired into the default path.

## Setup

| | |
|---|---|
| Library | 3,130 skills with a description (3,133 total) |
| Fields embedded | `name + description`, the same text BM25 indexes |
| Index A | `bge-m3` via Ollama, local, 1024d, built in **99s** (32ms/skill), 29MB |
| Index B | `qwen3-embedding-8b` via OpenCode Go, 1024d (Matryoshka cut), built in **229s** (73ms/skill), 29MB |
| Query embedding | A: local Ollama ~15ms; B: one HTTPS round trip ~500-900ms |
| Budgets compared | 20 and 50 candidates, **held constant per method** |
| Fusion | Reciprocal Rank Fusion, k=60 |

Dense is never run while labelling. BM25@50 is used only as a filter to decide
which cases count as recall-hard.

## Full sets (same budget, so a bigger pool cannot flatter a method)

### real-en-40 (broad labels), n=40

| budget | BM25 | Dense (bge-m3) | RRF |
|---:|---:|---:|---:|
| 20 | **97.5%** | 95.0% | 97.5% |
| 50 | 100% | 100% | 100% |

### blind-16 (strict labels), n=16

| budget | BM25 | Dense (bge-m3) | RRF |
|---:|---:|---:|---:|
| 20 | 93.8% | **100%** | **100%** |
| 50 | 100% | 100% | 100% |

`qwen3-embedding-8b` matches `bge-m3` on both sets and only changes RRF@20 on
real-en-40 (97.5% → 100%), which is one case.

## Recall-hard attempt

30 task sentences were written by hand against 30 randomly sampled skills, using
deliberately different vocabulary from the description, then filtered by BM25@50.

| | count |
|---|---:|
| written | 30 |
| BM25 found the label in top-50 | **29** |
| survived as recall-hard | **1** |

The 29 hits were usually at rank 1–5. Paraphrase is not what breaks BM25 here;
its stemming, IDF and description matching already absorb it.

The single survivor:

```
query: our security team ignores most of the pager noise, how do we cut it down
label: implementing-alert-fatigue-reduction
BM25@50:  absent
bge-m3:   label at rank 3; top-1 is performing-false-positive-reduction-in-siem, also valid
qwen3:    label at rank 20
```

So dense can recover a case BM25 misses entirely — roughly **1 in 30** of
deliberately adversarial paraphrases, and 0 in 56 of the ordinary sets.

## Latency, measured honestly

| path | time |
|---|---:|
| `byeol find` as a subprocess | ~530ms |
| BM25 inside the process | ~20ms |
| Dense query (embed + top-50 over 3,130 vectors) | 31ms local / 532–919ms via Go |

The 530ms is process start plus loading every `SKILL.md`, not search. Comparing
it to 31ms would be wrong.

## Decision

- No dense integration. The measured gain is 1 case in 86 queries, and the
  index adds a 29MB artifact plus an embedding dependency.
- If a selective fallback is ever wanted, the trigger should be "BM25 top-1
  score below threshold", not "always run dense" — but nothing in these numbers
  shows it firing often enough to justify the code.
- What would change the decision: a library several times larger, a query set
  where BM25@50 misses a meaningful share, or a language mix BM25 cannot tokenise.

## Reproduce

```bash
python3 build_index.py            # bge-m3 via Ollama  -> index.json
python3 build_index_go.py         # qwen3 via Go       -> index_go.json
python3 compare.py index.json ollama
python3 compare.py index_go.json go
python3 build_recall_hard.py      # writes recall_hard.json
```

The index files are build artifacts and are not committed.
