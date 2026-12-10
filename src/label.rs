//! Normalization, keys, hashes, ids, labels, log storage, and export for search traffic.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::eval;

/// Collapse runs of whitespace and lowercase, so the same query has one key.
pub fn normalize_query(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// FNV-1a 64-bit hash, stable across releases and platforms.
pub fn fnv1a64(s: &str) -> u64 {
    fnv1a64_bytes(s.as_bytes())
}

/// FNV-1a 64-bit hash over raw bytes.
pub fn fnv1a64_bytes(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Key for a query under a command, or under `legacy` when none was given.
pub fn query_key(command: Option<&str>, q: &str) -> String {
    format!(
        "{}:{:016x}",
        command.unwrap_or("legacy"),
        fnv1a64(&normalize_query(q))
    )
}

/// Advance a splitmix64 state and return the next 64-bit output.
pub fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Pick `n` distinct indices from `0..len`, deterministically from `seed`.
///
/// A seeded Fisher-Yates shuffle moves the whole index range; the first
/// `n.min(len)` slots are the sample, returned sorted so output is stable.
pub fn sample_indices(len: usize, n: usize, seed: u64) -> Vec<usize> {
    let take = n.min(len);
    let mut indices: Vec<usize> = (0..len).collect();
    let mut state = seed;
    for i in (1..len).rev() {
        let j = (splitmix64(&mut state) % (i as u64 + 1)) as usize;
        indices.swap(i, j);
    }
    let mut chosen = indices[..take].to_vec();
    chosen.sort_unstable();
    chosen
}

/// Keep only candidates whose normalized query is not in `excluded`.
pub fn retain_not_in(
    candidates: Vec<(String, String)>,
    excluded: &HashSet<String>,
) -> Vec<(String, String)> {
    candidates
        .into_iter()
        .filter(|(_, query_norm)| !excluded.contains(query_norm))
        .collect()
}

/// Identifier for a logged search event.
pub fn new_event_id(nanos: u128, pid: u32) -> String {
    format!("q-{nanos:x}-{pid:x}")
}

/// Identifier for a label attached to an event.
pub fn new_label_id(nanos: u128, pid: u32) -> String {
    format!("l-{nanos:x}-{pid:x}")
}

/// Format seconds since the Unix epoch as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn utc_rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (hour, minute, second) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Convert days since 1970-01-01 into a proleptic Gregorian date.
///
/// Howard Hinnant's `civil_from_days`: shift the epoch to 0000-03-01 so leap
/// days land at the end of the 400-year cycle, then undo the shift.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// One logged search run, as read back from `queries.jsonl`.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub event_id: String,
    pub query_key: String,
    pub query_norm: String,
    pub command: String,
    pub query: String,
    pub results: usize,
    pub top1: Option<String>,
    pub top1_score: Option<f64>,
    pub top5: Vec<String>,
    pub legacy: bool,
}

/// One human judgement, as stored in `labels.jsonl`.
///
/// Defaults keep hand-written and older lines loadable: only the identity and
/// verdict fields are required.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Label {
    pub label_id: String,
    pub event_id: String,
    pub query_key: String,
    pub query_norm: String,
    pub query: String,
    pub command: String,
    pub verdict: String,
    pub issue: Option<String>,
    #[serde(default = "default_scope")]
    pub scope: String,
    #[serde(default)]
    pub expected_skills: Vec<String>,
    #[serde(default)]
    pub observed_top5: Vec<String>,
    #[serde(default)]
    pub evaluator: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub judged_at: String,
}

fn default_scope() -> String {
    "event".into()
}

/// Wire shape of a `queries.jsonl` line; every field but `query` is additive.
#[derive(Deserialize)]
struct RawEvent {
    query: String,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    query_key: Option<String>,
    #[serde(default)]
    query_norm: Option<String>,
    #[serde(default)]
    results: usize,
    #[serde(default)]
    top1: Option<String>,
    #[serde(default)]
    top1_score: Option<f64>,
    #[serde(default)]
    top5: Vec<String>,
}

