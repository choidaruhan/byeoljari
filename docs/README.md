# byeoljari 문서

이 디렉터리는 **현재 무엇이 구현되어 있고, 무엇을 왜 만들 것인가**의 단일 진입점이다. 코드가 바뀌면 관련 문서를 같이 갱신한다.

## 한 줄 상태

| 구분 | 내용 |
|---|---|
| **현재** | 로컬 스킬 검색/숨김/로드 CLI `byeol` v0.3.2 (Rust) |
| **다음** | `.agents/skills`에 스킬을 두면 관련 있을 때만 자동 추천하는 **M0 Invisible Router** |
| **북극성** | 어떤 Agent에서든 동작하는 **Universal Skill Engine (USE)** |

## 읽는 순서

1. [`architecture.md`](./architecture.md) — 지금 구현된 것 (as-is)
2. [`roadmap.md`](./roadmap.md) — M0~M6 단계와 결정 게이트
3. [`rules.md`](./rules.md) — 불변 규칙, 평가 위생, 보안 경계
4. [`plans/2026-12-08-m0-invisible-router.md`](./plans/2026-12-08-m0-invisible-router.md) — **지금 할 일**
5. [`design/2026-12-08-universal-skill-engine.md`](./design/2026-12-08-universal-skill-engine.md) — 장기 비전
6. [`plans/2026-12-08-retrieval-quality.md`](./plans/2026-12-08-retrieval-quality.md) — 검색 품질/피드백 초안 (보류)

## 문서 상태

| 문서 | 상태 | 의미 |
|---|---|---|
| `architecture.md` | Living | 구현이 바뀌면 갱신 |
| `roadmap.md` | Living | 단계/게이트 변경 시 갱신 |
| `rules.md` | Living | 규칙 추가/변경 시 갱신 |
| `plans/2026-12-08-m0-invisible-router.md` | Proposed | 승인 후 구현 |
| `design/2026-12-08-universal-skill-engine.md` | Proposed | 북극성, 구현 아님 |
| `plans/2026-12-08-retrieval-quality.md` | Draft v1 | 보류, 일부 수정 필요 |

## 지금 결정할 것

- **M0 범위 승인**: 로컬 전용 + OpenCode/Claude hook + relevance gate. 원격/DB/daemon 없음.
- **OpenCode adapter 허용**: OpenCode의 native hook은 JS/TS 플러그인만 지원한다. 코어는 Rust로 두고, 어댑터만 얇은 JS shim으로 두는 것을 허용하는가?
- **주입 정책**: 최대 3개, 메타데이터(id + 한 줄 설명)만. 본문은 `byeol load` 시점에만.

## 관련 문서

- [`../README.md`](../README.md) — 사용자용 소개/설치/사용법
- [`../CHANGELOG.md`](../CHANGELOG.md) — 릴리스 노트
