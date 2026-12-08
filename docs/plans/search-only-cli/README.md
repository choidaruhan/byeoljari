---
title: "S1 — Search-only CLI"
type: plan
status: draft
updated: 2026-12-08
---

# S1 — Search-only CLI

> **Later:** `hide`/`show` were deleted in 0.4.0. Catalog visibility belongs to
> the host's permission setting. The safety work in §4 no longer exists; it is
> kept here as a record of what was built and why it was dropped.

## Intent

제품을 **`hide` + `find` + `recommend` + `load` CLI**로 좁힌다. 프롬프트 훅을 통한
자동 주입은 기본 경로에서 뺀다. 자연어 → 영어 변환은 호스트 모델이 한다.

한 문장으로: **스킬을 고르지 않는다. 고를 수 있게 해주고, 없으면 없다고 말한다.**

## Why

- 실사용 로그가 경로를 이미 결정했다: `queries.jsonl` 120건 vs `hook.jsonl` 4건.
- 훅은 사용자 프롬프트에 동기로 걸린다(어댑터 타임아웃 500ms). 호스트 모델 호출을
  넣을 수 없으므로 **"모델이 번역"과 "훅이 자동 주입"은 같은 턴에서 양립하지 않는다.**
- 어댑터는 호스트 계약에 묶인 유일한 부분이고, 실세션 검증이 끝나지 않았다.
- 토큰 절약의 원천은 검색이 아니라 카탈로그를 내리는 `hide`다
  (현재 381 effective 중 6 visible, 346 byeoljari-hidden, 29 self-hidden).
- 검색은 20ms 로컬 연산이다. 별도 에이전트·모델·리랭커를 넣으면 그 비용이 매 요청에
  붙는데, 그 비용이 정확도를 얼마나 올리는지는 측정된 바 없다.

## Goals

- `hide` / `show` / `find` / `recommend` / `load` / `status`가 제품의 전부가 된다.
- 한 줄 지시문만으로 모델이 필요한 순간에 검색한다.
- `recommend`가 후보뿐 아니라 **없는 능력(`missing`)과 모호함(`needs_clarification`)** 을
  함께 반환한다.
- `hide`가 스킬 문서를 손상시키지 않는다.
- 검색은 발견된 모든 루트를 합쳐서 본다(현행 유지, 변경 없음).

## Non-goals

- **스킬 조합(composition)**: 메타데이터(의존성·입출력)가 없다. 로드맵 M4 게이트
  (`load-after-inject > 70%`) 전에는 하지 않는다.
- **멀티 에이전트 구조**: 검색은 함수다. 별도 LLM 에이전트를 두면 요청당 지연·토큰이
  붙고, 정확도 이득은 미측정이다.
- 벡터 검색 / 리랭커: lexical 천장을 측정한 뒤 결정한다.
- 의존성 그래프: 존재하지 않는 메타데이터.
- 원격 동기화, MCP, 자동 주입.
- 미관리 소스(`~/.hermes/skills` 58, `~/.claude/plugins` 31, npm 캐시 15) 정리.
- **한국어 질의 처리**: S2에서 엔진에서 제거하고 비영어 질의는 거부한다
  ([S2](../english-only-search/README.md)).

## Approaches

| | 방식 | 얻는 것 | 잃는 것 |
|---|---|---|---|
| A | 훅 유지 + 사전/라벨 강화 | 자동 주입 보장 | 번역 불가, 호스트 결합, 사전 천장 |
| **B** | **어댑터 제거 + CLI + 지시문** | 최소 구조, 모든 호스트 이식, 번역은 모델 몫 | 자동 주입 보장 상실 |
| C | 로컬 임베딩 | 번역·어휘 문제를 근본 해결 | 모델 의존성, 로드맵 게이트 위반 |
| D | 멀티 에이전트(Skill Agent) | 갭 분석·되묻기 등 서술적 가치 | 별도 모델 비용, 미측정, 메타데이터 부재 |

**B 채택.** A는 번역과 양립하지 않고, C는 lexical 천장 측정 전에 도입할 수 없으며,
D는 B가 이미 제공하는 계약을 에이전트 인프라로 감싸는 것이다. D의 커널
(`missing`, `needs_clarification`)은 B의 출력 필드로 흡수한다.

## Design

### 1. 어댑터 제거

- `adapters/opencode/` 삭제 (JS shim). 호스트 결합과 500ms 타임아웃이 여기서 나온다.
- `byeol hook` 서브커맨드는 **남긴다**. 호스트에 독립적인 stdin/stdout 계약이고
  이미 테스트가 있으며, 훅 API가 있는 호스트가 스스로 붙일 수 있다. 기본 경로가
  아닐 뿐이다. — *내 판단. 삭제를 원하면 말해달라.*

