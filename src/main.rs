//! byeoljari - find the right agent skill for the task, and load only that one.

mod eval;
mod hook;
mod recommend;
mod search;
mod visibility;

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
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
        "recommend" | "r" => run_recommend(rest),
        "load" | "l" => run_load(rest),
        "hook" => run_hook(rest),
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
  byeol recommend \"<task>\" [--limit 5] [--root <path>]...
  byeol load <id> [--json] [--root <path>]...
  byeol hook [--agent <id>] [--max 3] [--json] [--root <path>]...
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
        if args[i] == "--root"
            && let Some(v) = args.get(i + 1)
        {
            roots.push(PathBuf::from(v));
            i += 1;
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

fn validate_args(
    args: &[String],
    allowed: &[&str],
    valued: &[&str],
    allow_positional: bool,
) -> Result<(), String> {
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg.starts_with("--") {
            if !allowed.contains(&arg.as_str()) {
                return Err(format!("unknown option \"{arg}\""));
            }
            if valued.contains(&arg.as_str()) {
                match args.get(i + 1) {
                    Some(value) if !value.is_empty() && !value.starts_with("--") => i += 1,
                    _ => return Err(format!("option \"{arg}\" needs a value")),
                }
            }
        } else if !allow_positional {
            return Err(format!("unexpected argument \"{arg}\""));
        }
        i += 1;
    }
    Ok(())
}

fn limit_from(args: &[String]) -> Result<usize, String> {
    match value_of(args, "--limit") {
        None => Ok(5),
        Some(value) => match value.parse::<usize>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(format!(
                "invalid --limit \"{value}\" (expected a positive integer)"
            )),
        },
    }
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

fn positional_query(args: &[String], valued: &[&str]) -> String {
    let mut parts = Vec::new();
    let mut skip = false;
    for (i, a) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if valued.contains(&a.as_str()) {
            skip = i + 1 < args.len();
            continue;
        }
        if a.starts_with("--") {
            continue;
        }
        parts.push(a.clone());
    }
    parts.join(" ").trim().to_string()
}

fn run_find(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(
        args,
        &["--limit", "--json", "--all", "--root"],
        &["--limit", "--root"],
        true,
    ) {
        eprintln!("byeol find: {e}");
        return ExitCode::from(2);
    }
    let limit = match limit_from(args) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("byeol find: {e}");
            return ExitCode::from(2);
        }
    };
    let show_all = args.iter().any(|a| a == "--all");
    let json_out = args.iter().any(|a| a == "--json");
    let roots = roots_from(args);

    let query = positional_query(args, &["--limit", "--root"]);
    if query.is_empty() {
        eprintln!("byeol find: missing query, e.g. byeol find \"fix a flaky test\"");
        return ExitCode::from(2);
    }
    if let Err(e) = search::ensure_english(&query) {
        eprintln!("byeol find: {e}");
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
                    "score": round_score(h.score),
                    "coverage": round_score(h.coverage),
                    "bestField": h.best_field,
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

fn run_recommend(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(args, &["--limit", "--root"], &["--limit", "--root"], true) {
        eprintln!("byeol recommend: {e}");
        return ExitCode::from(2);
    }
    let limit = match limit_from(args) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("byeol recommend: {e}");
            return ExitCode::from(2);
        }
    };
    let roots = roots_from(args);
    let query = positional_query(args, &["--limit", "--root"]);
    if query.is_empty() {
        eprintln!("byeol recommend: missing query, e.g. byeol recommend \"review jwt\"");
        return ExitCode::from(2);
    }
    if let Err(e) = search::ensure_english(&query) {
        eprintln!("byeol recommend: {e}");
        return ExitCode::from(2);
    }

    let started = std::time::Instant::now();
    let rec = recommend::recommend(&query, limit, &roots);
    let mut payload = recommend::to_json(&rec);
    payload["took_ms"] = json!(started.elapsed().as_millis() as u64);
    println!("{}", serde_json::to_string_pretty(&payload).unwrap());
    ExitCode::SUCCESS
}