/// Read `queries.jsonl`, skipping broken lines. Returns `(events, invalid)`.
///
/// Rows without `event_id` or `command` predate those fields: they get a stable
/// synthesized id derived from the raw line, so labels can still attach without
/// rewriting the log.
pub fn read_events(path: &Path) -> (Vec<Event>, usize) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut events = Vec::new();
    let mut invalid = 0;
    // Occurrence of each legacy raw line, so duplicates still get distinct ids.
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for raw_line in text.lines() {
        let raw: RawEvent = match serde_json::from_str(raw_line) {
            Ok(raw) => raw,
            Err(_) => {
                invalid += 1;
                continue;
            }
        };
        let legacy = raw.event_id.is_none() || raw.command.is_none();
        let (event_id, query_key) = match (&raw.event_id, &raw.command) {
            (Some(event_id), Some(command)) => {
                let key = raw
                    .query_key
                    .clone()
                    .unwrap_or_else(|| query_key(Some(command), &raw.query));
                (event_id.clone(), key)
            }
            _ => {
                let occurrence = seen.entry(raw_line).or_insert(0);
                let event_id = format!("legacy-{:016x}-{}", fnv1a64(raw_line), *occurrence);
                *occurrence += 1;
                (event_id, query_key(raw.command.as_deref(), &raw.query))
            }
        };
        let command = raw.command.clone().unwrap_or_else(|| "legacy".into());
        let query_norm = raw
            .query_norm
            .clone()
            .unwrap_or_else(|| normalize_query(&raw.query));
        events.push(Event {
            event_id,
            query_key,
            query_norm,
            command,
            query: raw.query,
            results: raw.results,
            top1: raw.top1,
            top1_score: raw.top1_score,
            top5: raw.top5,
            legacy,
        });
    }
    (events, invalid)
}

/// Check that a verdict carries exactly the issue the matrix allows.
///
/// `good`/`bad` also need at least one expected skill; the other verdicts may
/// have an empty expected set.
pub fn validate_label(
    verdict: &str,
    issue: Option<&str>,
    expected: &[String],
) -> Result<(), String> {
    let allowed: Option<&[&str]> = match verdict {
        "good" | "uncertain" => None,
        "bad" => Some(&["retrieval_failure", "ranking_failure"]),
        "unanswerable" => Some(&["catalog_gap"]),
        "ambiguous" => Some(&["ambiguous_query"]),
        other => return Err(format!("unknown verdict \"{other}\"")),
    };
    match (allowed, issue) {
        (None, None) => {}
        (None, Some(issue)) => {
            return Err(format!(
                "verdict \"{verdict}\" must not have an issue (got \"{issue}\")"
            ));
        }
        (Some(_), None) => {
            return Err(format!("verdict \"{verdict}\" needs an issue"));
        }
        (Some(allowed), Some(issue)) if !allowed.contains(&issue) => {
            return Err(format!(
                "verdict \"{verdict}\" does not accept issue \"{issue}\" (expected one of: {})",
                allowed.join(", ")
            ));
        }
        (Some(_), Some(_)) => {}
    }
    if matches!(verdict, "good" | "bad") && expected.is_empty() {
        return Err(format!(
            "verdict \"{verdict}\" needs at least one expected skill"
        ));
    }
    Ok(())
}

/// Build a label for one logged event, copying its identity and observed top5.
///
/// The event's own `query_key`, `query_norm`, and `command` are reused as-is:
/// legacy rows carry synthesized values that must not be recomputed. `scope`
/// must be exactly `event` or `group`.
pub fn label_for_event(
    events: &[Event],
    event_id: &str,
    verdict: &str,
    issue: Option<&str>,
    skills: &[String],
    note: &str,
    scope: &str,
) -> Result<Label, String> {
    let event = events
        .iter()
        .find(|e| e.event_id == event_id)
        .ok_or_else(|| format!("unknown event_id: {event_id}"))?;
    validate_label(verdict, issue, skills)?;
    if scope != "event" && scope != "group" {
        return Err(format!(
            "unknown scope \"{scope}\" (expected \"event\" or \"group\")"
        ));
    }
    Ok(Label {
        label_id: new_label_id(now_nanos(), std::process::id()),
        event_id: event.event_id.clone(),
        query_key: event.query_key.clone(),
        query_norm: event.query_norm.clone(),
        query: event.query.clone(),
        command: event.command.clone(),
        verdict: verdict.to_string(),
        issue: issue.map(str::to_string),
        scope: scope.to_string(),
        expected_skills: skills.to_vec(),
        observed_top5: event.top5.clone(),
        evaluator: std::env::var("USER").unwrap_or_else(|_| "unknown".into()),
        note: note.to_string(),
        judged_at: utc_rfc3339(now_secs()),
    })
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Read `labels.jsonl`, skipping broken or invalid lines.
///
/// A line that parses but breaks the verdict×issue matrix or carries an unknown
/// scope is treated like a corrupt line: skipped and counted, so a hand-edited
/// record cannot poison group state.
pub fn read_labels(path: &Path) -> (Vec<Label>, usize) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut labels = Vec::new();
    let mut invalid = 0;
    for line in text.lines() {
        let label: Label = match serde_json::from_str(line) {
            Ok(label) => label,
            Err(_) => {
                invalid += 1;
                continue;
            }
        };
        if (label.scope == "event" || label.scope == "group")
            && validate_label(&label.verdict, label.issue.as_deref(), &label.expected_skills)
                .is_ok()
        {
            labels.push(label);
        } else {
            invalid += 1;
        }
    }
    (labels, invalid)
}

