//! Routing evaluation helpers.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::hook::{self, HookInput};
use crate::search::{bm25_rank, load_skills};

#[derive(Debug, Deserialize)]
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
    pub total: usize,
    pub p1: usize,
    pub r3: usize,
    pub r5: usize,
    pub by_domain: BTreeMap<String, DomainStat>,
    pub rows: Vec<Row>,
}

pub fn run(cases: &[Case], limit: usize, roots: &[PathBuf]) -> EvalResult {
    let mut p1 = 0;
    let mut r3 = 0;
    let mut r5 = 0;
    let mut by_domain: BTreeMap<String, DomainStat> = BTreeMap::new();
    let mut rows = Vec::new();
    let skills = load_skills(roots);

    for c in cases {
        let mut hits = bm25_rank(&c.query, &skills);
        hits.truncate(limit);
        let ids: Vec<String> = hits.iter().map(|h| h.id.clone()).collect();
        let is_p1 = ids.first().map(|id| c.expected.contains(id)).unwrap_or(false);
        let is_r3 = ids.iter().take(3).any(|id| c.expected.contains(id));
        let is_r5 = ids.iter().any(|id| c.expected.contains(id));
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

        rows.push(Row {
            query: c.query.clone(),
            domain,
            got: ids,
            expect: c.expected.clone(),
            p1: is_p1,
            r3: is_r3,
            r5: is_r5,
        });
    }

    EvalResult {
        total: cases.len(),
        p1,
        r3,
        r5,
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

#[derive(Debug, Serialize)]
pub struct GateResult {
    pub total: usize,
    pub injected: usize,
    pub reasons: BTreeMap<String, usize>,
}

pub fn run_gate(cases: &[Case], roots: &[PathBuf]) -> GateResult {
    let mut injected = 0;
    let mut reasons = BTreeMap::new();
    for case in cases {
        let input = HookInput {
            prompt: case.query.clone(),
            ..HookInput::default()
        };
        let decision = hook::evaluate(&input, roots);
        if decision.inject {
            injected += 1;
        } else if let Some(reason) = decision.reason {
            *reasons.entry(format!("{reason:?}")).or_insert(0) += 1;
        }
    }
    GateResult {
        total: cases.len(),
        injected,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_counts_smalltalk_as_skipped() {
        let cases = vec![Case {
            query: "안녕?".to_string(),
            expected: Vec::new(),
            domain: None,
        }];
        let gate = run_gate(&cases, &[]);
        assert_eq!(gate.total, 1);
        assert_eq!(gate.injected, 0);
        assert_eq!(gate.reasons.get("Smalltalk"), Some(&1));
    }
}
