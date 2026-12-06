//! byeoljari - find the right agent skill for the task, and load only that one.

mod eval;
mod search;
mod visibility;

use std::process::ExitCode;

use serde_json::json;

use search::{default_root, search};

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
        "show" | "off" => run_show(),
        "status" => run_status(rest),
        "eval" => run_eval(rest),
        other => {
            eprintln!("byeol: unknown command \"{other}\". Run \"byeol help\".");
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    println!(
        "byeoljari {} - find the right skill for the task

usage:
  byeol find \"<task>\" [--limit 5] [--json] [--all]
  byeol hide [--core \"a,b,c\"]
  byeol show
  byeol status [--core \"a,b,c\"]
  byeol eval [--verbose] [--json]
  byeol version

library: {}",
        env!("CARGO_PKG_VERSION"),
        default_root().display()
    );
}

fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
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

    let mut query_parts = Vec::new();
    let mut skip = false;
    for (i, a) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if a == "--limit" {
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

    let root = default_root();
    let (rows, hits) = search(&query, if show_all { usize::MAX } else { limit }, &root);
    let hidden = rows.iter().filter(|s| s.hidden).count();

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
            "root": root.display().to_string(),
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

fn run_hide(args: &[String]) -> ExitCode {
    let core = core_from(args);
    let refs: Vec<&str> = core.iter().map(String::as_str).collect();
    let result = visibility::apply(&default_root(), false, &refs);
    println!(
        "hidden {} of {} skills.",
        result.total - result.core.len(),
        result.total
    );
    println!("visible core: {}", result.core.join(", "));
    ExitCode::SUCCESS
}

fn run_show() -> ExitCode {
    let result = visibility::apply(&default_root(), true, &[]);
    println!(
        "restored {} skill(s). The full catalog is advertised again.",
        result.changed
    );
    ExitCode::SUCCESS
}

fn run_status(args: &[String]) -> ExitCode {
    let core = core_from(args);
    let refs: Vec<&str> = core.iter().map(String::as_str).collect();
    let s = visibility::status(&default_root(), &refs);
    println!("skills: {}", s.total);
    println!("hidden by byeoljari: {}", s.hidden_by_router);
    println!("hidden by the skill itself: {}", s.native_hidden);
    println!("core (visible): {}", s.core.join(", "));
    println!("visible now: {}", s.visible);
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
    let unknown = eval::unknown_expectations(&cases, &default_root());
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
    let result = eval::run(&cases, limit, &default_root());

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
