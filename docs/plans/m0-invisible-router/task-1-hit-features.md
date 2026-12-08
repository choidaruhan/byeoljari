---
title: "M0 Task 1: Hit gate features"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 1: `Hit`에 gate feature 추가

**Files:**
- Modify: `src/search.rs` (`Hit`, `bm25_rank`, tests)
- Modify: `src/main.rs` (test helper `hit()`)

**Interfaces:**
- Produces:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
  pub enum MatchField { Id, Name, Alias, Description, None }

  pub struct Hit {
      pub id: String,
      pub name: String,
      pub description: String,
      pub hidden: bool,
      pub score: f64,
      pub matched: Vec<String>,
      pub coverage: f64,
      pub best_field: MatchField,
  }
  ```

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
#[test]
fn hit_exposes_coverage_and_best_field() {
    let rows = vec![fixture("security-audit", "security audit vulnerability")];
    let hits = bm25_rank("security audit", &rows);
    let hit = hits.first().unwrap();
    assert!(hit.coverage > 0.9);
    assert_eq!(hit.best_field, MatchField::Id);
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test hit_exposes_coverage_and_best_field -v`
Expected: FAIL — 필드 없음.

- [ ] **Step 3: 구현**

`bm25_rank`에서 이미 계산하는 `coverage`를 `Hit`에 넣는다. `best_field`는 점수 계산 중 가장 강한 슬롯(Id > Name > Alias > Description)을 기록한다. 매칭이 없으면 `None`.

- [ ] **Step 4: 기존 테스트 helper 수정**

`src/main.rs`의 `hit()`에 `coverage: 0.0, best_field: search::MatchField::None`을 추가한다. `src/search.rs`의 fixture 기반 테스트도 필요 시 수정한다.

- [ ] **Step 5: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add src/search.rs src/main.rs
git commit -m "feat(search): expose coverage and best match field on hits"
```

---

