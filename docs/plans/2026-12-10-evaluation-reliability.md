# 평가 재현성과 카탈로그 스냅샷 (0.7.1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 모든 평가 결과를 카탈로그 해시·데이터셋 버전·지표·개별 케이스와 함께 재현 가능한 JSON 보고서로 남긴다.

**Architecture:** 새 `src/catalog.rs`가 visible skill의 길이-프리픽스 직렬화와 FNV-1a 해시를 담는다. `src/eval.rs`는 카탈로그/데이터셋 메타데이터와 MRR/nDCG@5를 계산하고 보고서 구조를 만든다. `src/main.rs`는 `eval --save`, `status --json`, export 중복 검사를 배선한다. 검색/BM25는 건드리지 않는다.

**Tech Stack:** Rust 2024, `serde`, `serde_json` (새 crate 없음). 테스트는 각 모듈의 `#[cfg(test)]`.

**Spec:** `docs/design/evaluation-reliability.md`

## Global Constraints

- 의존성은 `serde`, `serde_json`만. 새 crate 금지.
- **BM25/토크나이저/필드 가중치/`LOW_SCORE`/judge를 변경하지 않는다.** 이 릴리스는 측정 계층만 바꾼다.
- 기존 `eval --json`/텍스트 필드는 additive. `p1/r3/r5` 이름과 의미 유지.
- `eval/heldout-*`, `eval/real-en-40` 케이스는 수정 금지.
- `cargo test` green. 수정 파일에 새 clippy 경고 0.
- `labels.jsonl` append-only, `BYEOLJARI_NO_LOG`가 쓰기를 억제.
- 보고서의 `catalog.hash`는 같은 visible 카탈로그에서 항상 같아야 한다.
- 공식 기준선 보고서만 `eval/reports/`에 커밋한다. candidate 보고서는 커밋하지 않는다.
- **`candidate → official` 자동 승격 금지.** 조건: 고유 query group 30개 이상,
  conflicted 0, invalid 0, 중복 query 0, expected skill 검증 통과, catalog hash 기록,
  기준선 보고서 존재, 사람 검토.
- 버전은 마지막 task에서 `0.7.1`로 올린다. tag/push/publish는 하지 않는다.

## Review Focus

사용자가 실제로 밟을 입력/조건과 기대 동작:

1. **manifest 없음/깨짐** — 평가는 계속 돌고 dataset은 기본값(`version: null`, `status: null`)이어야 한다.
2. **`--save` 대상이 이미 존재** — `--force` 없이는 덮어쓰지 않고 exit 2.
3. **빈 카탈로그** — hash는 FNV offset basis, count 0, 보고서에 `NaN`이 없어야 한다.
4. **hidden skill만 변경** — hash와 `skill_count`는 그대로, `hidden`/`total`만 변한다.
5. **필드 연결 모호성** — `id="ab",name="c"`와 `id="a",name="bc"`가 같은 해시가 되면 안 된다.
6. **root 순서 변경** — 같은 skill 집합이면 hash가 같아야 한다.
7. **`--file` 평가** — manifest에 없는 데이터셋은 `status: null`, `frozen: false`.
8. **중복 export** — 기존 eval set과 같은 `query_norm`은 skip하고 수를 보고한다.
9. **0케이스 보고서** — metrics는 0, 퍼센트는 `0.0%` 또는 `n/a`, `NaN` 금지.

---

### Task 1: 카탈로그 해시와 info

**Files:**
- Create: `src/catalog.rs`
- Modify: `src/label.rs` (`fnv1a64_bytes` 추가)
- Modify: `src/main.rs` (`mod catalog;`)
- Test: `src/catalog.rs`, `src/label.rs`

**Interfaces:**
- Produces:
  - `pub fn fnv1a64_bytes(bytes: &[u8]) -> u64` (label.rs)
  - `pub struct CatalogInfo { pub skill_count: usize, pub total: usize, pub hidden: usize, pub hash: String }`
  - `pub fn info(skills: &[Skill]) -> CatalogInfo`
  - `pub fn hash_visible(skills: &[Skill]) -> u64`
