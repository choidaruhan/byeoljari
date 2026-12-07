# Changelog

All notable changes to this project. The format is based on
[Keep a Changelog](https://keepachangelog.com/), and this project uses `0.x`
versions until the CLI stabilizes.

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
