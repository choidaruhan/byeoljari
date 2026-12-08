---
title: "M0 Task 5: Claude adapter and metrics"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 5: Claude Code adapter + 로그/지표

**Files:**
- Create: `adapters/claude/README.md`
- Create: `adapters/claude/settings.example.json`
- Modify: `src/hook.rs` (hook 로그)
- Modify: `src/main.rs` (`run_load` 로그, `stats` 최소 필드)

**Interfaces:**
- `hook.jsonl`: `{ts, agent, query_hash, query_len, inject, reason, top5, scores, coverage}`
- `loads.jsonl`: `{ts, id, in_top5, session_id}`
- `last_hook.json`: `{ts, session_id, top5}` (세션 단위 덮어쓰기)
- `stats --json`에 `hooks`와 `loads` 블록 추가.

- [ ] **Step 1: Claude Code hook 설정 예시 작성**

```json
{
  "hooks": {
    "UserPromptSubmit": [
      {
        "hooks": [
          { "type": "command", "command": "byeol hook --agent claude" }
        ]
      }
    ]
  }
}
```

`README.md`에:
- `~/.claude/settings.json`에 병합
- Claude Code는 stdout을 컨텍스트에 추가
- `byeol`이 PATH에 있어야 함
- JSON이 아닌 raw prompt도 처리됨

- [ ] **Step 2: hook 로그 구현**

`log_hook(input, decision)`:
- `BYEOLJARI_NO_LOG=1`이면 skip.
- `query_hash`는 간단한 FNV-1a 또는 SHA-256 대신 `std::collections::hash_map::DefaultHasher` 사용. (보안 목적 아님, 상관용)
- `BYEOLJARI_LOG_PROMPT=1`이면 `query` 원문도 기록.
- `top5`/`scores`/`coverage` 기록.

- [ ] **Step 3: load 로그 + `last_hook` 상관**

`log_load(id, session_id)`:
- `last_hook.json`을 읽어 `now - ts <= 600`이고 session이 일치(또는 last session 없음)하면 `in_top5` 계산.
- `loads.jsonl`에 append.
- `run_load` 성공 직후 호출.

- [ ] **Step 4: `stats`에 최소 지표 추가**

`run_stats --json`:
```json
{
  "hooks": { "total": 100, "injected": 42, "rate": 0.42 },
  "loads": { "total": 30, "in_top5": 21, "after_hook": 18 }
}
```

텍스트 출력:
```text
hooks: 100 (42 injected, 42.0%)
loads: 30 (21 in last top5, 18 after hook)
```

- [ ] **Step 5: 테스트**

- `log_hook_entry` 형태 테스트.
- `load` 상관: `last_hook`이 10분 이내면 `in_top5` true, 오래되면 false.
- `BYEOLJARI_NO_LOG`는 환경 변수 테스트가 어려우므로 수동 확인.

- [ ] **Step 6: E2E 측정**

```bash
cargo run -- eval --set no-skill --gate
cargo run -- eval --set cases --gate
cargo run -- stats
```

- [ ] **Step 7: Commit**

```bash
git add adapters/claude src/hook.rs src/main.rs
git commit -m "feat(adapter): add Claude Code hook and hook/load metrics"
```

---

