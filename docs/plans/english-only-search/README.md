---
title: "S2 — English-only search quality"
type: plan
status: draft
updated: 2026-12-08
---

# S2 — English-only search quality

## Intent

검색 엔진은 **영어 질의만** 받는다. 스킬 설명도 라벨도 영어이고, 자연어 → 영어 변환은
호스트 모델이 한다. 한국어 처리는 엔진에서 제거하고, 비영어 질의는 **명시적으로
거부**한다.

## Why

- 381개 스킬 설명은 전부 영어다. 한국어 지원은 사전 197쌍에 의존하는 부분 번역이었고,
  사전에 없는 단어는 커버리지 계산에서 조용히 빠졌다(`search.rs:1099`).
- 그 결과:
  ```
  "이 답변에 대한 의견을 정리해줘"  → git-workflow-and-versioning, score 2.9
      정리 → organize (사전에 있음)
      답변·의견·대한 → 사전에 없음 → 커버리지에서 제외
      결과: coverage 1.0, score 2.9  ← 거짓 확신
  ```
- 조용한 쓰레기보다 **계약 위반**이 낫다. 거부하면 모델이 스스로 번역해서 다시 부른다.
- 한국어 평가셋 383/656개가 유지 대상에서 빠진다.

## Goals

- 비영어 질의는 exit 2로 거부하고, 무엇을 해야 하는지 한 줄로 알린다.
- 한국어 토큰 처리·동의어 사전·한국어 라벨·한국어 휴리스틱을 제거한다.
- 실사용 영어 로그에서 확인된 랭킹 결함 3개를 고친다.
- 실사용 영어 질의 40개를 라벨링해 기준선을 만든다.

## Non-goals

- 번역 (호스트 모델이 한다)
- 임베딩 / 리랭커
- 스킬 조합
- 비영어 질의를 "잘" 처리하는 것

## Design

### 1. 계약: 비영어 거부

```console
$ byeol find "이 답변에 대한 의견을 정리해줘"
byeol find: English keywords only — translate the task first.
$ echo $?
2
```

- 판정: 질의에 한글 음절이 하나라도 있으면 거부. 섞인 질의(`JWT 검증 리뷰`)도 거부한다.
  일관성이 우선이고, 모델은 한 번 더 번역하면 된다.
- `find`와 `recommend` 둘 다 같은 규칙.
- 기존에는 조용히 부분 매칭했다. 이 변경으로 **실패가 보이게** 된다.

### 2. 제거

| 위치 | 제거 대상 |
|---|---|
| `src/search.rs` | 한국어 조사 처리, `SYNONYMS`(197쌍), `STRONG_SYNONYMS`, 한글 분기, 커버리지의 "비한글 단위 제외" 우회 |
| `src/hook.rs` | `SMALLTALK`, 한국어 `CONCEPT_MARKERS`, `FILLER_WORDS` |
| `eval/` | `cases.json`(46), `heldout.json`(100), `heldout-ko-30.json`(30), `no-skill.json`, `real-positive.json`, `real-negative.json` → `eval/archive/` |

영어 평가셋 370개는 그대로 유지한다(`dev-en`, `val-en`, `fresh*`, `heldout-en*`).

### 3. 영어 랭킹 결함

실사용 로그에서 확인된 것들이다.

| 질의 | 현재 결과 | 원인 |
|---|---|---|
| `PPT` | 결과 없음 | 대소문자/토큰 정규화 |
| `reviews` | `review-animations` | 복수형이 `code-review`를 놓침 |
| `research: documentation framework comparison best practices` | `vercel-react-best-practices` | 이름 가중치 2.6이 라벨 0.6을 이김 |

세 번째는 구조 문제다. 이름에 `best`, `practices`가 있어 2.6배를 받고, 라벨 `research`는
0.6으로 확장된다. 후보: 라벨 확장에 이름급 가중치를 주거나, 이름 매칭에 의도 토큰
일치를 요구하거나, 이름 가중치를 낮춘다. **측정 후 결정한다.**

### 4. 측정

- 실사용 영어 87개 중 40개를 라벨링 → `eval/real-en-40.json`
- 이 셋은 튜닝에 쓰지 않는다(held-out).
- 기준선: p@1 / r@3 / r@5, 수정 전후 비교.

## Baseline (2026-12-08, after S2)

`real-en-40` — 40 labelled queries from the real `queries.jsonl` log:

| set | p@1 | r@3 | r@5 |
|---|---:|---:|---:|
| `real-en-40` | 72.5% | 95.0% | 97.5% |

The single r@5 miss is `research: mac mini hardware purchase local LLM memory
bandwidth`: `research` is installed but was outranked by `lab-hardware-cad`
(3D-printed lab parts) and `get-available-resources`. This is a retrieval miss,
not a missing capability.

Caveat: the 40 cases are a hand-picked subset of the 61 unique English queries
in `queries.jsonl`, chosen for a determinable correct answer. They are not the
first 40, and they omit the ambiguous single-token probes (`reviews`, `parse`).
Treat the numbers as a baseline, not as an unbiased sample.

## Verification

- 비영어 질의 3개(`안녕`, `이 답변에 대한 의견을 정리해줘`, `JWT 검증 리뷰`)가 exit 2
- 영어 평가셋 회귀 없음 (`dev-en`, `val-en`, `heldout-en-30`, `fresh3-en`)
- `real-en-40` 기준선이 문서에 기록됨
- `cargo test` green, 제거된 한국어 관련 테스트 정리

## Open

- `cases.json`을 영어로 옮겨 살릴지, 그냥 archive할지
- 이름 가중치 수정 방식 (측정 후)
