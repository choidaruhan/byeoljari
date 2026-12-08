# M0 — Invisible Router 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use `subagent-driven-development` (권장) 또는 `executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `.agents/skills`에 스킬을 두면, 관련 있는 작업에서만 상위 1~3개를 자동 주입한다. 사용자는 스킬의 존재를 몰라도 된다.

**Architecture:** Rust core에 `byeol hook`을 추가한다. hook은 stdin으로 프롬프트를 받아 기존 `find` 검색을 실행하고, relevance gate를 통과한 경우에만 메타데이터 블록을 출력한다. Agent adapter는 이 출력을 각 Agent의 컨텍스트에 넣는다. OpenCode는 JS shim, Claude Code는 shell hook을 사용한다.

**Tech Stack:** Rust 2024, `serde_json`, 기존 `byeol` 검색. 새 런타임 의존성 없음. OpenCode adapter만 JS(<100줄).

**Spec:** 이 문서 + [`../design/2026-12-08-universal-skill-engine.md`](../design/2026-12-08-universal-skill-engine.md) + [`../rules.md`](../rules.md)

---

## 0.1 2026-12-08 확정 사항 (Addendum)

- **첫 adapter는 OpenCode**, 두 번째는 Claude Code. Core는 host-agnostic stdin/stdout JSON.
- 추천 payload: `id`, `name`, 1줄 설명, `path`, `byeol load <id>`, `trust`.
- `HookInput` 추가 필드: `visible_skills`, `loaded_skills`, `recommended_skills`, `recent`.
- **Active 기본값은 전체 380**, `byeol archive`는 opt-in. hook은 Active만 검색, `find` 기본은 전체 + `--active`.
- 프롬프트 원문 로그는 **opt-in** (`BYEOLJARI_LOG_PROMPT=1`). metrics는 항상.
- 시드 세트: `eval/real-positive.json`, `eval/real-negative.json`.
- Dedupe: `visible` 스킵, `loaded` 스킵, `recommended`는 2턴 이내 스킵.
- Universal은 동일 자동화가 아니라 **Level A/B/C 계약**이다.

---

## 0. M0 범위

### 포함

- `byeol hook` 서브커맨드 (stdin JSON → gate → text block)
- relevance gate: zero-match, smalltalk, coverage, 매칭 필드
- `eval/no-skill.json` + `byeol eval --gate`
- OpenCode V2 adapter (`session.hook("prompt")` + `instructions.entry`)
- Claude Code `UserPromptSubmit` adapter
- hook/load 로그 + 최소 지표

### 제외

- 원격 검색, GitHub, 자동 설치
- SQLite/DB, daemon, HTTP API
- MCP, Tool, Plugin
- 다중 Skill 조합
- 자동 로드 (모델이 `byeol load`로 결정)
- 보안 스캐너 (M5)

### 성공 기준

| 지표 | 목표 |
|---|---:|
| `no-skill` 오탐률 | < 5% |
| `cases` 주입률 | > 90% |
| load-after-inject | > 60% |
| hook p95 (380 스킬) | < 100ms |
| 기존 eval 회귀 | 없음 |

---

## 1. Global Constraints

- Core는 Rust. OpenCode adapter만 JS shim 허용.
- 새 런타임 의존성 금지. `serde`, `serde_json`만.
- `cargo test` green. 수정 파일에 새 clippy 경고 금지.
- `BYEOLJARI_NO_LOG=1`은 hook/load 로그를 모두 억제.
- 프롬프트 원문은 기본 미저장. hash + 길이 + 후보/점수만.
- hook 오류/타임아웃 시 **주입하지 않는다**. Agent 작업을 막지 않는다.
- `heldout-*` 수정 금지. 튜닝은 `cases`/`no-skill`만.
- 주입은 최대 3개, `id + 한 줄 설명`만. 본문 금지.

## 2. Review Focus

- **"안녕?"** → 주입 없음 (smalltalk/zero-match).
- **"고마워"**, **"ㅇㅋ"** → 주입 없음.
- **"코드"** 같은 일반어 → description-only 1개 매칭이면 주입하지 않음.
- **"최적화"** → id/name 매칭이면 주입.
- **stdin이 JSON이 아닌 raw text**여도 prompt로 처리.
- **hook 실패/타임아웃** → 빈 출력, exit 0.
- **OpenCode hook 이벤트에 sessionID가 없을 때** → 주입하지 않고 로그만.
- **같은 세션에서 반복 프롬프트** → 이전 `byeol-skills` 엔트리를 덮어쓴다.

## 3. File Structure

