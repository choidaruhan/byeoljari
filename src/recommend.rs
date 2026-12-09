//! Machine-readable skill recommendation.
//!
//! `recommend` is the agent-facing form of `find`: it returns candidates plus
//! the two signals an agent cannot compute itself — vocabulary the catalog does
//! not cover, and a near-tie between the top two candidates.

use std::path::PathBuf;

use serde_json::json;

use crate::judge::{self, JudgeConfig};
use crate::search::{
    missing_units, query_unit_count, search, MIN_COVERAGE, MIN_SCORE_GAP, MIN_TOP_SCORE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchLevel {
    Strong,
    Weak,
}

impl MatchLevel {
    fn as_str(self) -> &'static str {
        match self {
            MatchLevel::Strong => "strong",
            MatchLevel::Weak => "weak",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: String,
    pub score: f64,
    pub match_level: MatchLevel,
}

/// What the judge did, so the caller can tell "no judge" from "judge failed".
#[derive(Debug, Clone, Default)]
pub struct JudgeReport {
    pub applied: bool,
    /// The judge's own "nothing fits" answer.
    pub none: Option<f64>,
    /// 1 - best candidate relevance, from the same evidence as the verdicts.
    pub none_from_candidates: Option<f64>,
    /// The two disagree: some candidate is capable yet `none` is high.
    pub contradiction: bool,
    /// Per-candidate verdicts, for replay and for later model comparison.
    pub verdicts: Vec<serde_json::Value>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub recommended: Vec<Candidate>,
    pub missing: Vec<String>,
    pub needs_clarification: Vec<String>,
    pub judge: Option<JudgeReport>,
    /// Candidate ids in BM25 order, before the judge reordered them. Kept for
    /// the replay log so a different judge can be compared on the same pool.
    pub pool: Vec<String>,
}

/// Rank candidates for `query` and derive the gap and ambiguity signals.
///
/// A candidate must clear both `MIN_COVERAGE` and `MIN_TOP_SCORE`; `Weak` means
/// it cleared them but did not cover three quarters of the query.
pub fn recommend(
    query: &str,
    limit: usize,
    roots: &[PathBuf],
    judge_cfg: Option<&JudgeConfig>,
) -> Recommendation {
    let pool = match judge_cfg {
        Some(cfg) => limit.max(cfg.topk).max(2),
        None => limit.max(2),
    };
    let (rows, hits) = search(query, pool, roots);
    // A one-word query carries no context: never call it a strong match.
    let single_word = query_unit_count(query) <= 1;

    // Without a judge, lexical thresholds decide who is worth showing. With a
    // judge, they do not: a semantic match can score low on words and still be
    // the right skill, so the whole pool is offered and only the judge filters.
    let to_candidate = |h: &crate::search::Hit| Candidate {
        id: h.id.clone(),
        score: h.score,
        match_level: if !single_word && h.coverage >= 0.75 {
            MatchLevel::Strong
        } else {
            MatchLevel::Weak
        },
    };
    let mut passing: Vec<Candidate> = hits
        .iter()
        .filter(|h| {
            judge_cfg.is_some() || (h.coverage >= MIN_COVERAGE && h.score >= MIN_TOP_SCORE)
        })
        .map(&to_candidate)
        .collect();
    // The tie is computed before truncation: a caller asking for one result
    // still needs to know that the top two were indistinguishable.
    let mut needs_clarification = Vec::new();
    if passing.len() >= 2 {
        let top = passing[0].score;
        let gap = (top - passing[1].score) / top.max(f64::EPSILON);
        if gap < MIN_SCORE_GAP {
            needs_clarification.push(passing[0].id.clone());
            needs_clarification.push(passing[1].id.clone());
        }
    }
    // The judge sees every passing candidate, not just the ones we would show.
    let judge_report = judge_cfg.map(|cfg| {
        let input: Vec<(String, String)> = passing
            .iter()
            .filter_map(|c| {
                hits.iter()
                    .find(|h| h.id == c.id)
                    .map(|h| (c.id.clone(), h.description.clone()))
            })
            .collect();
        match judge::judge(query, &input, cfg) {
            Ok(j) => {
                let mut ordered: Vec<Candidate> = Vec::with_capacity(passing.len());
                for id in &j.ordered {
                    if let Some(c) = passing.iter().find(|c| &c.id == id) {
                        ordered.push(c.clone());
                    }
                }
                for c in &passing {
                    if !ordered.iter().any(|o| o.id == c.id) {
                        ordered.push(c.clone());
                    }
                }
                passing = ordered;
                JudgeReport {
                    applied: true,
                    none: Some(j.none),
                    none_from_candidates: Some(j.none_from_candidates),
                    contradiction: j.contradiction,
                    verdicts: j
                        .verdicts
                        .iter()
                        .map(|v| {
                            json!({"id": v.id, "capable": v.capable, "relevance": v.relevance})
                        })
                        .collect(),
                    error: None,
                }
            }
            Err(e) => JudgeReport {
                applied: false,
                none: None,
                none_from_candidates: None,
                contradiction: false,
                verdicts: Vec::new(),
                error: Some(e),
            },
        }
    });

    passing.truncate(limit);

    // An empty catalog is an environment problem, not a capability gap.
    let missing = if rows.is_empty() {
        Vec::new()
    } else {
        missing_units(query, &rows)
    };

    Recommendation {
        recommended: passing,
        missing,
        needs_clarification,
        judge: judge_report,
        pool: hits.iter().map(|h| h.id.clone()).collect(),
    }
}

pub fn to_json(rec: &Recommendation) -> serde_json::Value {
    json!({
        "recommended": rec
            .recommended
            .iter()
            .map(|c| json!({
                "id": c.id,
                "match": c.match_level.as_str(),
                "score": (c.score * 10.0).round() / 10.0,
            }))
            .collect::<Vec<_>>(),
        "missing": rec.missing,
        "needs_clarification": rec.needs_clarification,
        "judge": rec.judge.as_ref().map(|j| json!({
            "applied": j.applied,
            "none": j.none,
            "none_from_candidates": j.none_from_candidates,
            "contradiction": j.contradiction,
            "verdicts": j.verdicts,
            "error": j.error,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_root(skills: &[(&str, &str, &str)]) -> PathBuf {
        // A counter, not a hash of the fixture: two tests can share a fixture
        // shape and would otherwise race on the same directory.
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "byeol-recommend-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        for (id, name, desc) in skills {
            let d = dir.join(id);
            fs::create_dir_all(&d).unwrap();
            fs::write(
                d.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: {desc}\n---\n"),
            )
            .unwrap();
        }
        dir
    }

    #[test]
    fn strong_match_is_reported_as_strong() {
        let root = temp_root(&[(
            "security-audit",
            "security audit",
            "Review code for OWASP vulnerabilities and input handling.",
        )]);
        let rec = recommend("review owasp vulnerabilities", 5, std::slice::from_ref(&root), None);
        assert_eq!(rec.recommended.len(), 1);
        assert_eq!(rec.recommended[0].id, "security-audit");
        assert!(matches!(rec.recommended[0].match_level, MatchLevel::Strong));
    }

    #[test]
    fn no_match_returns_empty_without_panicking() {
        let root = temp_root(&[("ppt", "ppt", "Create slides.")]);
        let rec = recommend("helm chart deployment", 5, &[root], None);
        assert!(
            rec.recommended.is_empty(),
            "got {:?}",
            rec.recommended.len()
        );
        assert!(!rec.missing.is_empty());
    }

    #[test]
    fn empty_roots_return_empty_recommendation() {
        let rec = recommend("anything at all", 5, &[], None);
        assert!(rec.recommended.is_empty());
        assert!(rec.missing.is_empty());
    }

    #[test]
    fn respects_limit() {
        let root = temp_root(&[
            ("code-review", "code review", "Review commits for standards."),
            ("code-review-two", "code review two", "Review pull requests."),
            ("review-animations", "review animations", "Review motion code."),
        ]);
        let rec = recommend("review", 2, &[root], None);
        assert!(rec.recommended.len() <= 2);
    }

    #[test]
    fn limit_one_still_reports_the_tie() {
        let root = temp_root(&[
            ("alpha-widget", "alpha widget", "Review widgets for defects."),
            ("beta-widget", "beta widget", "Review widgets for defects."),
        ]);
        let rec = recommend("review widgets", 1, &[root], None);
        assert_eq!(rec.recommended.len(), 1, "rec={rec:?}");
        assert_eq!(
            rec.needs_clarification.len(),
            2,
            "tie must survive --limit 1: {rec:?}"
        );
    }

    #[test]
    fn judge_contradiction_is_reported_through_the_recommendation() {
        let root = temp_root(&[("alpha", "alpha", "Review widgets for defects.")]);
        let dir = std::env::temp_dir().join(format!("byeol-contra-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("judge.sh");
        // The judge says the candidate is capable and also that nothing fits.
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"results\":[{\"id\":\"alpha\",\"capable\":true,\"relevance\":0.9}],\"none\":0.8}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let cfg = JudgeConfig {
            command: script.display().to_string(),
            timeout_ms: 5000,
            topk: 10,
        };
        let rec = recommend("review widgets", 5, &[root], Some(&cfg));
        let report = rec.judge.clone().expect("judge report");
        assert!(report.contradiction, "contradiction must be surfaced");
        let derived = report.none_from_candidates.expect("derived none");
        assert!((derived - 0.1).abs() < 1e-9, "derived={derived}");
        let json = to_json(&rec);
        assert_eq!(json["judge"]["contradiction"], serde_json::json!(true));
    }

    #[test]
    fn judge_can_promote_a_candidate_the_thresholds_rejected() {
        let root = temp_root(&[
            ("weak-match", "weak match", "Widgets."),
            ("strong-match", "strong match", "Review widgets for defects."),
        ]);
        let dir = std::env::temp_dir().join(format!("byeol-judge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("judge.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"order\":[\"weak-match\"],\"none\":0.1}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let cfg = JudgeConfig {
            command: script.display().to_string(),
            timeout_ms: 5000,
            topk: 10,
        };
        let rec = recommend("review widgets defects", 5, &[root], Some(&cfg));
        assert_eq!(rec.recommended[0].id, "weak-match", "rec={rec:?}");
        assert!(rec.judge.as_ref().unwrap().applied);
    }

    #[test]
    fn single_token_query_is_never_strong() {
        let root = temp_root(&[(
            "review-animations",
            "review animations",
            "Reviews animation and motion code against a high craft bar.",
        )]);
        let rec = recommend("reviews", 5, &[root], None);
        assert!(
            rec.recommended
                .iter()
                .all(|c| matches!(c.match_level, MatchLevel::Weak)),
            "rec={rec:?}"
        );
    }

    #[test]
    fn near_tie_is_reported_as_needs_clarification() {
        // Identical descriptions and equal-length ids make the two candidates
        // score the same, which is the only way to pin a real tie.
        let root = temp_root(&[
            (
                "alpha-widget",
                "alpha widget",
                "Review widgets for defects.",
            ),
            ("beta-widget", "beta widget", "Review widgets for defects."),
        ]);
        let rec = recommend("review widgets", 5, &[root], None);
        assert_eq!(rec.recommended.len(), 2, "rec={rec:?}");
        assert_eq!(rec.needs_clarification.len(), 2, "rec={rec:?}");
    }
}
