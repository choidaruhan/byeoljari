---
title: "Retrieval Quality v1"
type: plan
status: deprecated
updated: 2026-12-08
---

# 검색 품질 + 피드백 루프 구현 계획 (v1, 초안)

> **Status: Draft v1 — 구현 승인되지 않음.**
> 현재 진행할 작업은 [`M0 Invisible Router`](../plans/m0-invisible-router/README.md)다.
>
> 2026-12-08 리뷰에서 확인된 수정 사항:
> - Task 3은 `heldout-ko-30`의 쿼리를 `cases`에 복사하면 안 된다(오염). 새 표현으로 바꿔야 한다.
> - `stats.agreement`는 품질 지표가 아니라 `outside_top5` 진단 지표로 이름을 바꾼다.
> - Task 4의 15% 임계값은 eval 분포로 캘리브레이션하거나 Phase 2로 미룬다.
> - Task 5의 `status --check`에는 의도적 노출을 위한 allowlist가 필요하다.
>
> 아래 본문은 히스토리 보존용이며, 위 수정 사항을 반영하기 전에는 그대로 실행하지 않는다.

> **For agentic workers:** REQUIRED SUB-SKILL: Use `subagent-driven-development` (권장) 또는 `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 스킬을 계속 추가해도 검색 품질과 선택 정확도가 유지되도록, `find → load` 피드백 루프를 만들고 한국어 보안/인증 검색과 후보 확장 신호를 개선한다.

**Architecture:** 세 계층으로 나눈다. (1) `byeol load` 성공을 `loads.jsonl`에 기록해 실제 선택을 측정하고, (2) 한국어 동의어와 alias 위생으로 검색 커버리지를 올리며, (3) 후보 점수가 애매할 때 더 넓은 후보를 요청하도록 신호를 준다. 임베딩 rerank는 Phase 3 결정 게이트를 통과할 때만 별도 계획으로 진행한다.

**Tech Stack:** Rust 2024, `serde_json`, 기존 CLI. Phase 1~2에서는 **새 런타임 의존성을 추가하지 않는다.**

**Spec:** 이 문서 자체가 스펙을 겸한다. 배경 진단은 2026-12-08 세션의 코드/평가 분석에 기반한다.

---

## 0. 배경과 진단

### 현재 구조

- `byeol hide`가 코어 6개를 제외한 모든 스킬의 `SKILL.md`에 `disable-model-invocation: true  # byeoljari`를 추가한다.
- `byeol find`는 숨김 여부와 무관하게 전체 스킬을 인덱싱하고 후보 5개를 반환한다.
- 모델이 후보를 보고 `byeol load <id>` 또는 호스트 skill 도구로 0~2개를 로드한다.

즉 **"무제한 설치"는 이미 지원된다.** 설치 수가 늘어도 프롬프트 토큰은 늘지 않는다. 문제는 검색 정확도와 선택 피드백이다.

### 측정 기준선 (2026-12-08, 380 스킬)

| 세트 | p@1 | r@3 | r@5 |
|---|---:|---:|---:|
| `cases` (개발, 46) | 89.1% | 100% | 100% |
| `heldout-ko-30` | 70.0% | 80.0% | 80.0% |
| `heldout-en-30` | 100% | 100% | 100% |
| `fresh3-en` | 65.0% | 80.0% | 90.0% |

`heldout-ko-30`의 security 도메인은 **0/3**이다. 실패 패턴:

- `로그인하면 계속 튕겨요` → `signup` (로그인을 signup으로 확장하는 동의어가 원인)
- `로그인 세션 안전한지 봐줘` → `signup`, `agent-browser` (agent-browser의 `login` alias가 흡수)
- `업로드 경로 조작 취약점` → 결과 0건 (한국어 보안 어휘 공백)
- `권한 체크 빠진 곳 찾아줘` → `diagnosing-bugs` 등 (권한/체크 어휘 공백)

### 핵심 판단

