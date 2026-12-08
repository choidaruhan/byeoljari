# S2 — English-only Search Quality Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 검색 엔진을 영어 전용으로 만들고, 비영어 질의를 명시적으로 거부하며, 실사용 로그에서 확인된 랭킹 결함을 고친다.

**Architecture:** `find`/`recommend` 앞에 언어 검사를 두고, 엔진 내부의 한국어 처리(동의어 사전, 조사 처리, 커버리지 우회)를 제거한다. 영어 전용이 되면 자연어 프롬프트를 받는 `byeol hook` 경로는 성립하지 않으므로 함께 삭제한다.

**Tech Stack:** Rust (edition 2021), `serde_json`. 새 크레이트 없음.

**Spec:** `docs/plans/english-only-search/README.md`

## Global Constraints

- 새 런타임 의존성을 추가하지 않는다.
- `cargo test`는 green을 유지한다.
- 영어 평가셋(`dev-en` 50, `val-en` 50, `heldout-en` 100, `heldout-en-30` 30, `fresh*` 90)은 튜닝에 쓰지 않는다. 회귀 확인용으로만 쓴다.
- 비영어 질의의 exit code는 2, 메시지는 정확히 `English keywords only — translate the task first.`
- `queries.jsonl`의 로그 형식은 바꾸지 않는다.

## 결정: `byeol hook`을 삭제한다

S1은 `byeol hook`을 남기기로 했다. **이 계획은 그것을 뒤집는다.** 이유는 구조적이다 — 훅은 사용자 프롬프트(한국어)를 그대로 받아 동기로 검색하는 경로인데, 엔진이 영어 전용이 되면 한국어 프롬프트에 대해 항상 빈 결과를 낸다. 남기면 동작하지 않는 경로를 유지하는 것이다. 삭제 대상: `src/hook.rs`, `run_hook`, `eval::run_gate`, `byeol hook` 관련 테스트·문서.

## Review Focus

1. 한글이 섞인 영어 질의(`JWT 검증 리뷰`)가 통과해 쓰레기 결과를 내는가 (Task 1).
2. 비ASCII 라틴 문자(`café`, `naïve`)를 한글로 오판하는가 (Task 1).
3. 빈 질의나 공백만 있는 질의가 exit 2가 아니라 패닉을 내는가 (Task 1).
4. 동의어 제거 후 영어 평가셋이 조용히 회귀하는가 (Task 3).
5. 단일 토큰 질의(`reviews`)가 확신 있는 1등을 내는가 (Task 5).

---

### Task 1: 비영어 질의 거부

**Files:**
- Modify: `src/search.rs` (`pub fn ensure_english` 추가)
- Modify: `src/main.rs` (`run_find`, `run_recommend`에서 호출)
- Test: `src/search.rs` 테스트 모듈

**Interfaces:**
- Produces: `pub fn ensure_english(query: &str) -> Result<(), String>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn english_query_passes() {
    assert!(ensure_english("review jwt validation logic").is_ok());
    assert!(ensure_english("PPT").is_ok());
}

#[test]
fn korean_query_is_rejected() {
    let err = ensure_english("이 답변에 대한 의견을 정리해줘").unwrap_err();
    assert_eq!(err, "English keywords only — translate the task first.");
}

#[test]
fn mixed_query_is_rejected() {
    assert!(ensure_english("JWT 검증 리뷰").is_err());
}

#[test]
fn accented_latin_is_not_rejected() {
    assert!(ensure_english("café menu design").is_ok());
}

#[test]
fn empty_query_is_rejected() {
    assert!(ensure_english("   ").is_err());
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test ensure_english -- --nocapture`
Expected: FAIL — `cannot find function ensure_english`

- [ ] **Step 3: Implement `ensure_english`**

공백 제거 후 비어 있으면 `Err("missing query".into())`. 한글 음절(`U+AC00..=U+D7A3` 또는 `U+1100..=U+11FF`)이 하나라도 있으면 `Err("English keywords only — translate the task first.".into())`. 그 외는 `Ok(())`. 기존 `is_hangul`을 재사용한다.

- [ ] **Step 4: Wire it into the CLI**

`run_find`의 질의 조립 직후, `run_recommend`의 질의 검사 직후에:

```rust
if let Err(e) = search::ensure_english(&query) {
    eprintln!("byeol find: {e}");   // recommend는 "byeol recommend: {e}"
    return ExitCode::from(2);
}
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test ensure_english -- --nocapture`
Expected: PASS

- [ ] **Step 6: Verify by hand**

