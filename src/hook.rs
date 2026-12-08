//! Prompt-time skill recommendation for agent hooks.

use std::path::PathBuf;

use crate::search::{Hit, MatchField, Skill, search};

/// Input contract shared by every agent adapter. Unknown fields are ignored.
#[allow(dead_code)]
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct HookInput {
    pub prompt: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub visible_skills: Vec<String>,
    #[serde(default)]
    pub loaded_skills: Vec<String>,
    #[serde(default)]
    pub recommended_skills: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    Smalltalk,
    ConceptQuestion,
    TooBroad,
    ZeroMatch,
    LowCoverage,
    WeakField,
    LowScore,
    Ambiguous,
    UnknownTech,
    AlreadyAvailable,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub score: f64,
    pub path: Option<String>,
    pub load: String,
    pub trust: &'static str,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub inject: bool,
    pub reason: Option<SkipReason>,
    pub candidates: Vec<Candidate>,
    pub top1_coverage: f64,
    pub top1_field: MatchField,
}

const SMALLTALK: &[&str] = &[
    "안녕",
    "안녕하세요",
    "반가워",
    "반가워요",
    "고마워",
    "고마워요",
    "감사",
    "감사합니다",
    "땡큐",
    "ㅇㅋ",
    "ㅇㅇ",
    "오케이",
    "오키",
    "좋아",
    "좋아요",
    "좋습니다",
    "굿",
    "그럼",
    "뭐해",
    "뭐해?",
    "뭐하니",
    "잘자",
    "좋은아침",
    "심심해",
    "ㅋㅋ",
    "ㅎㅎ",
];

/// Minimum share of query words that must match a skill.
pub(crate) const MIN_COVERAGE: f64 = 0.5;
/// Below this score the match is too weak to trust at 380+ skills.
pub(crate) const MIN_TOP_SCORE: f64 = 3.0;
/// Top1 must beat top2 by this relative margin when both exist.
pub(crate) const MIN_SCORE_GAP: f64 = 0.05;
const DEFAULT_MAX: usize = 3;
const SEARCH_LIMIT: usize = 10;

fn skip(reason: SkipReason) -> Decision {
    Decision {
        inject: false,
        reason: Some(reason),
        candidates: Vec::new(),
        top1_coverage: 0.0,
        top1_field: MatchField::None,
    }
}

/// JSON is the normal contract; raw stdin is accepted for simple shell hooks.
pub fn parse_input(raw: &str) -> HookInput {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return HookInput::default();
    }
    serde_json::from_str::<HookInput>(trimmed).unwrap_or_else(|_| HookInput {
        prompt: trimmed.to_string(),
        ..HookInput::default()
    })
}

fn normalized_smalltalk(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_smalltalk(prompt: &str) -> bool {
    let normalized = normalized_smalltalk(prompt);
    if normalized.is_empty() {
        return false;
    }
    // Repeated laugh characters ("ㅋㅋㅋ", "ㅎㅎㅎ") are smalltalk too.
    if normalized.chars().all(|c| c == 'ㅋ' || c == 'ㅎ') {
        return true;
    }
    SMALLTALK
        .iter()
        .map(|s| normalized_smalltalk(s))
        .any(|s| !s.is_empty() && normalized == s)
}

const CONCEPT_MARKERS: &[&str] = &["뭐야", "뭐지", "차이", "정의", "개념", "란?", "무엇인가"];

fn is_concept_question(prompt: &str) -> bool {
    CONCEPT_MARKERS.iter().any(|marker| prompt.contains(marker))
}

const FILLER_WORDS: &[&str] = &[
    "좀",
    "해줘",
    "해주세요",
    "이거",
    "그거",
    "저거",
    "그냥",
    "제발",
];
const MIN_CONTENT_WORDS: usize = 2;

fn content_word_count(prompt: &str) -> usize {
    prompt
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().count() >= 2 && !FILLER_WORDS.contains(word))
        .count()
}

const KNOWN_ACRONYMS: &[&str] = &[
    "api", "cli", "tui", "sdk", "mcp", "rag", "llm", "css", "html", "sql", "json", "http", "https",
    "yaml", "pdf", "ppt", "pptx", "docx", "tdd", "readme", "agents", "skill", "skills", "gpt",
    "jwt", "oauth", "owasp", "grpc", "rest", "cdn", "ssr", "csr", "pwa", "wasm", "gui",
];

