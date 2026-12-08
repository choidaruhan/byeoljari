---
title: Roadmap
type: plan
status: approved
updated: 2026-12-08
---

# 로드맵

> 북극성은 **Universal Skill Engine(USE)**이지만, 구현은 **로컬 Skill 하나**에서 시작한다. 각 단계는 이전 단계의 가정을 측정으로 통과한 뒤에만 진행한다.

## 0. 원칙

- **Rust core**: 검색·랭킹·CLI는 Rust. 호스트가 요구하는 어댑터만 얇은 JS/셸로 둔다.
- **Skills first**: `kind`/`transport` 필드는预留하되, 구현은 Skill만.
- **Local-first**: 작업 시점에 네트워크를 타지 않는다. 원격은 백그라운드 동기화.
- **Recommend, don't orchestrate**: 엔진은 무엇을 쓸지 제안한다. 실행 계획은 Agent가 한다.
- **Invisible UX, explicit trust**: 추천은 자동, 원격/미검증 설치·실행은 승인 또는 격리.
- **Measure before expanding**: 새 기능은 negative eval과 회귀 측정을 통과해야 한다.

## 1. 단계 요약

| 단계 | 목표 | 기간(추정) | 핵심 산출물 |
|---|---|---|---|
| **M0** | 로컬 Invisible Router | 1~2주 | `byeol hook`, relevance gate, OpenCode/Claude 어댑터 |
| **M1** | Local Catalog + provenance | 2~3주 | 로컬 메타데이터, trust, 검색 API |
| **M2** | Background remote sync | 1~2개월 | GitHub/skills.sh 동기화, 캐시, **자동 설치 없음** |
| **M3** | Adapter framework + MCP fallback | 1~2개월 | Agent support matrix, Tool/MCP 모드 |
| **M4** | Composition + learning | 이후 | 다중 Skill 힌트, 선택 로그 기반 개선 |
| **M5** | Trust & Safety | M2 이전 필수 | provenance, allowlist, sandbox, audit |
| **M6** | Capability 확장 | 이후 | MCP/Plugin/Tool/Extension |

> 순서 주의: 명세의 "Registry → Recommendation → Adapter → Security → Remote"가 아니라 **UX → Local Catalog → Security → Remote → Adapter → Composition** 순으로 간다. 원격을 붙이는 M2 직전에 M5의 최소 보안 장치가 있어야 한다.

## 2. M0 — Invisible Router (현재)

**목표:** `.agents/skills`에 스킬을 두면, 관련 있는 작업에서만 상위 1~3개를 자동 주입한다. 사용자는 스킬을 몰라도 된다.

**첫 adapter는 OpenCode, 두 번째는 Claude Code.** Core는 host-agnostic이며, 같은 계약 위에 adapter를 추가한다.

**포함:**
- `byeol hook`: stdin JSON → relevance gate → 컨텍스트 블록 또는 빈 출력
- `eval/no-skill.json`: "안녕?", "고마워" 같은 부정 케이스
- OpenCode V2 어댑터 (첫 타깃): `session.hook("prompt")` + `instructions.entry`
- Claude Code 어댑터 (두 번째, 같은 계약): `UserPromptSubmit`
- 주입/로드 로그

**제외:**
- 원격 검색, 자동 설치, SQLite, daemon, MCP, 다중 Skill 조합, 자동 로드

**Exit criteria:**
- `no-skill` 오탐률 < 5% (현재 0/100)
- `real-positive` 주입률 ≥ 50%, `real-negative` 오탐률 0% (precision-first)
- load-after-inject > 60% (M0 후반)
- hook p95 < 100ms (380 스킬)
- 기존 `cases`/`heldout` 회귀 없음
- OpenCode/Claude에서 사용자가 스킬을 몰라도 작업 가능

상세: [`M0 Invisible Router`](../plans/m0-invisible-router/README.md)

## 3. M1 — Local Catalog + Provenance

**목표:** 로컬 스킬의 메타데이터를 표준화하고, 출처·신뢰·버전을 추적한다.

- `capability` 최소 필드: `id`, `name`, `description`, `kind=skill`, `transport=local`, `source`, `trust`, `path`
- 기존 `.skill-lock.json`과 `SKILL.md` frontmatter에서 파생. 저자에게 새 필드를 강요하지 않는다.
- 검색은 기존 Rust lexical + tag matching. 벡터 없음.
- 중복 ID/버전/체크섬 기록.
- `status`에 provenance 요약 추가.

**Exit:** 같은 로컬 Skill을 CLI/API/어댑터에서 동일하게 조회. 원본 파일은 건드리지 않음.

## 4. M2 — Background Remote Sync (보안 게이트 후)

