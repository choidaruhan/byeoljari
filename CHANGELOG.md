# Changelog

All notable changes to this project. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project uses `0.x`
versions until the CLI stabilizes.

## [0.7.1] - 2026-12-10

No search change. This release makes evaluation results reproducible across catalog versions.

### Added

- `byeol eval --save <path> [--force]` writes a self-contained report with
  `tool.version`, `evaluated_at`, `catalog {skill_count,total,hidden,hash}`,
  `dataset {name,version,status,frozen}`, metrics, and per-case results.
- `catalog_hash` is FNV-1a over length-prefixed visible `id+name+description`,
  sorted by id. `byeol status --json` exposes it.
- `MRR` and `nDCG@5` are added to `eval` output (`--json` and reports).
- `eval/manifest.json` marks sets as `historical`, `working`, `candidate`, or
  `official`. `real-en-40` is historical and frozen.
- `byeol label --export` skips queries already present in an eval set;
  `--include-duplicates` overrides.
- `eval/live-2026-12-10.json` seeds the current-catalog candidate set, and
  `eval/reports/2026-12-10-real-en-40.json` records the historical baseline.

### Changed

- `eval` text output shows the catalog hash and dataset status before metrics.

## [0.7.0] - 2026-12-09

No search change. This release makes real usage labelable and promotable.

### Added

- `byeol label --list|--stats|--sample|--export|--interactive` and
  `byeol label <event_id> --verdict ...`. Labels are append-only JSONL
  (`labels.jsonl`); the unit of analysis is the `query_key` group.
- `queries.jsonl` lines now carry `event_id`, `query_key`, and `query_norm`.
  Old lines without ids still load and group under `legacy`.
- `byeol misses` separates `non-english` rows and flags `legacy` rows.
- `byeol eval --file <path>` evaluates a promoted file without a rebuild.
- `scripts/release-check.sh` asserts the release binary version matches the manifest.

### Changed

- `byeol misses` hides `non-english` rows by default; `--all` shows them.
- A `query_key` group with conflicting event labels is reported as `conflicted`
  and is never exported automatically.

## [0.6.1] - 2026-12-09

Two correctness fixes. No search or judging change.

### Fixed

- `recommend` now writes to `queries.jsonl`. Only `find` did, so `stats` and
  `misses` were blind to the command that actually runs the judge.
- `scripts/byeol-judge-jev` defaults to the Go endpoint
  (`/inference/go/systemone/v1/systemone`) and `jev-1.14`, which is the model Go
  includes. The plain endpoint and `jev-1.13-free` remain available through
  `BYEOL_JEV_URL` and `BYEOL_JEV_MODEL`.

### Added

- Log lines carry a `command` field (`find` or `recommend`). Older lines without
  it still load and are counted as `find` traffic.

## [0.6.0] - 2026-12-09

No search change. This release makes the engine observable, so the next
decision can be made from real traffic instead of synthetic sets.

### Added

- `byeol misses [--json] [--limit N]`: queries that returned nothing
  (`zero-result`) or only weak matches (`low-score`, top1 below 5), deduplicated
  with counts and ready for labelling.
- Judge events are logged by default to `$XDG_DATA_HOME/byeoljari/judge.jsonl`
  when a judge runs. `--judge-log <path>` still overrides the file and
  `BYEOLJARI_NO_LOG=1` disables it. A failed write never fails the command.
- `stats` reports a judge section: total runs, applied, fallback, contradiction
  and median latency.

### Changed

- Judge log lines carry `applied`, `fallback`, `contradiction`, `none`,
  `none_from_candidates`, `candidate_count`, `latency_ms`, `top_result` and
  `top_relevance`, alongside the retrieval pool and final ranking.

### Fixed

- `misses` treats log lines written before the `results` field existed as
  non-misses when they have a `top1`; they were previously counted as
  zero-result.

## [0.5.0] - 2026-12-09

BM25 stays the default path. A judge is an optional second stage you turn on.

### Added

- `byeol recommend --judge`: re-orders the top 20 candidates and reports
  per-candidate capability plus a "nothing fits" probability.
- `--judge-cmd <command>` and `BYEOL_JUDGE_CMD` for any external judge. The
  contract is JSON on stdin, JSON on stdout; `{"order": [...]}` and
  `{"results": [{"id", "capable", "relevance"}]}` are both accepted.
- `--judge-log <path>`: one JSONL line per run with the BM25 pool, the judge's
  verdicts and the final ranking, so a different judge can be compared on the
  same candidates.
- `scripts/byeol-judge-jev`, `scripts/byeol-judge-local` and
  `scripts/install-judge-wrappers.sh` (absolute-path install).
- `eval/real-en-40-broad.json`: labels widened to every skill that covers a task.
- `docs/benchmarks/2026-12-09-judge.md`: conditions, results, biases and the raw
  runs for two datasets.

### Changed

- Judge resolution order: `--judge-cmd`, then `BYEOL_JUDGE_CMD`, then
  `byeol-judge-jev`, then `byeol-judge-local`. An explicit command always wins.