### 2. 지시문

`AGENTS.md`에 한 줄. "매번"이 아니라 "애매할 때"로 둔다(비용은 툴 왕복 1회).

```text
애매한 작업이면 `byeol find "<작업 의도 영어>" --limit 5`로 스킬을 찾고,
맞는 게 있으면 `byeol load <id>`로 읽어라. 최대 2개.
"안녕" 같은 대화나 개념 질문에는 쓰지 마라.
```

검색어는 "도구 있어?"가 아니라 **작업 의도**여야 한다. `tool`/`skill` 같은 단어로
검색하면 `skill` 라벨 쪽으로 끌린다(로그에서 확인됨).

### 3. `recommend` 계약

`find`의 기계 판독용 변형. 기존 `hook::evaluate`의 skip 판정을 재사용한다.

```jsonc
// stdin
{ "request": "PDF 읽고 분석해서 PPT 만들어줘" }

// stdout
{
  "recommended": [
    { "id": "pdf",  "match": "strong", "score": 7.1 },
    { "id": "pptx", "match": "strong", "score": 6.4 }
  ],
  "missing": ["document_analysis"],
  "needs_clarification": ["후보 2개가 동점입니다: a, b"],
  "took_ms": 18
}
```

규칙(각 필드는 기존 신호에서만 파생한다 — 새 추론을 만들지 않는다):

| 필드 | 출처 | 규칙 |
|---|---|---|
| `recommended[].match` | `top1_coverage`, `MIN_COVERAGE` | `strong` ≥ 0.75, `weak` ≥ 0.5 |
| `missing` | `SkipReason::ZeroMatch`, `LowCoverage` | 매칭 없음/약함이면 요청에서 명사구를 뽑아 그대로 보고 |
| `needs_clarification` | `SkipReason::Ambiguous` | top1·top2 상대 차 < `MIN_SCORE_GAP` 이면 두 후보를 나열 |

`missing`은 "스킬이 없다"는 단정이 아니라 "이 표현으로는 못 찾았다"는 보고다.
문구를 그렇게 고정한다(오탐이 곧 잘못된 단정이 되지 않도록).

### 4. hide 쓰기 안전성

`hide`가 전 루트를 수정하는 것은 **필수**다. 한 루트만 숨기면 나머지 루트의 스킬이
그대로 모델 눈에 남아 토큰 절약이 깨진다. 따라서 "루트 제한"은 채택하지 않는다.

| 항목 | 현재 | 변경 |
|---|---|---|
| 쓰기 | `fs::write` (truncate + write) | 임시 파일 + `rename` (원자적) |
| 드리프트 | 없음 | `status`가 "숨겨졌어야 하는데 visible인 스킬"을 보고 |
| git repo | 구분 없음 | repo 안이면 경고 표시 (skip은 하지 않음) |
| dry-run | 변경 파일만 | 루트별 영향(공유 루트 표시) 요약 |

### 5. 검색

변경 없음. 모든 루트를 union하고, 같은 ID는 뒤 루트가 이긴다(OpenCode 우선순위와
동일). `status`의 `visible now`가 코어 수와 같은지가 숨김 완결성의 지표다.

## Verification

- `cargo test` green, 새 clippy 경고 없음
- `byeol status`: `visible now` == 코어 개수
- `byeol hide --dry-run`이 루트별 영향을 출력
- 중간에 프로세스를 죽여도 SKILL.md가 잘리지 않음 (원자적 쓰기 확인)
- 실제 세션 3회: `find` 호출이 지시문대로 발생하는지 `queries.jsonl`로 확인
- `recommend`가 `real-negative`/`no-skill`에서 `recommended: []`를 반환

## 별도 측정: hide가 값을 하는가

이 설계는 `hide`를 전제로 한다. 그 전제는 아직 측정되지 않았다. 같은 작업 10개를
두 조건으로 돌려 비교한다.

| 조건 | 프롬프트 |
|---|---|
| A | 381개 전체 노출, 검색 없음 |
| B | 코어 6개 노출 + `find` 상위 5개 |

B가 A보다 나으면 `hide`가 정당화된다. 같으면 `hide`와 `find` 모두 재검토 대상이다.
S1 구현과 **병행**한다(코드 변경 없음).

## Open

- 지시문 최종 문구
- `byeol hook` 유지 여부 (위 1번)
- `missing`의 명사구 추출을 어디까지 할지 (v1은 요청 문자열 그대로 인용하는 것이 최소)
