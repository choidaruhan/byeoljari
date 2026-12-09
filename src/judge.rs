//! Optional external judge: re-orders BM25 candidates and reports "none".
//!
//! The judge is a command. It receives one JSON object on stdin and must print
//! one JSON object on stdout:
//!
//! ```json
//! // stdin
//! {"query": "...", "candidates": [{"id": "...", "description": "..."}]}
//! // stdout
//! {"order": ["best", "second", "..."], "none": 0.12}
//! ```
//!
//! `none` is the probability that no candidate fits. Any failure (missing
//! command, bad JSON, timeout) is returned as an error so the caller can fall
//! back to BM25 order.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct JudgeConfig {
    /// Shell command. Run through `sh -c` so users can pipe or wrap.
    pub command: String,
    /// Milliseconds to wait before giving up.
    pub timeout_ms: u64,
    /// How many BM25 candidates to hand to the judge.
    pub topk: usize,
}

impl Default for JudgeConfig {
    fn default() -> Self {
        Self {
            command: String::new(),
            // A local 2B model judging 20 candidates takes ~3.5s on an M3 Pro.
            timeout_ms: 10_000,
            topk: 20,
        }
    }
}

/// One candidate's independent capability verdict.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub id: String,
    /// Can this skill actually do the task?
    pub capable: bool,
    /// How well it fits, 0..1. Used only to order capable candidates.
    pub relevance: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Judgement {
    /// Candidate ids, best first. Ids the judge invents are dropped by the caller.
    pub ordered: Vec<String>,
    /// Probability that no candidate fits.
    pub none: f64,
    /// Per-candidate verdicts, empty when the judge only returned an order.
    pub verdicts: Vec<Verdict>,
    /// 1 - best relevance. Grounded in the same evidence as the verdicts, so it
    /// can be compared against the judge's own "none" answer.
    pub none_from_candidates: f64,
    /// True when the judge says nothing fits but its own verdicts say something
    /// does. Observed in practice: the batch question is read less carefully
    /// than the per-candidate ones.
    pub contradiction: bool,
}

