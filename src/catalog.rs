//! Catalog identity: visible skill counts and a stable hash for reports.
//!
//! The hash identifies the **visible** catalog, so a report can state which
//! catalog it scored against without recording the whole library. Hidden skills
//! are excluded from the hash even though they still contribute to BM25 corpus
//! statistics (df/IDF); hidden edits are not covered by this hash.

use crate::search::Skill;

/// Counts and hash of one loaded catalog.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CatalogInfo {
    pub skill_count: usize,
    pub total: usize,
    pub hidden: usize,
    pub hash: String,
}

/// Summarize a loaded catalog; hidden skills affect the counts but not the hash.
pub fn info(skills: &[Skill]) -> CatalogInfo {
    let hidden = skills.iter().filter(|s| s.hidden).count();
    let visible = skills.len() - hidden;
    CatalogInfo {
        skill_count: visible,
        total: skills.len(),
        hidden,
        hash: format!("{:016x}", hash_visible(skills)),
    }
}

/// FNV-1a 64 over the visible skills, sorted by id and length-prefixed.
///
/// Fields are `id`, `name`, `description` in that order, each as a little-endian
/// `u64` byte length followed by the bytes, so no two field splits can collide.
/// Sorting makes the hash independent of root order, and the domain prefix keeps
/// it from colliding with other byte streams.
pub fn hash_visible(skills: &[Skill]) -> u64 {
    let mut visible: Vec<&Skill> = skills.iter().filter(|s| !s.hidden).collect();
    visible.sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"byeol-catalog-v1\0");
    for s in visible {
        for field in [s.id.as_bytes(), s.name.as_bytes(), s.description.as_bytes()] {
            bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
            bytes.extend_from_slice(field);
        }
    }
    crate::label::fnv1a64_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn write_skill(root: &Path, id: &str, name: &str, desc: &str, hidden: bool) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let flag = if hidden { "disable-model-invocation: true\n" } else { "" };
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {desc}\n{flag}---\nbody\n"),
        )
        .unwrap();
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "byeol-catalog-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn info_counts_visible_hidden_and_total() {
        let root = temp_root("counts");
        write_skill(&root, "alpha", "Alpha", "alpha skill", false);
        write_skill(&root, "beta", "Beta", "beta skill", true);
        let skills = crate::search::load_skills(std::slice::from_ref(&root));
        let info = info(&skills);
        assert_eq!(info.skill_count, 1);
        assert_eq!(info.hidden, 1);
        assert_eq!(info.total, 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_ignores_hidden_skills() {
        let with_hidden = temp_root("hidden-a");
        write_skill(&with_hidden, "alpha", "Alpha", "alpha skill", false);
        write_skill(&with_hidden, "beta", "Beta", "beta skill", true);
        let visible_only = temp_root("hidden-b");
        write_skill(&visible_only, "alpha", "Alpha", "alpha skill", false);

        let a = crate::search::load_skills(std::slice::from_ref(&with_hidden));
        let b = crate::search::load_skills(std::slice::from_ref(&visible_only));
        assert_eq!(hash_visible(&a), hash_visible(&b));
        std::fs::remove_dir_all(with_hidden).unwrap();
        std::fs::remove_dir_all(visible_only).unwrap();
    }

    #[test]
    fn hash_changes_when_description_changes() {
        let root = temp_root("desc");
        write_skill(&root, "alpha", "Alpha", "first description", false);
        let before = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        write_skill(&root, "alpha", "Alpha", "second description", false);
        let after = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        assert_ne!(before, after);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_is_independent_of_root_order() {
        let a = temp_root("order-a");
        let b = temp_root("order-b");
        write_skill(&a, "alpha", "Alpha", "alpha skill", false);
        write_skill(&b, "beta", "Beta", "beta skill", false);
        let ab = crate::search::load_skills(&[a.clone(), b.clone()]);
        let ba = crate::search::load_skills(&[b.clone(), a.clone()]);
        assert_eq!(hash_visible(&ab), hash_visible(&ba));
        std::fs::remove_dir_all(a).unwrap();
        std::fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn length_prefix_prevents_field_collisions() {
        let first = temp_root("prefix-a");
        write_skill(&first, "ab", "c", "d", false);
        let second = temp_root("prefix-b");
        write_skill(&second, "a", "bc", "d", false);
        let h1 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&first)));
        let h2 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&second)));
        assert_ne!(h1, h2);
        std::fs::remove_dir_all(first).unwrap();
        std::fs::remove_dir_all(second).unwrap();
    }

    #[test]
    fn hash_is_stable_across_reloads() {
        let root = temp_root("reload");
        write_skill(&root, "alpha", "Alpha", "alpha skill", false);
        let h1 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        let h2 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        assert_eq!(h1, h2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_description_hashes_stably() {
        let root = temp_root("empty-desc");
        write_skill(&root, "alpha", "Alpha", "", false);
        let h1 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        let h2 = hash_visible(&crate::search::load_skills(std::slice::from_ref(&root)));
        assert_eq!(h1, h2);
        assert_eq!(format!("{h1:016x}").len(), 16);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_matches_the_golden_vector() {
        // One fixed synthetic skill, hashed end to end. Changing the
        // serialization (field order, length prefixing, domain tag, or hash)
        // must update this test intentionally.
        const GOLDEN_HASH_VISIBLE: u64 = 0x4479_643e_b85f_c482;
        let root = temp_root("golden");
        write_skill(&root, "alpha", "Alpha", "alpha skill", false);
        let skills = crate::search::load_skills(std::slice::from_ref(&root));
        assert_eq!(hash_visible(&skills), GOLDEN_HASH_VISIBLE);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_catalog_has_zero_counts_and_a_stable_hash() {
        let info = info(&[]);
        assert_eq!(info.skill_count, 0);
        assert_eq!(info.total, 0);
        assert_eq!(info.hidden, 0);
        assert_eq!(info.hash.len(), 16);
        assert_eq!(info.hash, format!("{:016x}", hash_visible(&[])));
    }
}
