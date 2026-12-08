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
- Optional: OpenCode 2.4.5+ for the prompt hook.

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

## OpenCode Adapter

```bash
mkdir -p ~/.config/opencode/plugins
ln -sf "$PWD/adapters/opencode/byeol-skills.js" \
  ~/.config/opencode/plugins/byeol-skills.js
```

The adapter calls `byeol hook` on each prompt and writes a `byeol-skills`
instruction entry. See [the adapter README](../../adapters/opencode/README.md).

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
| Adapter does nothing | `byeol` on `PATH`, plugin symlink, OpenCode log |
| Too many visible skills | Run `byeol hide`, then `byeol status` |
| Hook times out | Check `~/.local/share/byeoljari/opencode-skills.log` |

## Related Documents

- [Testing](testing.md)
- [Architecture overview](../architecture/overview.md)
- [Rules](../rules.md)
