---
title: 평가 재현성과 카탈로그 스냅샷
type: design
status: Proposed
updated: 2026-12-10
---

# 평가 재현성과 카탈로그 스냅샷 (0.7.1)

## 1. 의도

0.7.0은 실사용 라벨링 루프를 배포했다. 0.7.1은 그 위에 **"어떤 카탈로그에서
어떤 데이터셋으로 측정했고, 결과가 얼마였는지"를 재현 가능하게 기록**한다.

0.7.0에서 확인한 근거:

- 카탈로그가 380 → 3,132 skills로 커진 뒤 `real-en-40`은 p@1 72.5% → 47.5%,
  r@5 97.5% → 82.5%로 떨어졌다.
- 같은 카탈로그에서 BM25 recall@20은 97.5%다. 즉 대부분의 손실은 **후보 생성이
  아니라 상위 순위**에서 발생한다.
- 첫 실사용 라벨에서 `review jwt`는 `security-and-hardening`이 top20에도 없는
  `retrieval_failure`로 기록됐다.

이 수치들은 카탈로그 크기를 모르면 비교할 수 없다. 0.7.1의 목표는 그 비교
가능성을 만드는 것이다.

## 2. 목표 / 비목표 / 안티골

### 목표

- 모든 평가 결과에 `catalog {skill_count, total, hidden, hash}`를 함께 기록한다.
- 데이터셋에 `version`/`frozen` 메타데이터를 부여하고, `real-en-40`을 역사적
  기준선으로 동결한다.
- `byeol eval --save <path>`로 카탈로그·데이터셋·지표·케이스가 담긴
  자기완결적 JSON 보고서를 남긴다.
- MRR과 nDCG@5를 기존 p@1/r@3/r@5에 **추가**한다.
- 현재 카탈로그 기준 새 평가셋을 라벨에서 승격하는 경로를 만든다(중복 방지 포함).

### 비목표

- BM25, 토크나이저, 필드 가중치, `LOW_SCORE` 변경
- Dense/hybrid/reranker 도입
- judge 변경
- 자동 임계값 튜닝, 자동 라벨링
- `eval/*.json` 케이스 스키마 변경(기존 `[{query, expect, domain}]` 유지)

### 안티골

- 카탈로그 정보 없이 점수만 기록하는 것
- `real-en-40`/`heldout-*`의 케이스를 수정하는 것
- 실사용 라벨을 검증 없이 공식 평가셋에 넣는 것
- 기존 평가셋과 중복되는 질의를 새 셋에 넣는 것

## 3. 제약

- 의존성은 `serde`, `serde_json`만. 새 crate 없음.
- 기존 `eval`의 JSON 필드는 additive. `p1/r3/r5` 이름과 의미 유지.
- `heldout-*`/`real-en-40`은 측정 전용. 케이스 수정 금지.
- 평가는 로컬 카탈로그만 본다. 네트워크 없음.
- 0.7.1은 검색 결과를 바꾸지 않는다. 측정/기록 계층만 추가한다.

## 4. 접근 비교

| 접근 | 내용 | 장점 | 단점 |
|---|---|---|---|
| A. 출력에만 메타데이터 | `eval --json`에 `catalog`만 추가 | 최소 변경 | 사용자가 저장하지 않으면 기록이 사라짐. 데이터셋 버전 없음 |
| **B. manifest + `--save` 보고서** | `eval/manifest.json` + 카탈로그/지표/케이스를 담은 보고서 파일 | 재현성, 공유 가능, 기존 포맷 유지 | manifest 관리 필요 |
| C. 로컬 평가 DB | `evals.jsonl`에 모든 평가를 append, `--history` 조회 | 자동 축적 | 로컬 전용, 공유 불가, 0.7.1에 과함 |

**B를 선택한다.** A는 "재현 가능한 평가셋" 목표를 못 채우고, C는 DB/조회
계층을 새로 만드는 과설계다. B는 파일 두 개(manifest, report)로 끝난다.

## 5. 확정 결정

### 5.1 카탈로그 식별자

평가 시 로드한 **visible** skill을 `id` 기준으로 정렬해 해시한다.