- Consumes: `crate::search::Skill`

- [ ] **Step 1: Write the failing tests**

`src/label.rs`:

```rust
#[test]
fn fnv1a64_bytes_matches_known_vectors() {
    assert_eq!(fnv1a64_bytes(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64_bytes(b"a"), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn fnv1a64_bytes_handles_empty_and_boundaries() {
    assert_ne!(fnv1a64_bytes(b"a\0b"), fnv1a64_bytes(b"a"));
    assert_ne!(fnv1a64_bytes(b"\x1f"), fnv1a64_bytes(b""));
    assert_eq!(fnv1a64_bytes(b""), fnv1a64_bytes(&[]));
}
```

`src/catalog.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn write_skill(root: &Path, id: &str, name: &str, desc: &str, hidden: bool) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let flag = if hidden { "disable-model-invocation: true\n" } else { "" };
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {desc}\n{flag}---\nbody\n"),
        )
        .unwrap();
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "byeol-catalog-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn info_counts_visible_hidden_and_total() {
        let root = temp_root("counts");
        write_skill(&root, "alpha", "Alpha", "alpha skill", false);
        write_skill(&root, "beta", "Beta", "beta skill", true);
        let skills = crate::search::load_skills(&[root.clone()]);
        let info = info(&skills);
        assert_eq!(info.skill_count, 1);
        assert_eq!(info.hidden, 1);
        assert_eq!(info.total, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_ignores_hidden_skills() {
        let with_hidden = temp_root("hidden-a");
        write_skill(&with_hidden, "alpha", "Alpha", "alpha skill", false);
        write_skill(&with_hidden, "beta", "Beta", "beta skill", true);
        let visible_only = temp_root("hidden-b");
        write_skill(&visible_only, "alpha", "Alpha", "alpha skill", false);

        let a = crate::search::load_skills(&[with_hidden.clone()]);
        let b = crate::search::load_skills(&[visible_only.clone()]);
        assert_eq!(hash_visible(&a), hash_visible(&b));
        std::fs::remove_dir_all(with_hidden).unwrap();
        std::fs::remove_dir_all(visible_only).unwrap();
    }

    #[test]
    fn hash_changes_when_description_changes() {
        let root = temp_root("desc");
        write_skill(&root, "alpha", "Alpha", "first description", false);
        let before = hash_visible(&crate::search::load_skills(&[root.clone()]));
        write_skill(&root, "alpha", "Alpha", "second description", false);
        let after = hash_visible(&crate::search::load_skills(&[root.clone()]));
        assert_ne!(before, after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_is_independent_of_root_order() {
        let a = temp_root("order-a");
        let b = temp_root("order-b");
        write_skill(&a, "alpha", "Alpha", "alpha skill", false);
        write_skill(&b, "beta", "Beta", "beta skill", false);
        let ab = crate::search::load_skills(&[a.clone(), b.clone()]);
        let ba = crate::search::load_skills(&[b.clone(), a.clone()]);
        assert_eq!(hash_visible(&ab), hash_visible(&ba));
        std::fs::remove_dir_all(a).unwrap();
        std::fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn length_prefix_prevents_field_collisions() {
        let first = temp_root("prefix-a");
        write_skill(&first, "ab", "c", "d", false);
        let second = temp_root("prefix-b");
        write_skill(&second, "a", "bc", "d", false);
        let h1 = hash_visible(&crate::search::load_skills(&[first.clone()]));
        let h2 = hash_visible(&crate::search::load_skills(&[second.clone()]));
        assert_ne!(h1, h2);
        std::fs::remove_dir_all(first).unwrap();
        std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn hash_is_stable_across_reloads() {
        let root = temp_root("reload");
        write_skill(&root, "alpha", "Alpha", "alpha skill", false);
        let h1 = hash_visible(&crate::search::load_skills(&[root.clone()]));
        let h2 = hash_visible(&crate::search::load_skills(&[root.clone()]));
        assert_eq!(h1, h2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_description_hashes_stably() {
        let root = temp_root("empty-desc");
        write_skill(&root, "alpha", "Alpha", "", false);
        let h1 = hash_visible(&crate::search::load_skills(&[root.clone()]));
        let h2 = hash_visible(&crate::search::load_skills(&[root.clone()]));
        assert_eq!(h1, h2);
        assert_eq!(format!("{h1:016x}").len(), 16);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_catalog_is_offset_basis_with_zero_counts() {
        let info = info(&[]);
        assert_eq!(info.skill_count, 0);
        assert_eq!(info.total, 0);
        assert_eq!(info.hidden, 0);
        assert_eq!(info.hash.len(), 16);
        assert_eq!(info.hash, format!("{:016x}", hash_visible(&[])));
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test catalog:: 2>&1 | tail -20`
Then: `cargo test fnv1a64_bytes 2>&1 | tail -10`
Expected: FAIL — `catalog` module and `fnv1a64_bytes` missing.