/// Ask the judge to order `candidates` for `query`.
pub fn judge(query: &str, candidates: &[(String, String)], cfg: &JudgeConfig) -> Result<Judgement, String> {
    if cfg.command.trim().is_empty() {
        return Err("judge command is empty".into());
    }
    let payload = json!({
        "query": query,
        "candidates": candidates
            .iter()
            .map(|(id, description)| json!({"id": id, "name": id, "description": description}))
            .collect::<Vec<_>>(),
    });

    let mut child = Command::new("sh")
        .arg("-c")
        .arg(&cfg.command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start judge: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload.to_string().as_bytes())
            .map_err(|e| format!("cannot write to judge: {e}"))?;
    }

    let deadline = Instant::now() + Duration::from_millis(cfg.timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("judge timed out after {}ms", cfg.timeout_ms));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(format!("judge failed: {e}")),
        }
    }

    let out = child
        .wait_with_output()
        .map_err(|e| format!("cannot read judge output: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    parse(&text)
}

fn parse(text: &str) -> Result<Judgement, String> {
    let start = text.find('{').ok_or("judge printed no JSON")?;
    let end = text.rfind('}').ok_or("judge printed no JSON")?;
    let value: Value =
        serde_json::from_str(&text[start..=end]).map_err(|e| format!("judge JSON: {e}"))?;
    let none = value.get("none").and_then(Value::as_f64).unwrap_or(0.0);

    // Shape A: {"results": [{"id", "capable", "relevance"}]} -- per-candidate.
    let verdicts: Vec<Verdict> = value
        .get("results")
        .or_else(|| value.get("verdicts"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item
                        .get("id")
                        .or_else(|| item.get("name"))
                        .and_then(Value::as_str)?
                        .to_string();
                    Some(Verdict {
                        id,
                        capable: item.get("capable").and_then(Value::as_bool).unwrap_or(true),
                        relevance: item.get("relevance").and_then(Value::as_f64).unwrap_or(0.0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    // Shape B: {"order": ["best", ...]} -- ranking only.
    let explicit: Vec<String> = value
        .get("order")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let ordered = if explicit.is_empty() {
        let mut capable: Vec<&Verdict> = verdicts.iter().filter(|v| v.capable).collect();
        capable.sort_by(|a, b| b.relevance.total_cmp(&a.relevance));
        let mut ids: Vec<String> = Vec::new();
        for v in capable {
            if !ids.contains(&v.id) {
                ids.push(v.id.clone());
            }
        }
        // Incapable candidates stay at the end so the caller can still see them.
        for v in verdicts.iter().filter(|v| !v.capable) {
            if !ids.contains(&v.id) {
                ids.push(v.id.clone());
            }
        }
        ids
    } else {
        explicit
    };

    if ordered.is_empty() {
        return Err("judge returned no usable candidates".into());
    }
    let best = verdicts
        .iter()
        .map(|v| v.relevance)
        .fold(0.0_f64, f64::max);
    let none_from_candidates = (1.0 - best).clamp(0.0, 1.0);
    let contradiction = !verdicts.is_empty()
        && verdicts.iter().any(|v| v.capable)
        && none > 0.5;
    Ok(Judgement {
        ordered,
        none,
        verdicts,
        none_from_candidates,
        contradiction,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cands() -> Vec<(String, String)> {
        vec![
            ("alpha".into(), "first candidate".into()),
            ("beta".into(), "second candidate".into()),
        ]
    }

    fn cfg(script: &str, timeout_ms: u64) -> JudgeConfig {
        JudgeConfig {
            command: script.to_string(),
            timeout_ms,
            topk: 20,
        }
    }

    #[test]
    fn orders_candidates_from_the_judge() {
        let j = judge(
            "do the thing",
            &cands(),
            &cfg(r#"cat >/dev/null; printf '{"order":["beta","alpha"],"none":0.1}'"#, 5000),
        )
        .unwrap();
        assert_eq!(j.ordered, vec!["beta".to_string(), "alpha".to_string()]);
        assert!((j.none - 0.1).abs() < 1e-9);
    }

    #[test]
    fn passes_the_query_and_candidates_on_stdin() {
        let j = judge(
            "unique-query-marker",
            &cands(),
            &cfg(
                r#"f=$(mktemp); cat >"$f"; grep -q 'unique-query-marker' "$f" && grep -q '"alpha"' "$f" && printf '{"order":["alpha","beta"],"none":0}' || printf '{"order":[],"none":0}'; rm -f "$f""#,
                5000,
            ),
        );
        assert!(j.is_ok(), "{j:?}");
    }

    #[test]
    fn reports_contradiction_between_any_and_candidates() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"cat >/dev/null; printf '{"results":[{"id":"alpha","capable":true,"relevance":0.9}],"none":0.8}'"#,
                5000,
            ),
        )
        .unwrap();
        assert!(j.contradiction, "contradiction should be flagged");
        assert!((j.none_from_candidates - 0.1).abs() < 1e-9);
    }

    #[test]
    fn duplicate_ids_appear_once() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"cat >/dev/null; printf '{"results":[{"id":"alpha","capable":true,"relevance":0.9},{"id":"alpha","capable":true,"relevance":0.8}]}'"#,
                5000,
            ),
        )
        .unwrap();
        assert_eq!(j.ordered.iter().filter(|x| *x == "alpha").count(), 1);
    }

    #[test]
    fn ties_keep_bm25_order() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"cat >/dev/null; printf '{"results":[{"id":"alpha","capable":true,"relevance":0.5},{"id":"beta","capable":true,"relevance":0.5}]}'"#,
                5000,
            ),
        )
        .unwrap();
        assert_eq!(j.ordered, vec!["alpha".to_string(), "beta".to_string()]);
    }

    #[test]
    fn accepts_per_candidate_verdicts() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"cat >/dev/null; printf '{"results":[{"id":"beta","capable":true,"relevance":0.9},{"id":"alpha","capable":true,"relevance":0.4},{"id":"gamma","capable":false,"relevance":0.99}],"none":0.05}'"#,
                5000,
            ),
        )
        .unwrap();
        assert_eq!(j.verdicts.len(), 3);
        assert_eq!(j.ordered[0], "beta");
        assert_eq!(j.ordered[1], "alpha");
        assert_eq!(j.ordered[2], "gamma", "incapable stays but last");
        assert!((j.none - 0.05).abs() < 1e-9);
    }

    #[test]
    fn verdicts_accept_name_as_the_key() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"cat >/dev/null; printf '{"results":[{"name":"alpha","capable":true,"relevance":0.8}]}'"#,
                5000,
            ),
        )
        .unwrap();
        assert_eq!(j.ordered, vec!["alpha".to_string()]);
    }

    #[test]
    fn sends_both_id_and_name_on_stdin() {
        let j = judge(
            "q",
            &cands(),
            &cfg(
                r#"f=$(mktemp); cat >"$f"; grep -q '"id":"alpha"' "$f" && grep -q '"name":"alpha"' "$f" && printf '{"order":["alpha"],"none":0}' || printf '{"order":[],"none":0}'; rm -f "$f""#,
                5000,
            ),
        );
        assert!(j.is_ok(), "{j:?}");
    }

    #[test]
    fn bad_output_is_an_error() {
        let e = judge("q", &cands(), &cfg("cat >/dev/null; echo not-json", 5000)).unwrap_err();
        assert!(e.contains("JSON") || e.contains("order"), "err={e}");
    }

    #[test]
    fn empty_order_is_an_error() {
        let e = judge("q", &cands(), &cfg(r#"cat >/dev/null; echo '{"order":[],"none":0}'"#, 5000))
            .unwrap_err();
        assert!(e.contains("no usable candidates"), "err={e}");
    }

    #[test]
    fn timeout_is_an_error() {
        let e = judge("q", &cands(), &cfg("sleep 5", 150)).unwrap_err();
        assert!(e.contains("timed out"), "err={e}");
    }

    #[test]
    fn missing_command_is_an_error() {
        let e = judge("q", &cands(), &cfg("   ", 1000)).unwrap_err();
        assert!(e.contains("empty"), "err={e}");
    }
}