**직렬화 규칙 (모호성 없이):**

```
domain   = b"byeol-catalog-v1\0"
for skill in visible_skills sorted by id (bytewise, UTF-8):
    u64le(len(id_bytes))
    id_bytes
    u64le(len(name_bytes))
    name_bytes
    u64le(len(description_bytes))
    description_bytes
catalog_hash = fnv1a64(domain + concatenated_fields)
```

- UTF-8 바이트 길이를 **길이 prefix(u64 little-endian)**로 쓴다. 구분자 문자열에
  의존하지 않으므로 필드 내용에 구분자가 들어가도 충돌하지 않는다.
- 필드 순서는 `id → name → description`으로 고정한다.
- 정렬은 `id`의 UTF-8 바이트 순서로 고정한다.
- `hidden`은 `skill.hidden == false`인 항목만 포함한다. hidden 정의는 기존
  `search::is_hidden` 판정을 그대로 따른다.
- `skill_count` = visible 수, `total` = 전체 정의 수, `hidden` = hidden 수.
- path/root는 해시에 넣지 않는다(기계 간 이동에 안정적).
- description을 포함하는 이유: BM25가 실제로 인덱싱하는 텍스트이므로 설명이
  바뀌면 검색 결과도 바뀐다.
- 해시는 `search::load_skills`가 이미 로드한 목록에서 계산한다. 추가 스캔 없음.
- `byeol status --json`에도 같은 값을 낸다(`skills`, `visible`, `hidden`,
  `catalog_hash`).

### 5.2 데이터셋 manifest

`eval/manifest.json`을 새로 두고 바이너리에 임베드한다(`include_str!`).

```json
{
  "sets": {
    "real-en-40": { "version": "2026-12-08", "status": "historical", "frozen": true, "note": "dataset originated at a 380-skill catalog; see catalog for this run" },
    "dev-en": { "version": "2026-12-08", "status": "working", "frozen": false },
    "heldout-en-30": { "version": "2026-12-08", "status": "historical", "frozen": true },
    "live-2026-12-10": { "version": "2026-12-10", "status": "candidate", "frozen": false }
  }
}
```

- `status` 값:
  - `historical`: 과거 카탈로그 기준선. 케이스 수정 금지, 교차 카탈로그 비교 금지.
  - `working`: 튜닝/개발용 셋(`dev-en`, `val-en`, `fresh*`). 공식 기준선이 아니다.
  - `candidate`: 라벨에서 승격한 탐색용 셋. 공식 비교에 쓰지 않는다.
  - `official`: 검증을 통과한 현재 카탈로그 기준선. `eval/reports/`에 보고서가 있다.
  - `unknown`: manifest에 없는 set(오타, `--file` stem, 깨진 manifest). 기본 보고서처럼
    보이지 않도록 명시적으로 표시한다.
- `frozen: true`는 케이스 불변을 뜻하고, `historical`과 함께 쓴다.
- `candidate → official` 승격 조건: **고유 query group 30개 이상, conflicting 0,
  invalid 0, 중복 query 0, expected skill 검증 통과, catalog hash 기록,
  `eval/reports/`의 기준선 보고서 존재, 사람 검토.** 자동 승격은 금지한다.

- manifest는 **채점에 쓰지 않는다.** 보고서에 이름/버전/frozen을 붙이는 용도다.
- manifest에 없는 set은 `{name: set, version: null, status: "unknown", frozen: false}`로 기록한다.
- `--file <path>`는 `{name: file stem, version: null, status: "unknown", frozen: false}`.
  텍스트 출력은 `dataset: <stem> (-, unknown, open)`처럼 상태를 드러낸다.
- manifest가 없거나 깨져도 평가는 실패하지 않는다. 해당 set은 `status: unknown`으로
  표시해 정상 보고서와 구분한다.

### 5.3 평가 보고서

```
byeol eval --set real-en-40 --save eval/reports/2026-12-10-real-en-40.json
```

보고서는 자기완결적이어야 한다.

