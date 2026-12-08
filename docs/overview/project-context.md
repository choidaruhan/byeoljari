---
title: Project Context
type: overview
status: approved
updated: 2026-12-08
---

# Project Context

## Purpose

`byeoljari` is a local skill router for coding agents. It hides the always-on
skill catalog, searches it when a task arrives, and lets the agent load only the
skill that fits.

The current milestone (M0) is an **invisible router**: skills live in
`.agents/skills`, a prompt-time hook asks `byeol hook` for candidates, and only
relevant metadata is injected. The longer-term direction is a
[Universal Skill Engine](../design/universal-skill-engine.md).

## Audience

- The maintainer working on the CLI, hook, and adapters.
- Contributors who need to understand current behavior before changing it.
- Future readers who need to know which parts are implemented and which are
  planned.

## Current State (2026-12-08)

| Item | State |
|---|---|
| Version | `byeol` v0.3.2 |
| Language | Rust 2024; `serde`, `serde_json` only |
| Skill library | 380 skills in `~/.agents/skills` |
| Tests | 75 passing |
| M0 Task 1–3 | Implemented (Hit features, `byeol hook`, gate eval) |
| M0 Task 4 | In progress (OpenCode adapter verified; full adapter installed) |
| M0 Task 5 | Not started (Claude Code adapter, load metrics) |

Current routing baseline:

| Set | p@1 | r@5 |
|---|---:|---:|
| `cases` (46) | 89.1% | 100% |
| `heldout-ko-30` | 73.3% | 80.0% |
| `heldout-en-30` | 100% | 100% |
| `fresh3-en` | 65.0% | 90.0% |

Gate baseline: `no-skill` 0/100 injected, `real-negative` 0/20,
`real-positive` 11/20 (precision-first).

## Scope and Constraints

- **Skills first.** MCP, Tool, Plugin, and Extension expansion is later.
- **Rust core.** Host-required adapters may be thin JS or shell shims.
- **Local-first.** Task-time search never blocks on the network.
- **Recommend, don't auto-load.** The model decides whether to load.
- **Held-out sets are frozen.** Tuning happens only in `cases`.
- **No new runtime dependencies** without a recorded decision.

## Related Documents

- [Architecture overview](../architecture/overview.md)
- [Roadmap](../project/roadmap.md)
- [Rules](../rules.md)
- [M0 plan](../plans/m0-invisible-router/README.md)
- [Universal Skill Engine](../design/universal-skill-engine.md)
