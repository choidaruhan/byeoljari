//! Routing evaluation helpers.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::retrieve::retrieve;
use crate::search::load_skills;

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
    pub mode: String,
    pub by_domain: BTreeMap<String, DomainStat>,
    pub rows: Vec<Row>,
}

pub fn run(cases: &[Case], limit: usize, root: &Path) -> EvalResult {
    let mut p1 = 0;
    let mut r3 = 0;
    let mut r5 = 0;
    let mut mode = String::from("bm25");
    let mut by_domain: BTreeMap<String, DomainStat> = BTreeMap::new();
    let mut rows = Vec::new();

    for c in cases {
        let (_, hits, m) = retrieve(&c.query, limit, root);
        mode = m.to_string();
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
        mode,
        by_domain,
        rows,
    }
}

/// Expected skill ids that are not installed; these can never match.
pub fn unknown_expectations(cases: &[Case], root: &Path) -> Vec<String> {
    let installed: std::collections::HashSet<String> =
        load_skills(root).into_iter().map(|s| s.id).collect();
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
