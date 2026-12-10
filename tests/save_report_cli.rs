//! End-to-end coverage for `byeol eval --save`.
//!
//! These tests drive the real binary so the new/refuse/force/reparse contract is
//! verified at the CLI boundary, including that a refused save leaves the old
//! report bytes untouched.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

/// Owns a temp directory and removes it even when an assertion panics.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before UNIX epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "byeol-save-cli-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_skill(root: &Path, id: &str, name: &str, description: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).expect("create skill dir");
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nbody\n"),
    )
    .expect("write SKILL.md");
}

fn run_save_cli(root: &Path, cases: &Path, report: &Path, force: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_byeol"));
    cmd.env("BYEOLJARI_NO_ALIASES", "1")
        .arg("eval")
        .arg("--file")
        .arg(cases)
        .arg("--root")
        .arg(root)
        .arg("--save")
        .arg(report);
    if force {
        cmd.arg("--force");
    }
    cmd.output().expect("run byeol eval")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_report_shape(report: &Path) {
    let text = std::fs::read_to_string(report).expect("read report");
    let json: serde_json::Value = serde_json::from_str(&text).expect("report is valid JSON");

    assert_eq!(
        json["tool"]["version"],
        env!("CARGO_PKG_VERSION"),
        "tool.version should match the built binary"
    );
    let hash = json["catalog"]["hash"]
        .as_str()
        .expect("catalog.hash is a string");
    assert_eq!(
        hash.len(),
        16,
        "catalog.hash should be 16 hex chars: {hash}"
    );
    assert!(
        hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "catalog.hash should be hex: {hash}"
    );
    assert_eq!(json["dataset"]["name"], "cases");
    assert_eq!(json["dataset"]["status"], "unknown");
    assert_eq!(json["metrics"]["total"], 1);
    let cases = json["cases"].as_array().expect("cases is an array");
    assert_eq!(cases.len(), 1);
    assert_eq!(cases[0]["query"], "alpha");
}

#[test]
fn save_cli_covers_new_refuse_force_and_reparse() {
    let base = TempDir::new("report");
    let root = base.join("skills");
    std::fs::create_dir_all(&root).expect("create skill root");
    write_skill(&root, "alpha", "Alpha", "alpha skill");

    let cases = base.join("cases.json");
    std::fs::write(&cases, r#"[{"query":"alpha","expect":["alpha"]}]"#).expect("write cases.json");
    let report = base.join("report.json");

    // New report: exit 0, valid JSON, expected fields, unknown dataset status.
    let first = run_save_cli(&root, &cases, &report, false);
    assert_eq!(
        first.status.code(),
        Some(0),
        "first save failed\nstdout: {}\nstderr: {}",
        stdout(&first),
        stderr(&first)
    );
    assert!(report.exists(), "report should be written");
    assert_report_shape(&report);
    let first_out = stdout(&first);
    assert!(
        first_out.contains("dataset: cases") && first_out.contains("unknown"),
        "unknown --file stems should report an explicit unknown status\nstdout: {first_out}"
    );

    // Refusal: exit 2, stderr explains how to overwrite, bytes unchanged.
    let before = std::fs::read(&report).expect("read report bytes");
    let refused = run_save_cli(&root, &cases, &report, false);
    assert_eq!(
        refused.status.code(),
        Some(2),
        "second save should be refused"
    );
    let refused_err = stderr(&refused);
    assert!(
        refused_err.contains("already exists") || refused_err.contains("--force"),
        "refusal should mention the existing file or --force: {refused_err}"
    );
    let after = std::fs::read(&report).expect("read report bytes");
    assert_eq!(
        before, after,
        "a refused save must leave the old report intact"
    );

    // Force: exit 0, replacing garbage proves the write is not a no-op.
    std::fs::write(&report, b"garbage").expect("seed a bogus report");
    let forced = run_save_cli(&root, &cases, &report, true);
    assert_eq!(
        forced.status.code(),
        Some(0),
        "forced save failed\nstdout: {}\nstderr: {}",
        stdout(&forced),
        stderr(&forced)
    );
    assert_report_shape(&report);
}