```json
{
  "tool": { "version": "0.7.1" },
  "evaluated_at": "2026-12-10T01:02:37Z",
  "catalog": { "skill_count": 3132, "total": 3132, "hidden": 47, "hash": "9f2c..." },
  "dataset": { "name": "real-en-40", "version": "2026-12-08", "status": "historical", "frozen": true },
  "limit": 5,
  "metrics": { "total": 40, "p1": 19, "r3": 27, "r5": 33, "mrr": 0.61, "ndcg5": 0.64 },
  "cases": [
    { "query": "...", "got": ["..."], "expect": ["..."], "p1": false, "r3": true, "r5": true, "mrr": 0.5, "ndcg5": 0.63 }
  ]
}
```

- 보고서는 `tool.version`, `evaluated_at`(UTC RFC3339), `catalog`, `dataset`,
  `metrics`, 개별 `cases`를 모두 포함한다.
- `--save`가 없으면 기존 출력만 낸다(동작 변화 없음).
- 경로가 이미 있으면 exit 2. `--force`가 있으면 덮어쓴다.
- 공식 기준선 보고서는 `eval/reports/`에 커밋한다. 도구는 파일만 쓴다.
- `eval` 텍스트 출력에 `catalog: 3132 skills (hash 9f2c...)`, `dataset: real-en-40 (2026-12-08, frozen)`을 추가한다.

### 5.4 지표

기존 p@1/r@3/r@5는 그대로 두고 다음을 추가한다.

| 지표 | 정의 |
|---|---|
| MRR | 각 케이스에서 첫 `expected` hit의 역순위. 없으면 0. 전체 평균 |
| nDCG@5 | 이진 gain. `DCG = Σ hit_i / log2(i+1)` (i=1..5), `IDCG = Σ_{i=1..min(|expected|,5)} 1/log2(i+1)`, `nDCG = DCG/IDCG` (expected가 비면 0) |
| catalog coverage | `frozen`/`historical` 셋을 제외한 라벨 기반 셋에서 별도 계산(0.7.2 후보) |

- MRR/nDCG는 `--json`과 `--save`에만 추가한다. 기존 텍스트 요약은 유지하고
  선택적으로 한 줄씩 덧붙인다.
- 임계값은 라벨 30그룹 전까지 고정하지 않는다.

### 5.5 새 평가셋 승격

- 기존 `byeol label --export` 경로를 그대로 쓴다.
  `byeol label --export --out eval/live-2026-12-10.json`.
- **중복 방지:** export 시 임베드된 모든 eval set의 `query_norm`과 비교해,
  이미 존재하는 질의는 내보내지 않고 `skipped duplicates: N`으로 보고한다.
  `--include-duplicates`로 해제할 수 있다.
- `review jwt`(bad/retrieval_failure, expected `security-and-hardening`)는 첫
  실사용 회귀 케이스로 승격한다.
- 새 셋을 공식 기준선으로 쓰려면 `eval/manifest.json`에 `status: official`
  항목을 추가한다. 그 전에는 `status: candidate`로 두고 "탐색용"으로 표시한다.
- 순서: **메커니즘 먼저 → 라벨 30그룹 → 공식 승격/측정**. 라벨 없이 30케이스
  셋을 먼저 만들 수는 없다.

### 5.6 `real-en-40` 역사 기준선

- 케이스는 수정하지 않는다(기존 규칙).
- manifest에 `status: historical`, `frozen: true`, `version: 2026-12-08`으로 표시한다.
- 보고서는 계속 실행 가능하지만, 카탈로그가 다르면 비교하지 않는다고 명시한다.
- 2026-12-08(380 skills)과 2026-12-10(3,132 skills) 수치를 `eval/reports/`에
  각각 남겨 역사로 보존한다.

#### 5.6.1 역사 기준선과 현재 기준선의 분리

| 구분 | 대상 | 용도 | 규칙 |
|---|---|---|---|
| `historical` | `real-en-40`, `heldout-*` | 과거 카탈로그의 기록 | 케이스 수정 금지, 교차 카탈로그 비교 금지 |
| `candidate` | `eval/live-YYYY-MM-DD.json` | 라벨 기반 탐색 | 공식 비교에 쓰지 않음, 계속 보강 가능 |
| `official` | 검증된 live 셋 | 현재 카탈로그의 공식 기준선 | 보고서 존재, 중복 0, 30그룹 이상 |

