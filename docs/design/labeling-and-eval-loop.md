---
title: 사용 라벨링과 평가셋 순환
type: design
status: Proposed
updated: 2026-12-09
---

# 사용 라벨링과 평가셋 순환 (0.7.0)

## 1. 의도

실사용 검색을 사람이 평가하고, 그 평가를 재현 가능한 평가셋으로 승격해서
검색 품질을 같은 기준으로 계속 비교할 수 있게 만든다.

```
사용 find/recommend → queries.jsonl → byeol label → labels.jsonl(로컬)
      → 검증·승격 → eval/*.json(git) → 회귀 테스트 → 다음 실험
```

0.7.0은 **검색 알고리즘을 바꾸지 않는다.** BM25가 어떤 검색에서 실패하는지를
믿을 수 있게 만드는 것이 목적이다. 지표 노출과 임계값 확정은 라벨이 쌓인 뒤
(0.7.1)로 미룬다.

## 2. 목표 / 비목표 / 안티골

### 목표

- `byeol label`로 실사용 검색 한 건을 평가하고 로컬에 append-only로 남긴다.
- 로컬 라벨에서 검증된 사례를 기존 `eval/*.json` 형식으로 승격한다.
- `byeol misses`가 평가 후보와 노이즈(비영어·입력 거부)를 구분한다.
- 어떤 알고리즘(BM25·Dense·Hybrid·Reranker·Judge)을 넣어도 같은 기준으로
  비교할 수 있는 평가셋을 만든다.

### 비목표

- BM25, 토크나이저, 가중치, `LOW_SCORE` 변경
- Dense/hybrid 검색, reranker 도입
- judge 프롬프트/모델 변경
- 자동 임계값 튜닝, 자동 라벨링

### 안티골 (실패로 간주)

- `heldout-*`/`real-en-40`을 결과가 좋아지도록 수정하는 것
- 실사용 `queries.jsonl` 원문을 그대로 git에 커밋하는 것
- 사람 확인 없이 로그에서 평가셋을 자동 생성하는 것
- 라벨 없이 지표 임계값을 고정하는 것

## 3. 제약

- **의존성**: `serde`, `serde_json`만. 새 crate 없음.
  - 해시는 FNV-1a 64-bit를 직접 구현한다(표준 라이브러리 `DefaultHasher`는
    버전 간 값이 보장되지 않아 영구 키로 쓰지 않는다).
  - 대화형 입력은 `std::io::stdin` 한 줄 읽기로 구현한다.
- **영어 전용**: 비영어 질의는 검색 전에 exit 2로 거부된다. 따라서
  비영어 입력은 라벨링 대상이 아니라 `misses` 분류에서 제외한다.
- **JSON additive**: `find`/`stats`/`eval`/`misses`의 기존 필드는 유지한다.
- **로그는 로컬만**: `BYEOLJARI_NO_LOG=1`이면 query/load/label 로그를 모두
  쓰지 않는다.
- **평가 위생**: `heldout-*`/`real-en-40`은 측정 전용이며 승격 대상이 아니다.
  승격은 `dev-en` 또는 새 set으로만 한다.

## 4. 접근 비교

| 접근 | 내용 | 장점 | 단점 |
|---|---|---|---|
| A. repo-only | 라벨을 `eval/labels.jsonl`에 바로 커밋 | 즉시 공유·재현 | 로컬 사용 이력이 그대로 공개되고, 커밋 전 검증 단계가 없다 |
| B. local-only | `~/.local/share/byeoljari/labels.jsonl`에만 저장 | 간단, 프라이버시 | 기계마다 달라 "재현 가능한 평가셋" 목표를 못 이룬다 |
| **C. local + promotion** | 로컬에 평가 이력을 쌓고, 검증된 사례만 `eval/`로 승격 | 목적 분리, 재현성, 프라이버시 | export/승격 절차가 필요 |

**C를 선택한다.** 0.7.0에서는 자동 동기화 파이프라인 없이, 로컬 수집과
평가셋 동결의 **경계만** 구현한다.

## 5. 확정 결정

### 5.1 저장 위치와 역할

