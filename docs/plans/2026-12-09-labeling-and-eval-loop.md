# 사용 라벨링과 평가셋 순환 (0.7.0) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 실사용 검색을 `byeol label`로 평가해 로컬에 남기고, 검증된 `find` 사례만 기존 `eval/*.json` 형식으로 승격해 `byeol eval --file`로 재현한다.

**Architecture:** 새 `src/label.rs`가 정규화·식별자·로그/라벨 파싱·그룹화·충돌 판정·표본·통계·export를 담는다. `src/main.rs`는 CLI 배선과 출력만 맡는다. 로그/라벨은 append-only JSONL이고, 분석 단위는 `query_key` 그룹이다. 검색 알고리즘은 건드리지 않는다.

**Tech Stack:** Rust 2024, `serde`, `serde_json` (새 crate 없음). 테스트는 각 모듈의 `#[cfg(test)]`.

**Spec:** `docs/design/labeling-and-eval-loop.md`

## Global Constraints

- 의존성은 `serde`, `serde_json`만. 새 crate 금지.
- `cargo test`는 항상 green. 동작 변경은 테스트를 동반한다.
- 수정한 파일에 새 clippy 경고 0.
- `find`/`stats`/`eval`/`misses` JSON은 additive. 기존 필드 제거/이름 변경 금지.
- 검색은 영어 전용. 비영어는 검색 전 exit 2.
- `BYEOLJARI_NO_LOG=1`이면 queries/loads/judge/labels 어떤 로그도 쓰지 않는다.
- `eval/heldout-*.json`, `eval/real-en-40.json`은 측정 전용. 수정 금지.
- 0.7.0에서 BM25/토크나이저/`LOW_SCORE`/judge를 변경하지 않는다.
- 커밋 메시지는 `feat(label): ...`, `test(label): ...`, `docs: ...` 형식.
- 버전은 마지막 task에서 `0.7.0`으로 올린다.
- **범위 동결:** 구현 중 나온 새 기능/개선 아이디어는 0.7.0에 넣지 않고 후속 이슈로 기록한다.
- **완료 조건:** 각 task는 구현자 보고만으로 끝나지 않는다. fresh reviewer가 테스트와 요구사항을 확인해야 완료다.

## Review Focus

사용자가 실제로 밟을 입력/조건과 기대 동작, 위험한 순서:

1. **손상된 JSONL 줄** — 라벨/로그 한 줄이 깨져도 명령은 나머지를 처리하고 `invalid_*`로 보고해야 한다.
2. **존재하지 않는 `event_id` 평가** — 조용히 새 라벨을 만들지 말고 exit 2로 거부해야 한다.
3. **그룹 내 상충 라벨** — 자동 최신 선택 없이 `conflicted`로 남기고 export에서 빼야 한다.
4. **`recommend` 라벨 export 시도** — 조용히 누락하지 말고 이유와 함께 exit 2.
5. **동시 label append** — 두 프로세스가 같은 `labels.jsonl`에 써도 줄이 깨지거나 잘리지 않아야 한다.
6. **legacy 로그(902줄)** — id가 없어도 안정적으로 그룹화/라벨링되어야 한다.
7. **표본 요청 > 후보 수** — panic 없이 전부 반환.

---

## Data Contract (frozen before Task 1)

모든 task는 이 이름과 필드를 그대로 쓴다. 이름 변경/필드 재정렬 금지.

```rust
// src/label.rs
pub struct Event {
    pub event_id: String,
    pub query_key: String,
    pub query_norm: String,
    pub command: String,      // "find" | "recommend" | "legacy"
    pub query: String,
    pub results: usize,
    pub top1: Option<String>,
    pub top1_score: Option<f64>,
    pub top5: Vec<String>,
    pub legacy: bool,
}

pub struct Label {
    pub label_id: String,
    pub event_id: String,
    pub query_key: String,
    pub query_norm: String,
    pub query: String,
    pub command: String,
    pub verdict: String,             // 아래 상수 집합
    pub issue: Option<String>,       // 아래 상수 집합 또는 null
    pub scope: String,               // "event" | "group"
    pub expected_skills: Vec<String>,
    pub observed_top5: Vec<String>,
    pub evaluator: String,
    pub note: String,
    pub judged_at: String,           // UTC RFC3339
}

pub enum GroupState { Unlabeled, Ready(Label), Conflicted(Vec<Label>) }

pub struct Group {
    pub query_key: String,
    pub query_norm: String,
    pub events: Vec<Event>,
    pub state: GroupState,
}
```

동결된 문자열 집합:

- `verdict`: `good`, `bad`, `unanswerable`, `ambiguous`, `uncertain`
- `issue`: `retrieval_failure`, `ranking_failure`, `catalog_gap`, `ambiguous_query`, 또는 `null`
- `scope`: `event`, `group`
- `command`: `find`, `recommend`, `legacy`

**Ruling:** `Verdict`/`Issue`/`Scope`는 Rust enum이 아니라 `String` + 위 상수 집합 +
`validate_label` 게이트로 동결한다. JSON 호환과 손상 줄 skip을 단순하게 유지하기
위함이다. 구현자는 enum 타입을 새로 도입하지 않는다.

JSON 규약:

- `queries.jsonl`은 기존 필드에 `event_id`, `query_key`, `query_norm`만 추가한다.
- `labels.jsonl`은 한 줄에 `Label` 객체 하나. `issue`는 `null` 허용.
- `query_norm` = 소문자화 + trim + 연속 공백 축약.
- `query_key` = `{command}:{fnv1a64(query_norm):016x}`; command가 없으면 `legacy:{...}`.

---

### Task 1: `label.rs` 기반 함수 (정규화·해시·ID)

**Files:**
- Create: `src/label.rs`
- Modify: `src/main.rs` (`mod label;` 추가)
- Test: `src/label.rs` (`#[cfg(test)]`)

