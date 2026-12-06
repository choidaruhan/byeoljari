//! Routing evaluation helpers.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::search::search;

#[derive(Debug, Deserialize)]
pub struct Case {
    pub query: String,
    #[serde(rename = "expect")]
    pub expected: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub query: String,
    pub got: Vec<String>,
    pub expect: Vec<String>,
    pub p1: bool,
    pub r3: bool,
    pub r5: bool,
}

#[derive(Debug, Serialize)]
pub struct EvalResult {
    pub total: usize,
    pub p1: usize,
    pub r3: usize,
    pub r5: usize,
    pub rows: Vec<Row>,
}

pub fn run(cases: &[Case], limit: usize, root: &Path) -> EvalResult {
    let mut p1 = 0;
    let mut r3 = 0;
    let mut r5 = 0;
    let mut rows = Vec::new();
    for c in cases {
        let (_, hits) = search(&c.query, limit, root);
        let ids: Vec<String> = hits.iter().map(|h| h.id.clone()).collect();
        let is_p1 = ids.first().map(|id| c.expected.contains(id)).unwrap_or(false);
        let is_r3 = ids
            .iter()
            .take(3)
            .any(|id| c.expected.contains(id));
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
        rows.push(Row {
            query: c.query.clone(),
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
        rows,
    }
}