| 데이터 | 위치 | 수명 |
|---|---|---|
| 검색 원본 | `$XDG_DATA_HOME/byeoljari/queries.jsonl` (기본 `~/.local/share/byeoljari`) | 계속 증가, 로테이션 가능 |
| 사람 평가 | `.../byeoljari/labels.jsonl` | append-only |
| 공식 평가셋 | `eval/*.json` (git) | 검증 후 동결 |
| 라벨 정의/이력 | `eval/LABELS.md` | 수동 갱신 |

새 공식 포맷을 만들지 않는다. 승격 결과는 기존 `eval::Case`
(`{"query", "expect": [...], "domain"}`) 형식을 그대로 쓴다.

**0.7.0의 소비 경로는 `byeol eval --file <path>`다.** `eval/*.json`에 파일을
두고 `--file`로 즉시 측정하는 것까지가 승격이다. `EVAL_SETS`/`eval_text`에
컴파일로 임베드하는 일(새 내장 set 등록)은 0.7.0 범위 밖이며, 필요해지면
`src/main.rs`와 `EVAL_SETS.len()` 테스트를 함께 고치는 별도 작업으로 한다.

### 5.2 식별자

`queries.jsonl`에 다음 필드를 additive로 추가한다.

```json
{
  "event_id": "q-18f3a2c9d4e5-4f21",
  "query_key": "recommend:9b2c1d7e4a6f8801",
  "query_norm": "review jwt",
  "command": "recommend",
  "query": "review jwt"
}
```

- `event_id`: 검색 실행 1회의 고유 키. `q-{unix_nanos:x}-{pid:x}`로 생성한다.
- `query_key`: 같은 의도 그룹. `{command}:{fnv1a64(normalized_query):016x}`.
  - 정규화: 소문자화, 앞뒤 공백 제거, 연속 공백을 하나로 축약.
  - `command`를 포함하는 이유: `find`와 `recommend`는 judge 유무 때문에 결과가
    다르므로 같은 질의라도 다른 이벤트로 묶인다.
  - **해시는 인덱스일 뿐이다.** 해시만으로 원본 동일성을 확정하지 않는다.
    로그와 라벨에 `query_norm`(정규화된 원문)을 함께 저장하고, 그룹의 최종
    동일성은 `(query_key, query_norm)` 쌍으로 검증한다. 해시 충돌이 나도
    서로 다른 질의가 한 그룹으로 합쳐지지 않는다.
- `label_id`: 평가 기록 1회의 고유 키. `l-{unix_nanos:x}-{pid:x}`.
- **기존 902줄(필드 없음)**: 읽을 때만 `legacy-{row_hash:016x}-{occurrence}`
  형태로 합성한다. 파일에 다시 쓰지 않는다. 행 번호는 로테이션에 취약하므로
  쓰지 않는다.
- 라벨은 `event_id`(정확한 실행)와 `query_key`(의도 그룹)를 함께 저장한다.
  한 번의 평가는 한 `event_id`에 붙지만, 그룹 통계는 `query_key`로 낸다.

### 5.3 라벨 스키마

```json
{
  "label_id": "l-18f3a2c9d4e5-4f21",
  "event_id": "q-18f3a2c9d4e5-4f21",
  "query_key": "find:9b2c1d7e4a6f8801",
  "query_norm": "review jwt",
  "query": "review jwt",
  "command": "find",
  "verdict": "bad",
  "issue": "ranking_failure",
  "scope": "event",
  "expected_skills": ["exploiting-jwt-algorithm-confusion-attack"],
  "observed_top5": ["code-review", "security-audit"],
  "evaluator": "choidaruhan",
  "note": "",
  "judged_at": "2026-12-09T17:00:00Z"
}
```

`observed_top5`를 라벨에 함께 저장한다. 로그가 로테이션돼도 라벨이
자기완결적이어야 지표를 다시 계산할 수 있다.

#### verdict × issue 제약