fn run_load(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(args, &["--json", "--root"], &["--root"], true) {
        eprintln!("byeol load: {e}");
        return ExitCode::from(2);
    }

    let mut ids = Vec::new();
    let mut skip = false;
    for (i, arg) in args.iter().enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if arg == "--root" {
            skip = i + 1 < args.len();
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        ids.push(arg.as_str());
    }
    if ids.len() != 1 {
        eprintln!("byeol load: expected exactly one skill id, e.g. byeol load security-audit");
        return ExitCode::from(2);
    }

    let roots = roots_from(args);
    let loaded = match search::load_skill(ids[0], &roots) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("byeol load: {e}");
            return ExitCode::from(2);
        }
    };

    log_load(&loaded.id);

    if args.iter().any(|a| a == "--json") {
        let payload = json!({
            "id": loaded.id,
            "name": loaded.name,
            "description": loaded.description,
            "hidden": loaded.hidden,
            "base": loaded.base.display().to_string(),
            "files": loaded.files,
            "body": loaded.body,
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return ExitCode::SUCCESS;
    }

    println!("skill: {}", loaded.id);
    println!("name: {}", loaded.name);
    println!("base: {}", loaded.base.display());
    if loaded.hidden {
        println!("hidden: true");
    }
    if !loaded.files.is_empty() {
        println!("files:");
        for file in &loaded.files {
            println!("  {file}");
        }
    }
    println!("---");
    println!("{}", loaded.body);
    ExitCode::SUCCESS
}

fn run_hook(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(
        args,
        &["--agent", "--max", "--json", "--root"],
        &["--agent", "--max", "--root"],
        false,
    ) {
        eprintln!("byeol hook: {e}");
        return ExitCode::from(2);
    }

    let max = match value_of(args, "--max") {
        None => 3,
        Some(value) => match value.parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => {
                eprintln!("byeol hook: invalid --max \"{value}\" (expected a positive integer)");
                return ExitCode::from(2);
            }
        },
    };

    use std::io::Read;
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return ExitCode::SUCCESS;
    }

    let mut input = hook::parse_input(&raw);
    if let Some(agent) = value_of(args, "--agent") {
        input.agent = Some(agent.to_string());
    }

    let roots = roots_from(args);
    let decision = hook::evaluate(&input, &roots);
    log_hook(&input, &decision);

    if has_flag(args, "--json") {
        println!("{}", serde_json::to_string_pretty(&decision).unwrap());
    } else {
        print!("{}", hook::render(&decision, max));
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
    if let Err(e) = validate_args(
        args,
        &["--core", "--dry-run", "--root"],
        &["--core", "--root"],
        false,
    ) {
        eprintln!("byeol hide: {e}");
        return ExitCode::from(2);
    }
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
        let mut per_root: Vec<(PathBuf, usize, bool)> =
            roots.iter().map(|r| (r.clone(), 0, false)).collect();
        for c in &pending {
            if let Some(slot) = per_root
                .iter_mut()
                .find(|(root, _, _)| c.file.starts_with(root))
            {
                slot.1 += 1;
                if visibility::git_root_of(&c.file).is_some() {
                    slot.2 = true;
                }
            }
        }
        for (root, count, in_git) in &per_root {
            let note = if *in_git {
                "  (git repo — will show as modified)"
            } else {
                ""
            };
            println!("  {:<60} {:>5}{}", root.display(), count, note);
        }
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
    if let Err(e) = validate_args(args, &["--dry-run", "--root"], &["--root"], false) {
        eprintln!("byeol show: {e}");
        return ExitCode::from(2);
    }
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

/// Skill sources byeol does not manage. `status` lists them so it is clear
/// that the catalog is smaller than everything on disk. Never searched or
/// hidden: these paths are left untouched.
const UNMANAGED_SOURCES: &[(&str, bool)] = &[
    (".cache/opencode/npm", true),
    (".hermes/skills", false),
    (".claude/plugins", false),
];

struct UnmanagedSource {
    count: usize,
    path: PathBuf,
    ephemeral: bool,
}

fn unmanaged_sources(home: &Path, roots: &[PathBuf]) -> Vec<UnmanagedSource> {
    let mut out = Vec::new();
    for (rel, ephemeral) in UNMANAGED_SOURCES {
        let path = home.join(rel);
        if !path.is_dir() {
            continue;
        }
        // Already covered by an explicit root (or contains one): not unmanaged.
        if roots
            .iter()
            .any(|r| path.starts_with(r) || r.starts_with(&path))
        {
            continue;
        }
        let count = search::count_skill_files(&path);
        if count == 0 {
            continue;
        }
        out.push(UnmanagedSource {
            count,
            path,
            ephemeral: *ephemeral,
        });
    }
    out
}

fn run_status(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(args, &["--core", "--root"], &["--core", "--root"], false) {
        eprintln!("byeol status: {e}");
        return ExitCode::from(2);
    }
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
    if !s.leaked.is_empty() {
        println!(
            "not hidden (drift): {}  (run `byeol hide`)",
            s.leaked.len()
        );
    }
    println!("roots:");
    for r in &s.roots {
        println!("  {:<4} {}", r.skills, r.path.display());
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let unmanaged = unmanaged_sources(Path::new(&home), &roots);
    if !unmanaged.is_empty() {
        println!("other skill sources (not managed):");
        for u in &unmanaged {
            let label = if u.ephemeral { "  (ephemeral)" } else { "" };
            println!("  {:<4} {}{}", u.count, u.path.display(), label);
        }
    }
    if !s.duplicates.is_empty() {
        println!("duplicate ids: {}", s.duplicates.join(", "));
    }
    ExitCode::SUCCESS
}

const EVAL_SETS: &[&str] = &[
    "cases",
    "heldout",
    "heldout-en",
    "dev-en",
    "val-en",
    "fresh-en",
    "fresh2-en",
    "fresh2-plain",
    "fresh3-en",
    "fresh3-plain",
    "heldout-ko-30",
    "heldout-en-30",
    "no-skill",
    "real-positive",
    "real-negative",
];

fn eval_text(set: &str) -> Option<&'static str> {
    Some(match set {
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
        "no-skill" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/no-skill.json")),
        "real-positive" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/real-positive.json"))
        }
        "real-negative" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/eval/real-negative.json"))
        }
        _ => return None,
    })
}

