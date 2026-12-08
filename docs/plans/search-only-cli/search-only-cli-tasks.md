# S1 — Search-only CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 제품에서 호스트 어댑터를 제거하고, `recommend` 서브커맨드와 `hide` 쓰기 안전성을 추가한다.

**Architecture:** 검색 엔진은 그대로 두고 CLI 표면만 바꾼다. `recommend`는 기존 `search()` 결과와 `hook.rs`의 임계값을 재사용해 기계 판독용 JSON을 낸다. `hide`는 `fs::write`를 원자적 쓰기로 교체하고, `status`가 숨김 누수를 보고하게 한다.

**Tech Stack:** Rust (edition 2021), `serde_json` (이미 의존), 새 크레이트 없음.

**Spec:** `docs/plans/search-only-cli/README.md`

## Global Constraints

- 새 런타임 의존성을 추가하지 않는다.
- `cargo test`는 green을 유지한다. 수정한 파일에 새 clippy 경고를 만들지 않는다.
- 임계값은 `hook.rs`의 기존 값을 복사하지 말고 `pub(crate)`로 노출해 재사용한다: `MIN_COVERAGE = 0.5`, `MIN_TOP_SCORE = 3.0`, `MIN_SCORE_GAP = 0.05`.
- `recommend`는 항상 JSON을 stdout에 쓰고, 매칭이 없어도 exit 0이다. exit 2는 사용법 오류에만 쓴다.
- 로그 형식(`queries.jsonl`)은 바꾸지 않는다.
- 스킬 문서(`SKILL.md`)는 `hide`/`show` 외에는 쓰지 않는다.

> 설계문서의 "별도 측정: hide가 값을 하는가"(A/B 10회)는 코드 변경이 없으므로 이 계획에 포함하지 않는다. 별도 기록으로 남긴다.

## Review Focus

가장 먼저 깨질 것들. 각 항목의 테스트는 해당 태스크에 있다.

1. `hide` 도중 프로세스가 죽거나 디스크가 차면 SKILL.md가 잘린 채 남는가 (Task 2).
2. 심링크된 `SKILL.md`를 수정 시도하는가 (Task 2).
3. 같은 ID가 두 루트에 있을 때 한쪽만 숨겨져 카탈로그에 남는가 (Task 3).
4. 루트가 하나도 없거나 스킬이 0개일 때 `recommend`가 패닉 없이 빈 배열을 내는가 (Task 1).
5. `recommend`가 후보를 3개 초과로 내보내 `--limit`을 무시하는가 (Task 1).

---

### Task 1: `recommend` 서브커맨드

**Files:**
- Create: `src/recommend.rs`
- Modify: `src/main.rs` (`mod recommend;` 추가, `match command`에 `"recommend"` 추가, `run_recommend` 구현, `print_help`에 한 줄)
- Modify: `src/search.rs` (`pub fn missing_units` 추가)
- Modify: `src/hook.rs` (임계값 `const` → `pub(crate) const`)
- Test: `src/recommend.rs`의 `#[cfg(test)] mod tests`, `src/search.rs`의 기존 테스트 모듈

**Interfaces:**
- Consumes: `search::search(query: &str, limit: usize, roots: &[PathBuf]) -> (Vec<Skill>, Vec<Hit>)`, `search::load_skills(roots) -> Vec<Skill>`, `hook::{MIN_COVERAGE, MIN_TOP_SCORE, MIN_SCORE_GAP}`
- Produces:
  ```rust
  pub enum MatchLevel { Strong, Weak }

  pub struct Candidate {
      pub id: String,
      pub score: f64,
      pub match_level: MatchLevel,
  }

  pub struct Recommendation {
      pub recommended: Vec<Candidate>,
      pub missing: Vec<String>,
      pub needs_clarification: Vec<String>,
  }

  pub fn recommend(query: &str, limit: usize, roots: &[PathBuf]) -> Recommendation;
  pub fn to_json(rec: &Recommendation) -> serde_json::Value;

  // src/search.rs
  pub fn missing_units(query: &str, rows: &[Skill]) -> Vec<String>;
  ```

- [ ] **Step 1: Write the failing test for `missing_units`**

`src/search.rs` 테스트 모듈에 추가:

```rust
#[test]
fn missing_units_reports_words_no_skill_covers() {
    let rows = vec![
        skill("pdf", "pdf", "Extract text from PDF files."),
        skill("pptx", "pptx", "Create PowerPoint presentations."),
    ];
    let missing = missing_units("helm pdf deployment", &rows);
    assert!(missing.contains(&"helm".to_string()), "missing={missing:?}");
    assert!(missing.contains(&"deployment".to_string()), "missing={missing:?}");
    assert!(!missing.contains(&"pdf".to_string()), "missing={missing:?}");
}
```

