---
title: Architecture Overview
type: architecture
status: approved
updated: 2026-12-08
---

# 아키텍처 (As-Is)

> 현재 구현된 `byeoljari` v0.3.2의 구조. 미래 설계는 [`Universal Skill Engine`](../design/universal-skill-engine.md)을 본다.

## 1. 한 줄 정의

**에이전트의 스킬 카탈로그를 프롬프트에서 숨기고, 작업이 들어오면 로컬에서 검색해 필요한 1~2개만 로드하게 하는 라우터.**

- 380개 스킬 설명(약 40k 토큰)을 코어 6개(약 780 토큰)로 줄인다.
- 검색은 네트워크/모델 없이 로컬에서 ~20ms.
- 숨겨도 설치는 유지되고 ID로 로드할 수 있다.

## 2. 저장소 구조

```
byeoljari/
├── src/
│   ├── main.rs        CLI, 명령 디스패치, 로깅, stats
│   ├── search.rs      발견·토크나이즈·동의어·스코어링 (핵심)
│   ├── visibility.rs  hide/show/status (frontmatter 편집)
│   └── eval.rs        precision@1 / recall@3/@5
├── eval/              12개 평가 세트 (630 케이스)
├── aliases/default.json
├── js/                v0.1.0에서 동결된 참조 포트
├── .github/workflows/ ci.yml, release.yml
├── Cargo.toml         의존성: serde, serde_json
└── README.md / CHANGELOG.md / docs/
```

Rust 2024. 런타임 의존성은 `serde`, `serde_json` 둘뿐이다. CLI 파서, 검색, 설정 로더를 직접 구현했다.

## 3. 실행 흐름

```
byeol find "다크모드 색이 이상해요"
  → default_roots()      OpenCode 우선순위로 스킬 루트 수집
  → load_skills()        SKILL.md 파싱 → ID 중복 제거(뒤 루트 승리)
  → build_query()        한국어→영어 동의어 확장 + 쿼리 단위 분해
  → bm25_rank()          IDF 가중 필드 스코어링
  → top-N 출력            + queries.jsonl 로그
  → 모델 판단             byeol load <id> 또는 호스트 skill 도구
```

`find`(검색)와 `load`(로드)의 분리가 핵심이다. 검색은 후보만 주고, 최종 선택은 모델이 한다.

## 4. 모듈

### `search.rs`

**루트 발견 (`default_roots`)**

OpenCode와 동일한 우선순위(낮음→높음):

1. `~/.claude/skills`
2. `<ancestor>/.claude/skills`
3. `~/.agents/skills`
4. `<ancestor>/.agents/skills`
5. `~/.config/opencode/skills`
6. `<ancestor>/.opencode/skills`

`BYEOLJARI_SKILLS` 또는 `--root`가 있으면 발견을 대체한다.

**스킬 발견 (`walk_skill_dir`)**

- 최대 6단계 깊이
- 루트 바로 아래 `*.md`는 플랫 스킬
- 하위 디렉터리의 `SKILL.md`는 디렉터리명을 ID로 사용
- 숨김 디렉터리, `node_modules`, 심볼릭 링크는 건너뜀
- 같은 ID는 나중 루트가 이김

**토크나이저 (`tokenize`)**

| 처리 | 예 |
|---|---|
| 스크립트 경계 분리 | `PPT를` → `ppt`, `를` |
| 조사 제거 | `테스트가` → `테스트` |
| 한글 바이그램 | `코드베이스` → `코드`, `드베`, ... |
| 영어 어간 | `planning` → `plan`, `parsing` → `parse` |
| 복수/과거형 | `vulnerabilities` → `vulnerability` |
| 알파넘 분리 | `last30days` → `last`, `30`, `days` |

**쿼리 계획 (`build_query`)**

- `QueryUnit` 단위로 쿼리 단어를 분해
- `SYNONYMS`: 한국어→영어 브리지 (약 160쌍)
  - 한국어 키는 최장 접두사 매칭
  - 영어 키는 완전 토큰 매칭
- 강한 의도어 0.85 / 일반 0.55
- `security: ...` 형태의 capability label은 0.6 소프트 사전확률
- 라벨은 coverage unit에 포함하지 않음

**스코어링 (`bm25_rank`)**

이름과 달리 고전 BM25는 아니다. IDF 가중 합 + 휴리스틱이다.

```
idf(t)      = ln(1 + N / df(t))
field hit   = id 3.0 (3글자 이하면 1.8) > name 2.6 > alias 2.2 > description 1.0
desc 정규화 = 1 / sqrt(1 + desc_tokens/30)
phrase 보너스 = 설명 3.5 / ID 4.0
다중 매칭     = 0.6 × (matched - 1)
coverage     = 0.55 + 0.45 × (매칭된 unit / 전체 unit)
포맷 보너스   = xlsx/docx/pptx/pdf ID 정확 일치 시 +12
번역 스킬     = `-ko`, `-ja` 등 접미사 ID는 ×0.25
```

### `visibility.rs`

파일을 지우지 않고 frontmatter 한 줄만 추가한다.

