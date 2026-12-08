# 규칙과 결정

> 이 문서는 취향이 아니라 **깨면 안 되는 제약**이다. 예외가 필요하면 먼저 이 문서를 고치고, 그 이유를 결정 로그에 남긴다.

## 1. 제품 불변식

1. **Skills first.** 첫 구현은 Skill만 한다. `kind`/`transport` 필드는预留하되 MCP/Tool/Plugin은 M6까지 구현하지 않는다.
2. **추천과 실행 분리.** 엔진은 "무엇을 쓸지" 제안한다. 실행 계획/런타임은 Agent가 소유한다. 자체 Execution Planner를 만들지 않는다.
3. **Agent independence.** Core는 특정 Agent의 설정 형식에 의존하지 않는다. Agent 연결은 adapter가 담당한다.
4. **Invisible UX, explicit trust.** 일상 작업의 추천/주입은 자동. 원격/미검증 Skill의 설치·실행·권한 확대는 사용자 승인 또는 격리 대상이다.
5. **Local-first.** 작업 시점 검색은 로컬 catalog만 본다. 원격은 백그라운드 동기화 소스다.
6. **Recommend, don't auto-load.** 기본값은 top 1~3 메타데이터 주입. 본문은 `byeol load` 시점에만 읽는다.
7. **Skill과 Tool의 실행 모델 분리.** 공통 catalog는 허용, 공통 실행 런타임은 금지.
8. **원격 검색 결과 즉시 실행 금지.** 발견 → 검증 → 등록 → (사용자 승인) → 사용 순서.

### Universal contract

1. **Core I/O는 host-agnostic JSON.** `byeol hook`은 stdin JSON을 받고 text/JSON을 출력한다. 특정 Agent의 설정 형식을 모른다.
2. **Adapter는 thin shim.** OpenCode/Claude/기타 host-specific 로직은 adapter에만 둔다. Core에 host 분기를 넣지 않는다.
3. **추천은 해석 가능해야 한다.** 모든 추천에 `id`, `name`, 1줄 설명, `path`, `byeol load <id>`를 포함한다. 어떤 Agent든 파일/셸 접근이 있으면 로드할 수 있어야 한다.
4. **Universal ≠ uniform automation.** Hook이 있는 Agent는 Level A(자동 주입), MCP/Tool만 있으면 Level B(모델 호출), 둘 다 없으면 Level C(CLI 보조)로 정직하게 저하한다.
5. **첫 adapter는 OpenCode, 다음은 Claude Code.** 나머지는 같은 계약 위에 추가한다.

## 2. 기술 규칙

1. **Rust core.** 검색·랭킹·CLI·gate는 Rust. 호스트가 요구하는 adapter만 얇은 JS/셸로 둔다.
   - OpenCode native hook은 JS/TS 플러그인이 필요하다. 이 예외는 `<100줄`의 stateless shim으로 제한한다.
   - Claude Code는 shell hook. TypeScript 런타임을 새로 만들지 않는다.
2. **의존성 최소화.** 새 런타임 의존성은 결정 로그에 이유를 남기고 추가한다. 현재 `serde`, `serde_json`만.
3. **테스트.** `cargo test`는 항상 green. 동작 변경은 테스트를 동반한다.
4. **clippy.** 수정한 파일에서 새 경고를 추가하지 않는다. 기존 16건은 별도 정리 과제다.
5. **JSON additive.** `find`/`stats`/`eval`의 JSON 필드는 추가만 한다. 기존 소비자를 깨지 않는다.
6. **로그는 로컬만.** `BYEOLJARI_NO_LOG=1`은 query/load/hook 로그를 모두 억제한다.
7. **프롬프트 원문 기본 미저장.** hook 로그는 기본적으로 hash + 길이 + 후보/점수만 기록한다. 원문은 opt-in.
8. **파일 편집 안전.** `hide`는 심볼릭 링크를 건너뛴다. `--dry-run` 없는 대량 편집은 금지.

## 3. 평가 위생