fn run_eval(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(
        args,
        &[
            "--set",
            "--heldout",
            "--verbose",
            "--json",
            "--gate",
            "--limit",
            "--root",
        ],
        &["--set", "--limit", "--root"],
        false,
    ) {
        eprintln!("byeol eval: {e}");
        return ExitCode::from(2);
    }
    // Embedded at build time so the installed binary does not depend on the repo.
    let set = value_of(args, "--set").unwrap_or_else(|| {
        if has_flag(args, "--heldout") {
            "heldout"
        } else {
            "cases"
        }
    });
    let Some(text) = eval_text(set) else {
        eprintln!(
            "byeol eval: unknown set \"{set}\" (one of: {})",
            EVAL_SETS.join(", ")
        );
        return ExitCode::from(2);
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
    let limit = match limit_from(args) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("byeol eval: {e}");
            return ExitCode::from(2);
        }
    };

    if has_flag(args, "--gate") {
        let gate = eval::run_gate(&cases, &roots);
        if args.iter().any(|a| a == "--json") {
            let payload = json!({"set": set, "gate": gate});
            println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        } else {
            let pct = if gate.total == 0 {
                0.0
            } else {
                gate.injected as f64 / gate.total as f64 * 100.0
            };
            println!("gate: {}/{} injected ({pct:.1}%)", gate.injected, gate.total);
            if !gate.reasons.is_empty() {
                let parts: Vec<String> = gate
                    .reasons
                    .iter()
                    .map(|(reason, count)| format!("{reason}={count}"))
                    .collect();
                println!("  skipped: {}", parts.join(", "));
            }
        }
        return ExitCode::SUCCESS;
    }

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
    if let Ok(x) = std::env::var("XDG_DATA_HOME")
        && !x.is_empty()
    {
        return PathBuf::from(x).join("byeoljari");
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
        .join(".local")
        .join("share")
        .join("byeoljari")
}

fn round_score(score: f64) -> f64 {
    (score * 100.0).round() / 100.0
}