**목표:** 원격 Skill을 **검색 가능한 후보**로 동기화하되, 작업 중 자동 설치/실행은 하지 않는다.

- GitHub/skills.sh/Git provider는 **백그라운드**에서 동기화
- 결과는 로컬 catalog에 `unverified`로 저장
- 작업 시점 검색은 로컬 catalog만
- 설치는 별도 명령 + 사용자 승인
- M5의 provenance/allowlist/scan이 먼저 있어야 한다

**Exit:** 네트워크가 끊겨도 추천이 동작. 원격 후보가 자동 실행되지 않음.

## 5. M3 — Adapter Framework + MCP Fallback

**목표:** Agent별 자동화 수준을 정직하게 관리한다.

| Agent | 방식 | 자동화 수준 |
|---|---|---|
| OpenCode V2 | `session.hook("prompt")` + `instructions.entry` | High |
| Claude Code | `UserPromptSubmit` hook | High |
| Codex/Cursor/Pi | hook 지원 여부 확인, 없으면 MCP/CLI | Medium/Limited |
| 기타 | `byeol hook` stdin/stdout 계약 | Adapter별 |

- `AgentProfile`에 `features: { hooks, skills, mcp, tools, filesystem, dynamicContext }` 명시
- 불가능한 자동화를 "가능한 척"하지 않는다
- MCP는 Skill의 대체가 아니라 **Tool fallback**이다

## 6. M4 — Composition + Learning

**목표:** 단일 Skill 선택이 충분히 정확해진 뒤에만 다중 Skill을 다룬다.

- 먼저 "조합 힌트"만 제공. 실행 계획/런타임은 만들지 않는다.
- 의존성/충돌 메타데이터가 없는 Skill은 조합하지 않는다.
- 로그에서 성공/실패 신호를 수집한 뒤 ranking 가중치를 조정한다.
- `quality`/`reliability`는 데이터가 쌓인 뒤에만 점수화한다.

**Gate:** 단일 Skill load-after-inject > 70%, 잘못된 조합으로 인한 회귀 < 5%.

## 7. M5 — Trust & Safety

**목표:** 원격/미검증 Skill을 다루기 전에 최소 안전 장치를 갖춘다.

- **Provenance**: 저장소, 작성자, 커밋, 체크섬
- **Trust level**: `trusted` / `reviewed` / `unverified` / `blocked`
- **Allowlist**: 의도적으로 노출/사용하는 Skill
- **권한 모델**: filesystem/network/shell 최소 권한
- **승인 지점**: 새 코드 실행, 비밀 접근, 외부 전송
- **Sandbox**: 가능한 Agent의 권한 시스템 활용. 자체 sandbox는 후순위.
- 정적 스캐너는 **보조**다. 프롬프트 인젝션을 완전 탐지한다고 가정하지 않는다.

## 8. M6 — Capability 확장

**목표:** Skill 외 Capability를 같은 catalog에 추가하되, 실행 모델은 분리한다.

| Kind | 실행 |
|---|---|
| `skill` | instruction injection |
| `tool` | tool invocation (MCP/HTTP) |
| `workflow` | agent planning hint (엔진이 실행하지 않음) |
| `knowledge` | context retrieval |

`transport`는 `local`, `git`, `mcp`, `http`, `plugin`으로 분리한다. **MCP는 kind가 아니라 transport다.**

## 9. 결정 게이트

| 결정 | 시점 | 통과 조건 |
|---|---|---|
| 원격 동기화 도입 | M2 | M5 provenance/allowlist, 네트워크 없이도 추천 동작 |
| 벡터 검색 도입 | M2 이후 | lexical r@5가 목표 미달, negative eval 회귀 없음 |
| 다중 Skill 조합 | M4 | 단일 Skill load-after-inject > 70% |
| SQLite/DB 도입 | M1 | JSON/JSONL로 한계가 확인됨 |
| daemon/API 도입 | M2 이후 | 두 번째 소비자(프로세스)가 생김 |
| 자동 선택(엔진이 load 결정) | M4 이후 | 성공/실패 라벨이 충분히 쌓임 |

## 10. 지금 하지 않는 것

- TypeScript로 전체 재작성
- 중앙 Registry 서버
- pgvector/임베딩 선행 도입
- Execution Planner/자체 실행 런타임
- 원격 Skill 자동 설치
- Dashboard

## 11. 기준선

2026-12-08, 380 스킬:

| 세트 | p@1 | r@5 |
|---|---:|---:|
| `cases` | 89.1% | 100% |
| `heldout-ko-30` | 73.3% | 80.0% |
| `heldout-en-30` | 100% | 100% |
| `fresh3-en` | 65.0% | 90.0% |

이 수치는 M0 이후에도 회귀 기준으로 사용한다. `heldout-*`는 수정하지 않는다.