/// Append one label as a single line, never rewriting what is already there.
///
/// The line is serialized up front and written with one `write_all` so
/// concurrent writers cannot interleave halves of a JSON object.
pub fn append_label(path: &Path, label: &Label) -> std::io::Result<()> {
    let line = serde_json::to_string(label).map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut bytes = line.into_bytes();
    bytes.push(b'\n');
    file.write_all(&bytes)
}

/// How a group of search runs stands after applying its labels.
///
/// Variants carry whole labels on purpose: callers print them, so boxing would
/// only move the clone around.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum GroupState {
    /// No effective label lands on any run in the group.
    Unlabeled,
    /// One distinct judgement, either from a group-scope label or from
    /// agreeing per-event labels.
    Ready(Label),
    /// Per-event labels disagree; a human must pick one.
    Conflicted(Vec<Label>),
}

/// Every logged run that asked the same normalized query under one command.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub query_key: String,
    pub query_norm: String,
    pub events: Vec<Event>,
    pub state: GroupState,
}

/// Counts over groups plus the read errors that never became labels.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct LabelStats {
    pub groups: usize,
    pub ready: usize,
    pub unlabeled: usize,
    pub conflicted: usize,
    pub by_verdict: BTreeMap<String, usize>,
    pub by_issue: BTreeMap<String, usize>,
    pub by_command: BTreeMap<String, BTreeMap<String, usize>>,
    pub invalid_lines: usize,
    pub invalid_labels: usize,
    pub orphan_labels: usize,
}

/// Bucket runs into `(query_key, query_norm)` groups and decide each one.
///
/// Runs are deduped by `event_id` (the last line wins) so a retried write does
/// not inflate a group's sample size. Groups come back sorted by
/// `(query_key, query_norm)` so callers can sample deterministically.
pub fn group_events(events: Vec<Event>, labels: &[Label]) -> Vec<Group> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut unique: Vec<Event> = Vec::new();
    for event in events {
        match index.get(&event.event_id) {
            Some(&slot) => unique[slot] = event,
            None => {
                index.insert(event.event_id.clone(), unique.len());
                unique.push(event);
            }
        }
    }

    // Later labels in the file override earlier ones, so a plain insert keeps
    // the last line for each key.
    let mut group_labels: HashMap<(&str, &str), &Label> = HashMap::new();
    let mut event_labels: HashMap<&str, &Label> = HashMap::new();
    for label in labels {
        match label.scope.as_str() {
            "group" => {
                group_labels.insert((label.query_key.as_str(), label.query_norm.as_str()), label);
            }
            "event" => {
                event_labels.insert(label.event_id.as_str(), label);
            }
            _ => {}
        }
    }

    let mut buckets: BTreeMap<(String, String), Vec<Event>> = BTreeMap::new();
    for event in unique {
        buckets
            .entry((event.query_key.clone(), event.query_norm.clone()))
            .or_default()
            .push(event);
    }

    buckets
        .into_iter()
        .map(|((query_key, query_norm), events)| {
            let state = match group_labels.get(&(query_key.as_str(), query_norm.as_str())) {
                Some(label) => GroupState::Ready((*label).clone()),
                None => {
                    let mut distinct: Vec<Label> = Vec::new();
                    let mut seen: Vec<(String, Option<String>, Vec<String>)> = Vec::new();
                    for event in &events {
                        let Some(label) = event_labels.get(event.event_id.as_str()) else {
                            continue;
                        };
                        let mut skills = label.expected_skills.clone();
                        skills.sort();
                        let key = (label.verdict.clone(), label.issue.clone(), skills);
                        if !seen.contains(&key) {
                            seen.push(key);
                            distinct.push((*label).clone());
                        }
                    }
                    match distinct.len() {
                        0 => GroupState::Unlabeled,
                        1 => GroupState::Ready(distinct.remove(0)),
                        _ => GroupState::Conflicted(distinct),
                    }
                }
            };
            Group {
                query_key,
                query_norm,
                events,
                state,
            }
        })
        .collect()
}

