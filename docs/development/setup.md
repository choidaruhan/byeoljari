---
title: Development Setup
type: guide
status: approved
updated: 2026-12-08
---

# Development Setup

## Prerequisites

- Rust stable with edition 2024 support.
- `cargo` on `PATH`.
- Optional: `npx skills` for installing a skill library.
- Optional: any agent with a shell (the CLI is the product surface).

## Build and Test

```bash
cargo test
cargo run -- status
```

`cargo run -- status` prints discovered skill roots, effective skill counts,
hidden skills, duplicates, and unmanaged sources.

## Install the CLI

```bash
cargo install --path . --root ~/.local
```

Ensure `~/.local/bin` is on `PATH`, then verify:

```bash
byeol version
printf '{"prompt":"안녕?"}' | byeol hook --json
```

The second command should return `"inject": false`.

## Skill Library

Skills are discovered from the OpenCode-compatible roots, primarily
`~/.agents/skills`. To hide non-core skills after installing or updating:

```bash
byeol hide --dry-run
byeol hide
byeol status
```

`byeol hide` edits `SKILL.md` frontmatter. Symlinked skill files are skipped by
design.

## Evaluation

```bash
cargo run -- eval --set cases
cargo run -- eval --set no-skill --gate
cargo run -- eval --set real-positive --gate
```

See [Testing](testing.md) for the set list and current numbers.

## Troubleshooting

| Symptom | Check |
|---|---|
| `byeol: unknown command "hook"` | Install the current build, not an older binary |
| Too many visible skills | Run `byeol hide`, then `byeol status` |

## Related Documents

- [Testing](testing.md)
- [Architecture overview](../architecture/overview.md)
- [Rules](../rules.md)