| verdict | issue | 의미 | 지표 포함 |
|---|---|---|---|
| `good` | `null` | 검색 성공 | 포함 (relevant) |
| `bad` | `retrieval_failure` | 정답이 있는데 후보에 없음 | 포함 |
| `bad` | `ranking_failure` | 후보에는 있으나 top5 밖/하위 | 포함 |
| `unanswerable` | `catalog_gap` | 라이브러리에 정답이 없음 | coverage만 |
| `ambiguous` | `ambiguous_query` | 질의 자체가 불명확 | 제외 |
| `uncertain` | `null` | 사람이 판단하기 어려움 | 제외 |

- `issue`는 verdict에 종속된다. 위 조합 외에는 `label` 명령이 거부한다.
- `expected_skills`는 "검색 결과에 들어 있던 스킬"이 아니라 "사람이 인정한
  정답 집합"이다. `relevant_skills` 대신 이 이름을 쓴다.
- 같은 `event_id`를 다시 평가하면 기존 줄을 지우지 않고 새 줄을 추가한다.
  - **유효 라벨 = 파일 순서상 마지막 레코드**(latest wins). `label_id`는 레코드
    고유성만 보장하며 정렬 키로 쓰지 않는다(타임스탬프 동률 가능).
  - 이전 레코드는 감사·변경 이력으로 보존한다. 삭제/수정 명령은 두지 않는다.
  - `evaluator`는 `$USER`(없으면 `unknown`), `judged_at`은 UTC RFC3339로 남긴다.
  - `--stats`/`--export`는 유효 라벨만 집계한다.
- `scope`는 라벨이 다루는 범위다.
  - `event`(기본): 그 실행 하나에 대한 평가.
  - `group`: `query_key` 그룹 전체에 대한 결정. 그룹 내 실행 라벨이 서로 다를 때
    사람이 내리는 최종 판단이며, 같은 그룹의 마지막 `group` 라벨이 이긴다.
  - **실행별 latest-wins는 `event` 라벨에만 적용한다.** 그룹 대표를 고를 때
    실행 라벨을 조용히 최신순으로 고르지 않는다(5.5.1 충돌 규칙).

### 5.4 `misses` 분류

| kind | 판정 | 기본 표시 | 라벨 대상 |
|---|---|---|---|
| `zero-result` | 결과 0건, 영어 통과 | 표시 | 예 |
| `low-score` | top1 < `LOW_SCORE` | 표시 | 예 |
| `non-english` | 한글 포함 (역사 기록) | 숨김 (`--all`로 표시) | 아니오 |

`kind`는 하나만 갖는다. **`legacy`는 kind가 아니라 불리언 표기**다.
`event_id` 또는 `command`가 없으면 `legacy: true`를 붙이되, kind는
`zero-result`/`low-score`/`non-english` 중 하나로 그대로 계산한다. 이렇게 해야
현재 12건의 분포(비영어 9, `zero-result` 2, `low-score` 1)가 보존되고,
`misses --json`의 기존 `kind` 집합도 깨지지 않는다(필드 추가만).

현재 12건의 실제 구성: 고유 12건 중 9건이 비영어, `x`/`PPT`는
의미 없는 입력이지만 영어 가드를 통과하므로 `zero-result`로 남는다. `label`
대상에서 자동 제외하지 않고 사람이 건너뛴다(5.4.1). 실제 영어 검색 약점은
`review jwt`(top1 4.6, 2회) 하나다. 따라서 과거 12건을 "첫 평가셋"으로 쓰지
않는다. `review jwt`를 먼저 평가하고, 성공 사례를 표본 추출해 함께 라벨링한다.

#### 5.4.1 노이즈 범위

0.7.0에서 자동으로 숨기는 노이즈는 **비영어뿐**이다. `x`, `PPT` 같은 짧은
영어 입력은 `zero-result` 후보로 남기고 사람이 판단한다. 길이·의미 기반
휴리스틱은 데이터가 쌓인 뒤(0.8.0 이후) 별도로 검토한다. 이는 0.7.0의
"후보와 노이즈 분리"가 완전 자동화가 아니라 **비영어 분리까지**라는 뜻이다.

초기 6건(약점 1 + 성공 5)은 **탐색용 표본**이다. 통계적 유의성을 주장하지
않는다. 라벨이 쌓이면 `command`(find/recommend) × `verdict`(good/bad) 층으로
표본을 늘리고, 층별 표본 수를 `label --stats`에 함께 표시한다.

