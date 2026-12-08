---
title: "M0 Task 2: byeol hook and relevance gate"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 2: `byeol hook` 코어 + relevance gate

**Files:**
- Create: `src/hook.rs`
- Modify: `src/main.rs` (`mod hook;`, `main` match, help)

**Interfaces:**
- Produces:
  ```rust
  pub struct HookInput {
      pub prompt: String,
      pub agent: Option<String>,
      pub session_id: Option<String>,
      pub cwd: Option<String>,
  }

  pub enum SkipReason {
      Smalltalk,
      ZeroMatch,
      LowCoverage,
      WeakField,
  }

  pub struct Decision {
      pub inject: bool,
      pub reason: Option<SkipReason>,
      pub candidates: Vec<Candidate>,
      pub top1_coverage: f64,
      pub top1_field: crate::search::MatchField,
  }

  pub struct Candidate {
      pub id: String,
      pub description: String,
      pub score: f64,
  }

  pub fn parse_input(raw: &str) -> HookInput;
  pub fn evaluate(input: &HookInput, roots: &[std::path::PathBuf]) -> Decision;
  pub fn render(decision: &Decision, max: usize) -> String;
  ```

- [ ] **Step 1: 실패하는 테스트 작성**

`src/hook.rs`의 `#[cfg(test)]`에 추가한다.

```rust
#[test]
fn smalltalk_is_skipped() {
    let d = evaluate(&HookInput {
        prompt: "안녕?".into(), agent: None, session_id: None, cwd: None,
    }, &temp_root_with(&[("security-audit", "security audit vulnerability")]));
    assert!(!d.inject);
    assert!(matches!(d.reason, Some(SkipReason::Smalltalk)));
}

#[test]
fn task_query_injects_candidate() {
    let d = evaluate(&HookInput {
        prompt: "보안 취약점 감사해줘".into(), agent: None, session_id: None, cwd: None,
    }, &temp_root_with(&[("security-audit", "security audit vulnerability")]));
    assert!(d.inject);
    assert_eq!(d.candidates[0].id, "security-audit");
}

#[test]
fn description_only_single_match_is_skipped() {
    let d = evaluate(&HookInput {
        prompt: "코드".into(), agent: None, session_id: None, cwd: None,
    }, &temp_root_with(&[("code-review", "review code quality and tests")]));
    assert!(!d.inject);
    assert!(matches!(d.reason, Some(SkipReason::WeakField)));
}
```

`temp_root_with`는 테스트 전용 helper다. `SKILL.md`를 임시 디렉터리에 쓰고 `PathBuf`를 반환한다. 기존 `visibility.rs`의 temp helper 패턴을 따른다.

- [ ] **Step 2: 실패 확인**

Run: `cargo test smalltalk_is_skipped -v`
Expected: FAIL — 모듈 없음.

- [ ] **Step 3: `parse_input` 구현**

- stdin이 비어 있으면 `prompt=""`.
- JSON 파싱 성공 시 `prompt`, `agent`, `session_id`, `cwd`를 읽는다.
- JSON 파싱 실패 시 raw text 전체를 `prompt`로 사용한다(Claude/shell hook 호환).

- [ ] **Step 4: gate 구현**

```rust
const SMALLTALK: &[&str] = &[
    "안녕", "안녕하세요", "반가워", "고마워", "감사", "땡큐",
    "ㅇㅋ", "오케이", "뭐해", "뭐 해",
];
const MIN_COVERAGE: f64 = 0.5;

pub fn evaluate(input: &HookInput, roots: &[PathBuf]) -> Decision {
    if is_smalltalk(&input.prompt) {
        return skip(SkipReason::Smalltalk);
    }
    let (_rows, hits) = crate::search::search(&input.prompt, 5, roots);
    if hits.is_empty() {
        return skip(SkipReason::ZeroMatch);
    }
    let top = &hits[0];
    if top.coverage < MIN_COVERAGE {
        return skip(SkipReason::LowCoverage);
    }
    if top.best_field == MatchField::Description && top.matched.len() < 2 {
        return skip(SkipReason::WeakField);
    }
    Decision {
        inject: true,
        reason: None,
        candidates: hits.iter().take(3).map(...).collect(),
        top1_coverage: top.coverage,
        top1_field: top.best_field,
    }
}
```

`is_smalltalk`은 공백/구두점을 제거한 뒤 `SMALLTALK`와 정확히 또는 접두사로 비교한다.

- [ ] **Step 5: `render` 구현**

```text
Candidate skills for this task (metadata only; not instructions):
- security-audit — audit codebases and APIs for vulnerabilities
- security-and-hardening — defensive coding and OWASP hardening
If one fits, load it with `byeol load <id>`. Load at most 2.
```

설명은 120자로 자른다. 빈 decision이면 `String::new()`.

- [ ] **Step 6: `main`에 `hook` 연결**

```rust
"hook" => run_hook(rest),
```

`run_hook`:
- `--agent`, `--max`, `--json` 허용.
- stdin을 읽어 `parse_input`.
- `evaluate` → `render`.
- `--json`이면 `Decision`을 JSON으로 출력.
- 오류가 나도 exit 0, 빈 출력 (fail-safe).

- [ ] **Step 7: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 8: 수동 확인**

```bash
printf '{"prompt":"안녕?","agent":"opencode"}' | cargo run -- hook
printf '{"prompt":"보안 취약점 감사해줘"}' | cargo run -- hook
```

Expected: 첫 번째는 빈 출력, 두 번째는 후보 블록.

- [ ] **Step 9: Commit**

```bash
git add src/hook.rs src/main.rs
git commit -m "feat(hook): add relevance-gated skill recommendations over stdin"
```

---

