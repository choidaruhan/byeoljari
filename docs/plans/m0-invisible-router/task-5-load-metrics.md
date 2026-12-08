---
title: "M0 Task 5: Load and adoption metrics"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 5: Load and adoption metrics

> **Scope change (2026-12-08):** the Claude Code adapter is deferred. M0 targets
> OpenCode only. This task records whether a recommended skill was actually
> loaded.

**Files:**
- Modify: `src/hook.rs` (hook log)
- Modify: `src/main.rs` (`run_load` log, `stats` fields)

**Interfaces:**
- `hook.jsonl`: `{ts, agent, query_hash, query_len, inject, reason, top5, scores, coverage}`
- `loads.jsonl`: `{ts, id, in_top5, session_id}`
- `last_hook.json`: `{ts, session_id, top5}` (per-session overwrite)
- `stats --json` adds `hooks` and `loads` blocks.

- [ ] **Step 1: Hook log**

`log_hook(input, decision)`:
- Skip when `BYEOLJARI_NO_LOG=1`.
- Hash the query with `DefaultHasher` for correlation, not security.
- Include the raw query only when `BYEOLJARI_LOG_PROMPT=1`.
- Record `top5`, `scores`, `coverage`, `inject`, and `reason`.

- [ ] **Step 2: Load log and `last_hook` correlation**

`log_load(id, session_id)`:
- Read `last_hook.json`.
- Treat the load as `in_top5` when `now - ts <= 600` and the session matches
  (or the last session is absent).
- Append to `loads.jsonl`.
- Call it immediately after a successful `run_load`.

- [ ] **Step 3: Minimal `stats` fields**

`run_stats --json`:

```json
{
  "hooks": { "total": 100, "injected": 42, "rate": 0.42 },
  "loads": { "total": 30, "in_top5": 21, "after_hook": 18 }
}
```

Text output:

```text
hooks: 100 (42 injected, 42.0%)
loads: 30 (21 in last top5, 18 after hook)
```

- [ ] **Step 4: Tests**

- `log_hook_entry` shape.
- `load` correlation: recent `last_hook` → `in_top5` true; stale → false.
- `BYEOLJARI_NO_LOG` is verified manually because it mutates process env.

- [ ] **Step 5: E2E measurement**

```bash
cargo run -- eval --set no-skill --gate
cargo run -- eval --set real-positive --gate
cargo run -- stats
```

- [ ] **Step 6: Commit**

```bash
git add src/hook.rs src/main.rs
git commit -m "feat(stats): log hook decisions and skill loads"
```

## Related Documents

- [M0 plan](./README.md)
- [Testing](../../development/testing.md)
- [Rules](../../rules.md)