### 5.5 CLI

| 명령 | 기능 |
|---|---|
| `byeol label --list [--limit N] [--all] [--labeled] [--conflicts] [--json]` | 미평가/충돌 `query_key` 그룹 목록 |
| `byeol label --sample N [--seed S] [--include-eval]` | 성공 표본 추출(아래 규칙) |
| `byeol label <event_id> --verdict <v> [--issue <i>] [--skills a,b] [--note "..."] [--scope event\|group]` | 비대화형 평가 |
| `byeol label --interactive [--limit N]` | TTY에서 한 건씩 순회 |
| `byeol label --stats [--json]` | verdict/issue 분포, 미평가 수, 층별 n |
| `byeol label --export [--out <path>]` | `eval::Case` 형식 후보 생성 (`find`만) |
| `byeol eval --file <path>` | 빌드 없이 승격 후보를 즉시 측정 |

비대화형 플래그를 1차 인터페이스로 둔다. 스크립트·테스트가 가능해야 한다.
`--interactive`는 stdin이 TTY가 아니면 exit 2로 거부한다.

#### 5.5.1 분석 단위

- **`label --list`는 `query_key` 그룹을 열거한다.** 각 행은 그룹, 실행 횟수,
  대표 `event_id`(최신 실행), top5 요약을 보여준다.
- **라벨은 `event_id`에 붙는다**(그룹의 특정 실행). 한 그룹의 다른 실행도
  개별로 평가할 수 있다. `--scope group`은 특정 실행을 가리키되 그룹 결정으로
  기록한다.
- **`--stats`/`--export`/미평가 수/30건 게이트는 `query_key` 그룹 단위**로
  센다. 그래야 `review jwt` 2회 실행이 p@1을 두 번 세지 않는다.
- **그룹 대표 라벨 결정 순서:**
  1. 마지막 `scope=group` 라벨이 있으면 그것.
  2. 없으면 그룹 내 `scope=event` 유효 라벨이 모두 같은
     `(verdict, issue, expected_skills)`면 그것.
  3. 라벨이 하나뿐이면 그것.
  4. 실행 라벨이 서로 다르면 **`conflicted`로 표시하고 대표를 정하지 않는다.**
     `--export`에서 제외하고, `--stats`/`--list --conflicts`에 드러낸다.
     자동으로 최신 라벨을 고르지 않는다. 해결은 사람이 `--scope group`으로
     그룹 결정을 추가하는 것이다.
- **실행별 결과 보존:** 그룹 대표 라벨과 별개로, 각 실행의 `top5`/점수는
  `event_id` 기준으로 원본 로그에 남는다. 그룹 대표 라벨을 개별 실행의 성능
  측정값으로 해석하지 않는다. 실행 간 결과 차이는 이후 안정성/변동성 분석에
  쓴다.
- `--all`은 `non-english` 그룹까지 포함한다. `--labeled`는 이미 유효 라벨이
  있는 그룹까지 포함한다(기본은 미평가만).

#### 5.5.2 성공 표본 규칙

- `label --sample N --seed S`는 **미평가 `query_key` 그룹**에서 결정론적으로
  N개를 고른다(같은 seed → 같은 표본).
- 기본적으로 임베드된 `eval/*.json`에 이미 있는 `query_norm`은 제외한다
  (기존 평가셋과 중복되지 않는 표본). `--include-eval`로 해제한다.
- 실패 후보(5.4)와 성공 후보를 구분해 뽑을 수 있도록 `--kind
  zero-result|low-score|success` 필터를 둔다. 초기 5건은 `--kind success`.
- "무작위"는 손으로 고르는 것이 아니라 이 명령으로 뽑는다. seed를 라벨
  노트나 커밋에 남겨 재현 가능하게 한다.

#### 5.5.3 export 규칙

- `--export`는 `verdict`가 `good`/`bad`이고 `expected_skills`가 비어 있지 않은
  **유효 라벨**만 낸다. 그룹당 `Case` 1개(대표 라벨 기준), 중복 없음.