```yaml
disable-model-invocation: true  # byeoljari
```

- `hide`: 코어가 아닌 모든 정의(중복 ID 포함)에 플래그 추가
- `show`: `# byeoljari` 마커가 붙은 줄만 제거 → 원본 복원
- `# skill-router` 레거시 마커 자동 마이그레이션
- 닫는 `---`는 정확히 `---`인 줄만 인정
- 심볼릭 링크는 쓰기 직전 재검사 후 스킵
- `plan()`(순수 계산)과 `apply()`(쓰기) 분리 → `--dry-run`

`status`는 정의 수/유효 스킬 수, 라우터 숨김/스킬 자체 숨김, 중복 ID, 미관리 소스(`.hermes/skills`, `.claude/plugins`, OpenCode npm 캐시)를 보여준다.

### `main.rs`

| 명령 | 역할 |
|---|---|
| `find` | 검색 + JSONL 로그 |
| `load` | 본문 + base dir + 지원 파일 목록 |
| `hide`/`show` | 카탈로그 숨김/복원 (`--dry-run`) |
| `status` | 유효 스킬·중복·미관리 소스 |
| `eval` | 12개 세트, 도메인별 breakdown, `--verbose`/`--json` |
| `stats` | 쿼리 로그 집계 (zero rate, top1 score, miss 그룹) |

CLI 파서는 직접 구현했다. `validate_args`가 허용 옵션/값 필요 옵션/위치 인자를 검사하고, 잘못된 입력은 exit code 2.

**로깅**: `$XDG_DATA_HOME/byeoljari/`의 append-only JSONL.
`queries.jsonl`(검색), `hook.jsonl`(hook 결정), `loads.jsonl`(로드/adoption), `last_hook.json`(상관용). `BYEOLJARI_NO_LOG=1`로 끄고, `BYEOLJARI_LOG_PROMPT=1`이면 hook 로그에 원문을 추가한다.

### `eval.rs`

- 지표: precision@1, recall@3, recall@5
- 세트는 `include_str!`로 바이너리에 내장
- 12개 세트, 총 630 케이스
- `expect`는 단일 정답이 아니라 허용 가능한 스킬 집합
- 설치되지 않은 기대 스킬은 경고

## 5. 데이터·설정 표면

| 표면 | 내용 |
|---|---|
| `BYEOLJARI_SKILLS` | 루트 경로 목록 (발견 대체) |
| `--root` | 반복 지정 가능한 루트 |
| `BYEOLJARI_ALIASES` | 사용자 alias 파일 |
| `BYEOLJARI_NO_ALIASES` | alias A/B 비활성화 |
| `BYEOLJARI_NO_LOG` | 쿼리 로그 비활성화 |
| `XDG_DATA_HOME` | 로그 위치 |
| `~/.config/byeoljari/aliases.json` | 번들 alias에 추가 병합 |

## 6. 현재 측정값 (2026-12-08, 380 스킬)

| 세트 | p@1 | r@3 | r@5 |
|---|---:|---:|---:|
| `cases` (개발, 46) | 89.1% | 100% | 100% |
| `heldout-ko-30` | 73.3% | 80.0% | 80.0% |
| `heldout-en-30` | 100% | 100% | 100% |
| `fresh3-en` | 65.0% | 80.0% | 90.0% |

- 테스트: 79개 (search 47, hook 10, main 13, visibility 8, eval 1)
- `find` 응답: 약 20ms (380 스킬)
- `heldout-ko-30` security: 0/3

## 7. 현재 한계

- **lexical retrieval**: 번역이 나쁘면 검색도 나쁘다. 한국어 어휘 공백이 큼.
- **r@5가 상한**: 정답이 top 5에 없으면 모델이 고를 수 없다. 한국어는 20%가 여기 해당.
- **피드백 루프 없음**: `find`의 top1만 기록하고, 모델이 실제로 `load`한 스킬은 기록하지 않는다.
- **near-duplicate**: TDD 3종, 디자인 4종 같은 모호성.
- **main.rs 비대**: 1,000줄에 CLI·로깅·stats·eval 로딩이 모두 있다.
- **clippy**: 최신 toolchain 기준 16건의 기존 경고. CI는 `cargo test`만 돌린다.
- **문서 드리프트**: README 품질 표가 일부 오래됐다.

## 8. 변경 지점 가이드

| 하려는 일 | 보는 곳 |
|---|---|
| 검색 품질 | `search.rs`의 `build_query` → `bm25_rank` → `SYNONYMS` |
| 스킬 숨김/복원 | `visibility.rs`의 `hide`/`unhide`/`plan`/`apply` |
| CLI 명령 추가 | `main.rs`의 `main` match + `validate_args` |
| 평가 세트 추가 | `main.rs`의 `EVAL_SETS`/`eval_text` + `eval/` |
| 자동 추천 (M0) | `../plans/m0-invisible-router/README.md` |

## 9. 관련 문서

- [Roadmap](../project/roadmap.md)
- [Rules](../rules.md)
- [M0 plan](../plans/m0-invisible-router/README.md)
- [Universal Skill Engine](../design/universal-skill-engine.md)