1. **스킬 추가는 해법이 아니다.** 검색이 lexical이라 스킬이 늘면 IDF와 경쟁이 바뀌고 near-duplicate 모호성이 커진다.
2. **r@5가 진짜 상한이다.** `find`는 5개만 주므로, 정답이 top 5에 없으면 모델이 고를 수 없다. 한국어는 20%가 여기 해당한다.
3. **피드백 루프가 끊겨 있다.** 현재 `queries.jsonl`은 `find`의 top1만 기록하고, 모델이 실제로 `load`한 스킬은 기록하지 않는다.

---

## 1. 목표 / 비목표

### 목표

- **G1:** `byeol load` 성공을 `loads.jsonl`에 기록하고, `stats`에서 실제 선택률과 후보 이탈률을 보여준다.
- **G2:** 한국어 보안/인증 쿼리가 `security-audit` / `security-and-hardening`으로 라우팅되게 한다. `로그인`이 `signup`으로 확장되지 않게 한다.
- **G3:** top1과 top2 점수가 가까울 때 `find`가 "후보를 넓혀라"는 신호를 출력/JSON으로 제공한다.
- **G4:** 새 스킬 설치 후 `byeol status --check`로 "숨기지 않은 비코어 스킬"을 자동 감지한다.
- **G5:** 5,000 스킬 규모에서 `find` p95 < 500ms, `hide --dry-run` < 10s를 측정한다. 초과하면 후속 계획에서 인덱스 캐시를 검토한다.

### 비목표

- 스킬 자동 설치/업데이트 (`npx skills`의 역할)
- 임베딩/LLM rerank (Phase 3 결정 게이트 전까지)
- 스킬 품질 자동 평가
- `hide`의 파일 포맷 변경

---

## 2. Global Constraints

- Phase 1~2에서 새 런타임 의존성을 추가하지 않는다. `Cargo.toml`의 `serde`, `serde_json`만 유지한다.
- 모든 동작 변경은 `cargo test`를 통과해야 한다.
- 수정한 파일에서 **새 clippy 경고를 추가하지 않는다.** 현재 최신 toolchain 기준 16건의 기존 경고가 있으므로, 전역 `-D warnings` 통과는 별도 정리 과제다. 새 경고는 `cargo clippy --all-targets` 출력에서 touched file 기준으로 확인한다.
- 평가 회귀 확인:
  - `cargo run -- eval --set cases`
  - `cargo run -- eval --set heldout-ko-30`
  - `cargo run -- eval --set heldout-en-30`
- `heldout-*` 세트는 **측정용**이다. 통과시키기 위해 케이스나 기대값을 수정하지 않는다. 튜닝은 `cases`에서만 한다.
- `queries.jsonl` / `loads.jsonl`의 기존 형식은 하위 호환한다. 새 필드는 추가만 한다.
- 로그는 로컬에만 쓴다. 스킬 본문이나 민감 정보를 기록하지 않는다.
- `BYEOLJARI_NO_LOG=1`은 query와 load 로그를 **둘 다** 억제한다.
- `find`의 텍스트/JSON 출력은 기존 소비자를 깨지 않는다. JSON 필드는 additive.

---

## 3. Review Focus

구현자가 놓치기 쉬운 입력/실패 모드다. 각 항목은 해당 Task의 테스트로 고정한다.

- **알 수 없는 ID로 `load`했을 때** load 로그가 남으면 안 된다. 성공한 로드만 기록한다.
- **`BYEOLJARI_NO_LOG=1`일 때** `loads.jsonl`도 생성/append되면 안 된다.
- **기존 `queries.jsonl`에 `top5`가 없는 행**이 있어도 `stats`가 죽지 않아야 한다.
- **마지막 줄이 깨진 JSON**이어도 `last_top5()`는 `None`을 반환하고 load 로깅은 계속돼야 한다.
- **`로그인`이 다시 `signup`으로 확장**되면 안 된다. 이 회귀는 테스트로 막는다.
- **`agent-browser`의 `login` alias 제거**가 "브라우저로 로그인" 쿼리를 망가뜨리지 않아야 한다.

---

## 4. File Structure

