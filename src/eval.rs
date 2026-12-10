//! Routing evaluation helpers.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::catalog::CatalogInfo;
use crate::search::{bm25_rank, load_skills};

#[derive(Debug, Deserialize, Serialize)]
pub struct Case {
    pub query: String,
    #[serde(rename = "expect")]
    pub expected: Vec<String>,
    #[serde(default)]
    pub domain: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub query: String,
    pub domain: String,
    pub got: Vec<String>,
    pub expect: Vec<String>,
    pub p1: bool,
    pub r3: bool,
    pub r5: bool,
    pub mrr: f64,
    pub ndcg5: f64,
}

#[derive(Debug, Default, Serialize, Clone)]
pub struct DomainStat {
    pub total: usize,
    pub p1: usize,
    pub r3: usize,
    pub r5: usize,
}

#[derive(Debug, Serialize)]
pub struct EvalResult {
    pub tool_version: String,
    pub evaluated_at: String,
    pub catalog: CatalogInfo,
    pub dataset: DatasetMeta,
    pub total: usize,
    pub p1: usize,
    pub r3: usize,
    pub r5: usize,
    pub mrr: f64,
    pub ndcg5: f64,
    pub by_domain: BTreeMap<String, DomainStat>,
    pub rows: Vec<Row>,
}

/// Self-contained, reproducible report file: everything needed to tell what was
/// scored, against which catalog, and how.
#[derive(Debug, Serialize)]
pub struct Report<'a> {
    pub tool: ToolInfo<'a>,
    pub evaluated_at: &'a str,
    pub catalog: &'a CatalogInfo,
    pub dataset: &'a DatasetMeta,
    pub limit: usize,
    pub metrics: Metrics,
    pub cases: &'a [Row],
}

#[derive(Debug, Serialize)]
pub struct ToolInfo<'a> {
    pub version: &'a str,
}

#[derive(Debug, Serialize)]
pub struct Metrics {
    pub total: usize,
    pub p1: usize,
    pub r3: usize,
    pub r5: usize,
    pub mrr: f64,
    pub ndcg5: f64,
}

/// Pretty-printed report JSON, newline-terminated like every other output file.
pub fn report_json(result: &EvalResult, limit: usize) -> String {
    let report = Report {
        tool: ToolInfo {
            version: &result.tool_version,
        },
        evaluated_at: &result.evaluated_at,
        catalog: &result.catalog,
        dataset: &result.dataset,
        limit,
        metrics: Metrics {
            total: result.total,
            p1: result.p1,
            r3: result.r3,
            r5: result.r5,
            mrr: result.mrr,
            ndcg5: result.ndcg5,
        },
        cases: &result.rows,
    };
    let mut json = serde_json::to_string_pretty(&report).expect("report is serializable");
    json.push('\n');
    json
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// First-occurrence-preserving dedupe, so a repeated skill id counts once.
fn dedupe(ids: &[String]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    ids.iter()
        .map(String::as_str)
        .filter(|id| seen.insert(*id))
        .collect()
}

/// Whether any of the first `k` retrieved ids is expected. Recall@k boundary,
/// so a hit at rank `k + 1` never counts.
pub fn hit_at(got: &[String], expected: &[String], k: usize) -> bool {
    got.iter().take(k).any(|id| expected.contains(id))
}

/// Per-case `(mrr, ndcg@5)` with binary relevance over deduped ids.
pub fn case_metrics(got: &[String], expected: &[String]) -> (f64, f64) {
    let got = dedupe(got);
    let expected = dedupe(expected);
    if expected.is_empty() {
        return (0.0, 0.0);
    }
    let relevant = |id: &str| expected.contains(&id);

    let mrr = got
        .iter()
        .position(|id| relevant(id))
        .map(|rank| 1.0 / (rank as f64 + 1.0))
        .unwrap_or(0.0);

    let dcg: f64 = got
        .iter()
        .take(5)
        .enumerate()
        .filter(|(_, id)| relevant(id))
        .map(|(i, _)| 1.0 / ((i as f64 + 2.0).log2()))
        .sum();
    let idcg: f64 = (1..=expected.len().min(5))
        .map(|i| 1.0 / ((i as f64 + 1.0).log2()))
        .sum();
    // `expected` is non-empty, so `idcg > 0`; normalize `-0.0` so reports never
    // print a negative zero.
    let ndcg5 = if dcg == 0.0 { 0.0 } else { dcg / idcg };

    (mrr, ndcg5)
}

/// Parse a JSON case list, as exported by `byeol label --export`.
pub fn cases_from_json(text: &str) -> Result<Vec<Case>, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

/// Provenance and trust level of one evaluation dataset.
#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct DatasetMeta {
    pub name: String,
    pub version: Option<String>,
    pub status: Option<String>,
    pub frozen: bool,
    pub note: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    sets: BTreeMap<String, DatasetMeta>,
}