| 파일 | 책임 | 변경 |
|---|---|---|
| `src/hook.rs` | HookInput, gate, render, 로그 | Create |
| `src/main.rs` | `hook` 디스패치, `eval --gate`, `stats` | Modify |
| `src/search.rs` | `Hit`에 `coverage`/`best_field` 추가 | Modify |
| `src/eval.rs` | gate 평가 helper (필요 시) | Modify |
| `eval/no-skill.json` | 부정 케이스 | Create |
| `adapters/opencode/byeol-skills.js` | OpenCode V2 shim | Create |
| `adapters/opencode/README.md` | 설치 방법 | Create |
| `adapters/claude/README.md` + `settings.example.json` | Claude Code hook | Create |
| `README.md` | `hook` 사용법 | Modify |
| `docs/architecture.md` | hook 추가 반영 | Modify |

---

## 4. Tasks

### Task 1: `Hit`에 gate feature 추가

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

### Task 2: `byeol hook` 코어 + relevance gate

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

### Task 3: negative eval + `eval --gate`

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

### Task 4: OpenCode V2 adapter (thin JS shim)

**Files:**
- Create: `adapters/opencode/byeol-skills.js`
- Create: `adapters/opencode/README.md`

**Interfaces:**
- OpenCode plugin `setup(ctx)`에서 `ctx.session.hook("prompt", handler)` 등록.
- handler는 `event.prompt.text`를 `byeol hook --agent opencode`에 stdin으로 전달.
- 출력이 비어 있지 않으면 `ctx.session.instructions.entry.put({ sessionID, key: "byeol-skills", value })`.
- 250ms timeout. 실패/타임아웃 시 아무것도 하지 않는다.

- [ ] **Step 1: OpenCode 2.4.5에서 hook shape 확인 (spike)**

최소 플러그인으로 `event.prompt.text`와 `event.sessionID`가 실제로 오는지 로그를 찍어 확인한다. V2 `setup(ctx)` + `ctx.session.hook("prompt")`가 동작하지 않으면, V1 `chat.message` hook으로 폴백한다. **이 확인 전에는 본 구현을 진행하지 않는다.**

- [ ] **Step 2: shim 구현**

```js
// adapters/opencode/byeol-skills.js
import { spawn } from "node:child_process";

function runHook(prompt) {
  return new Promise((resolve) => {
    const child = spawn("byeol", ["hook", "--agent", "opencode"], {
      stdio: ["pipe", "pipe", "ignore"],
    });
    let out = "";
    const timer = setTimeout(() => { child.kill(); resolve(""); }, 250);
    child.stdout.on("data", (d) => { out += d; });
    child.on("error", () => { clearTimeout(timer); resolve(""); });
    child.on("close", () => { clearTimeout(timer); resolve(out.trim()); });
    child.stdin.end(JSON.stringify({ prompt }));
  });
}

export const ByeolSkillsPlugin = async (ctx) => {
  await ctx.session.hook("prompt", async (event) => {
    const text = event?.prompt?.text ?? "";
    if (!text.trim() || !event?.sessionID) return;
    const block = await runHook(text);
    if (!block) return;
    await ctx.session.instructions.entry.put({
      sessionID: event.sessionID,
      key: "byeol-skills",
      value: block,
    });
  });
};

export default { id: "byeol.skills", setup: ByeolSkillsPlugin };
```

> 실제 export shape는 Step 1에서 확인한 API에 맞춘다. 위 코드는 목표 형태다.

- [ ] **Step 3: 설치 문서 작성**

`adapters/opencode/README.md`:
- `~/.config/opencode/plugins/byeol-skills.js`에 복사 또는 symlink
- OpenCode 재시작 없이 config reload
- `byeol`이 PATH에 있어야 함
- 문제 시 `BYEOLJARI_NO_LOG=1`로 로그 끄고 확인

- [ ] **Step 4: 수동 E2E**

OpenCode 세션에서:
1. "안녕?" → `byeol-skills` 컨텍스트가 없어야 함.
2. "보안 취약점 감사해줘" → 후보 블록이 붙어야 함.
3. "이 코드 리뷰해줘" → `code-review` 후보가 붙어야 함.

- [ ] **Step 5: Commit**

```bash
git add adapters/opencode
git commit -m "feat(adapter): add OpenCode prompt hook for byeol recommendations"
```

---

### Task 5: Claude Code adapter + 로그/지표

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

## 5. 완료 후

- [`../architecture.md`](../architecture.md)에 `hook`/adapter 섹션 추가.
- [`../roadmap.md`](../roadmap.md)의 M0 상태를 Done으로 갱신.
- README에 `byeol hook` 사용법과 "추천은 메타데이터만" 주의 추가.
- M0 지표를 `docs/README.md`에 기록.

## 6. 하지 말 것

- 원격 검색/자동 설치를 M0에 넣지 않는다.
- hook에서 Skill 본문을 주입하지 않는다.
- `no-skill` 기준을 맞추기 위해 부정 케이스를 약하게 바꾸지 않는다.
- `heldout`을 튜닝에 사용하지 않는다.
