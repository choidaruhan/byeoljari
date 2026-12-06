# 별자리 (byeoljari)

> 흩어진 스킬(별)을 이어, 지금 작업에 필요한 별을 찾습니다.

A local skill router for coding agents, written in Rust. It hides the full skill
catalog from the prompt, searches it when a task arrives, and lets the model
load only the skill that actually fits.

- **99% fewer always-on tokens.** 380 skill descriptions ≈ 40,200 tokens → 6 core skills ≈ 780.
- **~20 ms per search.** Native binary, no model, no network.
- **Load, don't list.** Hidden skills stay installed and loadable by ID.
- **AI judges.** The router returns up to five candidates; the model picks 0–2.

## Install

```bash
cargo install --path .
byeol status
```

The skill library is read from `~/.agents/skills` (override with `BYEOLJARI_SKILLS`).

## Usage

```bash
byeol find "refactor 300 line function split simplify" --limit 5
byeol hide          # hide all but the core skills
byeol show          # restore the full catalog
byeol status        # counts and core list
byeol eval --set heldout-en   # routing quality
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

Held-out sets contain colloquial Korean, translated only for the English set.
Nothing in them was used to tune the scorer.

| set | precision@1 | recall@3 | recall@5 |
| --- | ---: | ---: | ---: |
| development, 36 (tuned) | 91.7% | 100% | 100% |
| held-out Korean, 100 — BM25 | 25% | 35% | 39% |
| held-out English, 100 — before aliases | 76% | 86% | 91% |
| dev English, 50 — with aliases | 94% | 100% | 100% |
| val English, 50 — with aliases | 92% | 100% | 100% |
| **fresh blind English, 50** | **48%** | **74%** | **74%** |

End-to-end (blind, fresh 50): top-5 candidates given to a fresh model with no
expected answers.

| metric | value |
| --- | ---: |
| selection accuracy | **35/50 (70%)** |
| oracle (a correct skill was in top-5) | 37/50 |
| picked correctly when a correct skill was available | 35/37 (94.6%) |

The dev/val numbers were optimistic: the alias table was written after
inspecting the first 100 held-out failures, so those halves share the tuning
distribution. The fresh set was written with new phrasings and measured once;
**74% recall@5 is the honest generalisation number**. The 13 retrieval misses are
mostly intent vocabulary (`flaky`, `500 only in production`, `focus ring`,
`rate limits`, `jwt`, `threat model`) that appears in no skill description.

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