- **`conflicted` 그룹은 내보내지 않는다.** 제외한 그룹 수와 `query_key`를
  stderr에 요약한다. `--stats`에도 `conflicted` 수를 낸다.
- **`command == find` 라벨만 낸다.** `eval::run`은 `bm25_rank`로 채점하므로
  `recommend`(coverage 필터 + judge) 라벨을 섞으면 재현이 깨진다. `recommend`
  라벨은 0.7.0에서 로컬 분석용으로만 남긴다. `--export --command recommend`는
  이유를 출력하고 exit 2로 거부한다.
- 파일명 기본값은 `eval/labels-YYYY-MM-DD.json`. 기존 파일이 있으면 덮어쓰지
  않고 `-2`, `-3` 접미사를 붙인다.
- `--export`는 `eval/LABELS.md` 갱신 문구를 stdout에 안내하되 파일을 직접
  수정하지 않는다.

### 5.6 지표 (0.7.1, 라벨 축적 후)

라벨이 있을 때만 계산한다. 0.7.0에서는 `label --stats`의 분포까지만 낸다.

| 지표 | 정의 |
|---|---|
| Recall@5 | `expected_skills` 중 top5에 든 비율 (이진) |
| MRR | 첫 정답의 역순위 |
| nDCG@5 | 이진 gain 기준 (등급 라벨은 아직 없음) |
| No-match precision | `zero-result` 라벨 중 실제 `unanswerable` 비율 |
| Catalog coverage | `unanswerable` / 전체 라벨 |

임계값은 `query_key` 그룹 30개 전까지 고정하지 않는다.

### 5.7 무결성: 손상·회전·동시성

- **손상된 줄**: `read_jsonl`처럼 파싱 실패 줄은 건너뛴다. `--json`에는
  `invalid_lines` 수를 함께 낸다. 한 줄이 깨져도 명령 전체가 실패하지 않는다.
- **동시 append**: `O_APPEND`로 열고 한 줄 전체를 한 번의 write로 쓴다. 여러
  프로세스가 같은 `event_id`를 동시에 평가하면 중복 줄이 생길 수 있고,
  이때는 파일 순서상 마지막 레코드가 이긴다(latest wins).
- **로그 회전**: `queries.jsonl`이 회전해도 라벨은 `query_norm`,
  `observed_top5`, `expected_skills`를 자기완결적으로 보유하므로 지표를 다시
  계산할 수 있다. `labels.jsonl`은 회전 대상이 아니다.
- **중복 후보**: `label --list`는 유효 라벨이 없는 `query_key` 그룹만 낸다.
  그룹 안 개별 실행 중 일부만 평가된 경우는 그룹을 미평가로 본다(대표 라벨이
  없으므로).
- **중복 `event_id`**: 같은 `event_id`가 로그에 두 번 나오면 하나의 실행으로
  본다(파일 순서상 마지막 줄 기준). 쓰기 재시도로 생긴 중복을 별개 실행으로
  세지 않는다.
- **잘못된 조합**: verdict×issue 위반은 **쓸 때** exit 2로 거부한다. 이미 파일에
  있는 손상 라벨 줄은 읽을 때 건너뛰고 `invalid_labels` 수로 보고한다.
  손상된 query 줄은 `invalid_lines`로 따로 센다.

### 5.8 stale 바이너리 (0.7.0 착수 전)

확인 결과:

- `CARGO_TARGET_DIR` 미설정, workspace root는 `Code/byeoljari`, manifest 경로 정상.
- `target/release/byeol`은 **0.4.0**(2026-12-08 빌드). 당시 `Cargo.toml`도
  0.4.0이었으므로 stale이 아니라 **버전 범프 후 release를 다시 빌드하지 않은 것**이다.
- `target/debug/byeol`은 0.6.1이고 소스보다 나중에 빌드됐다. 현재 시점에
  "Fresh" 오판은 재현되지 않았다. 사용자가 본 0.6.1은 Homebrew 설치본이다.

따라서 0.7.0 전에 할 일은 추측성 수정이 아니라:

1. `scripts/release-check.sh`를 만든다: `cargo build --release --locked` 후
   `target/release/byeol version`이 `Cargo.toml`의 version과 같은지 확인하고,
   다르면 exit 1.
2. `.github/workflows/ci.yml`에 이 스크립트를 넣는다. 릴리스 태그 워크플로는
   이미 소스에서 새로 빌드하므로 그대로 둔다.
3. "Fresh" 재현 기록은 **착수 차단 조건이 아니다.** 다시 발생하면
   `cargo build --release -vv` 로그와 `stat` 결과를 이 문서에 남기고, 그때
   원인을 판다. 현재 증거는 작성자 경험뿐이며 재현되지 않았다.
4. `cargo clean -p byeoljari`를 자동 안내하지 않는다. 스크립트는 실패만 한다.

## 6. 빌더에게 남기는 것

- FNV-1a 64-bit 구현과 정규화 함수의 정확한 경계(유니코드 소문자화 포함 여부).
- `--interactive` 프롬프트 문구와 입력 파싱(잘못된 입력 재질문, 중단 후 재개).
- `--sample`의 난수 구현(seed 기반, 새 crate 없이)과 층화 방식의 세부.
- `label`을 `help`와 README에 넣는 문구.
- 단위/통합 테스트 목록의 구체화.

결정된 것(빌더 재량 아님): 저장 위치(C), id 스킴, verdict×issue 행렬,
`legacy` 불리언, `query_key` 단위 집계, `find`만 export, `eval --file` 소비,
비영어만 자동 제외, release-check 스크립트.

## 7. 검증

- `cargo test` green, 수정 파일에 새 clippy 경고 0.
- 단위 테스트:
  - verdict×issue 조합 검증이 잘못된 조합을 거부한다.
  - `query_key`가 정규화 차이(대소문자/공백)를 같은 키로 만든다.
  - `event_id`가 실행마다 다르다.
  - `non-english` 분류가 한글 행을 `zero-result`에서 분리한다.
  - 재평가 시 줄이 추가되고 마지막 레코드가 유효 라벨이 된다.
  - 손상된 JSONL 줄을 건너뛰고 `invalid_lines`/`invalid_labels`에 센다.
  - 같은 `query_key`라도 `query_norm`이 다르면 다른 그룹으로 센다(충돌 방어).
  - 같은 그룹의 실행 라벨이 다르면 `conflicted`가 되고 `--export`가 제외한다.
  - `--scope group` 라벨이 있으면 실행 라벨 충돌과 무관하게 그룹 대표가 된다.
  - 중복 `event_id`는 하나의 실행으로 센다.
- 통합 테스트:
  - 합성 이벤트를 라벨링 → `--export` → `eval --file`이 `eval::Case`로 파싱되고
    수치를 낸다.
  - `--export`가 `recommend` 라벨을 거부하고 `find` 라벨만 낸다.
  - `--sample`이 같은 데이터·같은 seed에서 같은 그룹 순서를 내고, 임베드된
    eval 질의를 기본 제외한다.
  - `BYEOLJARI_NO_LOG=1`이면 labels.jsonl이 생성되지 않는다.
- 수동 확인:
  - `review jwt` 1건 + 성공 표본 5건 라벨링 후 `label --stats` 출력.
  - 승격 1건을 `eval/`에 넣고 `eval --file`로 같은 수치가 재현된다.
  - `scripts/release-check.sh`가 버전 불일치를 실패로 잡는다.

## 8. 성공 기준

- `byeol label`로 최소 6건(약점 1 + 성공 표본 5)이 라벨링된다.
  - 6건은 **탐색용**이며, 품질 지표의 모집단으로 해석하지 않는다.
- 그중 최소 1건이 `eval/*.json`으로 승격되고, `eval --file`로 재현된다.
- 승격 전후 `heldout-en-30`/`real-en-40` 수치가 변하지 않는다(측정 전용).
- 로컬 로그 원문은 git에 들어가지 않는다.

## 9. 결정 기록

- 2026-12-09: 라벨은 로컬 수집 후 검증된 사례만 `eval/`로 승격(C). 검색
  알고리즘은 0.7.0에서 변경하지 않는다.