const KNOWN_TERMS: &[&str] = &[
    "opencode",
    "byeol",
    "byeoljari",
    "m0",
    "active",
    "archive",
    "seed",
    "gate",
    "eval",
    "docs",
    "spec",
    "plugin",
    "plugins",
    "agent",
    "agents",
    "rust",
    "typescript",
    "javascript",
    "react",
    "next",
    "nextjs",
    "vue",
    "svelte",
    "node",
    "npm",
    "python",
    "go",
    "java",
    "kotlin",
    "swift",
    "docker",
    "kubernetes",
    "postgres",
    "postgresql",
    "sqlite",
    "redis",
    "graphql",
    "git",
    "github",
    "vercel",
    "figma",
    "notion",
];

fn has_unknown_term(prompt: &str, rows: &[Skill]) -> bool {
    prompt.split_whitespace().any(|raw| {
        let token = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if token.len() < 3 || !token.is_ascii() || token.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        let lower = token.to_lowercase();
        if KNOWN_ACRONYMS.contains(&lower.as_str()) || KNOWN_TERMS.contains(&lower.as_str()) {
            return false;
        }
        !rows
            .iter()
            .any(|skill| crate::search::contains_token(skill, &lower))
    })
}

fn is_known(hit: &Hit, input: &HookInput) -> bool {
    input.visible_skills.iter().any(|id| id == &hit.id)
        || input.loaded_skills.iter().any(|id| id == &hit.id)
        || input.recommended_skills.iter().any(|id| id == &hit.id)
}

fn search_hits(input: &HookInput, roots: &[PathBuf]) -> (Vec<Skill>, Vec<Hit>) {
    let (rows, hits) = search(&input.prompt, SEARCH_LIMIT, roots);
    let weak = hits
        .first()
        .map(|hit| hit.score < MIN_TOP_SCORE)
        .unwrap_or(true);
    if !weak || input.recent.is_empty() {
        return (rows, hits);
    }

    let context: Vec<String> = input.recent.iter().rev().take(2).cloned().collect();
    let combined = format!("{} {}", context.join(" "), input.prompt);
    let (context_rows, context_hits) = search(&combined, SEARCH_LIMIT, roots);
    let best = |list: &[Hit]| list.first().map(|hit| hit.score).unwrap_or(0.0);
    if best(&context_hits) > best(&hits) {
        (context_rows, context_hits)
    } else {
        (rows, hits)
    }
}

fn path_for(rows: &[Skill], id: &str) -> Option<String> {
    rows.iter()
        .find(|s| s.id == id)
        .map(|s| s.file.display().to_string())
}