| 파일 | 책임 | 변경 |
|---|---|---|
| `src/main.rs` | CLI, `find`/`load`/`stats`, 로그 | Task 1, 2, 4, 5 |
| `src/search.rs` | 토크나이저, `SYNONYMS`, 스코어링 | Task 3 |
| `src/visibility.rs` | hide/show/status | Task 5 |
| `aliases/default.json` | 스킬 ID별 추가 어휘 | Task 3 |
| `eval/cases.json` | 개발 평가 케이스 | Task 3 |
| `README.md` | 사용법, `--check`/`loads` 문서화 | Task 4, 5 |
| `docs/unlimited-skills-auto-selection.md` | 이 계획 | — |

`main.rs`가 1,000줄로 커지고 있지만, 이 계획에서는 분리를 하지 않는다. 로깅/통계 추출은 별도 리팩터링 계획으로 미룬다.

---

## 5. Tasks

### Task 1: `load` 이벤트 로깅과 마지막 후보 문맥

**Files:**
- Modify: `src/main.rs` (`run_load`, `data_dir`, tests)
- Create: 없음 (런타임에 `$XDG_DATA_HOME/byeoljari/loads.jsonl` 생성)

**Interfaces:**
- Produces:
  - `fn parse_last_top5(text: &str) -> Option<Vec<String>>`
  - `fn last_top5() -> Option<Vec<String>>`
  - `fn log_load_entry(id: &str, ts: u64, last_top5: Option<&[String]>) -> serde_json::Value`
  - `fn log_load(id: &str)`
- `log_load_entry` 출력 형태:
  ```json
  {"ts": 42, "id": "security-audit", "in_top5": true, "last_top5": ["security-audit", "security-and-hardening"]}
  ```
  문맥이 없으면 `"in_top5": null`, `"last_top5": null`.

- [ ] **Step 1: 실패하는 테스트 작성 — 로그 형태**

`src/main.rs`의 `mod tests`에 추가한다.

```rust
#[test]
fn load_entry_marks_whether_id_was_in_last_top5() {
    let top5 = vec!["security-audit".to_string(), "signup".to_string()];
    let hit = log_load_entry("security-audit", 42, Some(&top5));
    assert_eq!(hit["ts"], json!(42));
    assert_eq!(hit["id"], json!("security-audit"));
    assert_eq!(hit["in_top5"], json!(true));
    assert_eq!(hit["last_top5"], json!(["security-audit", "signup"]));

    let miss = log_load_entry("code-review", 43, Some(&top5));
    assert_eq!(miss["in_top5"], json!(false));

    let no_context = log_load_entry("code-review", 44, None);
    assert_eq!(no_context["in_top5"], json!(null));
    assert_eq!(no_context["last_top5"], json!(null));
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test load_entry_marks_whether_id_was_in_last_top5 -v`
Expected: FAIL — `log_load_entry` not found.

- [ ] **Step 3: `log_load_entry` 최소 구현**

`log_entry` 근처에 추가한다.

```rust
fn log_load_entry(id: &str, ts: u64, last_top5: Option<&[String]>) -> serde_json::Value {
    let in_top5 = last_top5.map(|ids| ids.iter().any(|x| x == id));
    json!({
        "ts": ts,
        "id": id,
        "in_top5": in_top5,
        "last_top5": last_top5,
    })
}
```

- [ ] **Step 4: 실패하는 테스트 작성 — 마지막 top5 파싱**

```rust
#[test]
fn parse_last_top5_uses_last_valid_query_line() {
    let text = concat!(
        r#"{"query":"old","top5":["a"]}"#, "\n",
        r#"{"query":"new","top5":["security-audit","signup"]}"#, "\n",
    );
    assert_eq!(
        parse_last_top5(text),
        Some(vec!["security-audit".to_string(), "signup".to_string()])
    );
}

#[test]
fn parse_last_top5_ignores_empty_and_corrupt_tail() {
    assert_eq!(parse_last_top5(""), None);
    assert_eq!(parse_last_top5(r#"{"query":"x","top5":["a"]}"#), Some(vec!["a".to_string()]));
    assert_eq!(parse_last_top5("not json\n"), None);
    assert_eq!(parse_last_top5(r#"{"query":"x"}"#), None);
}
```

- [ ] **Step 5: 실패 확인**

Run: `cargo test parse_last_top5 -v`
Expected: FAIL — `parse_last_top5` not found.

- [ ] **Step 6: `parse_last_top5` / `last_top5` 구현**

