//! Hide/restore the advertised skill catalog by editing frontmatter flags.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crate::search::discover_skill_files;

pub const MARKER: &str = "# byeoljari";
pub const DEFAULT_CORE: &[&str] = &[
    "skill-router",
    "ponytail",
    "karpathy-guidelines",
    "planning-with-files",
    "graphify",
    "agent-browser",
];

fn flag_line() -> String {
    format!("disable-model-invocation: true  {MARKER}\n")
}

fn is_our_line(line: &str) -> bool {
    let t = line.trim_end_matches(['\r', '\n']);
    t.starts_with("disable-model-invocation:")
        && (t.contains("# byeoljari") || t.contains("# skill-router"))
}

fn is_legacy_line(line: &str) -> bool {
    let t = line.trim_end_matches(['\r', '\n']);
    t.starts_with("disable-model-invocation:") && t.contains("# skill-router")
}

fn hides_itself(fm: &str) -> bool {
    fm.lines().any(|line| {
        line.strip_prefix("disable-model-invocation:")
            .map(|rest| rest.split_whitespace().next() == Some("true"))
            .unwrap_or(false)
    }) || fm
        .lines()
        .any(|line| line.trim() == "opencode/autoinvoke: false")
}

fn frontmatter_range(text: &str) -> Option<(usize, usize)> {
    let start = if text.starts_with("---\n") {
        4
    } else if text.starts_with("---\r\n") {
        5
    } else {
        return None;
    };
    let close = text[start..].find("\n---")?;
    Some((start, start + close))
}

fn hide(text: &str) -> String {
    // Migrate flags written by the pre-project prototype.
    if text.lines().any(is_legacy_line) {
        let mut out = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            if is_legacy_line(line) {
                out.push_str(&flag_line());
            } else {
                out.push_str(line);
            }
        }
        return out;
    }
    if text.lines().any(is_our_line) {
        return text.to_string();
    }
    let Some((start, end)) = frontmatter_range(text) else {
        return text.to_string();
    };
    if hides_itself(&text[start..end]) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + flag_line().len());
    out.push_str(&text[..start]);
    out.push_str(&flag_line());
    out.push_str(&text[start..]);
    out
}

fn unhide(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if !is_our_line(line) {
            out.push_str(line);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct Change {
    pub id: String,
    pub file: PathBuf,
    pub before: String,
    pub after: String,
}

impl Change {
    pub fn changed(&self) -> bool {
        self.before != self.after
    }
}

// Pure plan: returns the intended content for every skill across all roots.
// Nothing is written. Core ids stay visible in every root; duplicate ids are
// hidden everywhere so no lower-precedence copy can still be advertised.
pub fn plan(roots: &[PathBuf], off: bool, core: &[&str]) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        for sf in discover_skill_files(root) {
            if !seen.insert(sf.file.clone()) {
                continue;
            }
            let before = fs::read_to_string(&sf.file).unwrap_or_default();
            let after = if off || core.contains(&sf.id.as_str()) {
                unhide(&before)
            } else {
                hide(&before)
            };
            changes.push(Change {
                id: sf.id,
                file: sf.file,
                before,
                after,
            });
        }
    }
    changes
}

pub struct ApplyResult {
    pub changed: usize,
    pub total: usize,
    pub core: Vec<String>,
    pub roots: Vec<PathBuf>,
    pub skipped_symlinks: Vec<PathBuf>,
    pub errors: Vec<String>,
}

pub fn apply(roots: &[PathBuf], off: bool, core: &[&str]) -> ApplyResult {
    let changes = plan(roots, off, core);
    let mut changed = 0;
    let mut skipped_symlinks = Vec::new();
    let mut errors = Vec::new();
    for c in &changes {
        if !c.changed() {
            continue;
        }
        match fs::symlink_metadata(&c.file) {
            Ok(meta) if meta.file_type().is_symlink() => {
                skipped_symlinks.push(c.file.clone());
                continue;
            }
            Ok(_) => {}
            Err(e) => {
                errors.push(format!("{}: {e}", c.file.display()));
                continue;
            }
        }
        match fs::write(&c.file, &c.after) {
            Ok(()) => changed += 1,
            Err(e) => errors.push(format!("{}: {e}", c.file.display())),
        }
    }
    let mut core_ids: Vec<String> = changes
        .iter()
        .filter(|c| core.contains(&c.id.as_str()))
        .map(|c| c.id.clone())
        .collect();
    core_ids.sort();
    core_ids.dedup();
    ApplyResult {
        changed,
        total: changes.len(),
        core: core_ids,
        roots: roots.to_vec(),
        skipped_symlinks,
        errors,
    }
}

#[derive(Debug, Clone)]
pub struct RootStatus {
    pub path: PathBuf,
    pub skills: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SkillState {
    RouterHidden,
    NativeHidden,
    Visible,
}

pub struct Status {
    pub total: usize,
    pub definitions: usize,
    pub hidden_by_router: usize,
    pub native_hidden: usize,
    pub visible: usize,
    pub core: Vec<String>,
    pub roots: Vec<RootStatus>,
    pub duplicates: Vec<String>,
}

pub fn status(roots: &[PathBuf], core: &[&str]) -> Status {
    let mut by_id: HashMap<String, SkillState> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut root_status = Vec::new();
    let mut definitions = 0;
    for root in roots {
        let files = discover_skill_files(root);
        root_status.push(RootStatus {
            path: root.clone(),
            skills: files.len(),
        });
        for sf in files {
            definitions += 1;
            *counts.entry(sf.id.clone()).or_default() += 1;
            let Ok(text) = fs::read_to_string(&sf.file) else {
                continue;
            };
            let fm = frontmatter_range(&text)
                .map(|(s, e)| &text[s..e])
                .unwrap_or("");
            let state = if text.lines().any(is_our_line) {
                SkillState::RouterHidden
            } else if hides_itself(fm) {
                SkillState::NativeHidden
            } else {
                SkillState::Visible
            };
            // Later roots win, matching OpenCode precedence.
            by_id.insert(sf.id, state);
        }
    }

    let mut hidden_by_router = 0;
    let mut native_hidden = 0;
    let mut visible = 0;
    for state in by_id.values() {
        match state {
            SkillState::RouterHidden => hidden_by_router += 1,
            SkillState::NativeHidden => native_hidden += 1,
            SkillState::Visible => visible += 1,
        }
    }
    let mut duplicates: Vec<String> = counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(id, _)| id)
        .collect();
    duplicates.sort();
    let mut core_present: Vec<String> = core
        .iter()
        .filter(|id| by_id.contains_key(**id))
        .map(|id| id.to_string())
        .collect();
    core_present.sort();

