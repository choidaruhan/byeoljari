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

## Quality

`byeol eval` on 36 Korean/English cases:

| metric | value |
| --- | ---: |
| precision@1 | 91.7% |
| recall@3 | 100% |
| recall@5 | 100% |

The eval set is tuned, so treat precision@1 as an upper bound. A held-out,
colloquial set is the next milestone.

## Development

```bash
cargo test           # 13 tests (search + visibility)
cargo run -- eval    # routing quality
```

The original JavaScript implementation is kept under `js/` for reference.

## Limitations

- Lexical retrieval, not embeddings. Colloquial paraphrases ("코드가 자꾸 터져요")
  can miss; the next step is a local multilingual embedding rerank.
- `npx skills check` reports hidden skills as "modified" because the frontmatter
  flag changes the content hash. Updates still work.
- After `npx skills update -g`, run `byeol hide` again.

## License

MIT
