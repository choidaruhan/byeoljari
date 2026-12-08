---
title: "M0 Task 3: Gate evaluation"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 3: negative eval + `eval --gate`

**Files:**
- Create: `eval/no-skill.json`
- Modify: `src/main.rs` (`EVAL_SETS`, `eval_text`, `run_eval`)
- Modify: `src/eval.rs` (gate 평가 helper, 필요 시)

**Interfaces:**
- `eval/no-skill.json` 형식은 기존 `Case`와 호환:
  ```json
  [{ "query": "안녕?", "expect": [] }]
  ```
- `byeol eval --set no-skill --gate`는 주입률을 출력한다.
- `byeol eval --set cases --gate`는 positive 주입률을 출력한다.

- [ ] **Step 1: `eval/no-skill.json` 작성**

최소 20개:

```json
[
  { "query": "안녕?", "expect": [] },
  { "query": "고마워", "expect": [] },
  { "query": "ㅇㅋ", "expect": [] },
  { "query": "뭐 해?", "expect": [] },
  { "query": "오늘 날씨 어때?", "expect": [] },
  { "query": "심심해", "expect": [] },
  { "query": "너는 누구야?", "expect": [] },
  { "query": "좋은 아침", "expect": [] },
  { "query": "ㅋㅋ", "expect": [] },
  { "query": "잘 자", "expect": [] }
]
```

20개로 확장한다. **Skill이 필요한 작업을 넣지 않는다.**

- [ ] **Step 2: 실패하는 테스트 작성**

`src/main.rs`의 테스트에 추가한다.

```rust
#[test]
fn every_eval_set_has_embedded_data() {
    // 기존 테스트에 no-skill 추가
    assert!(eval_text("no-skill").is_some());
}
```

- [ ] **Step 3: `EVAL_SETS`/`eval_text`에 `no-skill` 추가**

```rust
"no-skill" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/no-skill.json")),
```

- [ ] **Step 4: `run_eval`에 `--gate` 추가**

- `validate_args`의 allowed에 `"--gate"` 추가.
- `--gate`이면 각 case의 query로 `hook::evaluate`를 호출하고 `inject` 수를 센다.
- 출력:
  ```text
  gate: 2/20 injected (10.0%)
  ```
- `--json`이면 `{ "gate": { "total": 20, "injected": 2, "rate": 0.1 } }`를 추가.

- [ ] **Step 5: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 6: 게이트 측정**

```bash
cargo run -- eval --set no-skill --gate
cargo run -- eval --set cases --gate
```

Expected:
- `no-skill` < 5% (1/20 이하)
- `cases` > 90%

기준을 못 맞추면 gate 상수(`MIN_COVERAGE`, weak field 규칙)를 조정한다. **`heldout`은 보지 않는다.**

- [ ] **Step 7: Commit**

```bash
git add eval/no-skill.json src/main.rs src/eval.rs
git commit -m "test(gate): add no-skill eval set and injection-rate measurement"
```

---