fn log_entry(query: &str, hits: &[search::Hit], ts: u64) -> serde_json::Value {
    let top5: Vec<&str> = hits.iter().take(5).map(|h| h.id.as_str()).collect();
    let scores: Vec<f64> = hits.iter().take(5).map(|h| round_score(h.score)).collect();
    json!({
        "ts": ts,
        "query": query,
        "results": hits.len(),
        "top1": hits.first().map(|h| h.id.clone()),
        "top1_score": hits.first().map(|h| round_score(h.score)),
        "top5": top5,
        "scores": scores,
    })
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
    let entry = log_entry(query, hits, ts);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{entry}");
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn query_hash(query: &str) -> String {
    let mut hasher = DefaultHasher::new();
    query.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn hook_entry(input: &hook::HookInput, decision: &hook::Decision, ts: u64) -> serde_json::Value {
    let top5: Vec<String> = decision
        .candidates
        .iter()
        .take(5)
        .map(|c| c.id.clone())
        .collect();
    let scores: Vec<f64> = decision
        .candidates
        .iter()
        .take(5)
        .map(|c| round_score(c.score))
        .collect();
    let mut entry = json!({
        "ts": ts,
        "agent": input.agent,
        "session_id": input.session_id,
        "query_hash": query_hash(&input.prompt),
        "query_len": input.prompt.chars().count(),
        "inject": decision.inject,
        "reason": decision.reason,
        "top5": top5,
        "scores": scores,
        "coverage": round_score(decision.top1_coverage),
    });
    if std::env::var("BYEOLJARI_LOG_PROMPT").is_ok() {
        entry["query"] = json!(input.prompt);
    }
    entry
}

fn log_hook(input: &hook::HookInput, decision: &hook::Decision) {
    if std::env::var("BYEOLJARI_NO_LOG").is_ok() {
        return;
    }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let ts = now_secs();
    let entry = hook_entry(input, decision, ts);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("hook.jsonl"))
    {
        use std::io::Write;
        let _ = writeln!(file, "{entry}");
    }

    let top5: Vec<String> = decision
        .candidates
        .iter()
        .take(5)
        .map(|c| c.id.clone())
        .collect();
    let last = json!({
        "ts": ts,
        "session_id": input.session_id,
        "top5": top5,
    });
    let _ = std::fs::write(
        dir.join("last_hook.json"),
        serde_json::to_string(&last).unwrap_or_default(),
    );
}

fn load_entry(id: &str, ts: u64, last: Option<&serde_json::Value>) -> serde_json::Value {
    let after_hook = last
        .and_then(|v| v.get("ts").and_then(|t| t.as_u64()))
        .map(|t| ts.saturating_sub(t) <= 600)
        .unwrap_or(false);
    let in_top5 = after_hook
        && last
            .and_then(|v| v.get("top5").and_then(|t| t.as_array()))
            .map(|ids| ids.iter().any(|v| v.as_str() == Some(id)))
            .unwrap_or(false);
    let session_id = last.and_then(|v| v.get("session_id").cloned());
    json!({
        "ts": ts,
        "id": id,
        "in_top5": in_top5,
        "after_hook": after_hook,
        "session_id": session_id,
    })
}

fn log_load(id: &str) {
    if std::env::var("BYEOLJARI_NO_LOG").is_ok() {
        return;
    }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let last = std::fs::read_to_string(dir.join("last_hook.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let entry = load_entry(id, now_secs(), last.as_ref());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("loads.jsonl"))
    {
        use std::io::Write;
        let _ = writeln!(file, "{entry}");
    }
}

fn read_jsonl(path: &Path) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[derive(Debug, PartialEq)]
struct HookSummary {
    total: usize,
    injected: usize,
    reasons: Vec<(String, usize)>,
}

fn summarize_hooks(rows: &[serde_json::Value]) -> HookSummary {
    let mut reasons: HashMap<String, usize> = HashMap::new();
    let mut injected = 0;
    for row in rows {
        if row.get("inject").and_then(|v| v.as_bool()) == Some(true) {
            injected += 1;
        }
        let reason = row
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("none");
        *reasons.entry(reason.to_string()).or_default() += 1;
    }
    let mut reasons: Vec<(String, usize)> = reasons.into_iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    HookSummary {
        total: rows.len(),
        injected,
        reasons,
    }
}

#[derive(Debug, PartialEq)]
struct LoadSummary {
    total: usize,
    after_hook: usize,
    in_top5: usize,
}

fn summarize_loads(rows: &[serde_json::Value]) -> LoadSummary {
    let mut after_hook = 0;
    let mut in_top5 = 0;
    for row in rows {
        if row.get("after_hook").and_then(|v| v.as_bool()) == Some(true) {
            after_hook += 1;
        }
        if row.get("in_top5").and_then(|v| v.as_bool()) == Some(true) {
            in_top5 += 1;
        }
    }
    LoadSummary {
        total: rows.len(),
        after_hook,
        in_top5,
    }
}

#[derive(Debug, PartialEq)]
struct StatsSummary {
    queries: usize,
    unique: usize,
    zero: usize,
    scored: usize,
    avg_top1_score: Option<f64>,
    top1: Vec<(String, usize)>,
    misses: Vec<(String, usize)>,
}

fn summarize(rows: &[serde_json::Value]) -> StatsSummary {
    let mut unique: HashSet<String> = HashSet::new();
    let mut picks: HashMap<String, usize> = HashMap::new();
    let mut misses: HashMap<String, usize> = HashMap::new();
    let mut zero = 0;
    let mut score_sum = 0.0;
    let mut scored = 0;
    for row in rows {
        if let Some(query) = row.get("query").and_then(|v| v.as_str()) {
            unique.insert(query.to_string());
        }
        let top1 = row.get("top1").and_then(|v| v.as_str());
        let results = row.get("results").and_then(|v| v.as_u64());
        if top1.is_none() || results == Some(0) {
            zero += 1;
            if let Some(query) = row.get("query").and_then(|v| v.as_str()) {
                *misses.entry(query.to_string()).or_default() += 1;
            }
        }
        if let Some(id) = top1 {
            *picks.entry(id.to_string()).or_default() += 1;
        }
        if let Some(score) = row.get("top1_score").and_then(|v| v.as_f64()) {
            score_sum += score;
            scored += 1;
        }
    }
    let mut top1: Vec<(String, usize)> = picks.into_iter().collect();
    top1.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut misses: Vec<(String, usize)> = misses.into_iter().collect();
    misses.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    StatsSummary {
        queries: rows.len(),
        unique: unique.len(),
        zero,
        scored,
        avg_top1_score: if scored == 0 {
            None
        } else {
            Some(score_sum / scored as f64)
        },
        top1,
        misses,
    }
}

fn run_stats(args: &[String]) -> ExitCode {
    if let Err(e) = validate_args(args, &["--json"], &[], false) {
        eprintln!("byeol stats: {e}");
        return ExitCode::from(2);
    }
    let path = data_dir().join("queries.jsonl");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let rows: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();

    let s = summarize(&rows);
    let hooks = summarize_hooks(&read_jsonl(&data_dir().join("hook.jsonl")));
    let loads = summarize_loads(&read_jsonl(&data_dir().join("loads.jsonl")));
    let hook_rate = if hooks.total == 0 {
        0.0
    } else {
        hooks.injected as f64 / hooks.total as f64 * 100.0
    };
    let zero_rate = if rows.is_empty() {
        0.0
    } else {
        s.zero as f64 / rows.len() as f64 * 100.0
    };

    if args.iter().any(|a| a == "--json") {
        let payload = json!({
            "path": path.display().to_string(),
            "queries": s.queries,
            "unique": s.unique,
            "zero": s.zero,
            "zeroRate": zero_rate,
            "avgTop1Score": s.avg_top1_score.map(round_score),
            "top1": s.top1.iter().take(20)
                .map(|(id, n)| json!({"id": id, "count": n}))
                .collect::<Vec<_>>(),
            "misses": s.misses.iter().take(20)
                .map(|(query, n)| json!({"query": query, "count": n}))
                .collect::<Vec<_>>(),
            "hooks": {
                "total": hooks.total,
                "injected": hooks.injected,
                "rate": round_score(hook_rate / 100.0),
                "reasons": hooks.reasons.iter().take(10)
                    .map(|(reason, n)| json!({"reason": reason, "count": n}))
                    .collect::<Vec<_>>(),
            },
            "loads": {
                "total": loads.total,
                "afterHook": loads.after_hook,
                "inTop5": loads.in_top5,
            },
            "recent": rows.iter().rev().take(10).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return ExitCode::SUCCESS;
    }

    println!(
        "log: {} ({} queries, {} unique, {:.1}% no match)",
        path.display(),
        s.queries,
        s.unique,
        zero_rate
    );
    println!(
        "hooks: {} ({} injected, {:.1}%)",
        hooks.total, hooks.injected, hook_rate
    );
    if !hooks.reasons.is_empty() {
        let parts: Vec<String> = hooks
            .reasons
            .iter()
            .take(8)
            .map(|(reason, count)| format!("{reason}={count}"))
            .collect();
        println!("  skipped: {}", parts.join(", "));
    }
    println!(
        "loads: {} ({} after hook, {} in top5)",
        loads.total, loads.after_hook, loads.in_top5
    );
    if rows.is_empty() {
        return ExitCode::SUCCESS;
    }
    match s.avg_top1_score {
        Some(avg) => println!("avg top1 score: {avg:.1} (n={})", s.scored),
        None => println!("avg top1 score: n/a"),
    }
    println!("\ntop picks:");
    for (id, n) in s.top1.iter().take(10) {
        println!("  {n:>4}  {id}");
    }
    if !s.misses.is_empty() {
        println!("\nno match:");
        for (query, n) in s.misses.iter().take(10) {
            println!("  {n:>4}  {query}");
        }
    }
    println!("\nrecent:");
    for r in rows.iter().rev().take(5) {
        let q = r.get("query").and_then(|v| v.as_str()).unwrap_or("-");
        let id = r.get("top1").and_then(|v| v.as_str()).unwrap_or("no match");
        let score = r.get("top1_score").and_then(|v| v.as_f64());
        let results = r.get("results").and_then(|v| v.as_u64());
        match (score, results) {
            (Some(score), Some(results)) => {
                println!("  {q}  ->  {id}  ({score:.1}, {results} results)");
            }
            (Some(score), None) => println!("  {q}  ->  {id}  ({score:.1})"),
            _ => println!("  {q}  ->  {id}"),
        }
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

    #[test]
    fn validate_args_rejects_unknown_and_valueless_options() {
        assert!(validate_args(&["--nope".into()], &["--json"], &[], true).is_err());
        assert!(validate_args(&["--limit".into()], &["--limit"], &["--limit"], true).is_err());
        assert!(validate_args(
            &["--limit".into(), "--json".into()],
            &["--limit", "--json"],
            &["--limit"],
            true
        )
        .is_err());
        assert!(validate_args(
            &["--root".into(), "/tmp".into()],
            &["--root"],
            &["--root"],
            true
        )
        .is_ok());
    }

    #[test]
    fn validate_args_respects_positionals() {
        assert!(validate_args(&["query".into()], &[], &[], true).is_ok());
        assert!(validate_args(&["query".into()], &[], &[], false).is_err());
    }

    #[test]
    fn limit_defaults_and_requires_positive_integer() {
        assert_eq!(limit_from(&[]).unwrap(), 5);
        assert_eq!(limit_from(&["--limit".into(), "3".into()]).unwrap(), 3);
        assert!(limit_from(&["--limit".into(), "abc".into()]).is_err());
        assert!(limit_from(&["--limit".into(), "0".into()]).is_err());
    }

    #[test]
    fn unmanaged_sources_skip_managed_roots() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("byeoljari-unmanaged-{n}"));
        let managed = home.join(".cache/opencode/npm");
        std::fs::create_dir_all(managed.join("p/skills/x")).unwrap();
        std::fs::write(
            managed.join("p/skills/x/SKILL.md"),
            "---\nname: x\ndescription: x\n---\n",
        )
        .unwrap();
        std::fs::create_dir_all(home.join(".hermes/skills/y")).unwrap();
        std::fs::write(
            home.join(".hermes/skills/y/SKILL.md"),
            "---\nname: y\ndescription: y\n---\n",
        )
        .unwrap();

        let out = unmanaged_sources(&home, &[managed.clone()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, home.join(".hermes/skills"));
        assert_eq!(out[0].count, 1);
        assert!(!out[0].ephemeral);

        let all = unmanaged_sources(&home, &[]);
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|u| u.ephemeral && u.count == 1));

        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn every_eval_set_has_embedded_data() {
        assert_eq!(EVAL_SETS.len(), 15);
        for set in EVAL_SETS {
            assert!(eval_text(set).is_some(), "missing {set}");
        }
        assert!(eval_text("nope").is_none());
    }

    fn hit(id: &str, score: f64) -> search::Hit {
        search::Hit {
            id: id.to_string(),
            name: id.to_string(),
            description: String::new(),
            hidden: false,
            score,
            matched: Vec::new(),
            coverage: 0.0,
            best_field: search::MatchField::None,
        }
    }

    #[test]
    fn log_entry_records_results_and_scores() {
        let hits = vec![hit("alpha", 12.345), hit("beta", 6.789)];
        let entry = log_entry("query", &hits, 42);
        assert_eq!(entry["ts"], json!(42));
        assert_eq!(entry["query"], json!("query"));
        assert_eq!(entry["results"], json!(2));
        assert_eq!(entry["top1"], json!("alpha"));
        assert_eq!(entry["top5"], json!(["alpha", "beta"]));
        assert_eq!(entry["top1_score"].as_f64(), Some(12.35));
        assert_eq!(entry["scores"], json!([12.35, 6.79]));
    }

    #[test]
    fn hook_entry_records_decision() {
        let input = hook::HookInput {
            prompt: "보안 취약점 감사해줘".to_string(),
            agent: Some("opencode".to_string()),
            session_id: Some("ses_1".to_string()),
            ..hook::HookInput::default()
        };
        let decision = hook::Decision {
            inject: true,
            reason: None,
            candidates: vec![hook::Candidate {
                id: "security-audit".to_string(),
                name: "security-audit".to_string(),
                description: "desc".to_string(),
                score: 10.0,
                path: Some("/tmp/SKILL.md".to_string()),
                load: "byeol load security-audit".to_string(),
                trust: "local",
            }],
            top1_coverage: 1.0,
            top1_field: search::MatchField::Id,
        };
        let entry = hook_entry(&input, &decision, 42);
        assert_eq!(entry["ts"], json!(42));
        assert_eq!(entry["inject"], json!(true));
        assert_eq!(entry["top5"], json!(["security-audit"]));
        assert_eq!(entry["scores"], json!([10.0]));
        assert_eq!(entry["query_len"], json!(11));
    }

    #[test]
    fn load_entry_marks_top5_and_staleness() {
        let last = json!({"ts": 100, "session_id": "ses_1", "top5": ["security-audit"]});
        let hit = load_entry("security-audit", 160, Some(&last));
        assert_eq!(hit["after_hook"], json!(true));
        assert_eq!(hit["in_top5"], json!(true));

        let miss = load_entry("code-review", 160, Some(&last));
        assert_eq!(miss["in_top5"], json!(false));

        let stale = load_entry("security-audit", 1000, Some(&last));
        assert_eq!(stale["after_hook"], json!(false));
        assert_eq!(stale["in_top5"], json!(false));
    }

    #[test]
    fn summarize_hooks_counts_injections_and_reasons() {
        let rows = vec![
            json!({"inject": true, "reason": null}),
            json!({"inject": false, "reason": "smalltalk"}),
            json!({"inject": false, "reason": "smalltalk"}),
        ];
        let s = summarize_hooks(&rows);
        assert_eq!(s.total, 3);
        assert_eq!(s.injected, 1);
        assert_eq!(
            s.reasons,
            vec![("smalltalk".to_string(), 2), ("none".to_string(), 1)]
        );
    }

    #[test]
    fn summarize_loads_counts_after_hook_and_top5() {
        let rows = vec![
            json!({"after_hook": true, "in_top5": true}),
            json!({"after_hook": true, "in_top5": false}),
            json!({"after_hook": false, "in_top5": false}),
        ];
        let s = summarize_loads(&rows);
        assert_eq!(s.total, 3);
        assert_eq!(s.after_hook, 2);
        assert_eq!(s.in_top5, 1);
    }

    #[test]
    fn summarize_counts_zero_results_and_average_score() {
        let rows = vec![
            json!({"query":"a","top1":"x","results":1,"top1_score":10.0}),
            json!({"query":"a","top1":null,"results":0}),
            json!({"query":"b","top1":"y","top1_score":20}),
            json!({"query":"c"}),
        ];
        let s = summarize(&rows);
        assert_eq!(s.queries, 4);
        assert_eq!(s.unique, 3);
        assert_eq!(s.zero, 2);
        assert_eq!(s.scored, 2);
        assert_eq!(s.avg_top1_score, Some(15.0));
        assert_eq!(s.top1, vec![("x".to_string(), 1), ("y".to_string(), 1)]);
        assert_eq!(
            s.misses,
            vec![("a".to_string(), 1), ("c".to_string(), 1)]
        );
    }

    #[test]
    fn summarize_groups_repeated_misses() {
        let rows = vec![
            json!({"query":"missing","top1":null,"results":0}),
            json!({"query":"missing","top1":null,"results":0}),
            json!({"query":"found","top1":"x","results":1}),
        ];
        let s = summarize(&rows);
        assert_eq!(s.zero, 2);
        assert_eq!(s.misses, vec![("missing".to_string(), 2)]);
    }
}