- The judge sees the whole BM25 pool, so a candidate the lexical thresholds
  would drop can still be promoted.

### Reliability

- Judge failure, timeout or bad JSON falls back to BM25 order with exit 0 and
  `"judge": {"applied": false, "error": ...}`; the lexical path never depends on
  the judge.
- Unknown judge ids are dropped, duplicates collapse, missing ids keep their
  BM25 order, and equal relevance keeps BM25 order.
- `none` (the judge's own answer) and `none_from_candidates` (1 - best
  relevance) are reported separately, with `contradiction` when they disagree.

### Performance

- Default recommendation is unchanged: lexical, about 20ms, no process.
- Jev with 20 candidates: median 953ms. Local 2B: median 4.87s.

## [0.4.0] - 2026-12-08

The tool is now an English-only skill search CLI. Everything that changed which
skills a host advertises is gone: that is the host's setting to own.

### Added

- `byeol recommend "<task>"` prints JSON with `recommended`, `missing`, and
  `needs_clarification`, so an agent can see what the catalog does not cover and
  when the top two candidates are too close to choose.
- `byeol status` reports per-root counts, skills that hide themselves, and
  duplicate IDs.
- `eval/real-en-40`: 40 labelled queries taken from the real query log.

### Changed

- `find` and `recommend` reject non-English queries with exit 2 and a one-line
  instruction to translate first. The skill catalog is English, so a Korean
  prompt could only produce a bad match.
- Generic marketing words (`best`, `practices`, `guide`, ...) no longer score.
  `research: documentation framework comparison best practices` used to rank
  `vercel-react-best-practices` first.
- A one-word query can no longer be reported as a strong match.
- `stats --json` drops `hooks` and `loads.afterHook` / `loads.inTop5`; they
  measured a path that no longer exists. `loads.jsonl` records `{ts, id}`.
- `byeol eval` defaults to `dev-en`; the `--heldout` flag is gone.

### Removed

- **`byeol hide` / `byeol show`.** Editing 381 `SKILL.md` files to add a
  frontmatter flag is not this tool's job. Use the host's skill permissions
  instead (`{"action":"skill","resource":"*","effect":"deny"}` in OpenCode).
  Existing markers were removed with `byeol show` before the command was
  deleted.
- **`byeol hook`** and the OpenCode JS adapter. A hook fires on the raw user
  prompt, which is not English, so it cannot work against an English-only
  engine.
- Korean tokenization, the KO→EN synonym table, and Korean coverage handling.
- Korean eval sets, archived under `eval/archive/`.

## [0.3.2] - 2026-12-07

### Added

- `byeol stats` groups zero-result queries by count and exposes them as `misses`
  in `--json` output.
- New development cases for launch planning and squashing commits.

### Changed

- Generic `use` and `using` are stopwords, so `use docker` no longer matches
  `using-agent-skills`.
- Korean launch terms `론칭` and `런칭` expand to launch / go-to-market vocabulary.
- `git-workflow-and-versioning` gets `squash`, `rebase`, and commit-history aliases.

## [0.3.0] - 2026-12-07

### Added

- `byeol load <id>` prints the chosen skill body, base directory, and supporting
  files. It supports `--json` and repeatable `--root`.
- Hidden skills remain loadable by exact ID.
- A portable `find` -> `load` workflow for agents without a native skill tool.

## [0.2.2] - 2026-12-07

### Added

- Query log entries now include `results`, `top1_score`, and top-5 `scores`.
- `byeol stats` reports the zero-result rate and average top-1 score. Old log
  lines without the new fields still load.

## [0.2.1] - 2026-12-07

### Fixed

- Unknown options, missing option values, and invalid `--limit` values now fail
  with exit code 2 instead of being ignored.
- Unknown eval sets list every available set.
- Search and visibility share one frontmatter parser; only a line that is exactly
  `---` closes frontmatter.
- Plain multiline YAML descriptions are folded instead of truncated.

## [0.2.0] - 2026-12-07

### Added

- Multi-root skill discovery in OpenCode precedence order, including `--root`,
  `BYEOLJARI_SKILLS` path lists, flat markdown skills, and nested `SKILL.md`.
- `byeol status` reports per-root counts, duplicates, and effective skill counts.
- `byeol hide` / `byeol show` support `--dry-run` and skip symlinked files.
- Canonical skill IDs from later roots override earlier definitions.

### Fixed

- Capability labels no longer pollute phrase bonuses.
- Synonyms match by word or longest Korean prefix instead of substring.
- Coverage is grouped by query word, so inflections and Hangul bigrams do not
  dilute it.
- English stemming handles doubled consonants and silent `e`.
- `byeol eval` loads the skill library once per run instead of once per case.

## [0.1.1] - 2026-12-06

### Added

- Local query log at `$XDG_DATA_HOME/byeoljari/queries.jsonl`.
- `byeol stats` and `byeol stats --json`.

## [0.1.0] - 2026-12-06

### Added

- Initial release: local skill search, hide/restore, capability labels, aliases,
  and eval sets.