/// Roll groups and read errors into one summary.
///
/// `by_verdict`, `by_issue`, and `by_command` count only ready groups; an
/// unlabeled or conflicted group has no verdict worth tallying. Orphans are
/// event-scope labels whose `event_id` no run carries; group-scope labels are
/// keyed by `(query_key, query_norm)` and are never orphans.
pub fn summarize(
    groups: &[Group],
    labels: &[Label],
    invalid_lines: usize,
    invalid_labels: usize,
) -> LabelStats {
    let known: HashSet<&str> = groups
        .iter()
        .flat_map(|group| group.events.iter().map(|event| event.event_id.as_str()))
        .collect();

    let mut stats = LabelStats {
        groups: groups.len(),
        invalid_lines,
        invalid_labels,
        orphan_labels: labels
            .iter()
            .filter(|label| label.scope == "event")
            .filter(|label| !known.contains(label.event_id.as_str()))
            .count(),
        ..LabelStats::default()
    };

    for group in groups {
        match &group.state {
            GroupState::Unlabeled => stats.unlabeled += 1,
            GroupState::Conflicted(_) => stats.conflicted += 1,
            GroupState::Ready(label) => {
                stats.ready += 1;
                *stats.by_verdict.entry(label.verdict.clone()).or_default() += 1;
                if let Some(issue) = &label.issue {
                    *stats.by_issue.entry(issue.clone()).or_default() += 1;
                }
                if let Some(event) = group.events.first() {
                    *stats
                        .by_command
                        .entry(event.command.clone())
                        .or_default()
                        .entry(label.verdict.clone())
                        .or_default() += 1;
                }
            }
        }
    }

    stats
}

/// Export only supports `find`: eval scores BM25, which only `find` uses.
pub fn check_export_command(command: &str) -> Result<(), String> {
    if command == "find" {
        Ok(())
    } else {
        Err("only find labels can be promoted (eval scores BM25)".into())
    }
}

/// Promote ready `find` labels into eval cases.
///
/// Only a settled `good`/`bad` judgement with at least one expected skill names
/// an answer worth checking. A conflicted group has no single answer, so its
/// key is reported instead of guessing. Cases are sorted by `query_norm` so
/// repeated exports stay byte-identical.
pub fn export_cases(groups: &[Group]) -> (Vec<eval::Case>, Vec<String>) {
    let mut cases: Vec<(String, eval::Case)> = Vec::new();
    let mut conflicted: Vec<String> = Vec::new();
    for group in groups {
        match &group.state {
            GroupState::Conflicted(_) => {
                // Only `find` groups are promotable; a conflicted `recommend`
                // group is not skipped-from-export, it was never a candidate.
                if group
                    .events
                    .first()
                    .is_some_and(|event| event.command == "find")
                {
                    conflicted.push(group.query_key.clone());
                }
            }
            GroupState::Ready(label) => {
                let command = group
                    .events
                    .first()
                    .map(|event| event.command.as_str())
                    .unwrap_or_default();
                if command != "find"
                    || !matches!(label.verdict.as_str(), "good" | "bad")
                    || label.expected_skills.is_empty()
                {
                    continue;
                }
                let query = group
                    .events
                    .first()
                    .map(|event| event.query.clone())
                    .unwrap_or_default();
                let case = eval::Case {
                    query,
                    expected: label.expected_skills.clone(),
                    domain: Some("labels".to_string()),
                };
                cases.push((group.query_norm.clone(), case));
            }
            GroupState::Unlabeled => {}
        }
    }
    cases.sort_by(|a, b| a.0.cmp(&b.0));
    conflicted.sort();
    conflicted.dedup();
    (cases.into_iter().map(|(_, case)| case).collect(), conflicted)
}

/// Drop exported cases whose normalized query an embedded eval set or a
/// top-level `eval/*.json` in the current working directory already covers.
///
/// Order is preserved and the count of dropped cases is returned so the caller
/// can tell the user how much of the export was redundant.
pub fn dedupe_against_eval(
    cases: Vec<eval::Case>,
    excluded: &HashSet<String>,
) -> (Vec<eval::Case>, usize) {
    let before = cases.len();
    let kept: Vec<eval::Case> = cases
        .into_iter()
        .filter(|case| !excluded.contains(&normalize_query(&case.query)))
        .collect();
    let skipped = before - kept.len();
    (kept, skipped)
}

/// Which subcommand `byeol label` runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    List,
    Sample(usize),
    Stats,
    Export,
    Interactive,
    Rate,
}

