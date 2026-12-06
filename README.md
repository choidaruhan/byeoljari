# 별자리 (byeoljari)

> 흩어진 스킬(별)을 이어, 지금 작업에 필요한 별을 찾습니다.

A local skill router for coding agents, written in Rust. It hides the full skill
catalog from the prompt, searches it when a task arrives, and lets the model load
only the skill that actually fits.

- **99% fewer always-on tokens.** 380 skill descriptions ≈ 40,200 tokens → 6 core skills ≈ 780.
- **Local and deterministic.** Korean/English tokenization and scoring; no API calls.
- **Fast.** Single native binary, no runtime.
- **Load, don't list.** Hidden skills stay installed and loadable by ID.
- **AI judges.** The router returns up to five candidates; the model picks 0–2.

## Install

```bash
cargo install --path .
byeol status
```

Or build and copy the binary yourself:

```bash
cargo build --release
cp target/release/byeol ~/.local/bin/byeol
```

The skill library is read from `~/.agents/skills` (override with `BYEOLJARI_SKILLS`).

## Usage

```bash
byeol find "결제 실패 버그 원인"        # search
byeol find "landing page hero" --json  # machine-readable
byeol hide                             # hide all but the core skills
byeol show                             # restore the full catalog
byeol status                           # counts and core list
byeol eval --verbose                   # routing quality
```

## How it works

```
user task
  → global AGENTS.md asks for skill-router on non-trivial work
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

## Retrieval modes

| Mode | Env | Behavior |
| --- | --- | --- |
| off (default) | — | BM25 only (~10 ms) |
| auto | `BYEOLJARI_EMBED=auto` | BM25 fast path, embeddings only when the top BM25 score is weak |
| always | `BYEOLJARI_EMBED=always` | always fuse BM25 + embeddings |

Embedding models (local, ONNX): `multilingual-e5-small` (default, ~120 MB) or
`BYEOLJARI_EMBED_MODEL=mpnet` (multilingual mpnet, better quality, ~1 s cold start).
The index is cached under `~/.cache/byeoljari/`.

## Quality

Two evaluation sets:

| set | what it is | precision@1 | recall@3 | recall@5 |
| --- | --- | ---: | ---: | ---: |
| `eval/cases.json` (36) | development cases, tuned | 91.7% | 100% | 100% |
| `eval/heldout.json` (100) | colloquial Korean, never tuned on — BM25 | 25% | 35% | 39% |
| held-out, auto hybrid (e5-small) | | 30% | 47% | 54% |
| held-out, always hybrid (mpnet) | | 34% | 56% | 64% |

The 91.7% is an upper bound: it is measured on the cases used to tune the
scorer. The held-out set is the honest number. Local embeddings improve
held-out recall@5 from 39% to 54–64%.

### The English-query contract (best result)

Skill descriptions are English. When the agent translates the task into
English keywords before searching (`code keeps crashing debugging failure`),
BM25 alone wins. Same 30 cases (3 per domain, never tuned on):

| query language | precision@1 | recall@3 | recall@5 |
| --- | ---: | ---: | ---: |
| Korean prose, BM25 (100) | 25.0% | 35.0% | 39.0% |
| Korean prose, hybrid mpnet (100) | 34.0% | 56.0% | 64.0% |
| **English keywords, BM25 (100)** | **74.0%** | **84.0%** | **89.0%** |
| English keywords, auto hybrid (100) | 75.0% | 86.0% | 90.0% |

English keywords clear the 85% target on 100 held-out cases. Hybrid adds only
one point of recall@5 at the cost of a ~1 s model start on the queries it
touches, so BM25 is the default; embeddings remain opt-in for raw Korean input.
This is the recommended usage: translate in the agent loop, search in English.

Remaining ideas: drop the embedding dependency entirely (simpler build, no
1 GB model) or keep it as the Korean fallback.

Remaining ideas: expand the English held-out set from 30 to 100, then decide
whether to keep embeddings (useful for raw Korean input) or drop the 1 GB
model dependency.

## Development

```bash
cargo test                       # 14 tests (search, visibility, YAML parsing)
cargo run -- eval                # development set
cargo run -- eval --heldout      # honest held-out set
BYEOLJARI_EMBED=always cargo run -- eval --heldout   # hybrid
```

The original JavaScript implementation is kept under `js/` for reference.

### macOS build note

ONNX Runtime's CoreML objects reference `___isPlatformVersionAtLeast`, which is
missing when Rust links with `-nodefaultlibs`. `build.rs` links the clang
runtime (`libclang_rt.osx.a`) to resolve it; no RUSTFLAGS are needed.

## Limitations

- Lexical retrieval, not embeddings. Colloquial paraphrases ("코드가 자꾸 터져요")
  can miss; the next step is a local multilingual embedding rerank.
- `npx skills check` reports hidden skills as "modified" because the frontmatter
  flag changes the content hash. Updates still work.
- After `npx skills update -g`, run `byeol hide` again.

## License

MIT
