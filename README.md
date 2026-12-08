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
[releases](https://github.com/choidaruhan/byeoljari/releases). If `~/.cargo/bin`
is not on your `PATH`, install into a directory that is:
`cargo install --path . --root ~/.local`.

## Discovery

`byeol` searches the same skill sources as OpenCode, low to high precedence:

1. `~/.claude/skills`
2. `.claude/skills`, from the filesystem root to the current directory
3. `~/.agents/skills`
4. `.agents/skills`, from the filesystem root to the current directory
5. `~/.config/opencode/skills`
6. `.opencode/skills`, from the filesystem root to the current directory

Later sources win when two sources define the same skill ID. Root-level `*.md`
files and nested `SKILL.md` files (up to six directories deep) are both valid.
Hidden directories, `node_modules`, and symlinked skill directories are skipped
so `byeol hide` never edits a link target.

Override discovery with a path list in `BYEOLJARI_SKILLS` or repeatable
`--root <path>` flags. `byeol status` prints every source it found.

## Usage

```bash
byeol find "refactor 300 line function split simplify" --limit 5
byeol load security-audit      # print the chosen skill body + base dir + files
byeol recommend "review jwt validation logic"   # candidates + gaps, machine-readable
byeol find "review jwt" --root ~/team-skills   # extra or override roots
byeol hide --dry-run   # preview every file that would change
byeol hide             # hide all but the core skills, in every root
byeol show             # restore the full catalog
byeol status           # effective skills, per-root counts, duplicates
byeol eval --set heldout-en   # routing quality
byeol stats                   # local query log summary
```

`find` returns candidates; `load` opens the chosen ID. This works without an
agent-specific skill tool, so the same workflow runs in OpenCode, Claude Code,
Codex, or any agent with a shell:

```text
Before a task, ask yourself: "Is there a skill for this?"
If yes, byeol find "<task in English>" --limit 5, then byeol load <id>. At most 2.
If no match, proceed without a skill.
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
  → byeol discovers OpenCode skill roots and dedupes by ID (later root wins)
  → byeol find scores every effective skill
       tokenize (KO particles, script boundaries, bigrams, alnum splits)
       synonyms (KO ↔ EN; English by token, Korean by longest word prefix)
       IDF + id/name/alias/description weights + length normalization
       coverage by query word (inflections, bigrams, synonyms)
       phrase bonuses, translation demotion
  → top 5 candidates
  → model judges, loads 0-2 with `byeol load <id>` or the host's skill tool
```

| Module | Role |
| --- | --- |
| `src/search.rs` | root discovery, tokenizer, synonyms, IDF scoring, ranking |
| `src/visibility.rs` | multi-root hide/restore, symlink safety, legacy migration |
| `src/eval.rs` | precision@1 / recall@3 / recall@5 |
| `src/main.rs` | CLI |

`byeol hide` adds `disable-model-invocation: true  # byeoljari` to every
definition of a non-core skill in every discovered root. Symlinked `SKILL.md`
files are reported and skipped. Only the advertised list changes; files,
scripts, and IDs stay intact.

## Quality

| set | precision@1 | recall@3 | recall@5 |
| --- | ---: | ---: | ---: |
| development, 38 (tuned) | 86.8% | 100% | 100% |
| held-out Korean, 100 | 30% | 41% | 46% |
| held-out English, 100 | 96% | 100% | 100% |
| dev English, 50 | 96% | 100% | 100% |
| val English, 50 | 96% | 100% | 100% |
| fresh blind English, 50 | 50% | 74% | 74% |
| fresh2 English, 20 — plain | 45% | 70% | 75% |
| fresh2 English, 20 — capability label | 65% | 75% | 90% |
| fresh3 English, 20 — plain | 35% | 55% | 65% |
| fresh3 English, 20 — capability label | 65% | 80% | 90% |
| held-out Korean, 30 | 43.3% | 56.7% | 56.7% |
| held-out English, 30 | 100% | 100% | 100% |

Measured at v0.3.2 on the maintainer's 380-skill library. Five expected skills
in the development set are not installed on that machine, which is why its
precision@1 is 86.8% locally.

End-to-end selection below was measured at v0.1.1; the v0.2.0 search changes
have not been re-judged.

| set | selection accuracy | oracle |
| --- | ---: | ---: |
| fresh blind, 50 | 35/50 (70%) | 37/50 |
| fresh2, 20 (labels) | 17/20 (85%) | 18/20 |
| fresh3, 20 (labels) | 19/20 (95%) | 19/20 |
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
Fields: `ts`, `query`, `results`, `top1`, `top1_score`, `top5`, `scores`.
Nothing leaves the machine. Old log lines without the newer fields still load.

`byeol stats` reports the zero-result rate, average top1 score, top picks,
grouped no-match queries, and recent queries. The JSON payload includes
`zero`, `zeroRate`, `avgTop1Score`, and `misses`.

```bash
byeol stats          # zero-result rate, avg top1 score, top picks, no-match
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
cargo test                                   # 51 tests
cargo run -- status                          # discovered roots and counts
cargo run -- hide --dry-run                  # preview multi-root changes
cargo run -- find "review jwt" --root ~/.agents/skills
cargo run -- load security-audit             # full skill body + supporting files
cargo run -- eval                            # development set
cargo run -- eval --set heldout              # Korean held-out
cargo run -- eval --set heldout-en           # English held-out
cargo run -- eval --set dev-en               # tuning half
cargo run -- eval --set val-en               # sealed half
cargo run -- eval --set fresh-en             # fresh blind set (new phrasings)
cargo run -- eval --set fresh2-en            # capability labels
cargo run -- eval --set fresh2-plain         # same cases without labels
cargo run -- eval --set heldout-ko-30        # same 30 cases, both languages
cargo install --path . --root ~/.local       # install the local build
```

The original JavaScript implementation is kept under `js/` for reference.

## Limitations

- Lexical retrieval. A bad translation produces a bad search; the top-1 numbers
  measure retrieval, not the agent's translation quality.
- Near-duplicate skills (three TDD variants, four design skills) still cause
  ambiguity; the model's judgment covers most of it.
- Explicit `skills` arrays in `opencode.json` and HTTP skill catalogs are not
  discovered automatically. Pass them with `--root` or `BYEOLJARI_SKILLS`.
- Symlinked skill directories are skipped so `byeol hide` never edits a link
  target. Point `--root` at the real directory if needed.
- `npx skills check` reports hidden skills as "modified" because the frontmatter
  flag changes the content hash. Updates still work.
- After `npx skills update -g`, run `byeol hide` again.

## Documentation

- [Architecture](docs/architecture/overview.md) — what is implemented today
- [Roadmap](docs/project/roadmap.md) — M0–M6 and decision gates
- [Rules](docs/rules.md) — invariants, eval hygiene, security boundaries
- [M0 plan](docs/plans/m0-invisible-router/README.md) — current work
- [Universal Skill Engine](docs/design/universal-skill-engine.md) — north star

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for release notes.

## License

MIT