- [ ] **Step 3: Implement**

`label.rs`: `pub fn fnv1a64_bytes(bytes: &[u8]) -> u64` (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`), and make `fnv1a64(s)` call it.

`catalog.rs`:

```rust
use crate::search::Skill;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CatalogInfo {
    pub skill_count: usize,
    pub total: usize,
    pub hidden: usize,
    pub hash: String,
}

pub fn info(skills: &[Skill]) -> CatalogInfo {
    let hidden = skills.iter().filter(|s| s.hidden).count();
    let visible = skills.len() - hidden;
    CatalogInfo {
        skill_count: visible,
        total: skills.len(),
        hidden,
        hash: format!("{:016x}", hash_visible(skills)),
    }
}

pub fn hash_visible(skills: &[Skill]) -> u64 {
    let mut visible: Vec<&Skill> = skills.iter().filter(|s| !s.hidden).collect();
    visible.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"byeol-catalog-v1\0");
    for s in visible {
        for field in [s.id.as_bytes(), s.name.as_bytes(), s.description.as_bytes()] {
            bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
            bytes.extend_from_slice(field);
        }
    }
    crate::label::fnv1a64_bytes(&bytes)
}
```

Add `mod catalog;` to `src/main.rs`.

- [ ] **Step 4: Run tests**

Run: `cargo test catalog:: 2>&1 | tail -20`
Then: `cargo test fnv1a64 2>&1 | tail -10`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/catalog.rs src/label.rs src/main.rs
git commit -m "feat(catalog): length-prefixed visible catalog hash"
```

---

### Task 2: MRR과 nDCG@5

**Files:**
- Modify: `src/eval.rs` (`Row`, `EvalResult`, `run`)
- Modify: `src/main.rs` (text output)
- Test: `src/eval.rs`

**Interfaces:**
- Produces:
  - `pub fn case_metrics(got: &[String], expected: &[String]) -> (f64, f64)` — `(mrr, ndcg5)`
  - `Row { ..., pub mrr: f64, pub ndcg5: f64 }`
  - `EvalResult { ..., pub mrr: f64, pub ndcg5: f64 }`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn case_metrics_handles_rank_and_misses() {
    let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(case_metrics(&v(&["a", "x"]), &v(&["a"])), (1.0, 1.0));

    let (mrr, ndcg) = case_metrics(&v(&["x", "a"]), &v(&["a"]));
    assert!((mrr - 0.5).abs() < 1e-9);
    assert!((ndcg - 1.0 / 3.0_f64.log2()).abs() < 1e-9);

    assert_eq!(case_metrics(&v(&["x"]), &v(&["a"])), (0.0, 0.0));
    assert_eq!(case_metrics(&v(&[]), &v(&[])), (0.0, 0.0));
}

#[test]
fn case_metrics_counts_multiple_expected_hits() {
    let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let (mrr, ndcg) = case_metrics(&v(&["a", "b", "x"]), &v(&["a", "b"]));
    assert_eq!(mrr, 1.0);
    assert!((ndcg - 1.0).abs() < 1e-9);
}