`skill(id, name, desc)` 헬퍼가 없으면 이 테스트 안에 만든다(기존 테스트가 쓰는 생성 패턴을 확인해 같은 방식으로).

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test missing_units -- --nocapture`
Expected: FAIL — `cannot find function missing_units`

- [ ] **Step 3: Implement `missing_units` in `src/search.rs`**

```rust
/// Returns query units that no skill in `rows` contains in any field.
/// Order follows the query; duplicates removed.
pub fn missing_units(query: &str, rows: &[Skill]) -> Vec<String> {
    let plan = build_query(query);
    let mut out: Vec<String> = Vec::new();
    for unit in &plan.units {
        let covered = unit
            .tokens
            .iter()
            .any(|(t, _)| rows.iter().any(|s| skill_contains(s, t)));
        if !covered && !out.contains(&unit.word) {
            out.push(unit.word.clone());
        }
    }
    out
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test missing_units -- --nocapture`
Expected: PASS

- [ ] **Step 5: Write the failing tests for `recommend`**

`src/recommend.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_root(skills: &[(&str, &str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "byeol-recommend-{}-{}",
            std::process::id(),
            skills.len() * 7919 + skills.first().map(|s| s.0.len()).unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        for (id, name, desc) in skills {
            let d = dir.join(id);
            fs::create_dir_all(&d).unwrap();
            fs::write(
                d.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: {desc}\n---\n"),
            )
            .unwrap();
        }
        dir
    }

    #[test]
    fn strong_match_is_reported_as_strong() {
        let root = temp_root(&[(
            "security-audit",
            "security audit",
            "Review code for OWASP vulnerabilities and input handling.",
        )]);
        let rec = recommend("review owasp vulnerabilities", 5, &[root.clone()]);
        assert_eq!(rec.recommended.len(), 1);
        assert_eq!(rec.recommended[0].id, "security-audit");
        assert!(matches!(rec.recommended[0].match_level, MatchLevel::Strong));
    }

    #[test]
    fn no_match_returns_empty_without_panicking() {
        let root = temp_root(&[("ppt", "ppt", "Create slides.")]);
        let rec = recommend("helm chart deployment", 5, &[root]);
        assert!(rec.recommended.is_empty(), "got {:?}", rec.recommended.len());
        assert!(!rec.missing.is_empty());
    }

    #[test]
    fn empty_roots_return_empty_recommendation() {
        let rec = recommend("anything at all", 5, &[]);
        assert!(rec.recommended.is_empty());
        assert!(rec.missing.is_empty());
    }

    #[test]
    fn respects_limit() {
        let root = temp_root(&[
            ("code-review", "code review", "Review commits for standards."),
            ("code-review-two", "code review two", "Review pull requests."),
            ("review-animations", "review animations", "Review motion code."),
        ]);
        let rec = recommend("review", 2, &[root]);
        assert!(rec.recommended.len() <= 2);
    }

    #[test]
    fn near_tie_is_reported_as_needs_clarification() {
        let root = temp_root(&[
            ("alpha-review", "alpha review", "Review alpha widgets for defects."),
            ("beta-review", "beta review", "Review beta widgets for defects."),
        ]);
        let rec = recommend("review alpha widgets", 5, &[root]);
        assert!(
            !rec.needs_clarification.is_empty() || rec.recommended.len() < 2,
            "rec={rec:?}"
        );
    }
}
```

`Recommendation`/`Candidate`에 `#[derive(Debug)]`를 붙인다(테스트 출력용).

- [ ] **Step 6: Run tests to verify they fail**

Run: `cargo test recommend -- --nocapture`
Expected: FAIL — `cannot find function recommend`

- [ ] **Step 7: Implement `src/recommend.rs`**

규칙(S): 후보는 `coverage >= MIN_COVERAGE` 그리고 `score >= MIN_TOP_SCORE`인 것만. `match_level`은 `coverage >= 0.75`이면 `Strong`, 아니면 `Weak`. `limit`으로 자른다. `needs_clarification`은 후보가 2개 이상이고 `(s1 - s2) / s1 < MIN_SCORE_GAP`일 때 상위 두 id. `missing`은 `search::missing_units`를 그대로 쓴다. `took_ms`는 `recommend`를 부른 쪽에서 잰다.

`src/main.rs`에 배선:

```rust
"recommend" => run_recommend(rest),
```

`run_recommend`는 `--limit`, `--root`만 받고(위치 인자는 질의), 검색 후 `to_json`을 pretty-print한다. `took_ms`는 `std::time::Instant`로 잰 정수를 payload에 넣는다.

- [ ] **Step 8: Run tests to verify they pass**

Run: `cargo test recommend -- --nocapture`
Expected: PASS

- [ ] **Step 9: Verify the CLI by hand**

Run: `cargo run -q -- recommend "review jwt validation logic"`
Expected: JSON with `"recommended"` array whose first id is `security-audit` 또는 `ponytail-review`, `"missing"` empty or minimal, `"took_ms"` 숫자.

- [ ] **Step 10: Commit**

```bash
git add src/recommend.rs src/main.rs src/search.rs src/hook.rs
git commit -m "feat(cli): add recommend subcommand with missing and ambiguity signals"
```

---

### Task 2: `hide` 원자적 쓰기

**Files:**
- Modify: `src/visibility.rs` (`write_atomic` 추가, `apply`에서 사용)

**Interfaces:**
- Consumes: 기존 `plan()`, `Change { before, after, file, .. }`
- Produces: `fn write_atomic(path: &Path, content: &str) -> std::io::Result<()>` (모듈 private)

- [ ] **Step 1: Write the failing test**

`src/visibility.rs` 테스트 모듈에:

```rust
#[test]
fn write_atomic_replaces_content_and_leaves_no_temp_file() {
    let dir = std::env::temp_dir().join(format!("byeol-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("SKILL.md");
    std::fs::write(&file, "old").unwrap();

    write_atomic(&file, "new content").unwrap();

    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new content");
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains("tmp"))
        .collect();
    assert!(leftovers.is_empty(), "leftovers={leftovers:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test write_atomic -- --nocapture`
Expected: FAIL — `cannot find function write_atomic`

- [ ] **Step 3: Implement `write_atomic`**

같은 디렉터리에 `<파일명>.byeol.tmp`를 만들고 내용을 쓴 뒤 `fs::rename`으로 교체한다. rename이 실패하면 임시 파일을 지우고 에러를 반환한다. `apply()`의 `fs::write(&c.file, &c.after)`를 `write_atomic`으로 교체한다.

- [ ] **Step 4: Add the symlink test**

`apply()`는 심링크된 `SKILL.md`를 건너뛰어야 한다. 원본을 건드리지 않는지 고정한다.

```rust
#[test]
fn apply_skips_symlinked_skill_files() {
    let dir = std::env::temp_dir().join(format!("byeol-link-{}", std::process::id()));
    let real = dir.join("real");
    let root = dir.join("root");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    let target = real.join("SKILL.md");
    std::fs::write(&target, "---\nname: linked\n---\n").unwrap();
    std::os::unix::fs::symlink(&target, root.join("SKILL.md")).unwrap();

    let result = apply(&[root], false, &[]);

    assert_eq!(result.changed, 0);
    assert_eq!(result.skipped_symlinks.len(), 1);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "---\nname: linked\n---\n");
    let _ = std::fs::remove_dir_all(&dir);
}
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test visibility -- --nocapture`
Expected: PASS (기존 visibility 테스트 포함)

- [ ] **Step 6: Commit**

```bash
git add src/visibility.rs
git commit -m "fix(hide): write skill files atomically via temp file and rename"
```

---

### Task 3: `status` 숨김 누수 감지

**Files:**
- Modify: `src/visibility.rs` (`Status.leaked` 추가, `status()`에서 계산)
- Modify: `src/main.rs` (`run_status` 출력에 한 줄 추가)

**Interfaces:**
- Produces: `Status { .., pub leaked: Vec<String> }` — `visible`이면서 코어가 아닌 id 목록(정렬).

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn status_reports_visible_non_core_skills_as_leaked() {
    let root = std::env::temp_dir().join(format!("byeol-drift-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, "core-one", "");           // 코어, 노출 유지
    write(&root, "stray", "");              // 숨겨져야 하는데 노출됨
    let s = status(&[root.clone()], &["core-one"]);
    assert_eq!(s.leaked, vec!["stray".to_string()]);
    let _ = std::fs::remove_dir_all(&root);
}
```

(`write` 헬퍼는 기존 테스트에 있는 것을 그대로 쓴다.)

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test status_reports_visible -- --nocapture`
Expected: FAIL — `no field leaked on type Status`

- [ ] **Step 3: Implement**

`status()`에서 `visible` 카운트를 세는 루프에 `leaked`를 함께 만든다: `by_id`에서 `SkillState::Visible`이고 `core`에 없는 id. 정렬한다.

`run_status`에서 비어 있지 않으면 출력:

```
not hidden (drift): 2  (run `byeol hide`)
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test visibility -- --nocapture`
Expected: PASS

- [ ] **Step 5: Verify against the real library**

Run: `cargo run -q -- status | head -8`
Expected: `visible now: 6`, drift 줄 없음(현재 완결 상태).

- [ ] **Step 6: Commit**

```bash
git add src/visibility.rs src/main.rs
git commit -m "feat(status): report skills that should be hidden but are still visible"
```

---

### Task 4: `hide --dry-run` 루트별 영향과 git 경고

**Files:**
- Modify: `src/visibility.rs` (`pub fn git_root_of(path: &Path) -> Option<PathBuf>` 추가)
- Modify: `src/main.rs` (`run_hide`의 dry-run 출력)

**Interfaces:**
- Produces: `pub fn git_root_of(path: &Path) -> Option<PathBuf>` — 파일에서 위로 올라가며 `.git`을 찾으면 그 디렉터리.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn git_root_walks_up_to_the_repository() {
    let repo = std::env::temp_dir().join(format!("byeol-git-{}", std::process::id()));
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(repo.join("skills/x")).unwrap();
    let file = repo.join("skills/x/SKILL.md");
    std::fs::write(&file, "---\nname: x\n---\n").unwrap();
    assert_eq!(git_root_of(&file), Some(repo.clone()));
    let _ = std::fs::remove_dir_all(&repo);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test git_root -- --nocapture`
Expected: FAIL

- [ ] **Step 3: Implement `git_root_of`**

파일의 부모에서 시작해 조상 디렉터리를 따라 올라가며 `.git` 존재를 확인한다. 없으면 `None`.

- [ ] **Step 4: Implement dry-run 출력**

`--dry-run`에서 변경 예정 파일을 루트별로 묶어 개수를 출력하고, 각 루트에 속한 변경 파일 중 `git_root_of`가 `Some`인 것이 있으면 그 루트 옆에 `(git repo — will show as modified)`를 붙인다. 출력 형식:

```
hide (dry run): 346 file(s) would change
  /Users/.../.agents/skills     346  (git repo — will show as modified)
```

- [ ] **Step 5: Run tests and the real dry run**

Run: `cargo test visibility -- --nocapture`
Expected: PASS
Run: `cargo run -q -- hide --dry-run | head -6`
Expected: 루트별 줄과 합계

- [ ] **Step 6: Commit**

```bash
git add src/visibility.rs src/main.rs
git commit -m "feat(hide): show per-root impact and git repo warnings in dry run"
```

---

### Task 5: 어댑터 삭제와 문서 정리

**Files:**
- Delete: `adapters/opencode/` (전체)
- Modify: `README.md` (Usage에 `recommend` 추가, 어댑터/자동 주입 문구 제거)
- Modify: `docs/architecture/overview.md` (자동 주입 설명이 있으면 optional hook으로 수정)
- Modify: `docs/plans/README.md` (S1 상태를 `Implemented`로)

- [ ] **Step 1: Delete the adapter**

Run: `git rm -r adapters/opencode`
Expected: 삭제된 파일 목록

- [ ] **Step 2: Update README Usage block**

`byeol recommend "..."`를 사용 예시에 추가하고, "OpenCode adapter" 또는 자동 주입을 제품 기능으로 설명하는 문장을 제거한다.

같은 자리에 사용 규칙을 이 문구로 고정한다(README에도 그대로 넣는다):

```text
Before a task, ask yourself: "Is there a skill for this?"
If yes, `byeol find "<task in English>" --limit 5`, then `byeol load <id>`. At most 2.
If no match, proceed without a skill.
```

이 문구를 사용자의 전역 `AGENTS.md`(`~/.config/opencode/AGENTS.md`)에도 넣는다. 저장소 밖이므로 이 태스크에서는 README에 적고, 실행자가 수동으로 옮긴다.

- [ ] **Step 3: Verify the build is clean**

Run: `cargo build 2>&1 | tail -5`
Expected: 경고 없이 완료

- [ ] **Step 4: Run the full suite**

Run: `cargo test`
Expected: PASS, 실패 0

- [ ] **Step 5: Commit**

```bash
git add -A README.md docs adapters
git commit -m "refactor: drop the OpenCode adapter and document the CLI-only workflow"
```