/// Metadata for a known set, or an explicit `unknown` entry for any other set.
pub fn dataset_meta(set: &str) -> DatasetMeta {
    dataset_meta_from_json(
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/manifest.json")),
        set,
    )
}

/// Look up `set` in a `{"sets": {...}}` manifest.
///
/// Unknown sets and unreadable manifests return an explicit `unknown` status,
/// so a typo or a missing manifest cannot masquerade as a normal report.
pub fn dataset_meta_from_json(text: &str, set: &str) -> DatasetMeta {
    let fallback = DatasetMeta {
        name: set.to_string(),
        status: Some("unknown".to_string()),
        ..DatasetMeta::default()
    };
    let Ok(manifest) = serde_json::from_str::<Manifest>(text) else {
        return fallback;
    };
    match manifest.sets.get(set) {
        Some(meta) => DatasetMeta {
            name: set.to_string(),
            ..meta.clone()
        },
        None => fallback,
    }
}

pub fn run(cases: &[Case], limit: usize, roots: &[PathBuf], dataset: DatasetMeta) -> EvalResult {
    let mut p1 = 0;
    let mut r3 = 0;
    let mut r5 = 0;
    let mut mrr = 0.0;
    let mut ndcg5 = 0.0;
    let mut by_domain: BTreeMap<String, DomainStat> = BTreeMap::new();
    let mut rows = Vec::new();
    let skills = load_skills(roots);
    let catalog = crate::catalog::info(&skills);

    for c in cases {
        let mut hits = bm25_rank(&c.query, &skills);
        hits.truncate(limit);
        let ids: Vec<String> = hits.iter().map(|h| h.id.clone()).collect();
        let is_p1 = ids.first().map(|id| c.expected.contains(id)).unwrap_or(false);
        let is_r3 = hit_at(&ids, &c.expected, 3);
        let is_r5 = hit_at(&ids, &c.expected, 5);
        if is_p1 {
            p1 += 1;
        }
        if is_r3 {
            r3 += 1;
        }
        if is_r5 {
            r5 += 1;
        }

        let domain = c.domain.clone().unwrap_or_else(|| "all".into());
        let stat = by_domain.entry(domain.clone()).or_default();
        stat.total += 1;
        stat.p1 += is_p1 as usize;
        stat.r3 += is_r3 as usize;
        stat.r5 += is_r5 as usize;

        let (case_mrr, case_ndcg5) = case_metrics(&ids, &c.expected);
        mrr += case_mrr;
        ndcg5 += case_ndcg5;

        rows.push(Row {
            query: c.query.clone(),
            domain,
            got: ids,
            expect: c.expected.clone(),
            p1: is_p1,
            r3: is_r3,
            r5: is_r5,
            mrr: case_mrr,
            ndcg5: case_ndcg5,
        });
    }

    let denom = cases.len() as f64;
    let mean = |sum: f64| if denom > 0.0 { sum / denom } else { 0.0 };
    EvalResult {
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        evaluated_at: crate::label::utc_rfc3339(now_secs()),
        catalog,
        dataset,
        total: cases.len(),
        p1,
        r3,
        r5,
        mrr: mean(mrr),
        ndcg5: mean(ndcg5),
        by_domain,
        rows,
    }
}

