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
byeol status
```

`status` should report the core skills as the only visible ones.

## Skill Library

Skills are discovered from the OpenCode-compatible roots, primarily
`~/.agents/skills`. The host decides which of them appear in the prompt; see
"Turning the catalog off" in the README for the OpenCode setting.

`byeol status` reports how many skills each root contributes, which skills hide
themselves, and any duplicate IDs.

## Evaluation

```bash
cargo run -- eval --set dev-en
cargo run -- eval --set real-en-40
```

See [Testing](testing.md) for the set list and current numbers.

## Troubleshooting

| Symptom | Check |
|---|---|
| Too many visible skills | Check the host's skill permissions, then `byeol status` |

## Related Documents

- [Testing](testing.md)
- [Architecture overview](../architecture/overview.md)
- [Rules](../rules.md)