Run: `cargo run -q -- find "이 답변에 대한 의견을 정리해줘"; echo "exit=$?"`
Expected: `byeol find: English keywords only — translate the task first.` 그리고 `exit=2`

- [ ] **Step 7: Commit**

```bash
git add src/search.rs src/main.rs
git commit -m "feat(search): reject non-English queries with an explicit error"
```

---

### Task 2: `byeol hook` 경로 삭제

**Files:**
- Delete: `src/hook.rs`
- Modify: `src/main.rs` (`mod hook;`, `"hook" => run_hook(rest)`, `run_hook`, `print_help`의 hook 줄, `run_eval`의 `--gate` 분기)
- Modify: `src/eval.rs` (`GateResult`, `run_gate`, 게이트 테스트 삭제)
- Modify: `src/recommend.rs` (임계값을 `hook::` 대신 `search::`에서 가져오도록 변경)
- Modify: `src/search.rs` (임계값 상수 3개를 이전)
- Modify: `README.md` (hook 사용법 제거)

**Interfaces:**
- Consumes: 없음
- Produces: `search::{MIN_COVERAGE, MIN_TOP_SCORE, MIN_SCORE_GAP}` (`pub(crate) const`)

- [ ] **Step 1: Move the thresholds**

`MIN_COVERAGE = 0.5`, `MIN_TOP_SCORE = 3.0`, `MIN_SCORE_GAP = 0.05`를 `src/search.rs`로 옮기고 `pub(crate)`로 만든다. `src/recommend.rs`의 `use crate::hook::{...}`를 `use crate::search::{...}`로 바꾼다. `hook.rs`는 아직 컴파일되고 있어야 한다(같은 상수를 참조하도록).

- [ ] **Step 2: Run the suite**

Run: `cargo test`
Expected: PASS (아직 hook이 살아 있음)

- [ ] **Step 3: Delete the hook path**

`git rm src/hook.rs`. `main.rs`에서 `mod hook;`, `"hook" => run_hook(rest)`, `fn run_hook`, 도움말의 hook 줄을 제거. `eval.rs`에서 `GateResult`/`run_gate`와 그 테스트를 제거하고, `main.rs`의 `--gate` 분기와 `"--gate"` 허용 목록을 제거.

- [ ] **Step 4: Build and test**

Run: `cargo build 2>&1 | tail -20`
Expected: 미사용 import/함수 경고 없음
Run: `cargo test`
Expected: PASS

- [ ] **Step 5: Update README**

`byeol hook` 사용 예시와 "OpenCode adapter" 관련 문단을 제거한다. 남은 명령은 `find`, `recommend`, `load`, `hide`, `show`, `status`, `eval`, `stats`.

- [ ] **Step 6: Commit**

```bash
git add -A src README.md
git commit -m "refactor: remove the hook path now that the engine is English-only"
```

---

### Task 3: 한국어 처리 제거

**Files:**
- Modify: `src/search.rs` (동의어 사전, 조사 처리, 커버리지 우회 제거)
- Test: `src/search.rs` 테스트 모듈 (한국어 테스트 삭제, 커버리지 테스트 추가)

**Interfaces:**
- Produces: `build_query`는 더 이상 동의어를 확장하지 않는다. `coverage`는 전체 질의 단위를 분모로 쓴다.

- [ ] **Step 1: Record the English baseline**

Run: `cargo run -q -- eval --set dev-en; cargo run -q -- eval --set val-en; cargo run -q -- eval --set heldout-en-30; cargo run -q -- eval --set fresh3-en`
Expected: 네 세트의 `p@1 / r@3 / r@5`를 기록해 둔다. 이 값이 이후 회귀 기준이다.

- [ ] **Step 2: Write the failing coverage test**

한국어 우회가 사라졌음을 고정하는 테스트:

```rust
#[test]
fn coverage_counts_every_query_unit() {
    // 두 단어 중 하나만 매칭되면 커버리지는 0.5여야 한다.
    let rows = vec![skill("pdf", "pdf", "Extract text from PDF files.")];
    let hits = bm25_rank("pdf kubernetes", &rows);
    assert!(!hits.is_empty());
    assert!((hits[0].coverage - 0.5).abs() < 1e-9, "coverage={}", hits[0].coverage);
}
```

- [ ] **Step 3: Run the test to verify it fails**

Run: `cargo test coverage_counts_every_query_unit -- --nocapture`
Expected: FAIL — 현재는 매칭되지 않은 단어가 분모에서 빠져 `coverage == 1.0`