/// Expected skill ids that are not installed; these can never match.
pub fn unknown_expectations(cases: &[Case], roots: &[PathBuf]) -> Vec<String> {
    let installed: std::collections::HashSet<String> =
        load_skills(roots).into_iter().map(|s| s.id).collect();
    let mut unknown: Vec<String> = cases
        .iter()
        .flat_map(|c| c.expected.iter())
        .filter(|id| !installed.contains(*id))
        .cloned()
        .collect();
    unknown.sort();
    unknown.dedup();
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_from_json_reads_the_exported_schema() {
        let text = r#"[{"query":"review jwt","expect":["a"],"domain":"labels"}]"#;
        let cases = cases_from_json(text).unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].expected, vec!["a"]);
    }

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
        // Undeduped: dcg = 1 + 1/log2(3), idcg = 1, so nDCG would be ~1.63.
        assert_eq!(case_metrics(&v(&["a", "a"]), &v(&["a"])), (1.0, 1.0));

        // Undeduped: "a" would be rank 3, so MRR would be 1/3.
        let (mrr, ndcg) = case_metrics(&v(&["x", "x", "a"]), &v(&["a"]));
        assert!((mrr - 0.5).abs() < 1e-9);
        assert!((ndcg - 1.0 / 3.0_f64.log2()).abs() < 1e-9);

        // Repeated distractors collapse too, so "a" is rank 2, not rank 6.
        let (mrr, ndcg) = case_metrics(&v(&["x", "x", "x", "x", "x", "a"]), &v(&["a"]));
        assert!((mrr - 0.5).abs() < 1e-9);
        assert!((ndcg - 1.0 / 3.0_f64.log2()).abs() < 1e-9);
    }

    #[test]
    fn rank_six_counts_for_mrr_but_not_ndcg() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // Distinct distractors, so rank 6 survives dedupe.
        let (mrr, ndcg) = case_metrics(&v(&["x1", "x2", "x3", "x4", "x5", "a"]), &v(&["a"]));
        assert!((mrr - 1.0 / 6.0).abs() < 1e-9);
        assert_eq!(ndcg, 0.0);
    }

    #[test]
    fn hit_at_respects_the_rank_boundary() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let expect = v(&["a"]);
        let at_rank = |rank: usize| {
            let mut got = v(&["x1", "x2", "x3", "x4", "x5", "x6"]);
            got[rank - 1] = "a".to_string();
            got
        };

        assert!(hit_at(&at_rank(5), &expect, 5));
        assert!(!hit_at(&at_rank(6), &expect, 5));
        assert!(hit_at(&at_rank(3), &expect, 3));
        assert!(!hit_at(&at_rank(4), &expect, 3));
    }

    #[test]
    fn rank_six_hit_is_not_recall_at_five() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let got = v(&["x1", "x2", "x3", "x4", "x5", "a"]);
        let expect = v(&["a"]);

        assert!(!hit_at(&got, &expect, 5));

        let (mrr, ndcg) = case_metrics(&got, &expect);
        assert!((mrr - 1.0 / 6.0).abs() < 1e-9);
        assert_eq!(ndcg, 0.0);
    }

    #[test]
    fn idcg_caps_at_five_expected() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (mrr, ndcg) = case_metrics(
            &v(&["a", "b", "c", "d", "e"]),
            &v(&["a", "b", "c", "d", "e", "f"]),
        );
        assert_eq!(mrr, 1.0);
        assert!((ndcg - 1.0).abs() < 1e-9);
    }

    #[test]
    fn no_expected_or_no_hit_is_zero() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(case_metrics(&v(&["a"]), &v(&[])), (0.0, 0.0));
        assert_eq!(case_metrics(&v(&["x", "y"]), &v(&["a"])), (0.0, 0.0));
    }

    #[test]
    fn ndcg_is_never_negative_zero() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (_, ndcg) = case_metrics(&v(&["x", "y"]), &v(&["a"]));
        assert_eq!(ndcg, 0.0);
        assert!(ndcg.is_sign_positive());

        let (_, ndcg) = case_metrics(&v(&[]), &v(&[]));
        assert!(ndcg.is_sign_positive());
    }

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
        assert_eq!(unknown.status.as_deref(), Some("unknown"));
        assert!(!unknown.frozen);
    }

    #[test]
    fn broken_manifest_falls_back_to_unknown() {
        let m = dataset_meta_from_json("not json", "real-en-40");
        assert_eq!(m.name, "real-en-40");
        assert_eq!(m.version, None);
        assert_eq!(m.status.as_deref(), Some("unknown"));
        assert!(!m.frozen);
    }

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

    #[test]
    fn embedded_manifest_covers_every_eval_set() {
        for set in crate::EVAL_SETS {
            let m = dataset_meta(set);
            assert!(m.version.is_some(), "{set} has no version in the manifest");
            assert!(m.status.is_some(), "{set} has no status in the manifest");
        }
    }

    #[test]
    fn embedded_manifest_pins_known_set_statuses() {
        let historical = dataset_meta("real-en-40");
        assert_eq!(historical.status.as_deref(), Some("historical"));
        assert!(historical.frozen);

        let candidate = dataset_meta("live-2026-12-10");
        assert_eq!(candidate.status.as_deref(), Some("candidate"));
        assert!(!candidate.frozen);

        let working = dataset_meta("dev-en");
        assert_eq!(working.status.as_deref(), Some("working"));
        assert!(!working.frozen);
    }
}