**Interfaces:**
- Produces:
  - `pub fn normalize_query(q: &str) -> String`
  - `pub fn fnv1a64(s: &str) -> u64`
  - `pub fn query_key(command: Option<&str>, q: &str) -> String`
  - `pub fn new_event_id(nanos: u128, pid: u32) -> String`
  - `pub fn new_label_id(nanos: u128, pid: u32) -> String`
  - `pub fn utc_rfc3339(secs: u64) -> String`

- [ ] **Step 1: Write the failing tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_collapses_case_and_whitespace() {
        assert_eq!(normalize_query("  Review   JWT "), "review jwt");
        assert_eq!(normalize_query("a\tb\nc"), "a b c");
    }

    #[test]
    fn fnv1a64_matches_known_vectors() {
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn query_key_is_prefixed_and_normalized() {
        assert_eq!(
            query_key(Some("find"), "Review  JWT"),
            format!("find:{:016x}", fnv1a64("review jwt"))
        );
        assert_eq!(
            query_key(None, "Review  JWT"),
            format!("legacy:{:016x}", fnv1a64("review jwt"))
        );
    }

    #[test]
    fn ids_are_prefixed_and_differ_by_input() {
        assert_eq!(new_event_id(1, 2), "q-1-2");
        assert_eq!(new_label_id(1, 2), "l-1-2");
        assert_ne!(new_event_id(1, 2), new_event_id(2, 2));
    }

    #[test]
    fn utc_rfc3339_formats_known_timestamps() {
        assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_rfc3339(1796788719), "2026-12-09T03:58:39Z");
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test label:: 2>&1 | tail -20`
Expected: FAIL — module `label` not found / functions not defined.

- [ ] **Step 3: Implement the module**

`normalize_query`: `split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()`.
`fnv1a64`: offset basis `0xcbf29ce484222325`, prime `0x100000001b3`, XOR each byte then wrapping multiply.
`query_key`: `format!("{}:{:016x}", command.unwrap_or("legacy"), fnv1a64(&normalize_query(q)))`.
`new_event_id`: `format!("q-{:x}-{:x}", nanos, pid)`; `new_label_id`: prefix `l-`.
`utc_rfc3339`: 1970-01-01 기준 일수 계산(Howard Hinnant civil-from-days) 후
`YYYY-MM-DDTHH:MM:SSZ`로 포맷. `secs % 86400`으로 시/분/초.

Add `mod label;` to `src/main.rs` next to the other modules.

- [ ] **Step 4: Run tests**

Run: `cargo test label:: 2>&1 | tail -20`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add src/label.rs src/main.rs
git commit -m "feat(label): normalization, FNV-1a key, and ids"
```

---

### Task 2: 로그 줄에 `event_id` / `query_key` / `query_norm` 기록

**Files:**
- Modify: `src/main.rs:729-747` (`log_entry`)
- Test: `src/main.rs` (`log_entry_records_results_and_scores` 갱신, 새 테스트)

**Interfaces:**
- Consumes: `label::{normalize_query, query_key, new_event_id}`
- Produces: `log_entry(query, pairs, command, ts) -> serde_json::Value`가 기존 필드에 `event_id`, `query_key`, `query_norm`을 추가.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn log_entry_records_grouping_fields() {
    let entry = log_entry("Review  JWT", &[("a".to_string(), 1.0)], "find", 42);
    assert_eq!(entry["query_norm"], json!("review jwt"));
    assert_eq!(
        entry["query_key"],
        json!(format!("find:{:016x}", label::fnv1a64("review jwt")))
    );
    assert!(entry["event_id"].as_str().unwrap().starts_with("q-"));
}
```

기존 `log_entry_records_results_and_scores`에는 `assert_eq!(entry["query_norm"], json!("query"));` 한 줄을 추가한다.

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test log_entry_records_grouping_fields`
Expected: FAIL — `query_norm` is null.

- [ ] **Step 3: Implement**

`log_entry` 안에서 id를 만든다.

```rust
let nanos = SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_nanos())
    .unwrap_or(0);
let event_id = label::new_event_id(nanos, std::process::id());
```

`json!`에 `"event_id"`, `"query_key": label::query_key(Some(command), query)`, `"query_norm": label::normalize_query(query)`를 추가한다.

- [ ] **Step 4: Run the full suite**

Run: `cargo test 2>&1 | tail -20`
Expected: PASS (기존 + 신규).

- [ ] **Step 5: Commit**

```bash
git add src/main.rs
git commit -m "feat(label): log event_id, query_key, and query_norm"
```

---

### Task 3: `misses`에 `non-english` 분류와 `legacy` 표기

**Files:**
- Modify: `src/search.rs` (`contains_hangul` 추가)
- Modify: `src/main.rs:922-1027` (`Miss`, `classify_misses`, `run_misses`)
- Test: `src/search.rs`, `src/main.rs`

**Interfaces:**
- Produces: `pub fn contains_hangul(s: &str) -> bool` (search.rs)
- Produces: `Miss { query, count, kind, top1, top1_score, legacy: bool }`; `kind ∈ {"zero-result","low-score","non-english"}`

- [ ] **Step 1: Write the failing tests**

`src/search.rs`:

```rust
#[test]
fn contains_hangul_detects_korean_only() {
    assert!(contains_hangul("다크모드 색이 이상해요"));
    assert!(!contains_hangul("dark mode colors"));
}
```

`src/main.rs`:

```rust
#[test]
fn classify_misses_separates_non_english_and_legacy() {
    let rows = vec![
        json!({"query":"다크모드 색이 이상해요","results":0,"top1":null}),
        json!({"query":"x","results":0,"top1":null}),
        json!({"query":"x","results":0,"top1":null,"event_id":"q-1-2","command":"find"}),
    ];
    let misses = classify_misses(&rows);
    assert!(misses.iter().any(|m| m.query == "다크모드 색이 이상해요" && m.kind == "non-english"));
    let x_legacy = misses.iter().find(|m| m.query == "x").unwrap();
    assert_eq!(x_legacy.kind, "zero-result");
    // 마지막 `x` 행이 id를 가지므로 합쳐진 항목은 legacy가 아니다.
    assert!(!x_legacy.legacy);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test classify_misses 2>&1 | tail -20`
Then: `cargo test contains_hangul 2>&1 | tail -20`
Expected: FAIL — `contains_hangul` 없음, `legacy` 필드 없음.

- [ ] **Step 3: Implement**

`search.rs`: `pub fn contains_hangul(s: &str) -> bool { s.chars().any(is_hangul) }`.

`main.rs`:
- `Miss`에 `legacy: bool` 추가.
- kind 판정 순서: `contains_hangul(query)` → `"non-english"`; else 기존 zero/low.
- `legacy` = `row["event_id"]` 또는 `row["command"]`가 없음. 합칠 때 마지막 행 값으로 덮는다.
- `run_misses`에 `--all` 허용. 기본 출력/JSON에서 `non-english` 제외, `--all`이면 포함.
- `--json` 각 항목에 `legacy` 추가(additive).

- [ ] **Step 4: Run tests**

Run: `cargo test 2>&1 | tail -20`
Expected: PASS. 기존 `classify_misses_splits_zero_and_low_score`도 그대로 통과해야 한다.

- [ ] **Step 5: Commit**

```bash
git add src/search.rs src/main.rs
git commit -m "feat(label): classify non-english misses and flag legacy rows"
```

---

### Task 4: 이벤트/라벨 파싱, 검증, append

**Files:**
- Modify: `src/label.rs`
- Test: `src/label.rs`

**Interfaces:**
- Produces:
  - `pub struct Event { event_id, query_key, query_norm, command, query, results, top1, top1_score, top5, legacy }`
  - `pub fn read_events(path: &Path) -> (Vec<Event>, usize)`
  - `pub struct Label { label_id, event_id, query_key, query_norm, query, command, verdict, issue, scope, expected_skills, observed_top5, evaluator, note, judged_at }`
  - `pub fn validate_label(verdict: &str, issue: Option<&str>, expected: &[String]) -> Result<(), String>`
  - `pub fn read_labels(path: &Path) -> (Vec<Label>, usize)`
  - `pub fn append_label(path: &Path, label: &Label) -> std::io::Result<()>`

- [ ] **Step 1: Write the failing tests**

이 task에서 `src/label.rs` 테스트 모듈에 아래 헬퍼를 추가하고, 이후 task가 그대로 재사용한다.

```rust
fn event(event_id: &str, command: &str, query: &str) -> Event {
    Event {
        event_id: event_id.into(),
        query_key: query_key(Some(command), query),
        query_norm: normalize_query(query),
        command: command.into(),
        query: query.into(),
        results: 1,
        top1: Some("a".into()),
        top1_score: Some(1.0),
        top5: vec!["a".into(), "b".into()],
        legacy: false,
    }
}

fn label(event_id: &str, verdict: &str, issue: Option<&str>, skills: &[&str]) -> Label {
    Label {
        label_id: format!("l-{event_id}"),
        event_id: event_id.into(),
        query_key: query_key(Some("find"), "review jwt"),
        query_norm: "review jwt".into(),
        query: "review jwt".into(),
        command: "find".into(),
        verdict: verdict.into(),
        issue: issue.map(str::to_string),
        scope: "event".into(),
        expected_skills: skills.iter().map(|s| s.to_string()).collect(),
        observed_top5: vec![],
        evaluator: "tester".into(),
        note: String::new(),
        judged_at: "2026-12-09T00:00:00Z".into(),
    }
}

fn scope_label(event_id: &str, verdict: &str, issue: &str, skills: &[&str]) -> Label {
    let mut l = label(event_id, verdict, Some(issue), skills);
    l.scope = "group".into();
    l
}
```

```rust
#[test]
fn read_events_synthesizes_stable_legacy_ids() {
    let dir = std::env::temp_dir().join(format!("byeol-label-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("q.jsonl");
    std::fs::write(
        &path,
        "{\"query\":\"review jwt\",\"results\":0,\"top1\":null}\n\
         {\"query\":\"review jwt\",\"results\":0,\"top1\":null}\n",
    )
    .unwrap();
    let (events, invalid) = read_events(&path);
    assert_eq!(invalid, 0);
    assert_eq!(events.len(), 2);
    assert_ne!(events[0].event_id, events[1].event_id);
    assert_eq!(events[0].query_key, events[1].query_key);
    assert_eq!(events[0].query_norm, "review jwt");
    assert!(events[0].legacy);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn read_events_skips_broken_lines() {
    let dir = std::env::temp_dir().join(format!("byeol-label-broken-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("q.jsonl");
    std::fs::write(&path, "not json\n{\"query\":\"ok\",\"results\":1,\"top1\":\"a\"}\n").unwrap();
    let (events, invalid) = read_events(&path);
    assert_eq!(invalid, 1);
    assert_eq!(events.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn validate_label_enforces_the_matrix() {
    assert!(validate_label("good", None, &["a".into()]).is_ok());
    assert!(validate_label("good", Some("ranking_failure"), &["a".into()]).is_err());
    assert!(validate_label("bad", Some("retrieval_failure"), &["a".into()]).is_ok());
    assert!(validate_label("bad", None, &["a".into()]).is_err());
    assert!(validate_label("unanswerable", Some("catalog_gap"), &[]).is_ok());
    assert!(validate_label("unanswerable", Some("ranking_failure"), &[]).is_err());
    assert!(validate_label("ambiguous", Some("ambiguous_query"), &[]).is_ok());
    assert!(validate_label("uncertain", None, &[]).is_ok());
    assert!(validate_label("good", None, &[]).is_err(), "good needs expected_skills");
}

#[test]
fn append_label_writes_one_json_line_and_reads_back() {
    let dir = std::env::temp_dir().join(format!("byeol-label-write-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("labels.jsonl");
    let l = label("q-1-2", "good", None, &["a"]);
    append_label(&path, &l).unwrap();
    append_label(&path, &l).unwrap();
    let (labels, invalid) = read_labels(&path);
    assert_eq!(invalid, 0);
    assert_eq!(labels.len(), 2);
    assert_eq!(labels[0], l);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn concurrent_appends_keep_every_line_intact() {
    let dir = std::env::temp_dir().join(format!("byeol-label-concurrent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("labels.jsonl");
    let mut handles = Vec::new();
    for t in 0..4 {
        let path = path.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..25 {
                let l = label(&format!("q-{t}-{i}"), "good", None, &["a"]);
                append_label(&path, &l).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let (labels, invalid) = read_labels(&path);
    assert_eq!(invalid, 0, "no torn lines");
    assert_eq!(labels.len(), 100);
    std::fs::remove_dir_all(dir).unwrap();
}
```

`label` 헬퍼의 `query_key`/`query_norm`은 `review jwt` 고정값이다. event-scope 라벨은
`event_id`로 붙으므로 문제없고, group-scope 테스트는 모두 `review jwt` 이벤트를 쓴다.

- [ ] **Step 2: Run to verify failure**

Run: `cargo test label:: 2>&1 | tail -30`
Expected: FAIL — `Event`/`Label` not defined.

- [ ] **Step 3: Implement**

- `read_events`: `std::fs::read_to_string` → 줄 단위 `serde_json::from_str`. 실패 줄은 `invalid += 1`. 레거시 줄 id는 `format!("legacy-{:016x}-{}", fnv1a64(raw_line), occurrence)`; 같은 raw 줄의 occurrence를 센다.
- 라벨 `Serialize + Deserialize + PartialEq + Clone`.
- `validate_label`: verdict 허용 집합과 issue 조합을 검사. `good`/`bad`는 `expected` 비어 있으면 Err.
- `read_labels`: 손상 줄 skip + 카운트.
- `append_label`: `OpenOptions::new().create(true).append(true)` + `writeln!`. 한 줄 문자열을 먼저 `serde_json::to_string`으로 만든 뒤 한 번에 쓴다.

- [ ] **Step 4: Run tests**

Run: `cargo test label:: 2>&1 | tail -30`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs
git commit -m "feat(label): parse events and labels, validate matrix, append-only store"
```

---

### Task 5: 그룹화, 충돌 판정, 통계

**Files:**
- Modify: `src/label.rs`
- Test: `src/label.rs`

**Interfaces:**
- Produces:
  - `pub enum GroupState { Unlabeled, Ready(Label), Conflicted(Vec<Label>) }`
  - `pub struct Group { query_key, query_norm, events: Vec<Event>, state: GroupState }`
  - `pub fn group_events(events: Vec<Event>, labels: &[Label]) -> Vec<Group>`
  - `pub fn summarize(groups: &[Group], labels: &[Label], invalid_lines: usize, invalid_labels: usize) -> LabelStats`
  - `pub struct LabelStats { groups, ready, unlabeled, conflicted, by_verdict, by_issue, by_command, invalid_lines, invalid_labels, orphan_labels }`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn conflicting_event_labels_are_conflicted_not_latest() {
    let events = vec![event("q-1-2", "find", "review jwt"), event("q-3-4", "find", "review jwt")];
    let labels = vec![
        label("q-1-2", "good", None, &["a"]),
        label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
    ];
    let groups = group_events(events, &labels);
    assert_eq!(groups.len(), 1);
    assert!(matches!(groups[0].state, GroupState::Conflicted(_)));
}

#[test]
fn agreeing_event_labels_are_ready() {
    let events = vec![event("q-1-2", "find", "review jwt"), event("q-3-4", "find", "review jwt")];
    let labels = vec![
        label("q-1-2", "bad", Some("ranking_failure"), &["a"]),
        label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
    ];
    let groups = group_events(events, &labels);
    assert!(matches!(groups[0].state, GroupState::Ready(_)));
}

#[test]
fn group_scope_label_overrides_conflict() {
    let events = vec![event("q-1-2", "find", "review jwt"), event("q-3-4", "find", "review jwt")];
    let mut labels = vec![
        label("q-1-2", "good", None, &["a"]),
        label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
    ];
    labels.push(scope_label("q-3-4", "bad", "ranking_failure", &["a"]));
    let groups = group_events(events, &labels);
    assert!(matches!(groups[0].state, GroupState::Ready(_)));
}

#[test]
fn duplicate_event_ids_collapse_to_the_last_line() {
    let events = vec![
        event("q-1-2", "find", "review jwt"),
        event("q-1-2", "find", "review jwt"),
    ];
    let groups = group_events(events, &[]);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].events.len(), 1, "one run, not two");
}

#[test]
fn summarize_counts_orphan_labels_and_conflicts() {
    let events = vec![event("q-1-2", "find", "review jwt")];
    let labels = vec![label("q-999", "good", None, &["a"])];
    let s = summarize(&group_events(events, &labels), &labels, 0, 0);
    assert_eq!(s.groups, 1);
    assert_eq!(s.unlabeled, 1);
    assert_eq!(s.orphan_labels, 1);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test label:: 2>&1 | tail -30`
Expected: FAIL.

- [ ] **Step 3: Implement**

- 그룹 키: `(query_key, query_norm)`.
- 입력 `events`를 `event_id` 기준으로 중복 제거한다(파일 순서상 마지막 줄 유지). 그래야 쓰기 재시도 중복이 run 수를 부풀리지 않는다.
- event 유효 라벨: `scope == "event"` 중 파일 순서 마지막.
- group 유효 라벨: `scope == "group"` 중 마지막. 있으면 `Ready`.
- 없으면 event 유효 라벨을 `(verdict, issue, sorted expected_skills)`로 중복 제거.
  - 0개 → `Unlabeled`, 1개 → `Ready`, 2개 이상 → `Conflicted`.
- `summarize`: groups/ready/unlabeled/conflicted, `by_verdict`, `by_issue`,
  `by_command`(`command → verdict → n`), `orphan_labels`(어떤 event에도 안 붙은 라벨 수).

- [ ] **Step 4: Run tests**

Run: `cargo test label:: 2>&1 | tail -30`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs
git commit -m "feat(label): group by query_key and block conflicting labels"
```

---

### Task 6: `byeol label` 모드 해석 + `--list` / `--stats`

**Files:**
- Modify: `src/label.rs` (`mode_from`, `parse_verdict`)
- Modify: `src/main.rs` (dispatch, `run_label`, help)
- Test: `src/label.rs`, `src/main.rs`

**Interfaces:**
- Produces:
  - `pub enum Mode { List, Sample(usize), Stats, Export, Interactive, Rate }`
  - `pub fn mode_from(args: &[String]) -> Result<Mode, String>`
  - `pub fn parse_verdict(input: &str) -> Option<&'static str>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn mode_from_rejects_two_modes() {
    let args = vec!["--list".to_string(), "--stats".to_string()];
    assert!(mode_from(&args).is_err());
}

