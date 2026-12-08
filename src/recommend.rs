//! Machine-readable skill recommendation.
//!
//! `recommend` is the agent-facing form of `find`: it returns candidates plus
//! the two signals an agent cannot compute itself — vocabulary the catalog does
//! not cover, and a near-tie between the top two candidates.

use std::path::PathBuf;

use serde_json::json;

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

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub recommended: Vec<Candidate>,
    pub missing: Vec<String>,
    pub needs_clarification: Vec<String>,
}

/// Rank candidates for `query` and derive the gap and ambiguity signals.
///
/// A candidate must clear both `MIN_COVERAGE` and `MIN_TOP_SCORE`; `Weak` means
/// it cleared them but did not cover three quarters of the query.
pub fn recommend(query: &str, limit: usize, roots: &[PathBuf]) -> Recommendation {
    let (rows, hits) = search(query, limit.max(2), roots);
    // A one-word query carries no context: never call it a strong match.
    let single_word = query_unit_count(query) <= 1;

    let mut passing: Vec<Candidate> = hits
        .iter()
        .filter(|h| h.coverage >= MIN_COVERAGE && h.score >= MIN_TOP_SCORE)
        .map(|h| Candidate {
            id: h.id.clone(),
            score: h.score,
            match_level: if !single_word && h.coverage >= 0.75 {
                MatchLevel::Strong
            } else {
                MatchLevel::Weak
            },
        })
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_root(skills: &[(&str, &str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "byeol-recommend-{}-{}",
            std::process::id(),
            skills.len() * 7919 + skills.first().map(|s| s.0.len()).unwrap_or(0)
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
        let rec = recommend("review owasp vulnerabilities", 5, std::slice::from_ref(&root));
        assert_eq!(rec.recommended.len(), 1);
        assert_eq!(rec.recommended[0].id, "security-audit");
        assert!(matches!(rec.recommended[0].match_level, MatchLevel::Strong));
    }

    #[test]
    fn no_match_returns_empty_without_panicking() {
        let root = temp_root(&[("ppt", "ppt", "Create slides.")]);
        let rec = recommend("helm chart deployment", 5, &[root]);
        assert!(
            rec.recommended.is_empty(),
            "got {:?}",
            rec.recommended.len()
        );
        assert!(!rec.missing.is_empty());
    }

    #[test]
    fn empty_roots_return_empty_recommendation() {
        let rec = recommend("anything at all", 5, &[]);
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
        let rec = recommend("review", 2, &[root]);
        assert!(rec.recommended.len() <= 2);
    }

    #[test]
    fn limit_one_still_reports_the_tie() {
        let root = temp_root(&[
            ("alpha-widget", "alpha widget", "Review widgets for defects."),
            ("beta-widget", "beta widget", "Review widgets for defects."),
        ]);
        let rec = recommend("review widgets", 1, &[root]);
        assert_eq!(rec.recommended.len(), 1, "rec={rec:?}");
        assert_eq!(
            rec.needs_clarification.len(),
            2,
            "tie must survive --limit 1: {rec:?}"
        );
    }

    #[test]
    fn single_token_query_is_never_strong() {
        let root = temp_root(&[(
            "review-animations",
            "review animations",
            "Reviews animation and motion code against a high craft bar.",
        )]);
        let rec = recommend("reviews", 5, &[root]);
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
        let rec = recommend("review widgets", 5, &[root]);
        assert_eq!(rec.recommended.len(), 2, "rec={rec:?}");
        assert_eq!(rec.needs_clarification.len(), 2, "rec={rec:?}");
    }
}
