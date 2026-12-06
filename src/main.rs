//! byeoljari - find the right agent skill for the task, and load only that one.

mod eval;
mod search;
mod visibility;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;

use search::{default_roots, search};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };

    match command {
        "version" | "-v" | "--version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "help" | "-h" | "--help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "find" | "f" => run_find(rest),
        "hide" => run_hide(rest),
        "show" | "off" => run_show(rest),
        "status" => run_status(rest),
        "eval" => run_eval(rest),
        "stats" => run_stats(rest),
        other => {
            eprintln!("byeol: unknown command \"{other}\". Run \"byeol help\".");
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    let roots = default_roots();
    let library = if roots.is_empty() {
        "(none)".to_string()
    } else {
        roots
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n  ")
    };
    println!(
        "byeoljari {} - find the right skill for the task

usage:
  byeol find \"<task>\" [--limit 5] [--json] [--all] [--root <path>]...
  byeol hide [--core \"a,b,c\"] [--dry-run] [--root <path>]...
  byeol show [--dry-run] [--root <path>]...
  byeol status [--core \"a,b,c\"] [--root <path>]...
  byeol eval [--verbose] [--json] [--set <name>] [--root <path>]...
  byeol stats [--json]
  byeol version

library:
  {library}",
        env!("CARGO_PKG_VERSION")
    );
}

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn roots_from(args: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--root" {
            if let Some(v) = args.get(i + 1) {
                roots.push(PathBuf::from(v));
                i += 1;
            }
        }
        i += 1;
    }
    if roots.is_empty() {
        default_roots()
    } else {
        roots
    }
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn core_from(args: &[String]) -> Vec<String> {
    match value_of(args, "--core") {
        Some(list) => list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        None => visibility::DEFAULT_CORE.iter().map(|s| s.to_string()).collect(),
    }
}

fn run_find(args: &[String]) -> ExitCode {
    let limit = value_of(args, "--limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5);
    let show_all = args.iter().any(|a| a == "--all");
    let json_out = args.iter().any(|a| a == "--json");
    let roots = roots_from(args);

    let mut query_parts = Vec::new();
    let mut skip = false;
    for (i, a) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if a == "--limit" || a == "--root" {
            skip = i + 1 < args.len();
            continue;
        }
        if a.starts_with("--") {
            continue;
        }
        query_parts.push(a.clone());
    }
    let query = query_parts.join(" ").trim().to_string();
    if query.is_empty() {
        eprintln!("byeol find: missing query, e.g. byeol find \"fix a flaky test\"");
        return ExitCode::from(2);
    }

    let (rows, hits) = search(&query, if show_all { usize::MAX } else { limit }, &roots);
    let hidden = rows.iter().filter(|s| s.hidden).count();
    log_query(&query, &hits);

    if json_out {
        let results: Vec<_> = hits
            .iter()
            .map(|h| {
                json!({
                    "id": h.id,
                    "name": h.name,
                    "score": (h.score * 100.0).round() / 100.0,
                    "matched": h.matched.iter().take(8).collect::<Vec<_>>(),
                    "description": h.description.chars().take(160).collect::<String>(),
                    "hidden": h.hidden,
                })
            })
            .collect();
        let payload = json!({
            "query": query,
            "roots": roots.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "totalSkills": rows.len(),
            "hidden": hidden,
            "results": results,
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return ExitCode::SUCCESS;
    }

    println!("query: {query}");
    println!(
        "library: {} skills ({} hidden, {} visible)",
        rows.len(),
        hidden,
        rows.len().saturating_sub(hidden)
    );
    println!(
        "roots: {}",
        roots
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!();
    if hits.is_empty() {
        println!("no match. Proceed without a skill.");
        return ExitCode::SUCCESS;
    }
    for (i, h) in hits.iter().enumerate() {
        let desc: String = h.description.split_whitespace().collect::<Vec<_>>().join(" ");
        let desc: String = desc.chars().take(120).collect();
        println!(
            "{}. {}  (score {:.1}{})",
            i + 1,
            h.id,
            h.score,
            if h.hidden { ", hidden" } else { "" }
        );
        println!("   {desc}");
        println!(
            "   matched: {}",
            h.matched.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    ExitCode::SUCCESS
}

fn report_apply(result: &visibility::ApplyResult) {
    if !result.skipped_symlinks.is_empty() {
        eprintln!(
            "skipped {} symlinked skill file(s):",
            result.skipped_symlinks.len()
        );
        for p in &result.skipped_symlinks {
            eprintln!("  {}", p.display());
        }
    }
    if !result.errors.is_empty() {
        eprintln!("{} write error(s):", result.errors.len());
        for e in &result.errors {
            eprintln!("  {e}");
        }
    }
}

fn run_hide(args: &[String]) -> ExitCode {
    let core = core_from(args);
    let refs: Vec<&str> = core.iter().map(String::as_str).collect();
    let roots = roots_from(args);
    if roots.is_empty() {
        eprintln!("byeol hide: no skill roots found.");
        return ExitCode::from(1);
    }

    if has_flag(args, "--dry-run") {
        let changes = visibility::plan(&roots, false, &refs);
        let pending: Vec<_> = changes.iter().filter(|c| c.changed()).collect();
        println!(
            "dry run: would hide {} of {} definition(s) across {} root(s).",
            pending.len(),
            changes.len(),
            roots.len()
        );
        for c in pending.iter().take(20) {
            println!("  {}  {}", c.id, c.file.display());
        }
        if pending.len() > 20 {
            println!("  ... {} more", pending.len() - 20);
        }
        return ExitCode::SUCCESS;
    }

    let result = visibility::apply(&roots, false, &refs);
    println!(
        "hidden {} of {} definition(s) across {} root(s).",
        result.changed,
        result.total,
        result.roots.len()
    );
    println!("visible core: {}", result.core.join(", "));
    report_apply(&result);
    if result.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn run_show(args: &[String]) -> ExitCode {
    let roots = roots_from(args);
    if roots.is_empty() {
        eprintln!("byeol show: no skill roots found.");
        return ExitCode::from(1);
    }

    if has_flag(args, "--dry-run") {
        let changes = visibility::plan(&roots, true, &[]);
        let pending: Vec<_> = changes.iter().filter(|c| c.changed()).collect();
        println!(
            "dry run: would restore {} of {} definition(s) across {} root(s).",
            pending.len(),
            changes.len(),
            roots.len()
        );
        for c in pending.iter().take(20) {
            println!("  {}  {}", c.id, c.file.display());
        }
        if pending.len() > 20 {
            println!("  ... {} more", pending.len() - 20);
        }
        return ExitCode::SUCCESS;
    }

    let result = visibility::apply(&roots, true, &[]);
    println!(
        "restored {} of {} definition(s). The full catalog is advertised again.",
        result.changed, result.total
    );
    report_apply(&result);
    if result.errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn run_status(args: &[String]) -> ExitCode {
    let core = core_from(args);
    let refs: Vec<&str> = core.iter().map(String::as_str).collect();
    let roots = roots_from(args);
    if roots.is_empty() {
        eprintln!("byeol status: no skill roots found.");
        return ExitCode::from(1);
    }
    let s = visibility::status(&roots, &refs);
    println!("skills: {} effective ({} definitions)", s.total, s.definitions);
    println!("hidden by byeoljari: {}", s.hidden_by_router);
    println!("hidden by the skill itself: {}", s.native_hidden);
    println!("core (visible): {}", s.core.join(", "));
    println!("visible now: {}", s.visible);
    println!("roots:");
    for r in &s.roots {
        println!("  {:<4} {}", r.skills, r.path.display());
    }
    if !s.duplicates.is_empty() {
        println!("duplicate ids: {}", s.duplicates.join(", "));
    }
    ExitCode::SUCCESS
}

fn run_eval(args: &[String]) -> ExitCode {
    // Embedded at build time so the installed binary does not depend on the repo.
    let set = value_of(args, "--set").unwrap_or_else(|| {
        if args.iter().any(|a| a == "--heldout") {
            "heldout"
        } else {
            "cases"
        }
    });
    let text = match set {
        "cases" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/cases.json")),
        "heldout" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/heldout.json")),
        "heldout-en" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/heldout-en.json"))
        }
        "dev-en" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/dev-en.json")),
        "val-en" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/val-en.json")),
        "fresh-en" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/fresh-en.json")),
        "fresh2-en" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/fresh2-en.json")),
        "fresh2-plain" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/fresh2-plain.json"))
        }
        "fresh3-en" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/fresh3-en.json")),
        "fresh3-plain" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/fresh3-plain.json"))
        }
        "heldout-ko-30" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/heldout-ko-30.json"))
        }
        "heldout-en-30" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/heldout-en-30.json"))
        }
        other => {
            eprintln!(
                "byeol eval: unknown set \"{other}\" (cases, heldout, heldout-ko-30, heldout-en-30)"
            );
            return ExitCode::from(2);
        }
    };
    let cases: Vec<eval::Case> = match serde_json::from_str(text) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("byeol eval: invalid embedded eval data: {e}");
            return ExitCode::from(2);
        }
    };
    let roots = roots_from(args);
    let unknown = eval::unknown_expectations(&cases, &roots);
    if !unknown.is_empty() {
        eprintln!(
            "warning: {} expected skill id(s) are not installed: {}",
            unknown.len(),
            unknown.join(", ")
        );
    }
    let limit = value_of(args, "--limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5);
    let result = eval::run(&cases, limit, &roots);

    if args.iter().any(|a| a == "--json") {
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--verbose") {
        for r in &result.rows {
            println!("{} {}", if r.r5 { "✓" } else { "✗" }, r.query);
            println!("   got: {}", r.got.join(", "));
            println!("   expected any: {}", r.expect.join(", "));
        }
        println!();
    }
    let pct = |n: usize| format!("{:.1}%", n as f64 / result.total as f64 * 100.0);
    println!("cases: {}", result.total);
    println!("precision@1: {}/{} ({})", result.p1, result.total, pct(result.p1));
    println!("recall@3:    {}/{} ({})", result.r3, result.total, pct(result.r3));
    println!("recall@5:    {}/{} ({})", result.r5, result.total, pct(result.r5));

    if result.by_domain.len() > 1 || !result.by_domain.contains_key("all") {
        println!("\nby domain:");
        for (domain, s) in &result.by_domain {
            let p = |n: usize| format!("{:.0}%", n as f64 / s.total as f64 * 100.0);
            println!(
                "  {:<12} n={:<3} p@1={:<5} r@3={:<5} r@5={}",
                domain,
                s.total,
                p(s.p1),
                p(s.r3),
                p(s.r5)
            );
        }
    }
    ExitCode::SUCCESS
}

fn data_dir() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("byeoljari");
        }
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
        .join(".local")
        .join("share")
        .join("byeoljari")
}

fn log_query(query: &str, hits: &[search::Hit]) {
    if std::env::var("BYEOLJARI_NO_LOG").is_ok() {
        return;
    }
    let path = data_dir().join("queries.jsonl");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let top5: Vec<&str> = hits.iter().take(5).map(|h| h.id.as_str()).collect();
    let entry = json!({
        "ts": ts,
        "query": query,
        "top1": hits.first().map(|h| h.id.clone()),
        "top5": top5,
    });
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{entry}");
    }
}

