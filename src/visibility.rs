//! Hide/restore the advertised skill catalog by editing frontmatter flags.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::search::{discover_skill_files, frontmatter_range, is_hidden};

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
    if is_hidden(&text[start..end]) {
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

/// Nearest ancestor directory of `path` that contains a `.git` entry.
pub fn git_root_of(path: &Path) -> Option<PathBuf> {
    let mut current = path.parent();
    while let Some(dir) = current {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

/// Replace `path` with `content` without truncating the original first.
/// Writes a sibling temp file, then renames it over the target so an
/// interrupted run leaves the original intact.
fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("byeol.tmp");
    // Renaming replaces the inode, so the original mode has to be carried over
    // or a 0600 skill file silently becomes 0644.
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).ok().map(|m| m.permissions().mode())
    };
    if let Err(e) = fs::write(&tmp, content) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode));
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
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
        match write_atomic(&c.file, &c.after) {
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
    /// Visible skills that are not in the core list: they should have been
    /// hidden, so the catalog is leaking tokens.
    pub leaked: Vec<String>,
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
            } else if is_hidden(fm) {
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
    let mut leaked = Vec::new();
    for (id, state) in &by_id {
        match state {
            SkillState::RouterHidden => hidden_by_router += 1,
            SkillState::NativeHidden => native_hidden += 1,
            SkillState::Visible => {
                visible += 1;
                if !core.contains(&id.as_str()) {
                    leaked.push(id.clone());
                }
            }
        }
    }
    leaked.sort();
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
        leaked,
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
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let k = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "byeoljari-rs-{}-{n}-{k}",
            std::process::id()
        ));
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
    fn git_root_walks_up_to_the_repository() {
        let repo = temp_root();
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("skills/x")).unwrap();
        let file = repo.join("skills/x/SKILL.md");
        fs::write(&file, "---\nname: x\n---\n").unwrap();
        assert_eq!(git_root_of(&file), Some(repo.clone()));
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn status_reports_visible_non_core_skills_as_leaked() {
        let root = temp_root();
        write(&root, "core-one", "");
        write(&root, "stray", "");
        let s = status(&[root.clone()], &["core-one"]);
        assert_eq!(s.leaked, vec!["stray".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_preserves_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_root();
        let file = dir.join("SKILL.md");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();

        write_atomic(&file, "new").unwrap();

        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mode={mode:o}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_skips_symlinked_skill_files() {
        let dir = std::env::temp_dir().join(format!("byeol-link-{}", std::process::id()));
        let real = dir.join("real");
        let root = dir.join("root");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let target = real.join("SKILL.md");
        std::fs::write(&target, "---\nname: linked\n---\n").unwrap();
        std::os::unix::fs::symlink(&target, root.join("SKILL.md")).unwrap();

        let result = apply(&[root.clone()], false, &[]);

        // Discovery already refuses to follow symlinks, so nothing is planned
        // and the symlink target must be byte-identical afterwards.
        assert_eq!(result.changed, 0);
        assert!(result.skipped_symlinks.is_empty());
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "---\nname: linked\n---\n"
        );
        assert!(std::fs::symlink_metadata(root.join("SKILL.md"))
            .unwrap()
            .file_type()
            .is_symlink());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_replaces_content_and_leaves_no_temp_file() {
        let dir = temp_root();
        let file = dir.join("SKILL.md");
        fs::write(&file, "old").unwrap();

        write_atomic(&file, "new content").unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), "new content");
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains("tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftovers={leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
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

        apply(std::slice::from_ref(&root), false, &[]);
        assert!(fs::read_to_string(&file).unwrap().contains("# byeoljari"));
        apply(std::slice::from_ref(&root), true, &[]);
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

        let result = apply(std::slice::from_ref(&root), false, &[]);
        assert_eq!(result.changed, 0);
        assert_eq!(result.skipped_symlinks.len(), 1);
        assert_eq!(fs::read_to_string(&real).unwrap(), before);

        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn hide_does_not_duplicate_flag_after_non_delimiter_dashes() {
        let text = "---\nname: x\n---extra\ndisable-model-invocation: true\n---\n";
        assert_eq!(hide(text), text);
    }
}