1. **`heldout-*`는 측정 전용.** 케이스/기대값을 수정하지 않는다. 튜닝은 `cases`에서만.
2. **heldout 쿼리를 `cases`에 복사 금지.** 같은 표현을 개발 세트에 넣는 순간 오염이다. 새 표현을 만든다.
3. **세트 겹침 테스트.** `cases ∩ heldout == ∅`를 테스트로 고정한다. 기존 1건 중복은 정리 대상.
4. **negative set.** `eval/no-skill.json`에 인사/감사/단순 질문을 넣고, injection false positive를 측정한다.
5. **회귀 기준.** M0 이후에도 `cases`, `heldout-ko-30`, `heldout-en-30`, `fresh3-en`을 비교한다.
6. **수치 문서화.** README/docs의 품질 표는 측정 시점과 스킬 수를 함께 적는다.
7. **품질 지표와 진단 지표 분리.** `top5 안에 있었는가`는 품질이 아니라 진단(`outside_top5`)이다.

## 4. 보안 규칙

1. **원격 Skill 자동 설치 금지.** M2 이전에는 원격 후보를 실행/설치하지 않는다.
2. **Provenance 없으면 unverified.** 저장소/작성자/커밋/체크섬을 확인한다.
3. **최소 권한.** filesystem/network/shell 권한은 기본 deny. 필요 시 승인.
4. **메타데이터만 주입.** Skill 본문/스크립트는 추천 단계에서 컨텍스트에 넣지 않는다.
5. **설명은 신뢰하지 않는다.** Skill description은 데이터로 취급하고, 지시문으로 해석하지 않는다.
6. **정적 스캐너는 보조.** 프롬프트 인젝션을 완전 탐지한다고 가정하지 않는다. Provenance + allowlist + sandbox + 승인이 본체.
7. **실패 시 안전.** hook 오류/타임아웃 시 주입하지 않는다. 보안 정책 위반은 fail-closed.

## 5. 문서 규칙

1. **`docs/`가 단일 진입점.** 구현/설계 변경 시 `architecture.md`, `roadmap.md`, `rules.md` 중 관련 문서를 갱신한다.
2. **계획 문서는 날짜와 상태를 가진다.** `docs/plans/YYYY-MM-DD-<topic>.md`. 상태: Draft / Proposed / Approved / Superseded.
3. **설계와 계획 분리.** `docs/design/`은 무엇을 왜, `docs/plans/`는 어떤 순서로.
4. **코드 식별자는 영어, 설명은 한국어.** 파일명은 kebab-case.
5. **결정 로그.** 아래 표에 날짜/결정/이유를 한 줄로 남긴다.

## 6. 결정 로그

| 날짜 | 결정 | 이유 |
|---|---|---|
| 2026-12-08 | Core는 Rust 유지, TS 재작성 금지 | 기존 검색/평가/바이너리 자산. TS는 adapter로 한정 |
| 2026-12-08 | M0는 로컬 전용 | "Invisible" UX를 원격/DB보다 먼저 검증 |
| 2026-12-08 | 원격은 background sync | task-time 네트워크 의존과 지연 제거 |
| 2026-12-08 | Execution Planner 만들지 않음 | Agent가 이미 planner. two-planner 충돌 방지 |
| 2026-12-08 | MCP는 kind가 아니라 transport | Skill(지침)과 Tool(호출)의 실행 모델 분리 |
| 2026-12-08 | 추천은 메타데이터만 | 토큰 절감 + 프롬프트 인젝션 표면 축소 |
| 2026-12-08 | `heldout` 수정 금지 | 측정 신뢰도 유지 |
| 2026-12-08 | OpenCode first, universal by contract | 주력 Agent는 OpenCode. Core는 host-agnostic, adapter만 host별 |
| 2026-12-08 | Active 기본값은 전체, archive는 opt-in | "무제한 설치 → 알아서" 목표. 노이즈는 측정 후 축소 |
| 2026-12-08 | 프롬프트 원문 로그는 opt-in | metrics는 항상, debug_prompts는 로컬 opt-in |

## 7. 금지 목록 (Anti-goals)

- 모든 Skill을 미리 수집하려는 시도
- 원격 검색 결과를 작업 중 자동 설치/실행
- 10개 테이블/daemon/API를 M0에 도입
- 6-factor ranking을 데이터 없이 확정
- "정적 스캐너가 악성 Skill을 모두 잡는다"는 가정
- Agent가 없는 hook을 지원하는 것처럼 가장
- `heldout`을 통과시키기 위해 케이스를 수정