/// Flags whose following argument is a value, not a positional event id.
pub const VALUED_FLAGS: &[&str] = &[
    "--sample",
    "--verdict",
    "--issue",
    "--skills",
    "--note",
    "--scope",
    "--limit",
    "--seed",
    "--kind",
    "--out",
    "--command",
];

/// Decide which `byeol label` mode the arguments ask for.
///
/// Valued flags are skipped so their values are never mistaken for an event id.
/// Exactly one mode flag wins; no mode flag with an event id is `Rate`; no mode
/// flag and no event id asks the caller to pick one.
pub fn mode_from(args: &[String]) -> Result<Mode, String> {
    let mut modes: Vec<Mode> = Vec::new();
    let mut positional = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--list" => modes.push(Mode::List),
            "--stats" => modes.push(Mode::Stats),
            "--export" => modes.push(Mode::Export),
            "--interactive" => modes.push(Mode::Interactive),
            "--sample" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "option \"--sample\" needs a value".to_string())?;
                let n = value
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| {
                        format!("invalid --sample \"{value}\" (expected a positive integer)")
                    })?;
                modes.push(Mode::Sample(n));
                i += 1;
            }
            _ if VALUED_FLAGS.contains(&arg) => i += 1,
            _ if arg.starts_with("--") => {}
            _ => positional = true,
        }
        i += 1;
    }
    match modes.len() {
        0 if positional => Ok(Mode::Rate),
        0 => Err("pick a mode".into()),
        1 => Ok(modes.remove(0)),
        _ => Err("pick one mode: --list, --sample N, --stats, --export, or --interactive".into()),
    }
}