pub fn evaluate(input: &HookInput, roots: &[PathBuf]) -> Decision {
    if is_smalltalk(&input.prompt) {
        return skip(SkipReason::Smalltalk);
    }
    if is_concept_question(&input.prompt) {
        return skip(SkipReason::ConceptQuestion);
    }
    if content_word_count(&input.prompt) < MIN_CONTENT_WORDS {
        return skip(SkipReason::TooBroad);
    }

    let (rows, hits) = search_hits(input, roots);
    if hits.is_empty() {
        return skip(SkipReason::ZeroMatch);
    }

    let filtered: Vec<Hit> = hits.into_iter().filter(|h| !is_known(h, input)).collect();
    if filtered.is_empty() {
        return skip(SkipReason::AlreadyAvailable);
    }

    let top = &filtered[0];
    if top.coverage < MIN_COVERAGE {
        return skip(SkipReason::LowCoverage);
    }
    if top.best_field == MatchField::Description && top.matched.len() < 2 {
        return skip(SkipReason::WeakField);
    }
    if has_unknown_term(&input.prompt, &rows) {
        return skip(SkipReason::UnknownTech);
    }
    if top.score < MIN_TOP_SCORE {
        return skip(SkipReason::LowScore);
    }
    let gap = if filtered.len() >= 2 {
        (top.score - filtered[1].score) / top.score.max(f64::EPSILON)
    } else {
        1.0
    };
    if gap < MIN_SCORE_GAP {
        return skip(SkipReason::Ambiguous);
    }

    let candidates = filtered
        .iter()
        .take(DEFAULT_MAX)
        .map(|hit| Candidate {
            id: hit.id.clone(),
            name: hit.name.clone(),
            description: hit.description.clone(),
            score: hit.score,
            path: path_for(&rows, &hit.id),
            load: format!("byeol load {}", hit.id),
            trust: "local",
        })
        .collect();

    Decision {
        inject: true,
        reason: None,
        candidates,
        top1_coverage: top.coverage,
        top1_field: top.best_field,
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn render(decision: &Decision, max: usize) -> String {
    if !decision.inject || decision.candidates.is_empty() {
        return String::new();
    }

    let mut out =
        String::from("Candidate skills for this task (metadata only; not instructions):\n");
    for candidate in decision.candidates.iter().take(max) {
        let description: String = one_line(&candidate.description).chars().take(120).collect();
        out.push_str(&format!("- {} — {}\n", candidate.id, description));
        if let Some(path) = &candidate.path {
            out.push_str(&format!("  path: {path}\n"));
        }
        out.push_str(&format!("  load: {}\n", candidate.load));
    }
    out.push_str("If one fits, load it with `byeol load <id>`. Load at most 2.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(skills: &[(&str, &str)]) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let k = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("byeoljari-hook-{}-{n}-{k}", std::process::id()));
        for (id, description) in skills {
            let dir = root.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: {description}\n---\n"),
            )
            .unwrap();
        }
        root
    }

    fn input(prompt: &str) -> HookInput {
        HookInput {
            prompt: prompt.to_string(),
            ..HookInput::default()
        }
    }

    fn security_root() -> PathBuf {
        temp_root(&[(
            "security-audit",
            "security audit vulnerability authentication path traversal session",
        )])
    }

    #[test]
    fn smalltalk_is_skipped() {
        let root = security_root();
        let decision = evaluate(&input("안녕?"), std::slice::from_ref(&root));
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::Smalltalk));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn task_query_injects_candidate_with_resolution_path() {
        let root = security_root();
        let decision = evaluate(&input("보안 취약점 감사해줘"), std::slice::from_ref(&root));
        assert!(decision.inject);
        assert_eq!(decision.candidates[0].id, "security-audit");
        let rendered = render(&decision, 3);
        assert!(rendered.contains("byeol load security-audit"));
        assert!(rendered.contains("SKILL.md"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn description_only_single_match_is_skipped() {
        let root = temp_root(&[("zeta", "code review quality")]);
        let decision = evaluate(&input("코드 설명"), std::slice::from_ref(&root));
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::WeakField));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn loaded_skill_is_not_recommended() {
        let root = security_root();
        let mut request = input("보안 취약점 감사해줘");
        request.loaded_skills = vec!["security-audit".to_string()];
        let decision = evaluate(&request, std::slice::from_ref(&root));
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::AlreadyAvailable));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concept_question_is_skipped() {
        let root = security_root();
        let decision = evaluate(&input("보안과 취약점의 차이"), std::slice::from_ref(&root));
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::ConceptQuestion));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn too_broad_single_word_is_skipped() {
        let root = security_root();
        let decision = evaluate(&input("최적화"), std::slice::from_ref(&root));
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::TooBroad));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_tech_with_generic_match_is_skipped() {
        let root = temp_root(&[("writing-for-agents", "write documentation and prose")]);
        let decision = evaluate(
            &input("COBOL 배치 프로그램 작성해줘"),
            std::slice::from_ref(&root),
        );
        assert!(!decision.inject);
        assert_eq!(decision.reason, Some(SkipReason::UnknownTech));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn known_project_terms_are_not_unknown() {
        let root = temp_root(&[(
            "plugin-architecture",
            "plugin architecture structure design",
        )]);
        let decision = evaluate(
            &input("OpenCode 플러그인 구조를 설계해줘"),
            std::slice::from_ref(&root),
        );
        assert_ne!(decision.reason, Some(SkipReason::UnknownTech));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn raw_text_is_accepted_as_prompt() {
        let parsed = parse_input("안녕?");
        assert_eq!(parsed.prompt, "안녕?");
    }

    #[test]
    fn json_payload_parses_context() {
        let parsed = parse_input(
            r#"{"prompt":"이거 어떻게 생각해?","agent":"opencode","loaded_skills":["brainstorming"],"recent":["이전 메시지"]}"#,
        );
        assert_eq!(parsed.prompt, "이거 어떻게 생각해?");
        assert_eq!(parsed.agent.as_deref(), Some("opencode"));
        assert_eq!(parsed.loaded_skills, vec!["brainstorming".to_string()]);
        assert_eq!(parsed.recent.len(), 1);
    }
}