fn run_stats(args: &[String]) -> ExitCode {
    let path = data_dir().join("queries.jsonl");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let rows: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();

    let mut unique: HashSet<String> = HashSet::new();
    let mut picks: HashMap<String, usize> = HashMap::new();
    for r in &rows {
        if let Some(q) = r.get("query").and_then(|v| v.as_str()) {
            unique.insert(q.to_string());
        }
        if let Some(id) = r.get("top1").and_then(|v| v.as_str()) {
            *picks.entry(id.to_string()).or_default() += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = picks.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    if args.iter().any(|a| a == "--json") {
        let payload = json!({
            "path": path.display().to_string(),
            "queries": rows.len(),
            "unique": unique.len(),
            "top1": ranked.iter().take(20)
                .map(|(id, n)| json!({"id": id, "count": n}))
                .collect::<Vec<_>>(),
            "recent": rows.iter().rev().take(10).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return ExitCode::SUCCESS;
    }

    println!(
        "log: {} ({} queries, {} unique)",
        path.display(),
        rows.len(),
        unique.len()
    );
    if rows.is_empty() {
        return ExitCode::SUCCESS;
    }
    println!("\ntop picks:");
    for (id, n) in ranked.iter().take(10) {
        println!("  {n:>4}  {id}");
    }
    println!("\nrecent:");
    for r in rows.iter().rev().take(5) {
        let q = r.get("query").and_then(|v| v.as_str()).unwrap_or("-");
        let id = r.get("top1").and_then(|v| v.as_str()).unwrap_or("-");
        println!("  {q}  ->  {id}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_flags_are_repeatable() {
        let args = vec![
            "--root".to_string(),
            "/a".to_string(),
            "--root".to_string(),
            "/b".to_string(),
        ];
        assert_eq!(
            roots_from(&args),
            vec![PathBuf::from("/a"), PathBuf::from("/b")]
        );
    }
}