/// Resolve a verdict from its full name or one-letter shortcut.
pub fn parse_verdict(input: &str) -> Option<&'static str> {
    Some(match input {
        "g" | "good" => "good",
        "b" | "bad" => "bad",
        "u" | "unanswerable" => "unanswerable",
        "a" | "ambiguous" => "ambiguous",
        "?" | "uncertain" => "uncertain",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(event_id: &str, command: &str, query: &str) -> Event {
        Event {
            event_id: event_id.into(),
            query_key: query_key(Some(command), query),
            query_norm: normalize_query(query),
            command: command.into(),
            query: query.into(),
            results: 1,
            top1: Some("a".into()),
            top1_score: Some(1.0),
            top5: vec!["a".into(), "b".into()],
            legacy: false,
        }
    }

    fn label(event_id: &str, verdict: &str, issue: Option<&str>, skills: &[&str]) -> Label {
        Label {
            label_id: format!("l-{event_id}"),
            event_id: event_id.into(),
            query_key: query_key(Some("find"), "review jwt"),
            query_norm: "review jwt".into(),
            query: "review jwt".into(),
            command: "find".into(),
            verdict: verdict.into(),
            issue: issue.map(str::to_string),
            scope: "event".into(),
            expected_skills: skills.iter().map(|s| s.to_string()).collect(),
            observed_top5: vec![],
            evaluator: "tester".into(),
            note: String::new(),
            judged_at: "2026-12-09T00:00:00Z".into(),
        }
    }

    fn scope_label(event_id: &str, verdict: &str, issue: &str, skills: &[&str]) -> Label {
        let mut l = label(event_id, verdict, Some(issue), skills);
        l.scope = "group".into();
        l
    }

    #[test]
    fn read_events_synthesizes_stable_legacy_ids() {
        let dir = std::env::temp_dir().join(format!("byeol-label-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("q.jsonl");
        std::fs::write(
            &path,
            "{\"query\":\"review jwt\",\"results\":0,\"top1\":null}\n\
             {\"query\":\"review jwt\",\"results\":0,\"top1\":null}\n",
        )
        .unwrap();
        let (events, invalid) = read_events(&path);
        assert_eq!(invalid, 0);
        assert_eq!(events.len(), 2);
        assert_ne!(events[0].event_id, events[1].event_id);
        assert_eq!(events[0].query_key, events[1].query_key);
        assert_eq!(events[0].query_norm, "review jwt");
        assert!(events[0].legacy);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_events_skips_broken_lines() {
        let dir = std::env::temp_dir().join(format!("byeol-label-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("q.jsonl");
        std::fs::write(
            &path,
            "not json\n{\"query\":\"ok\",\"results\":1,\"top1\":\"a\"}\n",
        )
        .unwrap();
        let (events, invalid) = read_events(&path);
        assert_eq!(invalid, 1);
        assert_eq!(events.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn validate_label_enforces_the_matrix() {
        assert!(validate_label("good", None, &["a".into()]).is_ok());
        assert!(validate_label("good", Some("ranking_failure"), &["a".into()]).is_err());
        assert!(validate_label("bad", Some("retrieval_failure"), &["a".into()]).is_ok());
        assert!(validate_label("bad", None, &["a".into()]).is_err());
        assert!(validate_label("unanswerable", Some("catalog_gap"), &[]).is_ok());
        assert!(validate_label("unanswerable", Some("ranking_failure"), &[]).is_err());
        assert!(validate_label("ambiguous", Some("ambiguous_query"), &[]).is_ok());
        assert!(validate_label("uncertain", None, &[]).is_ok());
        assert!(
            validate_label("good", None, &[]).is_err(),
            "good needs expected_skills"
        );
    }

    #[test]
    fn label_for_event_carries_observed_top5_and_scope() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let l = label_for_event(
            &events,
            "q-1-2",
            "bad",
            Some("ranking_failure"),
            &["a".into()],
            "n",
            "event",
        )
        .unwrap();
        assert_eq!(l.observed_top5, vec!["a", "b"]);
        assert_eq!(l.scope, "event");
        assert_eq!(l.query_key, query_key(Some("find"), "review jwt"));
        assert_eq!(l.query_norm, "review jwt");
        assert_eq!(l.command, "find");
        assert_eq!(l.note, "n");
        assert!(l.label_id.starts_with("l-"));
    }

    #[test]
    fn label_for_event_rejects_unknown_event_id() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let err = label_for_event(&events, "q-9-9", "good", None, &["a".into()], "", "event")
            .unwrap_err();
        assert!(err.contains("q-9-9"));
    }

    #[test]
    fn label_for_event_rejects_unknown_scope() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let err = label_for_event(&events, "q-1-2", "good", None, &["a".into()], "", "bogus")
            .unwrap_err();
        assert!(err.contains("bogus"), "{err}");
    }

    #[test]
    fn append_label_writes_one_json_line_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("byeol-label-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("labels.jsonl");
        let l = label("q-1-2", "good", None, &["a"]);
        append_label(&path, &l).unwrap();
        append_label(&path, &l).unwrap();
        let (labels, invalid) = read_labels(&path);
        assert_eq!(invalid, 0);
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0], l);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_appends_keep_every_line_intact() {
        let dir =
            std::env::temp_dir().join(format!("byeol-label-concurrent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("labels.jsonl");
        let mut handles = Vec::new();
        for t in 0..4 {
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..25 {
                    let l = label(&format!("q-{t}-{i}"), "good", None, &["a"]);
                    append_label(&path, &l).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let (labels, invalid) = read_labels(&path);
        assert_eq!(invalid, 0, "no torn lines");
        assert_eq!(labels.len(), 100);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_labels_skips_matrix_invalid_and_bad_scope() {
        let dir = std::env::temp_dir().join(format!("byeol-label-invalid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("labels.jsonl");
        let good = label("q-1-2", "good", None, &["a"]);
        let bad_matrix = label("q-3-4", "good", Some("ranking_failure"), &["a"]);
        let mut bad_scope = label("q-5-6", "good", None, &["a"]);
        bad_scope.scope = "typo".into();
        let mut lines = String::new();
        for l in [&good, &bad_matrix, &bad_scope] {
            lines.push_str(&serde_json::to_string(l).unwrap());
            lines.push('\n');
        }
        std::fs::write(&path, lines).unwrap();
        let (labels, invalid) = read_labels(&path);
        assert_eq!(labels.len(), 1);
        assert_eq!(invalid, 2);
        assert_eq!(labels[0].event_id, "q-1-2");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn label_defaults_fill_missing_optional_fields() {
        let line = "{\"label_id\":\"l-1\",\"event_id\":\"q-1-2\",\
                    \"query_key\":\"find:0\",\"query_norm\":\"review jwt\",\
                    \"query\":\"review jwt\",\"command\":\"find\",\"verdict\":\"uncertain\"}";
        let l: Label = serde_json::from_str(line).unwrap();
        assert_eq!(l.scope, "event");
        assert_eq!(l.issue, None);
        assert!(l.expected_skills.is_empty());
        assert!(l.observed_top5.is_empty());
        assert_eq!(l.evaluator, "");
        assert_eq!(l.note, "");
        assert_eq!(l.judged_at, "");
    }

    #[test]
    fn normalize_collapses_case_and_whitespace() {
        assert_eq!(normalize_query("  Review   JWT "), "review jwt");
        assert_eq!(normalize_query("a\tb\nc"), "a b c");
    }

    #[test]
    fn fnv1a64_matches_known_vectors() {
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64("foobar"), 0x8594_4171_f739_67e8);
    }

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

    #[test]
    fn query_key_is_prefixed_and_normalized() {
        assert_eq!(
            query_key(Some("find"), "Review  JWT"),
            format!("find:{:016x}", fnv1a64("review jwt"))
        );
        assert_eq!(
            query_key(None, "Review  JWT"),
            format!("legacy:{:016x}", fnv1a64("review jwt"))
        );
    }

    #[test]
    fn ids_are_prefixed_and_differ_by_input() {
        assert_eq!(new_event_id(1, 2), "q-1-2");
        assert_eq!(new_label_id(1, 2), "l-1-2");
        assert_ne!(new_event_id(1, 2), new_event_id(2, 2));
    }

    #[test]
    fn conflicting_event_labels_are_conflicted_not_latest() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "find", "review jwt"),
        ];
        let labels = vec![
            label("q-1-2", "good", None, &["a"]),
            label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
        ];
        let groups = group_events(events, &labels);
        assert_eq!(groups.len(), 1);
        assert!(matches!(groups[0].state, GroupState::Conflicted(_)));
    }

    #[test]
    fn agreeing_event_labels_are_ready() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "find", "review jwt"),
        ];
        let labels = vec![
            label("q-1-2", "bad", Some("ranking_failure"), &["a"]),
            label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
        ];
        let groups = group_events(events, &labels);
        assert!(matches!(groups[0].state, GroupState::Ready(_)));
    }

    #[test]
    fn group_scope_label_overrides_conflict() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "find", "review jwt"),
        ];
        let mut labels = vec![
            label("q-1-2", "good", None, &["a"]),
            label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
        ];
        labels.push(scope_label("q-3-4", "bad", "ranking_failure", &["a"]));
        let groups = group_events(events, &labels);
        assert!(matches!(groups[0].state, GroupState::Ready(_)));
    }

    #[test]
    fn duplicate_event_ids_collapse_to_the_last_line() {
        let mut first = event("q-1-2", "find", "review jwt");
        first.results = 1;
        first.top1 = Some("a".into());
        let mut second = event("q-1-2", "find", "review jwt");
        second.results = 3;
        second.top1 = Some("z".into());
        let groups = group_events(vec![first, second], &[]);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].events.len(), 1, "one run, not two");
        assert_eq!(groups[0].events[0].results, 3);
        assert_eq!(groups[0].events[0].top1.as_deref(), Some("z"));
    }

    #[test]
    fn event_scope_labels_last_wins_per_event() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let labels = vec![
            label("q-1-2", "good", None, &["a"]),
            label("q-1-2", "bad", Some("ranking_failure"), &["b"]),
        ];
        let groups = group_events(events, &labels);
        assert!(matches!(
            &groups[0].state,
            GroupState::Ready(l) if l.verdict == "bad" && l.expected_skills == vec!["b".to_string()]
        ));
    }

    #[test]
    fn group_scope_labels_last_wins_per_group() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let labels = vec![
            scope_label("q-1-2", "bad", "ranking_failure", &["a"]),
            scope_label("q-1-2", "bad", "retrieval_failure", &["b"]),
        ];
        let groups = group_events(events, &labels);
        assert!(matches!(
            &groups[0].state,
            GroupState::Ready(l) if l.issue.as_deref() == Some("retrieval_failure")
                && l.expected_skills == vec!["b".to_string()]
        ));
    }

    #[test]
    fn summarize_excludes_unlabeled_and_conflicted_from_tallies() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "find", "review jwt"),
            event("q-5-6", "find", "other query"),
        ];
        let labels = vec![
            label("q-1-2", "good", None, &["a"]),
            label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
        ];
        let groups = group_events(events, &labels);
        let s = summarize(&groups, &labels, 0, 0);
        assert!(s.by_verdict.is_empty());
        assert!(s.by_issue.is_empty());
        assert!(s.by_command.is_empty());
        assert_eq!(s.conflicted, 1);
        assert_eq!(s.unlabeled, 1);
    }

    #[test]
    fn summarize_counts_orphan_labels_and_conflicts() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let labels = vec![label("q-999", "good", None, &["a"])];
        let s = summarize(&group_events(events, &labels), &labels, 0, 0);
        assert_eq!(s.groups, 1);
        assert_eq!(s.unlabeled, 1);
        assert_eq!(s.orphan_labels, 1);
    }

    #[test]
    fn group_scope_labels_are_never_counted_as_orphans() {
        let events = vec![event("q-1-2", "find", "review jwt")];
        let labels = vec![
            label("q-999", "good", None, &["a"]),
            scope_label("q-999", "bad", "ranking_failure", &["a"]),
        ];
        let s = summarize(&group_events(events, &labels), &labels, 0, 0);
        assert_eq!(s.orphan_labels, 1, "only the event-scope label is orphaned");
        assert_eq!(s.ready, 1, "the group label still decides the group");
    }

    #[test]
    fn utc_rfc3339_formats_known_timestamps() {
        assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_rfc3339(1796788719), "2026-12-09T03:58:39Z");
    }

    #[test]
    fn mode_from_rejects_two_modes() {
        let args = vec!["--list".to_string(), "--stats".to_string()];
        assert!(mode_from(&args).is_err());
    }

    #[test]
    fn mode_from_defaults_to_rate_with_event_id() {
        let args = vec![
            "q-1-2".to_string(),
            "--verdict".to_string(),
            "good".to_string(),
        ];
        assert!(matches!(mode_from(&args).unwrap(), Mode::Rate));
    }

    #[test]
    fn mode_from_reads_sample_count() {
        let args = vec!["--sample".to_string(), "5".to_string()];
        assert!(matches!(mode_from(&args).unwrap(), Mode::Sample(5)));
    }

    #[test]
    fn sample_indices_is_deterministic_and_bounded() {
        let a = sample_indices(10, 3, 42);
        assert_eq!(a, sample_indices(10, 3, 42));
        assert_eq!(a.len(), 3);
        assert!(a.iter().all(|&i| i < 10));
        assert_eq!(sample_indices(3, 9, 1), vec![0, 1, 2]);
    }

    #[test]
    fn sample_indices_different_seeds_differ() {
        assert_ne!(sample_indices(50, 5, 1), sample_indices(50, 5, 2));
    }

    #[test]
    fn retain_not_in_drops_eval_queries() {
        let cands = vec![("k1".into(), "review jwt".into()), ("k2".into(), "new".into())];
        let mut excluded = std::collections::HashSet::new();
        excluded.insert("review jwt".to_string());
        let kept = retain_not_in(cands, &excluded);
        assert_eq!(kept, vec![("k2".to_string(), "new".to_string())]);
    }

    #[test]
    fn dedupe_against_eval_skips_normalized_queries() {
        let cases = vec![
            eval::Case {
                query: "Review  JWT".into(),
                expected: vec!["a".into()],
                domain: None,
            },
            eval::Case {
                query: "new query".into(),
                expected: vec!["b".into()],
                domain: None,
            },
        ];
        let mut excluded = std::collections::HashSet::new();
        excluded.insert("review jwt".to_string());
        let (kept, skipped) = dedupe_against_eval(cases, &excluded);
        assert_eq!(skipped, 1);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].query, "new query");
    }

    #[test]
    fn export_keeps_find_good_and_bad_only() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "recommend", "deploy app"),
            event("q-5-6", "find", "ambiguous thing"),
        ];
        let labels = vec![
            label("q-1-2", "bad", Some("ranking_failure"), &["a"]),
            label("q-3-4", "good", None, &["b"]),
            label("q-5-6", "ambiguous", Some("ambiguous_query"), &[]),
        ];
        let (cases, conflicted) = export_cases(&group_events(events, &labels));
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].query, "review jwt");
        assert_eq!(cases[0].expected, vec!["a"]);
        assert_eq!(cases[0].domain, Some("labels".to_string()));
        assert!(conflicted.is_empty());
    }

    #[test]
    fn export_skips_conflicted_groups_and_reports_them() {
        let events = vec![
            event("q-1-2", "find", "review jwt"),
            event("q-3-4", "find", "review jwt"),
        ];
        let labels = vec![
            label("q-1-2", "good", None, &["a"]),
            label("q-3-4", "bad", Some("ranking_failure"), &["a"]),
        ];
        let (cases, conflicted) = export_cases(&group_events(events, &labels));
        assert!(cases.is_empty());
        assert_eq!(conflicted.len(), 1);
    }

    #[test]
    fn export_command_rejects_recommend() {
        assert!(check_export_command("find").is_ok());
        assert!(check_export_command("recommend").is_err());
    }

    #[test]
    fn parse_verdict_accepts_short_forms() {
        assert_eq!(parse_verdict("g"), Some("good"));
        assert_eq!(parse_verdict("b"), Some("bad"));
        assert_eq!(parse_verdict("?"), Some("uncertain"));
        assert_eq!(parse_verdict("nope"), None);
    }
}