- 새 셋은 `candidate`로 시작하고, 위 조건을 만족한 뒤 사람이 `official`로
  승격한다. 도구는 `status`를 표시만 하고 자동 승격하지 않는다.
- 평가 보고서와 텍스트 출력은 항상 `dataset.status`를 함께 보여준다. 그래야
  "47.5%가 역사 수치인지 현재 수치인지"를 혼동하지 않는다.

## 6. CLI 표면

| 명령 | 변경 |
|---|---|
| `byeol eval --set <name>` | 기존. `catalog`/`dataset` 메타데이터를 출력에 추가 |
| `byeol eval --file <path>` | 기존. dataset은 파일 stem |
| `byeol eval --save <path> [--force]` | 신규. 자기완결 JSON 보고서 |
| `byeol eval --json` | 기존 + `catalog`, `dataset`, `mrr`, `ndcg5`(additive) |
| `byeol status --json` | 신규. `skills`, `visible`, `hidden`, `catalog_hash` |
| `byeol label --export ...` | 중복 질의 skip + 보고 |
| `byeol label --export --include-duplicates` | 중복 검사 해제 |

## 7. 검증

- 단위:
  - catalog hash가 skill 순서/root 순서에 안정적이다.
  - description 변경 시 hash가 바뀐다.
  - hidden skill은 `skill_count`/hash에서 제외된다.
  - MRR/nDCG@5가 알려진 케이스에서 정확하다(정답 1위, 3위, 없음).
  - manifest 조회: 알려진 set, 모르는 set, 깨진 manifest.
  - `--save`가 기존 파일을 거부하고 `--force`가 덮어쓴다.
  - export가 이미 존재하는 `query_norm`을 skip한다.
- 통합:
  - `eval --save` 보고서가 `catalog`/`dataset`/`metrics`/`cases`를 모두 담는다.
  - 같은 카탈로그에서 두 번 실행하면 `catalog.hash`가 같다.
  - `real-en-40` 보고서가 `frozen: true`로 표시된다.
  - `review jwt`가 새 셋으로 export되고, 재평가에서 `security-and-hardening`이
    여전히 top5 밖이면 회귀 케이스로 실패한다(의도된 기준선).
- 수동:
  - 2026-12-08/2026-12-10 기준선 보고서를 각각 남긴다.

## 8. 성공 기준

- `byeol eval --save`가 `tool.version`, `evaluated_at`, `catalog`(count/hash),
  `dataset`(name/version/status), `metrics`, `cases`를 모두 포함한 보고서를 쓴다.
- `real-en-40`이 manifest에서 `historical`/`frozen`으로 표시되고, 보고서와 텍스트
  출력에 그대로 남는다.
- `candidate`와 `official`이 출력에서 구분되며, 자동 승격되지 않는다.
- `review jwt`를 포함한 새 셋이 export되고 중복 질의가 없다.
- `cargo test` green, 새 clippy 경고 0.
- 검색 결과/BM25 동작은 변하지 않는다.

## 9. 결정 기록

- 2026-12-10: 카탈로그 식별자는 visible `id+name+description`의 FNV-1a. 보고서는
  manifest + `--save` JSON(B안). `real-en-40`은 역사 기준선으로 동결.
- 2026-12-10: 새 셋은 메커니즘을 먼저 만들고, 라벨 30그룹 후 공식 승격한다.
- 2026-12-10: 해시 입력은 UTF-8 바이트 길이 prefix(u64le)로 직렬화하고,
  `id` 정렬·필드 순서 고정·hidden 제외를 명시한다.
- 2026-12-10: 보고서에 `tool.version`과 `evaluated_at`을 포함한다.
- 2026-12-10: 데이터셋은 `historical`/`candidate`/`official` 상태로 분리하고,
  자동 승격하지 않는다.
- 2026-12-10: a separate `scoring_hash` covering hidden skills (and BM25 df/IDF
  inputs) is deferred to 0.7.2.