- [ ] **Step 4: Remove Korean handling**

- `SYNONYMS`, `STRONG_SYNONYMS` 상수와 이를 쓰는 루프 두 개(`build_query` 안)를 삭제한다.
- 한국어 조사/어미 처리 분기를 삭제한다.
- `bm25_rank`의 `meaningful`/`meaningful_units` 로직을 삭제하고 `coverage = matched_units / units.len()`로 바꾼다.
- 더 이상 쓰이지 않는 `is_hangul`은 `ensure_english`에서 쓰이므로 남긴다.
- 컴파일이 깨지는 한국어 테스트를 삭제한다(`korean_*`, `*_ko*`, `synonym*` 중 한국어 전용).

- [ ] **Step 5: Run the test to verify it passes**

Run: `cargo test coverage_counts_every_query_unit -- --nocapture`
Expected: PASS

- [ ] **Step 6: Check for regression**

Run: `cargo run -q -- eval --set dev-en; cargo run -q -- eval --set val-en; cargo run -q -- eval --set heldout-en-30; cargo run -q -- eval --set fresh3-en`
Expected: Step 1의 값과 같거나 높다. 낮아지면 여기서 멈추고 원인을 찾는다(임계값 조정으로 덮지 않는다).

- [ ] **Step 7: Commit**

```bash
git add src/search.rs
git commit -m "refactor(search): drop Korean synonyms and coverage workaround"
```

---

### Task 4: 한국어 평가셋 아카이브

**Files:**
- Move: `eval/cases.json`, `eval/heldout.json`, `eval/heldout-ko-30.json`, `eval/no-skill.json`, `eval/real-positive.json`, `eval/real-negative.json` → `eval/archive/`
- Modify: `src/main.rs` (`EVAL_SETS`, `eval_text`)
- Modify: `README.md` (평가 표에서 한국어 행 제거, 영어 행만 남김)

- [ ] **Step 1: Move the files**

Run: `mkdir -p eval/archive && git mv eval/cases.json eval/heldout.json eval/heldout-ko-30.json eval/no-skill.json eval/real-positive.json eval/real-negative.json eval/archive/`

- [ ] **Step 2: Update the embedded sets**

`EVAL_SETS`에서 위 6개를 제거한다. 남는 세트: `heldout-en`, `dev-en`, `val-en`, `fresh-en`, `fresh2-en`, `fresh2-plain`, `fresh3-en`, `fresh3-plain`, `heldout-en-30`. `eval_text`의 `include_str!` 경로와 매치 팔도 함께 정리한다. `include_str!`은 디렉터리를 만들 수 없으니 archive 파일은 컴파일 대상에서 빠져야 한다.

- [ ] **Step 3: Run the remaining sets**

Run: `cargo run -q -- eval --set cases; echo "exit=$?"`
Expected: `unknown set "cases"` 그리고 `exit=2`
Run: `cargo run -q -- eval --set dev-en`
Expected: 정상 출력

- [ ] **Step 4: Update README**

품질 표에서 한국어 행과 "held-out Korean" 설명을 제거한다. 영어 행만 남기고, 표 아래 문장을 "Measured on the maintainer's 380-skill library"로 정리한다.

- [ ] **Step 5: Run the suite**

Run: `cargo test`
Expected: PASS

- [ ] **Step 6: Commit**

```bash
git add -A eval src/main.rs README.md
git commit -m "chore(eval): archive Korean sets now that the engine is English-only"
```

---

### Task 5: 영어 랭킹 결함

**Files:**
- Modify: `src/search.rs` (일반어 목록, 단일 토큰 신뢰도)
- Modify: `src/recommend.rs` (`Weak` 판정에 단일 토큰 규칙)
- Test: `src/search.rs`, `src/recommend.rs`

**Interfaces:**
- Produces: `search::GENERIC_TERMS: &[&str]` (점수 계산에서 무시), `MatchLevel::Weak`의 단일 토큰 규칙

**증거(실사용 로그):**
```
research: documentation framework comparison best practices
  → vercel-react-best-practices  (이름의 best/practices가 2.6배씩 획득)
reviews
  → review-animations  (단일 토큰인데 coverage 1.0으로 확신)
```

- [ ] **Step 1: Write the failing tests**

`src/search.rs`:

```rust
#[test]
fn generic_marketing_terms_do_not_decide_the_ranking() {
    let rows = vec![
        skill("vercel-react-best-practices", "vercel react best practices",
              "React and Next.js performance optimization guidelines."),
        skill("doc-coauthoring", "doc coauthoring",
              "Guide users through co-authoring documentation and framework comparisons."),
    ];
    let hits = bm25_rank("research: documentation framework comparison best practices", &rows);
    assert_ne!(hits[0].id, "vercel-react-best-practices", "top={}", hits[0].id);
}
```

`src/recommend.rs` (`temp_root` 헬퍼는 S1 Task 1에서 만든 것을 그대로 쓴다):

```rust
#[test]
fn single_token_query_is_never_strong() {
    let root = temp_root(&[(
        "review-animations",
        "review animations",
        "Reviews animation and motion code against a high craft bar.",
    )]);
    let rec = recommend("reviews", 5, &[root]);
    assert!(
        rec.recommended.iter().all(|c| matches!(c.match_level, MatchLevel::Weak)),
        "rec={rec:?}"
    );
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test generic_marketing_terms single_token_query -- --nocapture`
Expected: 두 테스트 모두 FAIL

- [ ] **Step 3: Implement the generic-term list**

`src/search.rs`에 추가:

```rust
/// Words that appear in marketing copy and rarely carry task intent.
pub(crate) const GENERIC_TERMS: &[&str] = &[
    "best", "practice", "practices", "guide", "guides", "tips", "advanced",
    "complete", "ultimate", "modern", "simple", "quick", "effective", "pro",
    "expert", "awesome", "great",
];
```

`build_query`의 가중치 맵에서 이 단어들을 제외한다(질의 단위는 유지하되 토큰을 넣지 않는다). 커버리지 계산에는 남겨서, 일반어만 있는 질의가 커버리지 1.0이 되지 않게 한다.

- [ ] **Step 4: Implement the single-token rule**

`recommend()`에서 `search::query_unit_count(query) == 1`이고 그 단위의 토큰이 1개면 `match_level`을 항상 `Weak`로 만든다. `src/search.rs`에 `pub fn query_unit_count(query: &str) -> usize`를 추가해 `build_query(query).units.len()`을 반환한다.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test generic_marketing_terms single_token_query -- --nocapture`
Expected: PASS

- [ ] **Step 6: Check for regression**

Run: `cargo run -q -- eval --set dev-en; cargo run -q -- eval --set val-en; cargo run -q -- eval --set fresh3-en`
Expected: Task 3 Step 1에서 기록한 값 이상

- [ ] **Step 7: Commit**

```bash
git add src/search.rs src/recommend.rs
git commit -m "fix(search): ignore generic marketing terms and distrust single-token queries"
```

---

### Task 6: `real-en-40` 라벨링과 기준선

**Files:**
- Create: `eval/real-en-40.json`
- Modify: `src/main.rs` (`EVAL_SETS`, `eval_text`)
- Modify: `docs/plans/english-only-search/README.md` (기준선 기록)

**Interfaces:**
- Produces: `eval/real-en-40.json` — `[{"query": str, "expect": [str], "domain": str}]` 40개

- [ ] **Step 1: Extract candidate queries**

Run:
```bash
python3 - <<'EOF'
import json,re
rows=[json.loads(l) for l in open('/Users/choidaruhan/.local/share/byeoljari/queries.jsonl')]
en=[r['query'] for r in rows if not re.search(r'[가-힣]',r['query'])]
seen=[]
for q in en:
    if q not in seen: seen.append(q)
print(json.dumps(seen[:60],ensure_ascii=False,indent=1))
EOF
```
Expected: 영어 질의 목록(중복 제거). 앞에서 40개를 고른다.

- [ ] **Step 2: Label them**

각 질의에 정답 스킬 id를 **최소 1개** 적는다. 정답이 없는 질의(단순 개념 질문 등)는 `"expect": []`로 두고 `domain: "no-skill"`.

- [ ] **Step 3: Add the set to the binary**

`EVAL_SETS`에 `"real-en-40"`을 추가하고 `eval_text`에 `include_str!("../eval/real-en-40.json")`을 연결한다.

- [ ] **Step 4: Run it and record the baseline**

Run: `cargo run -q -- eval --set real-en-40`
Expected: `p@1 / r@3 / r@5` 출력. 이 값을 `docs/plans/english-only-search/README.md`의 "Verification" 아래에 날짜와 함께 적는다.

- [ ] **Step 5: Full suite**

Run: `cargo test`
Expected: PASS

- [ ] **Step 6: Commit**

```bash
git add eval/real-en-40.json src/main.rs docs/plans/english-only-search/README.md
git commit -m "test(eval): add a labelled set from real English queries"
```
