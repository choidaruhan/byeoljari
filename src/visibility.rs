//! Report which skills the host will advertise.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::search::{discover_skill_files, frontmatter_range, is_hidden};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillState {
    /// The host advertises this skill to the model.
    Visible,
    /// The skill opts out of the model-facing list in its own frontmatter.
    SelfHidden,
}

pub struct RootStatus {
    pub path: PathBuf,
    pub skills: usize,
}

pub struct Status {
    pub total: usize,
    pub definitions: usize,
    pub self_hidden: usize,
    pub visible: usize,
    pub roots: Vec<RootStatus>,
    pub duplicates: Vec<String>,
}

pub fn status(roots: &[PathBuf]) -> Status {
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
            let state = if is_hidden(fm) {
                SkillState::SelfHidden
            } else {
                SkillState::Visible
            };
            // Later roots win, matching OpenCode precedence.
            by_id.insert(sf.id, state);
        }
    }

    let mut self_hidden = 0;
    let mut visible = 0;
    for state in by_id.values() {
        match state {
            SkillState::SelfHidden => self_hidden += 1,
            SkillState::Visible => visible += 1,
        }
    }

    let mut duplicates: Vec<String> = counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(id, _)| id)
        .collect();
    duplicates.sort();

    Status {
        total: by_id.len(),
        definitions,
        self_hidden,
        visible,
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
    fn counts_visible_and_self_hidden_skills() {
        let root = temp_root();
        write(&root, "alpha", "");
        write(&root, "beta", "disable-model-invocation: true\n");
        let s = status(&[root.clone()]);
        assert_eq!(s.total, 2);
        assert_eq!(s.visible, 1);
        assert_eq!(s.self_hidden, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_duplicate_ids() {
        let first = temp_root();
        let second = temp_root();
        write(&first, "same", "");
        write(&second, "same", "");
        let s = status(&[first.clone(), second.clone()]);
        assert_eq!(s.duplicates, vec!["same".to_string()]);
        assert_eq!(s.definitions, 2);
        assert_eq!(s.total, 1);
        let _ = fs::remove_dir_all(&first);
        let _ = fs::remove_dir_all(&second);
    }

    #[test]
    fn empty_root_list_is_not_an_error() {
        let s = status(&[]);
        assert_eq!(s.total, 0);
        assert!(s.roots.is_empty());
    }
}
