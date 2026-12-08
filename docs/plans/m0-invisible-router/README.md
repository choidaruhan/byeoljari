---
title: "M0 — Invisible Router"
type: plan
status: approved
updated: 2026-12-08
---

# M0 — Invisible Router

## Objective

Place skills in `.agents/skills`, and inject up to three relevant skill
candidates at prompt time. The user does not need to know which skills exist.

## Status

| Task | State | Document |
|---|---|---|
| 1. `Hit` gate features | Done | [Task 1](task-1-hit-features.md) |
| 2. `byeol hook` + gate | Done | [Task 2](task-2-hook-gate.md) |
| 3. Gate evaluation | Done | [Task 3](task-3-gate-eval.md) |
| 4. OpenCode adapter | Done (verified) | [Task 4](task-4-opencode-adapter.md) |
| 5. Claude adapter + metrics | Not started | [Task 5](task-5-claude-logs.md) |

The V2 OpenCode hook (`session.hook("prompt")` + `instructions.entry`) was
verified on OpenCode 2.4.5. The full adapter is installed and waiting for a
real-session confirmation.

## Scope

### Included

- `byeol hook`: stdin JSON → relevance gate → metadata block or empty output
- `eval/no-skill`, `eval/real-positive`, `eval/real-negative`
- OpenCode adapter (first target)
- Claude Code `UserPromptSubmit` adapter (second target)
- Hook/load logs and minimal metrics

### Excluded

- Remote search, GitHub, auto-install
- SQLite/DB, daemon, HTTP API
- MCP, Tool, Plugin, multi-skill composition
- Auto-load (the model decides)
- Security scanner (M5)

## Success Criteria

| Metric | Target | Current |
|---|---:|---:|
| `no-skill` false injection | < 5% | 0/100 |
| `real-positive` injection | ≥ 50% | 11/20 |
| `real-negative` false injection | 0% | 0/20 |
| Hook p95 (380 skills) | < 100ms | ~60–80ms |
| Existing eval regression | none | `cases` 89.1%, `heldout-ko-30` 73.3% |

## Constraints

- Rust core; OpenCode adapter is a thin JS shim.
- No new runtime dependencies.
- `cargo test` stays green; no new clippy warnings in touched files.
- `BYEOLJARI_NO_LOG=1` suppresses hook/load logs.
- Prompt text is not logged by default; `BYEOLJARI_LOG_PROMPT=1` opts in.
- Hook failures fail closed: no injection, no host breakage.
- Metadata only: `id`, one-line description, `path`, `byeol load <id>`.
- Held-out sets are never tuned.

## Review Focus

- `"안녕?"`, `"고마워"`, `"ㅇㅋ"` → no injection.
- `"코드"`, `"최적화"` → too broad, no injection.
- `"Rust가 뭐야?"`, `"BM25와 벡터 검색의 차이"` → concept question, no injection.
- `"COBOL 배치 프로그램 작성해줘"` → unsupported tech, no injection.
- `"보안 취약점 감사해줘"` → security candidates.
- Hook timeout/error → empty output, exit 0.

## File Structure

| Path | Responsibility |
|---|---|
| `src/hook.rs` | `HookInput`, gate, render, dedupe |
| `src/search.rs` | `MatchField`, `Hit.coverage`, `Hit.best_field` |
| `src/main.rs` | `byeol hook`, `eval --gate`, JSON output |
| `eval/no-skill.json` | 100 hard negatives |
| `adapters/opencode/byeol-skills.js` | OpenCode V2 adapter |
| `adapters/claude/` | Claude Code hook (pending) |
| `docs/architecture/overview.md` | Architecture update |

## Decisions (2026-12-08)

- OpenCode is the first adapter; Claude Code is second. Core stays
  host-agnostic.
- Recommendation payload includes `path` and `byeol load <id>` so any agent can
  resolve a hidden skill.
- `HookInput` carries `visible_skills`, `loaded_skills`,
  `recommended_skills`, and `recent`.
- Active defaults to the full library; `archive` is opt-in.
- Prompt logging is opt-in; metrics are always local.
- Dedupe: skip visible, loaded, and recently recommended skills.
- Universal means the same contract with Level A/B/C automation, not identical
  behavior on every host.

## Completion

When Tasks 4–5 are done:

1. Update [Architecture overview](../../architecture/overview.md) with the hook
   and adapter.
2. Update the [Roadmap](../../project/roadmap.md) M0 state.
3. Record the final gate and adoption numbers here.
4. Run `cargo test`, `cargo clippy --all-targets`, and the gate evals.

## Do Not

- Add remote search or auto-install to M0.
- Inject skill bodies from the hook.
- Weaken `no-skill` cases to hit a target.
- Tune on `heldout-*`.

## Related Documents

- [Architecture overview](../../architecture/overview.md)
- [Universal Skill Engine](../../design/universal-skill-engine.md)
- [Rules](../../rules.md)
- [Plan index](../README.md)