```rust
fn parse_last_top5(text: &str) -> Option<Vec<String>> {
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
    let row: serde_json::Value = serde_json::from_str(line).ok()?;
    let arr = row.get("top5")?.as_array()?;
    let ids: Vec<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    if ids.is_empty() { None } else { Some(ids) }
}

fn last_top5() -> Option<Vec<String>> {
    let path = data_dir().join("queries.jsonl");
    let text = std::fs::read_to_string(path).ok()?;
    parse_last_top5(&text)
}
```

- [ ] **Step 7: `log_load` 구현 및 `run_load` 연결**

```rust
fn log_load(id: &str) {
    if std::env::var("BYEOLJARI_NO_LOG").is_ok() {
        return;
    }
    let path = data_dir().join("loads.jsonl");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entry = log_load_entry(id, ts, last_top5().as_deref());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{entry}");
    }
}
```

`run_load`에서 `load_skill` 성공 직후, 출력 전에 호출한다.

```rust
log_load(&loaded.id);
```

- [ ] **Step 8: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS (기존 62개 + 신규 3개).

- [ ] **Step 9: 실제 로그 확인 (수동)**

```bash
rm -f "${XDG_DATA_HOME:-$HOME/.local/share}/byeoljari/loads.jsonl"
cargo run -- find "security audit" --limit 5
cargo run -- load security-audit
tail -1 "${XDG_DATA_HOME:-$HOME/.local/share}/byeoljari/loads.jsonl"
```

Expected: `id`, `in_top5`, `last_top5` 필드가 있는 한 줄.

- [ ] **Step 10: Commit**

```bash
git add src/main.rs
git commit -m "feat(stats): log successful skill loads with top5 context"
```

---

### Task 2: `stats`에 실제 선택 지표 추가

**Files:**
- Modify: `src/main.rs` (`StatsSummary`, `summarize`, `run_stats`, tests)

**Interfaces:**
- Consumes: `loads.jsonl`의 `{"ts","id","in_top5","last_top5"}`.
- Produces:
  - `struct LoadSummary { total: usize, unique: usize, in_top5: usize, scored: usize, top: Vec<(String, usize)>, outside: Vec<(String, usize)> }`
  - `fn summarize_loads(rows: &[serde_json::Value]) -> LoadSummary`