#[test]
fn mode_from_defaults_to_rate_with_event_id() {
    let args = vec!["q-1-2".to_string(), "--verdict".to_string(), "good".to_string()];
    assert!(matches!(mode_from(&args).unwrap(), Mode::Rate));
}

#[test]
fn mode_from_reads_sample_count() {
    let args = vec!["--sample".to_string(), "5".to_string()];
    assert!(matches!(mode_from(&args).unwrap(), Mode::Sample(5)));
}

#[test]
fn parse_verdict_accepts_short_forms() {
    assert_eq!(parse_verdict("g"), Some("good"));
    assert_eq!(parse_verdict("b"), Some("bad"));
    assert_eq!(parse_verdict("?"), Some("uncertain"));
    assert_eq!(parse_verdict("nope"), None);
}
```

`src/main.rs`:

```rust
#[test]
fn label_rejects_unknown_options() {
    assert!(validate_args(&["--nope".into()], &["--list"], &[], true).is_err());
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test mode_from 2>&1 | tail -20`
Then: `cargo test parse_verdict 2>&1 | tail -20`
Then: `cargo test label_rejects_unknown 2>&1 | tail -20`
Expected: FAIL.

- [ ] **Step 3: Implement**

`mode_from`: 플래그 `--list`, `--stats`, `--export`, `--interactive`, `--sample <n>` 중 정확히 하나.
`--sample`은 valued. valued 옵션의 값은 positional로 세지 않는다.
아무 모드도 없고 positional이 있으면 `Rate`. 하나도 없으면 Err("pick a mode").
`parse_verdict`: `g|good`, `b|bad`, `u|unanswerable`, `a|ambiguous`, `?|uncertain`.

`main.rs`:
- dispatch `"label" => run_label(rest)`.
- `run_label`: `label::mode_from` → 각 `cmd_*`로 분기.
- `cmd_list`: `read_events` + `read_labels` → `group_events`. 기본은 `Unlabeled`, `--conflicts`는 `Conflicted`, `--labeled`는 전체, `--all`이면 `non-english` 그룹도 포함. `--json`은 `{groups:[{query_key,query_norm,query,command,runs,state}]}`.
- `cmd_stats`: `summarize` 출력 + `--json`. 텍스트 출력은 최소한 아래 줄을
  정확히 이 형식으로 낸다(E2E가 grep한다):
  `groups: N`, `ready: N`, `unlabeled: N`, `conflicted: N`, `invalid_lines: N`,
  `invalid_labels: N`, `orphan_labels: N`, 그 다음 `verdict <v>: N`,
  `issue <i>: N`, `command <c> verdict <v>: N`.
- `print_help`에 두 줄 추가.

- [ ] **Step 4: Run tests and a smoke check**

Run: `cargo test 2>&1 | tail -20`
Then: `cargo run -q -- label --stats`
Expected: `groups: 137 ...` 형태 출력, panic 없음.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs src/main.rs
git commit -m "feat(label): list and stats commands"
```

---

### Task 7: `byeol label <event_id>` 쓰기 + `--interactive`

**Files:**
- Modify: `src/label.rs` (`label_for_event`)
- Modify: `src/main.rs` (`cmd_rate`, `cmd_interactive`)
- Test: `src/label.rs`, `src/main.rs`

**Interfaces:**
- Consumes: `label::{read_events, read_labels, validate_label, append_label, new_label_id, utc_rfc3339}`
- Produces: `pub fn label_for_event(events: &[Event], event_id: &str, verdict: &str, issue: Option<&str>, skills: &[String], note: &str, scope: &str) -> Result<Label, String>`

- [ ] **Step 1: Write the failing tests**

`src/label.rs`:

```rust
#[test]
fn label_for_event_carries_observed_top5_and_scope() {
    let events = vec![event("q-1-2", "find", "review jwt")];
    let l = label_for_event(
        &events, "q-1-2", "bad", Some("ranking_failure"), &["a".into()], "n", "event",
    )
    .unwrap();
    assert_eq!(l.observed_top5, vec!["a", "b"]);
    assert_eq!(l.scope, "event");
    assert_eq!(l.query_key, query_key(Some("find"), "review jwt"));
    assert!(l.label_id.starts_with("l-"));
}

#[test]
fn label_for_event_rejects_unknown_event_id() {
    let events = vec![event("q-1-2", "find", "review jwt")];
    let err = label_for_event(&events, "q-9-9", "good", None, &["a".into()], "", "event")
        .unwrap_err();
    assert!(err.contains("q-9-9"));
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test label_for_event 2>&1 | tail -20`
Expected: FAIL.

- [ ] **Step 3: Implement**

`label_for_event` (label.rs):
1. `events.iter().find(|e| e.event_id == event_id)`, 없으면 `Err(format!("unknown event_id: {event_id}"))`.
2. `validate_label(verdict, issue, skills)?`.
3. `Label { label_id: new_label_id(now_nanos, pid), event_id, query_key, query_norm, query, command, verdict, issue, scope, expected_skills: skills, observed_top5: event.top5.clone(), evaluator: $USER or "unknown", note, judged_at: utc_rfc3339(now_secs) }`.
   - `label.rs`에 `fn now_secs() -> u64`, `fn now_nanos() -> u128` 로컬 헬퍼를 둔다(기존 `main.rs`의 것과 별개).

`cmd_rate` (main.rs):
1. `event_id` positional + `--verdict` 필수.
2. `read_events(&data_dir().join("queries.jsonl"))`.
3. `--issue`, `--skills`(콤마 분리, trim, 빈 값 제거), `--note`, `--scope`(기본 `event`).
4. `label_for_event(...)` 실패 시 exit 2.
5. `BYEOLJARI_NO_LOG`면 쓰지 않고 성공 exit 0(메시지만).
6. `append_label(data_dir().join("labels.jsonl"), &l)`; `label_id` 출력.

`cmd_interactive`: stdin이 TTY가 아니면 exit 2. `--limit`만큼 `Unlabeled` 그룹을 돌며 쿼리/top5 출력 → `verdict [g/b/u/a/?/q]>` → `label_for_event` → append. `q`면 중단. 잘못된 입력은 다시 묻는다.

- [ ] **Step 4: Run tests + manual smoke**

Run: `cargo test 2>&1 | tail -20`
Manual: 임시 `XDG_DATA_HOME`으로 `byeol label q-... --verdict bad --issue ranking_failure --skills a,b` 실행 → `labels.jsonl` 한 줄 생성 확인.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs src/main.rs
git commit -m "feat(label): rate an event and interactive loop"
```

---

### Task 8: `--sample` 결정론적 표본 추출

**Files:**
- Modify: `src/label.rs` (`splitmix64`, `sample_indices`, `retain_not_in`)
- Modify: `src/main.rs` (`cmd_sample`, `eval_query_norms`)
- Test: `src/label.rs`, `src/main.rs`

**Interfaces:**
- Produces:
  - `pub fn splitmix64(state: &mut u64) -> u64`
  - `pub fn sample_indices(len: usize, n: usize, seed: u64) -> Vec<usize>`
  - `pub fn retain_not_in(candidates: Vec<(String, String)>, excluded: &std::collections::HashSet<String>) -> Vec<(String, String)>`
  - `fn eval_query_norms() -> std::collections::HashSet<String>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn sample_indices_is_deterministic_and_bounded() {
    let a = sample_indices(10, 3, 42);
    assert_eq!(a, sample_indices(10, 3, 42));
    assert_eq!(a.len(), 3);
    assert!(a.iter().all(|&i| i < 10));
    assert_eq!(sample_indices(3, 9, 1), vec![0, 1, 2]);
}

#[test]
fn sample_indices_different_seeds_differ() {
    assert_ne!(sample_indices(50, 5, 1), sample_indices(50, 5, 2));
}

#[test]
fn retain_not_in_drops_eval_queries() {
    let cands = vec![("k1".into(), "review jwt".into()), ("k2".into(), "new".into())];
    let mut excluded = std::collections::HashSet::new();
    excluded.insert("review jwt".to_string());
    let kept = retain_not_in(cands, &excluded);
    assert_eq!(kept, vec![("k2".to_string(), "new".to_string())]);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test sample_indices 2>&1 | tail -20`
Then: `cargo test retain_not_in 2>&1 | tail -20`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `splitmix64`: 표준 splitmix64 next 함수(상수 `0x9E3779B97F4A7C15`, `0xBF58476D1CE4E5B9`, `0x94D049BB133111EB`).
- `sample_indices`: `0..len` 벡터에 Fisher-Yates를 seed로 섞고 앞 `n.min(len)`개를 정렬해 반환.
- `cmd_sample`: 후보 = `Unlabeled` 그룹을 `(query_key, query_norm)`으로, 정렬 후 `eval_query_norms()`로 제외(`--include-eval`이면 안 함). `--kind` 필터:
  `success` = miss가 아님(`results > 0` 그리고 `top1_score >= LOW_SCORE`),
  `zero-result`/`low-score` = `misses` 분류와 동일.
  `sample_indices`로 뽑고 `--json`/텍스트 출력. `--seed` 없으면 현재 초를 쓰고 출력에 `seed: N`을 남긴다.
- `eval_query_norms`: `EVAL_SETS`의 모든 `eval_text`를 `serde_json::from_str::<Vec<eval::Case>>`로 읽어 `normalize_query(&c.query)` 집합.

- [ ] **Step 4: Run tests**

Run: `cargo test 2>&1 | tail -20`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs src/main.rs
git commit -m "feat(label): deterministic sampling that excludes eval queries"
```

---

### Task 9: `--export` + `byeol eval --file`

**Files:**
- Modify: `src/eval.rs` (`Case: Serialize`, `cases_from_json`)
- Modify: `src/main.rs` (`cmd_export`, `run_eval`)
- Test: `src/eval.rs`, `src/label.rs`, `src/main.rs`

**Interfaces:**
- Produces:
  - `pub fn cases_from_json(text: &str) -> Result<Vec<Case>, String>` (eval.rs)
  - `pub fn export_cases(groups: &[Group]) -> (Vec<eval::Case>, Vec<String>)` — `(cases, conflicted_query_keys)`
  - `pub fn check_export_command(command: &str) -> Result<(), String>` (label.rs)
  - `fn eval_source_conflict(args: &[String]) -> bool` (main.rs)
- Consumes: `eval::Case`

- [ ] **Step 1: Write the failing tests**

`src/label.rs`:

```rust
#[test]
fn export_keeps_find_good_and_bad_only() {
    let events = vec![
        event("q-1-2", "find", "review jwt"),
        event("q-3-4", "recommend", "deploy app"),
        event("q-5-6", "find", "ambiguous thing"),
    ];
    let labels = vec![
        label("q-1-2", "bad", Some("ranking_failure"), &["a"]),
        label("q-3-4", "good", None, &["b"]),
        label("q-5-6", "ambiguous", Some("ambiguous_query"), &[]),
    ];
    let (cases, conflicted) = export_cases(&group_events(events, &labels));
    assert_eq!(cases.len(), 1);
    assert_eq!(cases[0].query, "review jwt");
    assert_eq!(cases[0].expected, vec!["a"]);
    assert!(conflicted.is_empty());
}

#[test]
fn export_skips_conflicted_groups_and_reports_them() {
    let events = vec![event("q-1-2", "find", "review jwt"), event("q-3-4", "find", "review jwt")];
    let labels = vec![
        label("q-1-2", "good", None, &["a"]),
        label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
    ];
    let (cases, conflicted) = export_cases(&group_events(events, &labels));
    assert!(cases.is_empty());
    assert_eq!(conflicted.len(), 1);
}

#[test]
fn export_command_rejects_recommend() {
    assert!(check_export_command("find").is_ok());
    assert!(check_export_command("recommend").is_err());
}
```

`src/eval.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_from_json_reads_the_exported_schema() {
        let text = r#"[{"query":"review jwt","expect":["a"],"domain":"labels"}]"#;
        let cases = cases_from_json(text).unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].expected, vec!["a"]);
    }
}
```

`src/main.rs`:

```rust
#[test]
fn eval_rejects_set_and_file_together() {
    let args = vec![
        "--set".to_string(), "dev-en".to_string(),
        "--file".to_string(), "x.json".to_string(),
    ];
    assert!(validate_args(&args, &["--set", "--file"], &["--set", "--file"], false).is_ok());
    assert!(eval_source_conflict(&args));
    assert!(!eval_source_conflict(&["--set".into(), "dev-en".into()]));
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test export_ 2>&1 | tail -20`
Then: `cargo test cases_from_json 2>&1 | tail -20`
Then: `cargo test eval_rejects 2>&1 | tail -20`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `Case`에 `Serialize` derive 추가.
- `cases_from_json`: `serde_json::from_str(text).map_err(|e| e.to_string())`.
- `check_export_command`: `find`만 Ok, 그 외 `Err("only find labels can be promoted (eval scores BM25)".into())`.
- `export_cases`: `Ready`만 대상. `command == "find"`, `verdict ∈ good|bad`,
  `expected_skills` 비어 있지 않음. `domain: Some("labels".into())`.
  `Conflicted`는 `query_key`를 모아 반환.
- `eval_source_conflict`: `--set`과 `--file`이 둘 다 있으면 true.
- `cmd_export`: `--command`(기본 `find`)에 `check_export_command` 적용, 실패 시
  이유 출력 + exit 2. 기본 파일명 `eval/labels-YYYY-MM-DD.json`, 존재하면
  `-2`, `-3`. pretty JSON 쓰기. stderr에 제외한 conflicted 수.
- `run_eval`: `--file` 추가(valued). `--set`과 `--file` 동시 지정은 exit 2.
  `--file`이면 `cases_from_json(&std::fs::read_to_string(path)?)`.

- [ ] **Step 4: Run tests + end-to-end**

Run: `cargo test 2>&1 | tail -20`
E2E: 임시 라벨 → `byeol label --export --out /tmp/l.json` → `byeol eval --file /tmp/l.json`
Expected: export 파일이 `[{"query",...}]`이고 eval이 케이스 수/지표를 출력.

- [ ] **Step 5: Commit**

```bash
git add src/eval.rs src/label.rs src/main.rs
git commit -m "feat(label): export find labels and evaluate a file"
```

---

### Task 10: 릴리스 버전 검증 스크립트 + CI

**Files:**
- Create: `scripts/release-check.sh`
- Modify: `.github/workflows/ci.yml`
- Test: 수동 실행

**Interfaces:**
- Produces: `scripts/release-check.sh` — 실패 시 exit 1.

- [ ] **Step 1: Write the script**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked
want=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)
got=$(./target/release/byeol version)
if [ "$want" != "$got" ]; then
  echo "release binary version '$got' != manifest '$want'" >&2
  exit 1
fi
echo "release version ok: $got"
```

`chmod +x scripts/release-check.sh`.

- [ ] **Step 2: Wire CI**

`.github/workflows/ci.yml`의 `cargo test --locked` 다음에 추가:

```yaml
      - run: ./scripts/release-check.sh
```

- [ ] **Step 3: Verify locally**

Run: `./scripts/release-check.sh`
Expected: `release version ok: 0.6.1` (버전 범프 전) 또는 `0.7.0`.
그 다음 `Cargo.toml` version을 임시로 바꾸지 않고, 일부러 `target/release/byeol`을
오래된 것으로 두면 실패하는지 확인한다(수동 1회).

- [ ] **Step 4: Commit**

```bash
git add scripts/release-check.sh .github/workflows/ci.yml
git commit -m "chore(release): assert built binary version matches the manifest"
```

---

### Task 11: E2E — `find → label → stats → export → eval`

**Files:**
- Create: `scripts/e2e-labeling.sh`
- Modify: `.github/workflows/ci.yml`
- Test: 스크립트 자체

**Interfaces:**
- Consumes: Task 1–9의 CLI 전부.

- [ ] **Step 1: Write the script**

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q
bin=target/debug/byeol
tmp=$(mktemp -d)
export XDG_DATA_HOME="$tmp"
trap 'rm -rf "$tmp"' EXIT

$bin find "review jwt" >/dev/null
$bin find "review jwt" >/dev/null
log="$tmp/byeoljari/queries.jsonl"
id1=$(grep -o '"event_id":"[^"]*"' "$log" | head -1 | cut -d'"' -f4)
id2=$(grep -o '"event_id":"[^"]*"' "$log" | tail -1 | cut -d'"' -f4)
[ -n "$id1" ] && [ -n "$id2" ] && [ "$id1" != "$id2" ]

$bin label "$id1" --verdict bad --issue ranking_failure --skills code-review-and-quality
$bin label --stats | grep -q '^ready: 1$'
$bin label --export --out "$tmp/promoted.json"
grep -q '"expect":\["code-review-and-quality"\]' "$tmp/promoted.json"
$bin eval --file "$tmp/promoted.json" | grep -q '^cases: 1$'

$bin label "$id2" --verdict good --skills code-review-and-quality
$bin label --stats | grep -q '^conflicted: 1$'
$bin label --export --out "$tmp/conflicted.json"
grep -q '^\[\]$' "$tmp/conflicted.json"
echo "e2e ok"
```

`chmod +x scripts/e2e-labeling.sh`.

- [ ] **Step 2: Wire CI**

`.github/workflows/ci.yml`의 `release-check` 다음에 추가:

```yaml
      - run: ./scripts/e2e-labeling.sh
```

- [ ] **Step 3: Run it**

Run: `./scripts/e2e-labeling.sh`
Expected: 마지막 줄 `e2e ok`.

- [ ] **Step 4: Commit**

```bash
git add scripts/e2e-labeling.sh .github/workflows/ci.yml
git commit -m "test(label): end-to-end find to eval flow"
```

---

### Task 12: 버전 0.7.0, 문서, 최종 검증

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock` (cargo가 갱신)
- Modify: `CHANGELOG.md`
- Modify: `README.md` (명령 목록)
- Modify: `docs/README.md` (Current State)
- Modify: `docs/development/testing.md` (label / eval --file)
- Modify: `docs/plans/README.md` (이 계획 행)
- Test: 전체

**Interfaces:**
- 없음 (배포/문서).

- [ ] **Step 1: Bump version**

`Cargo.toml`의 `version = "0.7.0"`으로 변경. `cargo build`로 `Cargo.lock` 갱신.

- [ ] **Step 2: Changelog**

`CHANGELOG.md` 맨 위:

```markdown
## [0.7.0] - 2026-12-09

No search change. This release makes real usage labelable and promotable.

### Added

- `byeol label --list|--stats|--sample|--export|--interactive` and
  `byeol label <event_id> --verdict ...`. Labels are append-only JSONL
  (`labels.jsonl`); the unit of analysis is the `query_key` group.
- `queries.jsonl` lines now carry `event_id`, `query_key`, and `query_norm`.
  Old lines without ids still load and group under `legacy`.
- `byeol misses` separates `non-english` rows and flags `legacy` rows.
- `byeol eval --file <path>` evaluates a promoted file without a rebuild.
- `scripts/release-check.sh` asserts the release binary version matches the manifest.

### Changed

- `byeol misses` hides `non-english` rows by default; `--all` shows them.
- A `query_key` group with conflicting event labels is reported as `conflicted`
  and is never exported automatically.
```

- [ ] **Step 3: Update the docs that name behavior**

- `README.md` usage block: 두 줄 추가.
- `docs/README.md` Current State: `byeol` v0.7.0, Tests 수 갱신.
- `docs/development/testing.md`: `eval --file` 사용법과 `label` 흐름, "labels are local, only promoted files are committed" 한 줄.
- `docs/plans/README.md`: `[0.7.0 — Labeling and eval loop](2026-12-09-labeling-and-eval-loop.md)`.

- [ ] **Step 4: Full verification**

Run: `cargo test --locked`
Expected: PASS, 신규 테스트 포함.
Run: `cargo clippy --all-targets 2>&1 | tail -20`
Expected: 새 경고 0 (기존 9건은 동일).
Run: `./scripts/release-check.sh`
Expected: `release version ok: 0.7.0`.
Run: `cargo run -q -- misses` / `cargo run -q -- label --stats`
Expected: 비영어 기본 숨김, stats에 groups/ready/unlabeled/conflicted.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/
git commit -m "release: v0.7.0 - labeling and eval loop"
```

---

## Self-Review Notes

- Spec §5.1 저장 위치 → Task 4/7. §5.2 식별자 → Task 1/2/4. §5.3 라벨 스키마·행렬 → Task 4.
  §5.3 scope/충돌 → Task 5. §5.4 misses → Task 3. §5.5 CLI → Task 6/7/8/9.
  §5.6 지표는 0.7.1 범위라 Task에 넣지 않음(설계대로). §5.7 무결성 → Task 4/5/9.
  §5.8 stale → Task 10.
- 그룹 충돌은 "최신 선택"이 아니라 `Conflicted` + export 제외로 구현한다.
- `recommend` export 거부는 Task 9에서 명시적으로 테스트한다.
