# 별자리 (byeoljari)

> 흩어진 스킬(별)을 이어, 지금 작업에 필요한 별을 찾습니다.

[![crates.io](https://img.shields.io/crates/v/byeoljari.svg)](https://crates.io/crates/byeoljari)
[![ci](https://github.com/choidaruhan/byeoljari/actions/workflows/ci.yml/badge.svg)](https://github.com/choidaruhan/byeoljari/actions/workflows/ci.yml)

A local skill router for coding agents, written in Rust. It hides the full skill
catalog from the prompt, searches it when a task arrives, and lets the model
load only the skill that actually fits.

- **99% fewer always-on tokens.** 380 skill descriptions ≈ 40,200 tokens → 6 core skills ≈ 780.
- **~20 ms per search.** Native binary, no model, no network.
- **Load, don't list.** Hidden skills stay installed and loadable by ID.
- **AI judges.** The router returns up to five candidates; the model picks 0–2.

## Install

```bash
cargo install byeoljari
byeol status
```

From source: `cargo install --path .`, or download a platform archive from
[releases](https://github.com/choidaruhan/byeoljari/releases).

The skill library is read from `~/.agents/skills` (override with `BYEOLJARI_SKILLS`).

## Usage

```bash
byeol find "refactor 300 line function split simplify" --limit 5
byeol hide          # hide all but the core skills
byeol show          # restore the full catalog
byeol status        # counts and core list
byeol eval --set heldout-en   # routing quality
byeol stats                   # local query log summary
```

**Search in English keywords.** The skill descriptions are English, so the
agent translates the task before searching:

| Task | Query |
| --- | --- |
| 코드가 자꾸 터져요 | `code keeps crashing debugging failure` |
| 함수가 300줄이에요 쪼개줘 | `refactor 300 line function split simplify` |
| 다크모드 색이 이상해요 | `dark mode colors wrong theme contrast` |

## How it works

```
user task
  → skill-router asks for an English keyword query
  → byeol find scores every installed skill
       tokenize (KO particles, script boundaries, bigrams, alnum splits)
       synonyms (KO ↔ EN), intent words weighted higher
       IDF + id/name/description weights + length normalization
       coverage + phrase bonuses, translation demotion
  → top 5 candidates
  → model judges, loads 0-2 with the skill tool
```

| Module | Role |
| --- | --- |
| `src/search.rs` | tokenizer, synonyms, IDF scoring, ranking |
| `src/visibility.rs` | hide/restore frontmatter flags, legacy migration |
| `src/eval.rs` | precision@1 / recall@3 / recall@5 |
| `src/main.rs` | CLI |

Hiding adds `disable-model-invocation: true  # byeoljari` to each `SKILL.md`.
Only the advertised list changes; files, scripts, and IDs stay intact.

## Quality

| set | precision@1 | recall@3 | recall@5 |
| --- | ---: | ---: | ---: |
| development, 36 (tuned) | 91.7% | 100% | 100% |
| held-out Korean, 100 — BM25 | 25% | 35% | 39% |
| held-out English, 100 — before aliases | 76% | 86% | 91% |
| dev English, 50 — with aliases | 94% | 100% | 100% |
| val English, 50 — with aliases | 92% | 100% | 100% |
| fresh blind English, 50 | 48% | 74% | 74% |
| fresh2 English, 20 — plain | 45% | 70% | 70% |
| fresh2 English, 20 — capability label | 65% | 75% | 90% |
| fresh3 English, 20 — plain | 30% | 55% | 70% |
| **fresh3 English, 20 — capability label** | **65%** | **85%** | **95%** |

End-to-end (blind: top-5 given to a fresh model with no expected answers).

| set | selection accuracy | oracle |
| --- | ---: | ---: |
| fresh blind, 50 | 35/50 (70%) | 37/50 |
| fresh2, 20 (labels) | 17/20 (85%) | 18/20 |
| **fresh3, 20 (labels)** | **19/20 (95%)** | 19/20 |
| fresh2 + fresh3, 40 | 36/40 (90%) | 37/40 |

fresh3 was written after the label work and measured once, without tuning. It is
the current unbiased number; the only miss is a retrieval gap (`trial to paid
conversion` → `cro`/`paywalls` were not in the top 5). The model picked
correctly in 19/19 cases where a correct skill was available.

Caveats: 20 cases give roughly a ±10% confidence interval, and the dev/val rows
are optimistic because aliases were written after inspecting seen failures.

## Capability labels

Skill descriptions are English and miss colloquial intent (`flaky`, `focus
ring`, `jwt`). The agent prepends a capability label:

```
byeol find "security: review jwt validation logic"
byeol find "accessibility: focus ring is invisible"
byeol find "debugging: flaky test fails one in ten runs"
```

Labels: `debugging`, `security`, `accessibility`, `design`, `animation`,
`documents`, `research`, `marketing`, `science`, `browser`, `planning`,
`refactor`, `review`, `performance`, `data`, `architecture`, `skill`.

The label is a **soft prior** (weight 0.6): a specific keyword in the task can
still outrank it. On the same 20 cases: plain queries 70% recall@5, labelled
queries 90%, and end-to-end 85%.

## Logging

`byeol find` appends one JSON line per query to
`$XDG_DATA_HOME/byeoljari/queries.jsonl` (default `~/.local/share/byeoljari/`).
Fields: `ts`, `query`, `top1`, `top5`. Nothing leaves the machine.

```bash
byeol stats          # counts, top picks, recent queries
byeol stats --json
```

Disable with `BYEOLJARI_NO_LOG=1`; redirect with `XDG_DATA_HOME`.

## Aliases

Skill descriptions are vendor copy and miss common vocabulary. `aliases/default.json`
maps a skill id to extra capability terms (`reddit` → `last30days`, `memory leak`
→ `diagnosing-bugs`, `bypass` → `security-audit`). Aliases are indexed with a
weight between the name and the description.

```jsonc
// ~/.config/byeoljari/aliases.json adds to the bundled defaults
{ "my-skill": ["internal-tool", "billing-service"] }
```

Disable them for an A/B run with `BYEOLJARI_NO_ALIASES=1`.

## Development

```bash
cargo test                                   # 14 tests
cargo run -- eval                            # development set
cargo run -- eval --set heldout              # Korean held-out
cargo run -- eval --set heldout-en           # English held-out
cargo run -- eval --set dev-en               # tuning half
cargo run -- eval --set val-en               # sealed half
cargo run -- eval --set fresh-en             # fresh blind set (new phrasings)
cargo run -- eval --set fresh2-en            # capability labels
cargo run -- eval --set fresh2-plain         # same cases without labels
cargo run -- eval --set heldout-ko-30        # same 30 cases, both languages
```

The original JavaScript implementation is kept under `js/` for reference.

## Limitations

- Lexical retrieval. A bad translation produces a bad search; the 74% top-1
  number measures retrieval, not the agent's translation quality.
- Near-duplicate skills (three TDD variants, four design skills) still cause
  ambiguity; the model's judgment covers most of it.
- `npx skills check` reports hidden skills as "modified" because the frontmatter
  flag changes the content hash. Updates still work.
- After `npx skills update -g`, run `byeol hide` again.

## License

MIT