- `run_stats --json`의 `loads` 객체:
  ```json
  {"total": 10, "unique": 4, "agreement": 0.7,
   "top": [{"id": "security-audit", "count": 5}],
   "outside": [{"id": "code-review", "count": 2}]}
  ```

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
#[test]
fn summarize_loads_counts_agreement_and_outside() {
    let rows = vec![
        json!({"id":"security-audit","in_top5":true}),
        json!({"id":"security-audit","in_top5":true}),
        json!({"id":"code-review","in_top5":false}),
        json!({"id":"old-row"}),
    ];
    let s = summarize_loads(&rows);
    assert_eq!(s.total, 4);
    assert_eq!(s.unique, 3);
    assert_eq!(s.in_top5, 2);
    assert_eq!(s.scored, 3);
    assert_eq!(s.top, vec![("security-audit".to_string(), 2), ("code-review".to_string(), 1)]);
    assert_eq!(s.outside, vec![("code-review".to_string(), 1)]);
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test summarize_loads_counts_agreement_and_outside -v`
Expected: FAIL.

- [ ] **Step 3: `LoadSummary` / `summarize_loads` 구현**

`StatsSummary` 근처에 추가한다. 정렬은 count 내림차순, 동률이면 id 오름차순으로 한다.

- [ ] **Step 4: `run_stats`에 로그 읽기와 출력 연결**

`queries.jsonl`을 읽는 부분 아래에 추가한다.

```rust
let loads_path = data_dir().join("loads.jsonl");
let loads_text = std::fs::read_to_string(&loads_path).unwrap_or_default();
let load_rows: Vec<serde_json::Value> = loads_text
    .lines()
    .filter_map(|l| serde_json::from_str(l).ok())
    .collect();
let l = summarize_loads(&load_rows);
let agreement = if l.scored == 0 {
    None
} else {
    Some(l.in_top5 as f64 / l.scored as f64)
};
```

텍스트 출력 예:

```text
loads: 10 (unique 4, in last top5 70.0% of 10)
  loaded most:
     5  security-audit
  outside top5:
     2  code-review
```

JSON에 `"loads"` 객체를 추가한다.

- [ ] **Step 5: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 6: 실제 출력 확인**

```bash
cargo run -- stats
cargo run -- stats --json
```

Expected: `loads:` 블록과 `loads.agreement` 필드.

- [ ] **Step 7: Commit**

```bash
git add src/main.rs
git commit -m "feat(stats): report load agreement and candidates chosen outside top5"
```

---

### Task 3: 한국어 보안/인증 라우팅 수정

**Files:**
- Modify: `src/search.rs` (`SYNONYMS`, tests)
- Modify: `aliases/default.json` (`agent-browser`)
- Modify: `eval/cases.json` (3개 케이스 추가)
- Modify: `README.md` (품질 표 갱신은 Task 완료 후)

**Interfaces:**
- 변경 없음. `build_query`, `bm25_rank`의 시그니처를 유지한다.

- [ ] **Step 1: 실패하는 테스트 작성 — 로그인 ≠ signup**

`src/search.rs`의 `mod tests`에 추가한다.

```rust
#[test]
fn login_does_not_expand_to_signup() {
    let w = build_query("로그인").weights;
    assert!(w.contains_key("login"));
    assert!(!w.contains_key("signup"));
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test login_does_not_expand_to_signup -v`
Expected: FAIL — `signup`이 포함되어 있음.

- [ ] **Step 3: 동의어 수정**

`SYNONYMS`에서 기존 `("로그인", "auth login signup")`을 교체하고, 아래 항목을 추가한다.

```rust
("로그인", "login authentication auth session"),
("세션", "session"),
("인증", "authentication auth"),
("권한", "authorization permission access control"),
("취약점", "vulnerability security"),
("경로", "path"),
("조작", "traversal manipulation"),
("안전", "security safe audit"),
("체크", "check validation"),
("업로드", "upload file"),
```

- [ ] **Step 4: 실패하는 테스트 작성 — 보안 라우팅**

기존 `fixture` 헬퍼를 사용한다.

```rust
#[test]
fn korean_security_words_route_to_security() {
    let rows = vec![
        fixture(
            "security-audit",
            "security audit vulnerability authorization authentication path traversal session",
        ),
        fixture("signup", "signup registration onboarding new account"),
        fixture("agent-browser", "browser automation screenshot fill form cookies"),
    ];
    let hits = bm25_rank("로그인 세션 안전한지 봐줘", &rows);
    assert_eq!(hits.first().map(|h| h.id.as_str()), Some("security-audit"));
}

#[test]
fn korean_path_traversal_routes_to_security() {
    let rows = vec![
        fixture("security-audit", "security audit path traversal upload vulnerability"),
        fixture("agent-browser", "browser automation screenshot upload file"),
    ];
    let hits = bm25_rank("업로드 경로 조작 취약점", &rows);
    assert_eq!(hits.first().map(|h| h.id.as_str()), Some("security-audit"));
}
```

- [ ] **Step 5: 실패/통과 확인**

Run: `cargo test korean_security -v && cargo test korean_path_traversal -v`
Expected: Step 3 적용 전 FAIL, 적용 후 PASS.

- [ ] **Step 6: `agent-browser` alias에서 `login` 제거**

`aliases/default.json`의 `agent-browser` 배열에서 `"login"`을 제거한다. "브라우저로 로그인"은 `"browser"` 토큰으로 여전히 매칭돼야 한다.

```json
"agent-browser": ["browser automation", "screenshot", "fill form", "cookies", "scrape", "browser test"]
```

- [ ] **Step 7: 회귀 테스트 추가 — 브라우저 로그인**

```rust
#[test]
fn browser_login_still_routes_to_browser() {
    let rows = vec![
        fixture("agent-browser", "browser automation screenshot fill form cookies"),
        fixture("security-audit", "security audit vulnerability authorization"),
    ];
    let hits = bm25_rank("browser login to website", &rows);
    assert_eq!(hits.first().map(|h| h.id.as_str()), Some("agent-browser"));
}
```

- [ ] **Step 8: 개발 평가 케이스 3개 추가**

`eval/cases.json` 끝에 추가한다.

```json
{ "domain": "security", "query": "로그인 세션 안전한지 봐줘", "expect": ["security-and-hardening", "security-audit"] },
{ "domain": "security", "query": "업로드 경로 조작 취약점", "expect": ["security-audit", "security-and-hardening"] },
{ "domain": "security", "query": "권한 체크 빠진 곳 찾아줘", "expect": ["security-audit", "security-and-hardening"] }
```

- [ ] **Step 9: 평가 실행 및 기록**

```bash
cargo test
cargo run -- eval --set cases
cargo run -- eval --set heldout-ko-30
cargo run -- eval --set heldout-en-30
```

Expected:
- `cases` p@1 ≥ 89.1% (신규 3개 포함, 하락 없음)
- `heldout-ko-30` security 도메인 ≥ 2/3 (측정값)
- `heldout-en-30` p@1 100% 유지

수치가 하락하면 동의어 가중치를 조정한다. `STRONG_SYNONYMS`에는 추가하지 않는다(0.55 유지).

- [ ] **Step 10: Commit**

```bash
git add src/search.rs aliases/default.json eval/cases.json
git commit -m "fix(search): route Korean security queries and stop login->signup expansion"
```

---

### Task 4: 후보 ambiguity 신호

**Files:**
- Modify: `src/main.rs` (`run_find`, tests)
- Modify: `README.md` (find 사용법)

**Interfaces:**
- Produces:
  - `fn score_gap(hits: &[search::Hit]) -> Option<f64>` — `(top1 - top2) / top1`, hit 2개 미만이면 `None`.
  - `fn is_ambiguous(gap: Option<f64>) -> bool` — `gap < 0.15`.
- JSON 출력에 `"scoreGap"`, `"ambiguous"` 추가.
- 텍스트 출력: `ambiguous && limit <= 5`이면 한 줄 안내.

- [ ] **Step 1: 실패하는 테스트 작성**

```rust
#[test]
fn score_gap_is_relative_difference() {
    let hits = vec![hit("a", 10.0), hit("b", 8.0)];
    assert!((score_gap(&hits).unwrap() - 0.2).abs() < 1e-9);
}

#[test]
fn score_gap_is_none_for_single_hit() {
    assert_eq!(score_gap(&[hit("a", 10.0)]), None);
    assert_eq!(score_gap(&[]), None);
}

#[test]
fn ambiguity_threshold_is_fifteen_percent() {
    assert!(is_ambiguous(Some(0.14)));
    assert!(!is_ambiguous(Some(0.15)));
    assert!(!is_ambiguous(None));
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test score_gap -v`
Expected: FAIL.

- [ ] **Step 3: 구현**

```rust
fn score_gap(hits: &[search::Hit]) -> Option<f64> {
    let a = hits.first()?.score;
    let b = hits.get(1)?.score;
    if a <= 0.0 { None } else { Some((a - b) / a) }
}

fn is_ambiguous(gap: Option<f64>) -> bool {
    matches!(gap, Some(g) if g < 0.15)
}
```

- [ ] **Step 4: `run_find` 연결**

- `hits` 계산 후 `let gap = score_gap(&hits); let ambiguous = is_ambiguous(gap);`
- JSON payload에 `"scoreGap": gap.map(round_score), "ambiguous": ambiguous` 추가.
- 텍스트 출력에서 hits가 2개 이상이고 `ambiguous && limit <= 5`이면:
  ```text
  note: top scores are close. If none fit, rerun with --limit 10.
  ```

- [ ] **Step 5: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 6: 수동 확인**

```bash
cargo run -- find "review" --limit 5
cargo run -- find "review" --limit 5 --json
```

Expected: 애매한 경우 note 출력, JSON에 `ambiguous: true`.

- [ ] **Step 7: Commit**

```bash
git add src/main.rs README.md
git commit -m "feat(find): surface score ambiguity and suggest a wider candidate list"
```

---

### Task 5: 설치 후 자동 점검과 규모 측정

**Files:**
- Modify: `src/visibility.rs` (`Status`, `status`, tests)
- Modify: `src/main.rs` (`run_status`, tests)
- Modify: `README.md`

**Interfaces:**
- `Status`에 `non_core_visible: usize` 추가.
- `fn status_check_failed(s: &visibility::Status) -> bool` — `s.non_core_visible > 0`.
- `byeol status --check`는 비코어 가시 스킬이 있으면 exit code 1.

- [ ] **Step 1: 실패하는 테스트 작성 — visibility**

`src/visibility.rs`의 `mod tests`에 추가한다.

```rust
#[test]
fn status_counts_visible_non_core_skills() {
    let root = temp_root();
    write(&root, "core-skill", "");
    write(&root, "other", "");
    let s = status(&[root.clone()], &["core-skill"]);
    assert_eq!(s.non_core_visible, 1);
    fs::remove_dir_all(root).unwrap();
}
```

- [ ] **Step 2: 실패 확인**

Run: `cargo test status_counts_visible_non_core_skills -v`
Expected: FAIL.

- [ ] **Step 3: `Status`와 `status` 구현**

`by_id`를 순회할 때 id를 함께 사용해 `SkillState::Visible`이면서 코어가 아닌 것을 센다.

```rust
let mut non_core_visible = 0;
for (id, state) in &by_id {
    match state {
        SkillState::RouterHidden => hidden_by_router += 1,
        SkillState::NativeHidden => native_hidden += 1,
        SkillState::Visible => {
            visible += 1;
            if !core.contains(&id.as_str()) {
                non_core_visible += 1;
            }
        }
    }
}
```

- [ ] **Step 4: 실패하는 테스트 작성 — CLI check**

`src/main.rs`의 `mod tests`에 추가한다. 실제 `Status` 생성이 번거로우므로 순수 함수만 테스트한다.

```rust
#[test]
fn status_check_fails_when_non_core_is_visible() {
    assert!(status_check_failed(&visibility::Status {
        total: 2, definitions: 2, hidden_by_router: 0, native_hidden: 0,
        visible: 2, non_core_visible: 1, core: vec!["core".into()],
        roots: vec![], duplicates: vec![],
    }));
    assert!(!status_check_failed(&visibility::Status {
        total: 1, definitions: 1, hidden_by_router: 0, native_hidden: 0,
        visible: 1, non_core_visible: 0, core: vec!["core".into()],
        roots: vec![], duplicates: vec![],
    }));
}
```

- [ ] **Step 5: `run_status`에 `--check` 연결**

- `validate_args`의 allowed에 `"--check"` 추가.
- 출력 후:
  ```rust
  if has_flag(args, "--check") && status_check_failed(&s) {
      eprintln!("check: {} non-core skill(s) are visible; run `byeol hide`.", s.non_core_visible);
      return ExitCode::from(1);
  }
  ```

- [ ] **Step 6: 테스트 통과 확인**

Run: `cargo test`
Expected: PASS.

- [ ] **Step 7: 5,000 스킬 규모 측정**

```bash
cargo build --release
TMP=$(mktemp -d)
for i in $(seq 1 5000); do
  mkdir -p "$TMP/s$i"
  printf -- '---\nname: s%s\ndescription: test skill %s for scale benchmark\n---\n' "$i" "$i" > "$TMP/s$i/SKILL.md"
done
/usr/bin/time -p target/release/byeol find "test skill 42" --root "$TMP" --limit 5
/usr/bin/time -p target/release/byeol hide --dry-run --root "$TMP"
rm -rf "$TMP"
```

Expected:
- `find` < 500ms
- `hide --dry-run` < 10s

초과하면 이 Task에서는 수치만 기록하고, 인덱스 캐시는 별도 계획으로 분리한다.

- [ ] **Step 8: README 갱신**

- `byeol status --check` 설명 추가
- `loads.jsonl`과 `stats`의 `loads` 필드 설명 추가
- 품질 표는 Task 3 측정값으로 갱신

- [ ] **Step 9: Commit**

```bash
git add src/visibility.rs src/main.rs README.md
git commit -m "feat(status): add --check for visible non-core skills and document scale limits"
```

---

## 6. Phase 3 (별도 계획): 임베딩 rerank 결정 게이트

이 계획에는 포함하지 않는다. 아래 조건을 만족할 때만 별도 계획을 연다.

**배경:** git 이력에 `refactor: remove the embedding dependency`가 있다. 임베딩은 한 번 제거된 적이 있으므로, 다시 도입하려면 근거가 필요하다.

**실험:**
- 로컬 multilingual 소형 모델(`fastembed` 또는 `candle`)로 top 20 후보를 rerank
- 비교 대상: `heldout-ko-30`, `fresh3-en`, `heldout-en-30`
- 측정: p@1, r@5, `find` p95, 바이너리 크기, 콜드 스타트, 메모리

**통과 조건:**
- `heldout-ko-30` p@1 +10pt 이상
- `heldout-en-30` p@1 하락 없음
- `find` p95 < 300ms (모델 로드 제외 또는 포함 명시)
- 바이너리 증가 < 15MB
- 새 의존성이 `Cargo.toml`에 추가됨을 문서화

하나라도 실패하면 임베딩 대신 taxonomy/카테고리 라우팅을 검토한다.

---

## 7. 성공 지표

| 지표 | 기준선 | 목표 |
|---|---:|---:|
| `cases` p@1 | 89.1% | ≥ 92% |
| `heldout-ko-30` p@1 | 70.0% | ≥ 80% (측정) |
| `heldout-ko-30` security | 0/3 | ≥ 2/3 |
| `heldout-en-30` p@1 | 100% | 100% 유지 |
| `stats.loads.agreement` | 없음 | 2주 후 ≥ 70% |
| 5k `find` | 미측정 | < 500ms |
| 5k `hide --dry-run` | 미측정 | < 10s |

`stats.loads.agreement`는 실제 사용 로그가 쌓여야 의미가 있다. 초기에는 방향성 지표로만 본다.

---

## 8. 리스크와 완화

| 리스크 | 영향 | 완화 |
|---|---|---|
| 한국어 동의어 과확장 | p@1 하락 | `cases` 회귀 + `heldout-ko-30` 측정, 가중치 0.55 유지 |
| `agent-browser` login alias 제거 | 브라우저 로그인 쿼리 약화 | `browser login` 회귀 테스트 |
| `last_top5` 상관이 부정확 | agreement 왜곡 | 세션 단위가 아니라 "마지막 find" 휴리스틱임을 문서화 |
| `status --check` exit code | 기존 스크립트 깨짐 | 새 플래그로만 동작, 기본 `status`는 그대로 |
| 5k에서 `hide` 느림 | 설치 후 통합 지연 | `--dry-run` 측정, 필요 시 인덱스/배치 캐시 별도 계획 |
| eval 과적합 | held-out 신뢰도 하락 | `heldout-*` 수정 금지, 튜닝은 `cases`만 |

---

## 9. 실행 순서와 커밋 전략

1. Task 1 (load 로깅) — 독립적, 먼저 머지 가능
2. Task 2 (stats 지표) — Task 1에 의존
3. Task 3 (한국어 보안) — Task 1/2와 독립, 병렬 가능
4. Task 4 (ambiguity 신호) — 독립
5. Task 5 (status --check + 규모 측정) — 독립

각 Task는 자체 테스트와 커밋을 가진다. Task 3 완료 후 README 품질 표를 갱신하고, 전체 머지 전에 `cargo test`와 `cargo clippy --all-targets`를 실행해 **새 경고가 없는지** 확인한다. 기존 clippy 16건은 이 계획의 범위가 아니므로, 별도 정리 커밋으로 분리한다.

---

## 10. Self-Review 체크리스트

- [ ] 각 Task가 독립적으로 테스트 가능한가?
- [ ] 모든 시그니처가 Task 간에 일치하는가? (`log_load_entry`, `parse_last_top5`, `summarize_loads`, `score_gap`, `status_check_failed`)
- [ ] `heldout-*`를 수정하지 않았는가?
- [ ] `BYEOLJARI_NO_LOG=1`이 load 로그에도 적용되는가?
- [ ] 기존 `queries.jsonl` 하위 호환이 테스트로 고정됐는가?
- [ ] `로그인 → signup` 회귀 테스트가 있는가?
- [ ] README 수치가 실제 측정값과 일치하는가?