    Status {
        total: by_id.len(),
        definitions,
        hidden_by_router,
        native_hidden,
        visible,
        core: core_present,
        roots: root_status,
        duplicates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("byeoljari-rs-{}-{n}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(root: &std::path::Path, id: &str, extra: &str) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: {id} skill\n{extra}---\n\n# {id}\n"),
        )
        .unwrap();
    }

    #[test]
    fn plan_keeps_core_and_hides_the_rest() {
        let root = temp_root();
        write(&root, "core-skill", "");
        write(&root, "other-skill", "");
        write(&root, "native-hidden", "disable-model-invocation: true\n");

        let changes = plan(&[root.clone()], false, &["core-skill"]);
        let get = |id: &str| changes.iter().find(|c| c.id == id).unwrap();
        assert!(!get("core-skill").changed());
        assert!(get("other-skill").changed());
        assert!(get("other-skill").after.contains("# byeoljari"));
        assert!(!get("native-hidden").changed());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apply_then_show_restores_the_original() {
        let root = temp_root();
        write(&root, "core-skill", "");
        write(&root, "other-skill", "");
        let original = fs::read_to_string(root.join("other-skill").join("SKILL.md")).unwrap();

        apply(&[root.clone()], false, &["core-skill"]);
        let hidden = fs::read_to_string(root.join("other-skill").join("SKILL.md")).unwrap();
        assert!(hidden.contains("# byeoljari"));

        let s = status(&[root.clone()], &["core-skill"]);
        assert_eq!(s.hidden_by_router, 1);
        assert_eq!(s.visible, 1);

        apply(&[root.clone()], true, &[]);
        let restored = fs::read_to_string(root.join("other-skill").join("SKILL.md")).unwrap();
        assert_eq!(restored, original);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migrates_legacy_markers() {
        let root = temp_root();
        write(
            &root,
            "legacy",
            "disable-model-invocation: true  # skill-router\n",
        );
        apply(&[root.clone()], false, &[]);
        let text = fs::read_to_string(root.join("legacy").join("SKILL.md")).unwrap();
        assert!(text.contains("# byeoljari"));
        assert!(!text.contains("# skill-router"));

        apply(&[root.clone()], true, &[]);
        let text = fs::read_to_string(root.join("legacy").join("SKILL.md")).unwrap();
        assert!(!text.contains("disable-model-invocation"));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plan_hides_duplicate_ids_in_every_root() {
        let a = temp_root();
        let b = temp_root();
        write(&a, "core-skill", "");
        write(&a, "other", "");
        write(&b, "other", "");

        let changes = plan(&[a.clone(), b.clone()], false, &["core-skill"]);
        let others: Vec<_> = changes.iter().filter(|c| c.id == "other").collect();
        assert_eq!(others.len(), 2);
        assert!(others.iter().all(|c| c.changed()));
        let core = changes.iter().find(|c| c.id == "core-skill").unwrap();
        assert!(!core.changed());

        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn status_counts_effective_skills_and_duplicates() {
        let a = temp_root();
        let b = temp_root();
        write(&a, "dup", "");
        write(&a, "only-a", "");
        write(&b, "dup", "");

        let s = status(&[a.clone(), b.clone()], &[]);
        assert_eq!(s.definitions, 3);
        assert_eq!(s.total, 2);
        assert_eq!(s.duplicates, vec!["dup".to_string()]);
        assert_eq!(s.roots.len(), 2);

        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn flat_markdown_skill_hides_and_restores() {
        let root = temp_root();
        let file = root.join("flat.md");
        let original = "---\nname: flat\ndescription: flat skill\n---\n\n# flat\n";
        fs::write(&file, original).unwrap();

        apply(&[root.clone()], false, &[]);
        assert!(fs::read_to_string(&file).unwrap().contains("# byeoljari"));
        apply(&[root.clone()], true, &[]);
        assert_eq!(fs::read_to_string(&file).unwrap(), original);

        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn apply_skips_symlinked_skill_md() {
        use std::os::unix::fs::symlink;
        let root = temp_root();
        let target = temp_root();
        let real = target.join("SKILL.md");
        fs::write(
            &real,
            "---\nname: real\ndescription: real skill\n---\n",
        )
        .unwrap();
        let dir = root.join("linked");
        fs::create_dir_all(&dir).unwrap();
        symlink(&real, dir.join("SKILL.md")).unwrap();
        let before = fs::read_to_string(&real).unwrap();

        let result = apply(&[root.clone()], false, &[]);
        assert_eq!(result.changed, 0);
        assert_eq!(result.skipped_symlinks.len(), 1);
        assert_eq!(fs::read_to_string(&real).unwrap(), before);

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(target).unwrap();
    }
}
