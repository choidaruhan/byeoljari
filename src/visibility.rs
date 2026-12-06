//! Hide/restore the advertised skill catalog by editing frontmatter flags.

use std::fs;
use std::path::{Path, PathBuf};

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

pub fn skill_ids(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().join("SKILL.md").is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    ids.sort();
    ids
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

// Pure plan: returns the intended content for every skill. Nothing is written.
pub fn plan(root: &Path, off: bool, core: &[&str]) -> Vec<Change> {
    skill_ids(root)
        .into_iter()
        .map(|id| {
            let file = root.join(&id).join("SKILL.md");
            let before = fs::read_to_string(&file).unwrap_or_default();
            let after = if off {
                unhide(&before)
            } else if core.contains(&id.as_str()) {
                unhide(&before)
            } else {
                hide(&before)
            };
            Change { id, file, before, after }
        })
        .collect()
}

pub struct ApplyResult {
    pub changed: usize,
    pub total: usize,
    pub core: Vec<String>,
}

pub fn apply(root: &Path, off: bool, core: &[&str]) -> ApplyResult {
    let changes = plan(root, off, core);
    let mut changed = 0;
    for c in &changes {
        if c.changed() && fs::write(&c.file, &c.after).is_ok() {
            changed += 1;
        }
    }
    ApplyResult {
        changed,
        total: changes.len(),
        core: changes
            .iter()
            .filter(|c| core.contains(&c.id.as_str()))
            .map(|c| c.id.clone())
            .collect(),
    }
}

pub struct Status {
    pub total: usize,
    pub hidden_by_router: usize,
    pub native_hidden: usize,
    pub visible: usize,
    pub core: Vec<String>,
}

pub fn status(root: &Path, core: &[&str]) -> Status {
    let ids = skill_ids(root);
    let mut hidden_by_router = 0;
    let mut native_hidden = 0;
    let mut visible = 0;
    for id in &ids {
        let Ok(text) = fs::read_to_string(root.join(id).join("SKILL.md")) else {
            continue;
        };
        let fm = frontmatter_range(&text)
            .map(|(s, e)| &text[s..e])
            .unwrap_or("");
        if text.lines().any(is_our_line) {
            hidden_by_router += 1;
        } else if hides_itself(fm) {
            native_hidden += 1;
        } else {
            visible += 1;
        }
    }
    Status {
        total: ids.len(),
        hidden_by_router,
        native_hidden,
        visible,
        core: ids
            .into_iter()
            .filter(|id| core.contains(&id.as_str()))
            .collect(),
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

    fn write(root: &Path, id: &str, extra: &str) {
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

        let changes = plan(&root, false, &["core-skill"]);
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

        apply(&root, false, &["core-skill"]);
        let hidden = fs::read_to_string(root.join("other-skill").join("SKILL.md")).unwrap();
        assert!(hidden.contains("# byeoljari"));

        let s = status(&root, &["core-skill"]);
        assert_eq!(s.hidden_by_router, 1);
        assert_eq!(s.visible, 1);

        apply(&root, true, &[]);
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
        apply(&root, false, &[]);
        let text = fs::read_to_string(root.join("legacy").join("SKILL.md")).unwrap();
        assert!(text.contains("# byeoljari"));
        assert!(!text.contains("# skill-router"));

        apply(&root, true, &[]);
        let text = fs::read_to_string(root.join("legacy").join("SKILL.md")).unwrap();
        assert!(!text.contains("disable-model-invocation"));

        fs::remove_dir_all(root).unwrap();
    }
}