#[test]
fn duplicate_ids_are_counted_once() {
    let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let (mrr, ndcg) = case_metrics(&v(&["a", "a", "x"]), &v(&["a", "a"]));
    assert_eq!(mrr, 1.0);
    assert!((ndcg - 1.0).abs() < 1e-9);
}

#[test]
fn no_expected_or_no_hit_is_zero() {
    let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(case_metrics(&v(&["a"]), &v(&[])), (0.0, 0.0));
    assert_eq!(case_metrics(&v(&["x", "y"]), &v(&["a"])), (0.0, 0.0));
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test case_metrics 2>&1 | tail -20`
Expected: FAIL.

- [ ] **Step 3: Implement**

`case_metrics`:
- 이진 관련성: expected에 있는 id → gain 1, 없으면 0.
- `got`과 `expected` 모두 id 기준으로 **중복 제거**(첫 등장 유지)한 뒤 계산한다.
  같은 Skill ID는 한 번만 평가한다.
- MRR = 첫 relevant hit의 `1/rank` (1-based). expected가 비었거나 hit이 없으면 0.
- nDCG@5: `got`의 상위 5개에서 unique relevant hit마다 `1/log2(i+1)`를 더한 `dcg`.
  `idcg = Σ_{i=1..min(unique_expected.len(), 5)} 1/log2(i+1)`. `idcg == 0`이면 0.
  상위 5개에 relevant가 없으면 0.
- 여러 expected가 있어도 unique expected 수를 기준으로 IDCG를 계산해 일관성을 유지한다.
- In `run`, compute per case, store in `Row`, sum, and divide by `cases.len()` (0 if empty).
- Add text lines after `recall@5`:
  `mrr:         {:.3}` and `ndcg@5:      {:.3}`.

- [ ] **Step 4: Run tests**

Run: `cargo test 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/eval.rs src/main.rs
git commit -m "feat(eval): add MRR and nDCG@5"
```

---

### Task 3: 데이터셋 manifest

**Files:**
- Create: `eval/manifest.json`
- Modify: `src/eval.rs` (`DatasetMeta`, `dataset_meta`, `dataset_meta_from_json`)
- Test: `src/eval.rs`

**Interfaces:**
- Produces:
  - `pub struct DatasetMeta { pub name: String, pub version: Option<String>, pub status: Option<String>, pub frozen: bool, pub note: Option<String> }`
  - `pub fn dataset_meta(set: &str) -> DatasetMeta`
  - `pub fn dataset_meta_from_json(text: &str, set: &str) -> DatasetMeta`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn dataset_meta_reads_known_and_unknown_sets() {
    let text = r#"{"sets":{"x":{"version":"1","status":"historical","frozen":true}}}"#;
    let x = dataset_meta_from_json(text, "x");
    assert_eq!(x.name, "x");
    assert_eq!(x.version.as_deref(), Some("1"));
    assert_eq!(x.status.as_deref(), Some("historical"));
    assert!(x.frozen);

    let unknown = dataset_meta_from_json(text, "nope");
    assert_eq!(unknown.name, "nope");
    assert_eq!(unknown.version, None);
    assert_eq!(unknown.status, None);
    assert!(!unknown.frozen);
}

#[test]
fn broken_manifest_falls_back_to_defaults() {
    let m = dataset_meta_from_json("not json", "real-en-40");
    assert_eq!(m.name, "real-en-40");
    assert_eq!(m.status, None);
    assert!(!m.frozen);
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test dataset_meta 2>&1 | tail -15`
Expected: FAIL.

- [ ] **Step 3: Implement**

`eval/manifest.json` lists every `EVAL_SETS` entry:
- `dev-en`, `val-en`, `fresh-en`, `fresh2-en`, `fresh2-plain`, `fresh3-en`, `fresh3-plain`: `status: "working"`, `frozen: false`, `version: "2026-12-08"`.
- `heldout-en`, `heldout-en-30`: `status: "historical"`, `frozen: true`, `version: "2026-12-08"`.
- `real-en-40`: `status: "historical"`, `frozen: true`, `version: "2026-12-08"`, `note: "380-skill historical baseline"`.
- `live-2026-12-10`: `status: "candidate"`, `frozen: false`, `version: "2026-12-10"` (file created in Task 7).

`DatasetMeta` derives `Serialize, Deserialize, Clone, Debug, PartialEq, Default`. `dataset_meta_from_json` parses `{"sets": {...}}`; on any error returns default with `name` set. `dataset_meta` uses `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/manifest.json"))` via `dataset_meta_from_json`.

- [ ] **Step 4: Run tests**

Run: `cargo test dataset_meta 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add eval/manifest.json src/eval.rs
git commit -m "feat(eval): dataset manifest with historical/candidate/official status"
```

---

### Task 4: 평가 보고서와 `--save`

**Files:**
- Modify: `src/eval.rs` (`EvalResult`, `Report`, `Metrics`, `report_json`)
- Modify: `src/main.rs` (`run_eval`, `save_report`)
- Test: `src/eval.rs`, `src/main.rs`

**Interfaces:**
- Produces:
  - `EvalResult { tool_version: String, evaluated_at: String, catalog: CatalogInfo, dataset: DatasetMeta, total, p1, r3, r5, mrr, ndcg5, by_domain, rows }`
  - `pub fn run(cases: &[Case], limit: usize, roots: &[PathBuf], dataset: DatasetMeta) -> EvalResult`
  - `pub fn report_json(result: &EvalResult, limit: usize) -> String`
  - `fn save_report(path: &Path, force: bool, json: &str) -> Result<(), String>` (main.rs)

- [ ] **Step 1: Write the failing tests**

`src/eval.rs`:

```rust
#[test]
fn report_json_has_catalog_dataset_and_metrics() {
    let result = EvalResult {
        tool_version: "0.7.1".into(),
        evaluated_at: "2026-12-10T00:00:00Z".into(),
        catalog: crate::catalog::CatalogInfo {
            skill_count: 3,
            total: 4,
            hidden: 1,
            hash: "abc".into(),
        },
        dataset: DatasetMeta {
            name: "real-en-40".into(),
            version: Some("2026-12-08".into()),
            status: Some("historical".into()),
            frozen: true,
            note: None,
        },
        total: 1,
        p1: 1,
        r3: 1,
        r5: 1,
        mrr: 1.0,
        ndcg5: 1.0,
        by_domain: Default::default(),
        rows: vec![Row {
            query: "q".into(),
            domain: "all".into(),
            got: vec!["a".into()],
            expect: vec!["a".into()],
            p1: true,
            r3: true,
            r5: true,
            mrr: 1.0,
            ndcg5: 1.0,
        }],
    };
    let v: serde_json::Value = serde_json::from_str(&report_json(&result, 5)).unwrap();
    assert_eq!(v["tool"]["version"], "0.7.1");
    assert_eq!(v["catalog"]["hash"], "abc");
    assert_eq!(v["dataset"]["status"], "historical");
    assert_eq!(v["metrics"]["mrr"], 1.0);
    assert_eq!(v["cases"][0]["query"], "q");
}
```

`src/main.rs`:

```rust
#[test]
fn save_report_refuses_overwrite_without_force() {
    let dir = std::env::temp_dir().join(format!("byeol-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.json");
    save_report(&path, false, "{}\n").unwrap();
    assert!(save_report(&path, false, "{\"x\":1}\n").is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n", "refused save leaves the old report intact");
    save_report(&path, true, "{\"x\":1}\n").unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("\"x\""));
    assert!(!dir.join(format!("r.json.tmp-{}", std::process::id())).exists());
    std::fs::remove_dir_all(dir).unwrap();
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test report_json 2>&1 | tail -15`
Then: `cargo test save_report 2>&1 | tail -10`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `EvalResult` gains the metadata fields; `run` takes `dataset` and computes:
  - `tool_version = env!("CARGO_PKG_VERSION").to_string()`
  - `evaluated_at = crate::label::utc_rfc3339(now_secs())`
  - `catalog = crate::catalog::info(&skills)`
- `Report`:
```rust
#[derive(Serialize)]
pub struct Report<'a> {
    pub tool: ToolInfo<'a>,
    pub evaluated_at: &'a str,
    pub catalog: &'a CatalogInfo,
    pub dataset: &'a DatasetMeta,
    pub limit: usize,
    pub metrics: Metrics,
    pub cases: &'a [Row],
}
#[derive(Serialize)] pub struct ToolInfo<'a> { pub version: &'a str }
#[derive(Serialize)] pub struct Metrics { pub total: usize, pub p1: usize, pub r3: usize, pub r5: usize, pub mrr: f64, pub ndcg5: f64 }
```
`report_json` returns pretty JSON + `\n`.
- `run_eval`:
  - allowed flags add `--save` (valued) and `--force`.
  - dataset: `--file` → `dataset_meta(file_stem)` (manifest에 항목이 있으면
    status/version을 쓰고, 없으면 name만 채운 기본값); `--set` → `dataset_meta(set)`.
  - call `eval::run(&cases, limit, &roots, dataset)`.
  - text: print `catalog: {skill_count} visible, {hidden} hidden, hash {hash}` and `dataset: {name} ({version or '-'}, {status or '-'})`.
  - `--save`: `save_report(path, force, &report_json(&result, limit))`; print `saved: {path}` to stderr; error exit 2.
- `save_report`: `--save` 대상이 이미 있으면 `--force` 없이는 Err(기존 파일 유지).
  `--force`는 **지정한 파일 하나만** 덮어쓴다. 부모 디렉터리는 자동 생성한다.
  저장은 같은 디렉터리의 임시 파일(`<name>.tmp-<pid>`)에 쓴 뒤 `rename`으로
  교체한다. write/rename 실패 시 임시 파일을 지우고 기존 보고서는 그대로 둔다.

- [ ] **Step 4: Run tests**

Run: `cargo test 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/eval.rs src/main.rs
git commit -m "feat(eval): save reproducible reports with catalog and dataset metadata"
```

---

### Task 5: `status --json`와 카탈로그 해시

**Files:**
- Modify: `src/main.rs` (`run_status`)
- Test: `src/main.rs` (smoke + pure check)

**Interfaces:**
- Consumes: `catalog::info`, `search::load_skills`, `visibility::status`
- Produces: `byeol status --json` 출력:
  `{"skills":N,"definitions":N,"hidden":N,"visible":N,"catalog_hash":"...","roots":[...],"duplicates":[...]}`

- [ ] **Step 1: Write the failing test**

`src/main.rs`:

```rust
#[test]
fn status_json_matches_catalog_hash() {
    let root = std::env::temp_dir().join(format!("byeol-status-{}", std::process::id()));
    std::fs::create_dir_all(root.join("alpha")).unwrap();
    std::fs::write(
        root.join("alpha").join("SKILL.md"),
        "---\nname: Alpha\ndescription: alpha skill\n---\nbody\n",
    )
    .unwrap();
    let skills = search::load_skills(&[root.clone()]);
    let c = catalog::info(&skills);
    let payload = status_payload(1, 1, 0, 1, &c.hash, &[], &[]);
    assert_eq!(payload["catalog_hash"], c.hash);
    assert_eq!(payload["skills"], 1);
    std::fs::remove_dir_all(root).unwrap();
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test status_json_matches 2>&1 | tail -15`
Expected: FAIL.

- [ ] **Step 3: Implement**

- Add `fn status_payload(skills, definitions, hidden, visible, hash, roots: &[(String, usize)], duplicates: &[String]) -> serde_json::Value`.
- `run_status`: allow `--json`. If `--json`, load skills via `search::load_skills(&roots)`, compute `catalog::info`, and print `status_payload`; return.
- Text path additionally prints `catalog: {visible} visible, hash {hash}` before `roots:`.

- [ ] **Step 4: Run tests + smoke**

Run: `cargo test status_json_matches 2>&1 | tail -10`
Run: `cargo run -q -- status --json | head -5`
Expected: JSON with `catalog_hash`.

- [ ] **Step 5: Commit**

```bash
git add src/main.rs
git commit -m "feat(status): expose catalog hash as JSON"
```

---

### Task 6: export 중복 질의 차단

**Files:**
- Modify: `src/label.rs` (`dedupe_against_eval`)
- Modify: `src/main.rs` (`cmd_export`)
- Test: `src/label.rs`, `src/main.rs`

**Interfaces:**
- Produces: `pub fn dedupe_against_eval(cases: Vec<eval::Case>, excluded: &std::collections::HashSet<String>) -> (Vec<eval::Case>, usize)`
- Consumes: `normalize_query`

- [ ] **Step 1: Write the failing test**

`src/label.rs`:

```rust
#[test]
fn dedupe_against_eval_skips_normalized_queries() {
    let cases = vec![
        eval::Case { query: "Review  JWT".into(), expected: vec!["a".into()], domain: None },
        eval::Case { query: "new query".into(), expected: vec!["b".into()], domain: None },
    ];
    let mut excluded = std::collections::HashSet::new();
    excluded.insert("review jwt".to_string());
    let (kept, skipped) = dedupe_against_eval(cases, &excluded);
    assert_eq!(skipped, 1);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].query, "new query");
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test dedupe_against_eval 2>&1 | tail -15`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `dedupe_against_eval`: retain cases whose `normalize_query(&c.query)` is not in `excluded`; count removed.
- `cmd_export`: add `--include-duplicates` to `LABEL_ALLOWED`. After `export_cases`, unless the flag is set, call `dedupe_against_eval(cases, &eval_query_norms())`; print `skipped duplicates: N` to stderr when N>0.
- Existing `export_cases` order remains stable.

- [ ] **Step 4: Run tests**

Run: `cargo test 2>&1 | tail -15`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/label.rs src/main.rs
git commit -m "feat(label): skip eval-duplicate queries on export"
```

---

### Task 7: candidate 셋과 역사 기준선 보고서

**Files:**
- Create: `eval/live-2026-12-10.json` (생성물)
- Create: `eval/reports/2026-12-10-real-en-40.json` (생성물)
- Modify: `eval/manifest.json` (candidate 항목은 Task 3에서 추가)
- Test: 생성 후 `eval --file`/`eval --save` 실행

- [ ] **Step 1: Export the current real labels as a candidate set**

Run:
```bash
cargo run -q -- label --export --out eval/live-2026-12-10.json
```
Expected: `skipped duplicates: 0` (or a count if a live query already exists in an embedded set).
The file should contain the two first live labels (`review jwt`, acceptance-criteria success).

- [ ] **Step 2: Save a draft historical report (not committed)**

Run:
```bash
cargo run -q -- eval --set real-en-40 --save /tmp/byeol-historical-report.json
```
Expected: report with `dataset.status == "historical"`, `dataset.frozen == true`,
`catalog.skill_count` = current visible count, `metrics.mrr`/`ndcg5` present.
`tool.version` is still `0.7.0` at this point; the **final** historical report is
generated after the version bump in Task 8.

- [ ] **Step 3: Verify the candidate set runs**

Run:
```bash
cargo run -q -- eval --file eval/live-2026-12-10.json
```
Expected: `cases: N` (N = exported cases) with metrics; no `NaN`.

- [ ] **Step 4: Sanity-check the draft report**

Run:
```bash
python3 - <<'PY'
import json
r=json.load(open('/tmp/byeol-historical-report.json'))
print(r['tool']['version'], r['dataset']['status'], r['catalog']['skill_count'], r['metrics']['mrr'])
PY
```
Expected: `0.7.0 historical 3132 <number>` (skill_count may differ by environment).
The final committed report must say `0.7.1`.

- [ ] **Step 5: Commit the candidate set**

```bash
git add eval/live-2026-12-10.json eval/manifest.json
git commit -m "test(eval): seed current-catalog candidate set"
```

---

### Task 8: 버전 0.7.1, 문서, 최종 검증

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock`
- Modify: `CHANGELOG.md`
- Modify: `README.md`
- Modify: `docs/README.md`
- Modify: `docs/development/testing.md`
- Modify: `docs/plans/README.md`
- Create: `eval/reports/2026-12-10-real-en-40.json`
- Test: 전체

**Interfaces:**
- 없음.

- [ ] **Step 1: Bump version**

`Cargo.toml` → `version = "0.7.1"`. Run `cargo build` (not `--locked`) so `Cargo.lock` updates, then `cargo test --locked`.

- [ ] **Step 2: Changelog**

Insert before `## [0.7.0]`:

```markdown
## [0.7.1] - 2026-12-10

No search change. This release makes evaluation results reproducible across catalog versions.

### Added

- `byeol eval --save <path> [--force]` writes a self-contained report with
  `tool.version`, `evaluated_at`, `catalog {skill_count,total,hidden,hash}`,
  `dataset {name,version,status,frozen}`, metrics, and per-case results.
- `catalog_hash` is FNV-1a over length-prefixed visible `id+name+description`,
  sorted by id. `byeol status --json` exposes it.
- `MRR` and `nDCG@5` are added to `eval` output (`--json` and reports).
- `eval/manifest.json` marks sets as `historical`, `working`, `candidate`, or
  `official`. `real-en-40` is historical and frozen.
- `byeol label --export` skips queries already present in an eval set;
  `--include-duplicates` overrides.
- `eval/live-2026-12-10.json` seeds the current-catalog candidate set, and
  `eval/reports/2026-12-10-real-en-40.json` records the historical baseline.

### Changed

- `eval` text output shows the catalog hash and dataset status before metrics.
```

- [ ] **Step 3: Docs**

- `README.md`: add `byeol eval --save` and `byeol status --json` to the usage examples.
- `docs/README.md`: `byeol` v0.7.1; tests count actual.
- `docs/development/testing.md`: add "Reports" subsection: `--save`, `eval/reports/`, `historical/candidate/official`, and the rule that reports include the catalog hash. Add a **Promotion checklist** that requires: ≥30 unique query groups, `conflicted: 0`, `invalid_labels: 0`, duplicate query 0, every `expected` skill id installed, a saved report with the catalog hash, and explicit human review. State that the tool never promotes automatically.
- `docs/plans/README.md`: add the 0.7.1 plan row.

- [ ] **Step 4: Full verification**

Run:
- `cargo test --locked` → all pass.
- `cargo clippy --all-targets 2>&1 | grep -c '^warning'` → same 9 (no new).
- `./scripts/e2e-labeling.sh` → `e2e ok`.
- `./scripts/release-check.sh` → `release version ok: 0.7.1`.
- **Final historical report (after the bump):**
  `cargo run -q -- eval --set real-en-40 --save eval/reports/2026-12-10-real-en-40.json`
  then verify `tool.version == "0.7.1"`, `dataset.status == "historical"`,
  `dataset.frozen == true`, and running it twice yields the same `catalog.hash`.
- `cargo run -q -- eval --set real-en-40 --save /tmp/report.json` → fields present;
  run twice → same `catalog.hash`.
- `cargo run -q -- status --json` → hash equals the report's `catalog.hash`.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/ eval/reports/2026-12-10-real-en-40.json
git commit -m "release: v0.7.1 - evaluation reliability"
```

---

## Self-Review Notes

- Design §5.1 hash → Task 1. §5.2 manifest/status → Task 3. §5.3 report → Task 4.
  §5.4 metrics → Task 2. §5.5 promotion/dedupe → Task 6/7. §5.6 historical/current →
  Task 3/4/7.
- No BM25/search change in any task.
- The only generated files committed are the candidate set and the historical
  baseline report; candidate reports stay local.
- `real-en-40` cases are never edited.
