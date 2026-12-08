//! Core search for byeoljari: tokenize, weight, score, rank.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn default_roots() -> Vec<PathBuf> {
    if let Ok(v) = std::env::var("BYEOLJARI_SKILLS") {
        let roots: Vec<PathBuf> = std::env::split_paths(&v)
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        if !roots.is_empty() {
            return roots;
        }
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let home = Path::new(&home);
    let mut roots = Vec::new();
    let mut push = |path: PathBuf| {
        if path.is_dir() && !roots.contains(&path) {
            roots.push(path);
        }
    };

    // OpenCode precedence, low to high: Claude compatibility, agents
    // compatibility, then OpenCode's own global and project sources.
    push(home.join(".claude").join("skills"));
    for ancestor in project_ancestors() {
        push(ancestor.join(".claude").join("skills"));
    }
    push(home.join(".agents").join("skills"));
    for ancestor in project_ancestors() {
        push(ancestor.join(".agents").join("skills"));
    }
    push(home.join(".config").join("opencode").join("skills"));
    for ancestor in project_ancestors() {
        push(ancestor.join(".opencode").join("skills"));
    }
    roots
}

fn project_ancestors() -> Vec<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut dirs = Vec::new();
    let mut current = Some(cwd.as_path());
    while let Some(dir) = current {
        dirs.push(dir.to_path_buf());
        current = dir.parent();
    }
    dirs.reverse();
    dirs
}

/// Korean/English bridge: map query words to likely English skill vocabulary.
/// The weight matters: intent words (버그, 디버깅) steer harder than domain words.
const SYNONYMS: &[(&str, &str)] = &[
    ("버그", "bug error fault defect debug"),
    ("오류", "error bug fault debug"),
    ("디버깅", "debug debugging diagnose"),
    ("디자인", "design ui ux style visual"),
    ("리디자인", "redesign design refresh"),
    ("화면", "ui screen page frontend"),
    ("레이아웃", "layout grid spacing"),
    ("애니메이션", "animation motion transition animate"),
    ("모션", "motion animation transition"),
    ("리뷰", "review critique audit"),
    ("검토", "review audit check"),
    ("테스트", "test testing tdd"),
    ("문서", "docs documentation writing prose"),
    ("글", "writing copy prose"),
    ("카피", "copy copywriting"),
    ("계획", "plan planning roadmap"),
    ("기획", "plan spec product"),
    ("배포", "deploy deployment release ship"),
    ("론칭", "launch release go-to-market"),
    ("런칭", "launch release go-to-market"),
    ("보안", "security audit vulnerability"),
    ("성능", "performance perf optimize speed"),
    ("최적화", "optimize optimization performance"),
    ("접근성", "accessibility a11y wcag"),
    ("엑셀", "xlsx spreadsheet excel"),
    ("스프레드시트", "xlsx spreadsheet"),
    ("피피티", "pptx slides presentation deck"),
    ("프레젠테이션", "pptx slides presentation"),
    ("슬라이드", "slides pptx deck"),
    ("피디에프", "pdf"),
    ("워드", "docx word document"),
    ("이미지", "image photo picture"),
    ("사진", "photo image photograph"),
    ("영상", "video"),
    ("마케팅", "marketing growth seo ads"),
    ("광고", "ads advertising"),
    ("카피라이팅", "copywriting copy"),
    ("과학", "science scientific research"),
    ("논문", "paper literature research"),
    ("데이터", "data analysis dataframe"),
    ("통계", "statistics statistical analysis"),
    ("옵시디언", "obsidian vault note markdown"),
    ("노트", "note markdown obsidian"),
    ("브라우저", "browser web page automation"),
    ("자동화", "automation browser workflow"),
    ("스크래핑", "scrape scraping extract"),
    ("리서치", "research lookup search"),
    ("번역", "translation translate"),
    ("회고", "retro retrospective"),
    ("인수인계", "handoff"),
    ("설계", "design architecture spec"),
    ("아키텍처", "architecture design"),
    ("리팩터링", "refactor refactoring simplify"),
    ("단순화", "simplify simplification"),
    ("명세", "spec specification requirements"),
    ("티켓", "ticket tickets issue"),
    ("이슈", "issue ticket triage"),
    ("온보딩", "onboarding activation"),
    ("결제", "payment billing checkout"),
    ("실패", "failure fail error exception"),
    ("원인", "cause root reason diagnosis"),
    ("코드", "code coding implementation"),
    ("코드베이스", "codebase architecture structure"),
    ("구조", "structure architecture"),
    ("파악", "understand overview analyze"),
    ("이해", "understand explain"),
    ("파일", "file files"),
    ("추출", "extract extraction parse"),
    ("정리", "organize clean format"),
    ("가격", "pricing price"),
    ("랜딩", "landing page hero"),
    ("로고", "logo brand identity"),
    ("브랜드", "brand identity guidelines"),
    ("배너", "banner design"),
    ("아이콘", "icon icons"),
    ("폼", "form forms input"),
    ("로그인", "auth login signup"),
    ("데이터베이스", "database sql query"),
    ("쿼리", "query sql"),
    ("서버", "server backend api"),
    ("api", "api endpoint rest graphql"),
    ("클라우드", "cloud deployment infrastructure"),
    ("도커", "docker container"),
    ("쿠버네티스", "kubernetes k8s"),
    ("깃", "git version control commit"),
    ("커밋", "commit git"),
    ("브랜치", "branch git worktree"),
    // Acronyms / file formats.
    ("ppt", "pptx slides presentation deck"),
    ("pptx", "pptx slides presentation deck"),
    ("pdf", "pdf document"),
    ("excel", "xlsx spreadsheet"),
    ("xls", "xlsx spreadsheet"),
    ("word", "docx document"),
    ("doc", "docx document"),
    ("tdd", "tdd test-driven testing test"),
    ("ui", "ui design interface"),
    ("ux", "ux design usability"),
    ("seo", "seo search optimization"),
    ("mcp", "mcp server protocol"),
    // Task vocabulary that otherwise falls through.
    ("기능", "feature functionality"),
    ("구현", "implement implementation"),
    ("개선", "improve improvement optimize"),
    ("아이디어", "ideas ideation"),
    ("전환율", "conversion cro conversion-rate"),
    ("단일세포", "single-cell scrna scrna-seq"),
    ("세포", "cell cells"),
    ("분석", "analysis analyze"),
    ("분자", "molecule molecular"),
    ("도킹", "docking dock"),
    ("요구사항", "requirements spec specification"),
    ("스펙", "spec specification"),
    ("깨졌", "broken broke fail failing"),
    ("갑자기", "sudden suddenly regression"),
    ("왜", "why cause root"),
    ("찾", "find diagnose"),
    ("만들어", "create creator build make author"),
    ("새", "new"),
    ("스킬", "skill skills"),
    ("변환", "convert conversion"),
    ("컴포넌트", "component components"),
    ("설정", "settings config"),
    ("에러", "error exception"),
    ("로그", "log logging"),
    ("감사", "audit review"),
    ("작성", "write create document"),
    ("파이프라인", "pipeline ci-cd automation"),
    ("최근", "recent last latest"),
    ("뉴스", "news"),
    ("검색", "search find"),
    ("수정", "fix edit modify"),
    ("문제", "problem issue bug"),
    ("해결", "solve resolve fix"),
    // Everyday Korean that otherwise leaves a query with no English token.
    ("다크모드", "dark mode theme"),
    ("다크테마", "dark mode theme"),
    ("테마", "theme dark mode"),
    ("모바일", "mobile touch viewport"),
    ("폰", "mobile phone"),
    ("터치", "touch tap"),
    ("탭", "tap touch"),
    ("시계열", "time series forecasting"),
    ("예측", "forecast prediction"),
    ("스크린샷", "screenshot capture browser automation"),
    ("캡처", "screenshot capture browser automation"),
    ("이탈률", "churn retention"),
    ("이탈", "churn retention"),
    ("구독", "subscription billing"),
    ("취소", "cancel cancellation churn"),
    ("문헌고찰", "literature review synthesis"),
    ("선행연구", "literature review paper"),
    ("체계적", "systematic review"),
    ("정규분포", "normal distribution statistics"),
    ("분포", "distribution statistics"),
    ("수집", "scrape crawling collect browser automation"),
    ("매일", "daily scrape"),
    // Planning/architecture vocabulary used in real design prompts.
    ("프로젝트", "project codebase repository"),
    ("생겼", "structure architecture"),
    ("게이트", "gate validation"),
    ("플러그인", "plugin extension"),
    ("트레이드오프", "tradeoff compromise"),
    ("마일스톤", "milestone roadmap"),
    ("위험", "risk danger"),
    ("비교", "compare comparison"),
    ("설명", "explain explanation"),
    ("품질", "quality"),
    ("규칙", "rules guidelines conventions"),
    ("상태", "state status"),
    ("스키마", "schema structure"),
    ("세트", "set suite"),
    ("측정", "measure measurement"),
    ("자동", "automatic automation"),
    ("선택", "selection choose"),
    ("설치", "install setup"),
    ("범용", "universal general"),
    ("에이전트", "agent"),
    ("컨텍스트", "context"),
    ("토큰", "token"),
    ("추천", "recommend recommendation"),
    ("라우팅", "routing"),
    ("평가", "evaluation eval"),
    ("실험", "experiment"),
];

const STRONG_SYNONYMS: &[&str] = &[
    "버그", "오류", "디버깅", "에러", "실패", "깨졌", "문제", "해결", "캡처", "스크린샷", "수집",
];

const STOP: &[&str] = &[
    "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "with", "is", "are", "be",
    "it", "this", "that", "my", "me", "i", "you", "we", "they", "use", "using", "좀", "이",
    "그", "저", "것",
    "수", "등", "및", "그리고", "하지만", "하는", "하게", "해서", "으로", "에서", "에게", "부터",
    "까지", "해줘", "해주세요", "알려줘", "보여줘", "만들어줘", "찾아줘", "도와줘", "어때", "어떤",
    "어떻게",
];

const PARTICLES: &[&str] = &[
    "으로", "에서", "에게", "부터", "까지", "해주세요", "해줘", "입니다", "이다", "로", "를",
    "을", "의", "가", "이", "은", "는", "도", "와", "과", "만",
];

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

fn strip_particle(word: &str) -> String {
    if !word.chars().any(is_hangul) {
        return word.to_string();
    }
    for p in PARTICLES {
        if char_len(word) > char_len(p) + 1 && word.ends_with(p) {
            return word[..word.len() - p.len()].to_string();
        }
    }
    word.to_string()
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn push_stem(out: &mut HashSet<String>, s: String) {
    if char_len(&s) >= 3 && s.chars().any(is_vowel) {
        out.insert(s);
    }
}

fn add_stem_variants(base: &str, out: &mut HashSet<String>) {
    let chars: Vec<char> = base.chars().collect();
    let mut doubled = false;
    if chars.len() >= 4 {
        let last = chars[chars.len() - 1];
        let prev = chars[chars.len() - 2];
        // running -> runn -> run, planning -> plann -> plan, debugging -> debugg -> debug
        if last == prev && last.is_ascii_alphabetic() && !matches!(last, 'l' | 's' | 'z') {
            let mut trimmed = base.to_string();
            trimmed.pop();
            push_stem(out, trimmed);
            doubled = true;
        }
    }
    push_stem(out, base.to_string());
    // parsing -> pars -> parse, using -> us -> use
    if !doubled && !base.ends_with('e') && base.chars().any(is_vowel) {
        push_stem(out, format!("{base}e"));
    }
}

fn add_english_variants(w: &str, out: &mut HashSet<String>) {
    let n = w.len();
    if n > 4 && w.ends_with("ies") {
        push_stem(out, format!("{}y", &w[..n - 3]));
    }
    if n > 4 && w.ends_with("ing") {
        add_stem_variants(&w[..n - 3], out);
    }
    if n > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("ies") {
        push_stem(out, w[..n - 1].to_string());
        if n > 4
            && (w.ends_with("ses")
                || w.ends_with("xes")
                || w.ends_with("zes")
                || w.ends_with("ches")
                || w.ends_with("shes"))
        {
            push_stem(out, w[..n - 2].to_string());
        }
    }
    if n > 5 && w.ends_with("ed") {
        add_stem_variants(&w[..n - 2], out);
    }
    if w.chars().any(|c| c.is_ascii_digit()) {
        let mut part = String::new();
        let mut prev_digit: Option<bool> = None;
        for c in w.chars() {
            let is_digit = c.is_ascii_digit();
            if let Some(prev) = prev_digit
                && prev != is_digit
                && !part.is_empty()
            {
                if char_len(&part) > 1 {
                    out.insert(std::mem::take(&mut part));
                } else {
                    part.clear();
                }
            }
            part.push(c);
            prev_digit = Some(is_digit);
        }
        if char_len(&part) > 1 {
            out.insert(part);
        }
    }
}

fn normalized_words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut normalized = String::with_capacity(lower.len() + 8);
    let mut prev: Option<char> = None;
    for c in lower.chars() {
        if let Some(p) = prev {
            let boundary = (is_ascii_word(p) && is_hangul(c)) || (is_hangul(p) && is_ascii_word(c));
            if boundary {
                normalized.push(' ');
            }
        }
        if c.is_alphanumeric() {
            normalized.push(c);
        } else if !normalized.ends_with(' ') {
            normalized.push(' ');
        }
        prev = Some(c);
    }
    normalized
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

pub fn tokenize(text: &str) -> Vec<String> {
    let mut out: HashSet<String> = HashSet::new();
    for raw in normalized_words(text) {
        if char_len(&raw) < 2 || STOP.contains(&raw.as_str()) {
            continue;
        }
        let w = strip_particle(&raw);
        if char_len(&w) < 2 || STOP.contains(&w.as_str()) {
            continue;
        }
        out.insert(w.clone());
        if w.chars().any(is_hangul) {
            let chars: Vec<char> = w.chars().collect();
            for pair in chars.windows(2) {
                out.insert(pair.iter().collect());
            }
        } else {
            add_english_variants(&w, &mut out);
        }
    }
    out.into_iter().collect()
}

const CAPABILITY_LABELS: &[(&str, &str)] = &[
    ("debugging", "debugging bug error crash"),
    ("security", "security audit vulnerability"),
    ("accessibility", "accessibility a11y"),
    ("design", "design ui"),
    ("animation", "animation motion"),
    ("documents", "docs documentation document"),
    ("research", "research literature"),
    ("marketing", "marketing growth"),
    ("science", "science scientific"),
    ("browser", "browser automation"),
    ("planning", "planning plan"),
    ("refactor", "refactor simplify"),
    ("review", "review"),
    ("performance", "performance optimization"),
    ("data", "data analysis"),
    ("architecture", "architecture codebase"),
    ("skill", "skill skills"),
];

fn split_label(text: &str) -> Option<(&str, &str)> {
    let (head, rest) = text.split_once(':')?;
    let head = head.trim().to_lowercase();
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    CAPABILITY_LABELS
        .iter()
        .find(|(label, _)| *label == head)
        .map(|(label, _)| (*label, rest))
}

#[derive(Debug, Clone)]
struct QueryUnit {
    word: String,
    surface: HashSet<String>,
    tokens: Vec<(String, f64)>,
}

#[derive(Debug, Clone)]
struct QueryPlan {
    weights: HashMap<String, f64>,
    units: Vec<QueryUnit>,
}

fn insert_token(tokens: &mut Vec<(String, f64)>, token: String, weight: f64) {
    if let Some(existing) = tokens.iter_mut().find(|(t, _)| *t == token) {
        if weight > existing.1 {
            existing.1 = weight;
        }
    } else {
        tokens.push((token, weight));
    }
}

fn build_query(text: &str) -> QueryPlan {
    let (label, body) = match split_label(text) {
        Some((label, body)) => (Some(label), body),
        None => (None, text),
    };

    // One unit per query word. Inflections and bigrams are alternatives for
    // matching and coverage; synonyms are attached below.
    #[derive(Clone, Copy)]
    enum WordKind {
        Unit,
        Short,
        Stop,
    }

    let mut units = Vec::new();
    let mut words: Vec<(String, WordKind)> = Vec::new();
    for raw in normalized_words(body) {
        let w = strip_particle(&raw);
        if w.is_empty() {
            continue;
        }
        if STOP.contains(&w.as_str()) {
            words.push((w, WordKind::Stop));
            continue;
        }
        if char_len(&w) < 2 {
            // "글", "폼" are content words, not noise. Keep them for synonyms.
            words.push((w, WordKind::Short));
            continue;
        }

        let mut tokens: Vec<(String, f64)> = Vec::new();
        insert_token(&mut tokens, w.clone(), 1.0);
        if w.chars().any(is_hangul) {
            let chars: Vec<char> = w.chars().collect();
            for pair in chars.windows(2) {
                insert_token(&mut tokens, pair.iter().collect(), 1.0);
            }
        } else {
            let mut variants = HashSet::new();
            add_english_variants(&w, &mut variants);
            for t in variants {
                insert_token(&mut tokens, t, 1.0);
            }
        }
        let surface = tokens.iter().map(|(t, _)| t.clone()).collect();
        units.push(QueryUnit {
            word: w.clone(),
            surface,
            tokens,
        });
        words.push((w, WordKind::Unit));
    }

    let mut weight_only: Vec<(String, f64)> = Vec::new();

    // Korean keys match the longest word prefix, so "로그인" means login, not
    // log, and "블로그" does not match "로그". Short content words ("글", "폼")
    // and stems inside stop phrases ("만들어줘") still count; plain stopwords
    // only add weight, not coverage.
    for (word, kind) in &words {
        if !word.chars().any(is_hangul) {
            continue;
        }
        let best = SYNONYMS
            .iter()
            .filter(|(ko, _)| !ko.is_ascii() && word.starts_with(ko))
            .max_by_key(|(ko, _)| ko.chars().count());
        let Some((ko, en)) = best else { continue };
        let weight = if STRONG_SYNONYMS.contains(ko) { 0.85 } else { 0.55 };
        let expansions = tokenize(en);
        match kind {
            WordKind::Unit => {
                if let Some(unit) = units.iter_mut().find(|u| u.word == *word) {
                    for t in &expansions {
                        insert_token(&mut unit.tokens, t.clone(), weight);
                    }
                } else {
                    for t in expansions {
                        weight_only.push((t, weight));
                    }
                }
            }
            WordKind::Short => {
                let mut tokens: Vec<(String, f64)> = Vec::new();
                for t in expansions {
                    insert_token(&mut tokens, t, weight);
                }
                let surface = HashSet::from([word.clone()]);
                units.push(QueryUnit {
                    word: word.clone(),
                    surface,
                    tokens,
                });
            }
            WordKind::Stop => {
                for t in expansions {
                    weight_only.push((t, weight));
                }
            }
        }
    }

    // English keys match whole tokens, so "doc" no longer matches "docker" or
    // "build" match "ui".
    let body_tokens: HashSet<String> = tokenize(body).into_iter().collect();
    for (ko, en) in SYNONYMS {
        if !ko.is_ascii() || !body_tokens.contains(*ko) {
            continue;
        }
        let weight = if STRONG_SYNONYMS.contains(ko) { 0.85 } else { 0.55 };
        let expansions = tokenize(en);
        let mut attached = false;
        for unit in &mut units {
            if unit.surface.contains(*ko) {
                for t in &expansions {
                    insert_token(&mut unit.tokens, t.clone(), weight);
                }
                attached = true;
            }
        }
        if !attached {
            for t in expansions {
                weight_only.push((t, weight));
            }
        }
    }

    let mut weights: HashMap<String, f64> = HashMap::new();
    // The capability label is a soft prior: it steers, but a specific keyword
    // in the task must be able to outrank it. It is not a coverage unit.
    if let Some(label) = label {
        let expansion = CAPABILITY_LABELS
            .iter()
            .find(|(l, _)| *l == label)
            .map(|(_, e)| *e)
            .unwrap_or(label);
        for t in tokenize(expansion) {
            weights.entry(t).or_insert(0.6);
        }
    }
    for (t, weight) in units
        .iter()
        .flat_map(|unit| unit.tokens.iter().map(|(t, w)| (t, w)))
        .chain(weight_only.iter().map(|(t, w)| (t, w)))
    {
        weights
            .entry(t.clone())
            .and_modify(|w| {
                if *weight > *w {
                    *w = *weight;
                }
            })
            .or_insert(*weight);
    }

    QueryPlan { weights, units }
}

#[derive(Debug, Clone)]
pub struct SkillFile {
    pub id: String,
    pub file: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    pub file: PathBuf,
    id_tokens: HashSet<String>,
    name_tokens: HashSet<String>,
    alias_tokens: HashSet<String>,
    desc_tokens: HashSet<String>,
    desc_lower: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum MatchField {
    Id,
    Name,
    Alias,
    Description,
    None,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Hit {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    pub score: f64,
    pub matched: Vec<String>,
    pub coverage: f64,
    pub best_field: MatchField,
}

/// Byte range of the frontmatter body, excluding the `---` delimiters.
/// A closing delimiter is a line that is exactly `---` (trailing whitespace
/// allowed); indented or prefixed dash lines are content.
pub fn frontmatter_range(text: &str) -> Option<(usize, usize)> {
    let start = if text.starts_with("---\n") {
        4
    } else if text.starts_with("---\r\n") {
        5
    } else {
        return None;
    };
    let mut offset = start;
    for line in text[start..].split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n', ' ', '\t']);
        if trimmed == "---" {
            return Some((start, offset));
        }
        offset += line.len();
    }
    None
}

fn parse_frontmatter(text: &str) -> Option<&str> {
    let (start, end) = frontmatter_range(text)?;
    Some(&text[start..end])
}

/// The skill body after the closing `---` line.
pub fn frontmatter_body(text: &str) -> Option<&str> {
    let (_, end) = frontmatter_range(text)?;
    let rest = &text[end..];
    let line_end = rest.find('\n').map(|i| i + 1).unwrap_or(rest.len());
    Some(&rest[line_end..])
}

fn field(fm: &str, key: &str) -> Option<String> {
    let lines: Vec<&str> = fm.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        let Some(value) = rest.strip_prefix(':') else {
            continue;
        };
        let v = value.trim();
        // YAML block scalars: `description: >-` followed by indented lines.
        if matches!(v, ">" | ">-" | "|" | "|-") {
            let mut parts = Vec::new();
            for next in &lines[i + 1..] {
                if next.trim().is_empty() {
                    continue;
                }
                if next.starts_with(' ') || next.starts_with('\t') {
                    parts.push(next.trim());
                } else {
                    break;
                }
            }
            return Some(parts.join(" "));
        }
        // Plain scalars may continue on indented lines.
        let mut parts = Vec::new();
        let first = v.trim_matches(|c| c == '"' || c == '\'');
        if !first.is_empty() {
            parts.push(first.to_string());
        }
        for next in &lines[i + 1..] {
            if next.trim().is_empty() {
                continue;
            }
            if next.starts_with(' ') || next.starts_with('\t') {
                parts.push(next.trim().to_string());
            } else {
                break;
            }
        }
        return Some(parts.join(" "));
    }
    None
}

pub fn is_hidden(fm: &str) -> bool {
    for line in fm.lines() {
        if let Some(rest) = line.strip_prefix("disable-model-invocation:")
            && rest.split_whitespace().next() == Some("true")
        {
            return true;
        }
        if line.trim() == "opencode/autoinvoke: false" {
            return true;
        }
    }
    false
}

fn aliases_path() -> PathBuf {
    if let Ok(p) = std::env::var("BYEOLJARI_ALIASES")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    Path::new(&home)
        .join(".config")
        .join("byeoljari")
        .join("aliases.json")
}

const DEFAULT_ALIASES: &str = include_str!("../aliases/default.json");

fn load_aliases() -> HashMap<String, Vec<String>> {
    if std::env::var("BYEOLJARI_NO_ALIASES").is_ok() {
        return HashMap::new();
    }
    let mut map: HashMap<String, Vec<String>> =
        serde_json::from_str(DEFAULT_ALIASES).unwrap_or_default();
    // A user file adds to the bundled defaults.
    if let Ok(text) = fs::read_to_string(aliases_path())
        && let Ok(user) = serde_json::from_str::<HashMap<String, Vec<String>>>(&text)
    {
        for (id, list) in user {
            map.entry(id).or_default().extend(list);
        }
    }
    map
}

/// One skill definition on disk. Duplicate ids across roots are possible.
pub fn discover_skill_files(root: &Path) -> Vec<SkillFile> {
    let mut out = Vec::new();
    walk_skill_dir(root, 0, &mut out);
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// Count `SKILL.md` files under a directory, including plugin caches that
/// normal discovery skips (it does not descend into `node_modules`).
/// `status` uses this to describe sources it does not manage.
pub fn count_skill_files(root: &Path) -> usize {
    fn walk(dir: &Path, out: &mut usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(&path, out);
            } else if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
                *out += 1;
            }
        }
    }
    let mut count = 0;
    walk(root, &mut count);
    count
}

fn walk_skill_dir(dir: &Path, depth: usize, out: &mut Vec<SkillFile>) {
    // OpenCode searches six directories below the source root.
    if depth >= 6 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        // Do not follow symlinks: hiding a skill must never edit its target.
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            // OpenCode treats root-level markdown files as flat skills.
            if depth == 0
                && path.extension().and_then(|e| e.to_str()) == Some("md")
                && name != "SKILL.md"
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(SkillFile {
                    id: id.to_string(),
                    file: path,
                });
            }
            continue;
        }
        if !meta.is_dir() {
            continue;
        }
        let skill_md = path.join("SKILL.md");
        if skill_md.is_file() {
            out.push(SkillFile {
                id: name,
                file: skill_md,
            });
            continue;
        }
        walk_skill_dir(&path, depth + 1, out);
    }
}

pub fn load_skills(roots: &[PathBuf]) -> Vec<Skill> {
    let mut by_id: HashMap<String, Skill> = HashMap::new();
    // Later roots win, matching OpenCode precedence.
    for root in roots {
        for sf in discover_skill_files(root) {
            let Ok(text) = fs::read_to_string(&sf.file) else {
                continue;
            };
            let fm = parse_frontmatter(&text).unwrap_or("");
            let name = field(fm, "name").unwrap_or_else(|| sf.id.clone());
            let description = field(fm, "description").unwrap_or_default();
            let skill = Skill {
                id_tokens: tokenize(&sf.id.replace(['-', '_'], " ")).into_iter().collect(),
                name_tokens: tokenize(&name).into_iter().collect(),
                alias_tokens: HashSet::new(),
                desc_tokens: tokenize(&description).into_iter().collect(),
                desc_lower: description.to_lowercase(),
                hidden: is_hidden(fm),
                id: sf.id,
                name,
                description,
                file: sf.file,
            };
            by_id.insert(skill.id.clone(), skill);
        }
    }

    let mut rows: Vec<Skill> = by_id.into_values().collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let aliases = load_aliases();
    if !aliases.is_empty() {
        for s in &mut rows {
            let Some(list) = aliases.get(&s.id) else { continue };
            let mut tokens = HashSet::new();
            for alias in list {
                for t in tokenize(alias) {
                    tokens.insert(t);
                }
            }
            s.alias_tokens = tokens;
        }
    }
    rows
}

#[derive(Debug, Clone)]
pub struct LoadedSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub hidden: bool,
    pub base: PathBuf,
    pub files: Vec<String>,
    pub body: String,
}

pub fn load_skill(id: &str, roots: &[PathBuf]) -> Result<LoadedSkill, String> {
    let skill = load_skills(roots)
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("unknown skill id \"{id}\""))?;
    let text =
        fs::read_to_string(&skill.file).map_err(|e| format!("{}: {e}", skill.file.display()))?;
    let body = frontmatter_body(&text)
        .unwrap_or(&text)
        .trim_start()
        .to_string();
    let base = skill
        .file
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let files = if skill.file.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
        supporting_files(&base)
    } else {
        Vec::new()
    };
    Ok(LoadedSkill {
        id: skill.id,
        name: skill.name,
        description: skill.description,
        hidden: skill.hidden,
        base,
        files,
        body,
    })
}

fn supporting_files(base: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        if depth > 4 || out.len() >= 20 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if out.len() >= 20 {
                return;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
                    continue;
                }
                if let Ok(rel) = path.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            } else if meta.is_dir() {
                walk(base, &path, depth + 1, out);
            }
        }
    }

    let mut out = Vec::new();
    walk(base, base, 0, &mut out);
    out
}

fn normalized_phrase(q: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in q.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
            space = false;
        } else if !space && !out.is_empty() {
            out.push(' ');
            space = true;
        }
    }
    out.trim().to_string()
}

fn translation_suffix(id: &str) -> bool {
    const SUFFIXES: &[&str] = &[
        "-ar", "-de", "-es", "-zh", "-zht", "-ja", "-fr", "-pt", "-ru", "-ko", "-it", "-nl",
        "-pl", "-tr", "-vi", "-th", "-id",
    ];
    SUFFIXES.iter().any(|s| id.ends_with(s))
}

fn skill_contains(s: &Skill, t: &str) -> bool {
    s.id_tokens.contains(t)
        || s.name_tokens.contains(t)
        || s.alias_tokens.contains(t)
        || s.desc_tokens.contains(t)
}

/// Minimum share of query words that must match a skill.
pub(crate) const MIN_COVERAGE: f64 = 0.5;
/// Below this score the match is too weak to trust at 380+ skills.
pub(crate) const MIN_TOP_SCORE: f64 = 3.0;
/// Top1 must beat top2 by this relative margin when both exist.
pub(crate) const MIN_SCORE_GAP: f64 = 0.05;

/// Reject queries that are not English keywords.
///
/// The catalog and its labels are English, so a Korean prompt can only produce
/// a bad match. Failing loudly lets the caller translate and retry.
pub fn ensure_english(query: &str) -> Result<(), String> {
    if query.trim().is_empty() {
        return Err("missing query".to_string());
    }
    if query.chars().any(is_hangul) {
        return Err("English keywords only — translate the task first.".to_string());
    }
    Ok(())
}

/// Returns query units that no skill in `rows` contains in any field.
/// Order follows the query; duplicates removed.
pub fn missing_units(query: &str, rows: &[Skill]) -> Vec<String> {
    let plan = build_query(query);
    let mut out: Vec<String> = Vec::new();
    for unit in &plan.units {
        let covered = unit
            .tokens
            .iter()
            .any(|(t, _)| rows.iter().any(|s| skill_contains(s, t)));
        if !covered && !out.contains(&unit.word) {
            out.push(unit.word.clone());
        }
    }
    out
}

pub fn bm25_rank(query: &str, rows: &[Skill]) -> Vec<Hit> {
    let QueryPlan { weights, units } = build_query(query);
    if weights.is_empty() {
        return Vec::new();
    }
    let q: Vec<String> = weights.keys().cloned().collect();

    let mut df: HashMap<String, usize> = HashMap::new();
    for t in &q {
        df.insert(t.clone(), rows.iter().filter(|s| skill_contains(s, t)).count());
    }
    let total = rows.len() as f64;
    let idf = |t: &str| (1.0 + total / (*df.get(t).unwrap_or(&0)).max(1) as f64).ln();
    let body = split_label(query).map(|(_, body)| body).unwrap_or(query);
    let phrase = normalized_phrase(body);

    let mut hits = Vec::new();
    for s in rows {
        let mut id_score = 0.0;
        let mut name_score = 0.0;
        let mut alias_score = 0.0;
        let mut desc_score = 0.0;
        let mut matched: Vec<String> = Vec::new();
        let mut best_slot: Option<i32> = None;

        for t in &q {
            let w = idf(t) * weights[t];
            let hit = if s.id_tokens.contains(t) {
                Some((if char_len(&s.id) <= 3 { 1.8 } else { 3.0 }, 0))
            } else if s.name_tokens.contains(t) {
                Some((2.6, 1))
            } else if s.alias_tokens.contains(t) {
                Some((2.2, 2))
            } else if s.desc_tokens.contains(t) {
                Some((1.0, 3))
            } else {
                None
            };
            if let Some((hit, slot)) = hit {
                best_slot = Some(best_slot.map_or(slot, |s| s.min(slot)));
                match slot {
                    0 => id_score += w * hit,
                    1 => name_score += w * hit,
                    2 => alias_score += w * hit,
                    _ => desc_score += w * hit,
                }
                if !matched.contains(t) {
                    matched.push(t.clone());
                }
            }
        }

        let length_norm = 1.0 / (1.0 + s.desc_tokens.len() as f64 / 30.0).sqrt();
        let mut score = id_score + name_score + alias_score + desc_score * length_norm;
        if phrase.len() >= 5 && s.desc_lower.contains(&phrase) {
            score += 3.5;
        }
        if phrase.len() >= 5 && s.id.replace(['-', '_'], " ").contains(&phrase) {
            score += 4.0;
        }
        if matched.len() >= 2 {
            score += 0.6 * (matched.len() - 1) as f64;
        }
        let meaningful = |unit: &QueryUnit| {
            unit.tokens
                .iter()
                .any(|(token, _)| !token.chars().any(is_hangul))
        };
        let meaningful_units = units.iter().filter(|unit| meaningful(unit)).count();
        let unit_hits = units
            .iter()
            .filter(|unit| {
                meaningful(unit) && unit.tokens.iter().any(|(t, _)| skill_contains(s, t))
            })
            .count();
        let coverage = if meaningful_units == 0 {
            1.0
        } else {
            (unit_hits as f64 / meaningful_units as f64).min(1.0)
        };
        score *= 0.55 + 0.45 * coverage;
        let best_field = match best_slot {
            Some(0) => MatchField::Id,
            Some(1) => MatchField::Name,
            Some(2) => MatchField::Alias,
            Some(3) => MatchField::Description,
            _ => MatchField::None,
        };
        const FORMATS: &[&str] = &["xlsx", "docx", "pptx", "xls", "doc", "ppt", "pdf"];
        if q.iter().any(|t| t.as_str() == s.id) && FORMATS.contains(&s.id.as_str()) {
            score += 12.0;
        }
        if translation_suffix(&s.id) {
            score *= 0.25;
        }
        if score > 0.0 {
            hits.push(Hit {
                id: s.id.clone(),
                name: s.name.clone(),
                description: s.description.clone(),
                hidden: s.hidden,
                score,
                matched: matched.clone(),
                coverage,
                best_field,
            });
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    hits
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn search(query: &str, limit: usize, roots: &[PathBuf]) -> (Vec<Skill>, Vec<Hit>) {
    let rows = load_skills(roots);
    let mut hits = bm25_rank(query, &rows);
    hits.truncate(limit);
    (rows, hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(q: &str) -> Option<String> {
        let roots = default_roots();
        if roots.is_empty() {
            return None;
        }
        search(q, 1, &roots).1.first().map(|h| h.id.clone())
    }

    #[test]
    fn korean_bigrams_and_words() {
        let t = tokenize("코드베이스 구조");
        assert!(t.contains(&"코드베이스".to_string()));
        assert!(t.contains(&"구조".to_string()));
    }

    #[test]
    fn particles_and_script_boundaries() {
        assert!(tokenize("PPT를").contains(&"ppt".to_string()));
        assert!(tokenize("TDD로").contains(&"tdd".to_string()));
        assert!(tokenize("테스트가").contains(&"테스트".to_string()));
    }

    #[test]
    fn english_plurals() {
        let t = tokenize("vulnerabilities reviews");
        assert!(t.contains(&"vulnerability".to_string()));
        assert!(t.contains(&"review".to_string()));
    }

    #[test]
    fn capability_label_is_a_soft_prior() {
        let w = build_query("marketing: ads not converting").weights;
        assert_eq!(w.get("ads"), Some(&1.0));
        assert!(w.get("marketing").copied().unwrap_or(0.0) < 1.0);
    }

    #[test]
    fn mixed_alphanumeric_tokens_split() {
        let t = tokenize("last30days");
        assert!(t.contains(&"last".to_string()));
        assert!(t.contains(&"30".to_string()));
        assert!(t.contains(&"days".to_string()));
    }

    #[test]
    fn reads_yaml_block_scalar_descriptions() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("byeoljari-block-{n}"));
        std::fs::create_dir_all(dir.join("x")).unwrap();
        std::fs::write(
            dir.join("x").join("SKILL.md"),
            "---\nname: x\ndescription: >-\n  line one\n  line two\n---\n",
        )
        .unwrap();
        let rows = load_skills(&[dir.clone()]);
        assert_eq!(rows[0].description, "line one line two");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn count_skill_files_walks_plugin_caches() {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("byeoljari-count-{n}"));
        std::fs::create_dir_all(dir.join("a/node_modules/pkg/skills/x")).unwrap();
        std::fs::write(
            dir.join("a/node_modules/pkg/skills/x/SKILL.md"),
            "---\nname: x\ndescription: x\n---\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            "---\nname: top\ndescription: top\n---\n",
        )
        .unwrap();
        assert_eq!(count_skill_files(&dir), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn synonyms_weigh_less_than_direct_terms() {
        let w = build_query("결제 실패").weights;
        assert_eq!(w.get("결제"), Some(&1.0));
        assert!(w.get("payment").copied().unwrap_or(0.0) < 1.0);
    }

    fn expands(query: &str, token: &str) -> bool {
        build_query(query)
            .weights
            .get(token)
            .copied()
            .unwrap_or(0.0)
            > 0.0
    }

    #[test]
    fn korean_theme_words_bridge_to_english() {
        assert!(expands("다크테마에서 글자가 안 보여요", "dark"));
        assert!(expands("다크모드 색이 이상해요", "dark"));
    }

    #[test]
    fn korean_mobile_words_bridge_to_english() {
        assert!(expands("폰에서 탭이 씹혀요", "mobile"));
        assert!(expands("모바일에서 버튼이 잘 안 눌려요", "mobile"));
    }

    #[test]
    fn korean_forecast_words_bridge_to_english() {
        assert!(expands("시계열 수요 예측해줘", "forecast"));
    }

    #[test]
    fn korean_capture_words_bridge_to_english() {
        assert!(expands("화면 캡처 떠줘", "screenshot"));
        assert!(expands("스크린샷 찍어줘", "screenshot"));
    }

    #[test]
    fn korean_churn_words_bridge_to_english() {
        assert!(expands("구독 취소를 줄이고 싶어", "churn"));
    }

    #[test]
    fn korean_literature_words_bridge_to_english() {
        assert!(expands("체계적 문헌고찰 해줘", "literature"));
    }

    #[test]
    fn korean_statistics_words_bridge_to_english() {
        assert!(expands("정규분포인지 확인해줘", "distribution"));
    }

    #[test]
    fn korean_collect_words_bridge_to_english() {
        assert!(expands("상품 가격을 매일 수집하고 싶어", "scrape"));
    }

    #[test]
    fn korean_dark_theme_routes_to_design_skill() {
        let rows = [fixture(
            "impeccable",
            "design, redesign, polish ui: color contrast, dark mode, theme, typography",
        )];
        let hits = bm25_rank("다크테마에서 글자가 안 보여요", &rows);
        assert_eq!(hits.first().map(|h| h.id.as_str()), Some("impeccable"));
    }

    #[test]
    fn hit_exposes_coverage_and_best_field() {
        let rows = vec![fixture("security-audit", "security audit vulnerability")];
        let hits = bm25_rank("security audit", &rows);
        let hit = hits.first().unwrap();
        assert!(hit.coverage > 0.9);
        assert_eq!(hit.best_field, MatchField::Id);
    }

    #[test]
    fn description_only_hit_reports_description_field() {
        let rows = vec![fixture("misc", "security audit vulnerability")];
        let hits = bm25_rank("security", &rows);
        let hit = hits.first().unwrap();
        assert_eq!(hit.best_field, MatchField::Description);
    }

    #[test]
    fn routes_debugging() {
        if let Some(id) = top("결제 실패 버그 원인 찾기") {
            assert_eq!(id, "diagnosing-bugs");
        }
    }

    #[test]
    fn routes_code_review() {
        if let Some(id) = top("PR 코드 리뷰해줘") {
            assert_eq!(id, "code-review");
        }
    }

    #[test]
    fn routes_xlsx() {
        if let Some(id) = top("엑셀 파일에서 표 추출해서 정리") {
            assert_eq!(id, "xlsx");
        }
    }

    #[test]
    fn routes_docx() {
        if let Some(id) = top("워드 문서 작성해줘") {
            assert_eq!(id, "docx");
        }
    }

    #[test]
    fn nonsense_has_no_match() {
        let roots = default_roots();
        if !roots.is_empty() {
            assert!(search("zxqv wplk", 5, &roots).1.is_empty());
        }
    }

    fn fixture(id: &str, desc: &str) -> Skill {
        Skill {
            id: id.to_string(),
            name: id.to_string(),
            description: desc.to_string(),
            hidden: false,
            file: PathBuf::new(),
            id_tokens: tokenize(&id.replace(['-', '_'], " ")).into_iter().collect(),
            name_tokens: tokenize(id).into_iter().collect(),
            alias_tokens: HashSet::new(),
            desc_tokens: tokenize(desc).into_iter().collect(),
            desc_lower: desc.to_lowercase(),
        }
    }

    fn score_of(query: &str, id: &str, desc: &str) -> f64 {
        let rows = vec![fixture(id, desc)];
        bm25_rank(query, &rows)
            .into_iter()
            .find(|h| h.id == id)
            .map(|h| h.score)
            .unwrap_or(0.0)
    }

    #[test]
    fn label_does_not_pollute_phrase_bonus() {
        let plain = score_of("code review", "code-review", "code review");
        let labeled = score_of("review: code review", "code-review", "code review");
        assert!(
            (plain - labeled).abs() < 1e-9,
            "plain={plain} labeled={labeled}"
        );
    }

    #[test]
    fn acronym_synonyms_match_case_insensitively() {
        let rows = vec![fixture("pptx", "create presentation decks and slides")];
        let hits = bm25_rank("PPT", &rows);
        assert_eq!(hits.first().map(|h| h.id.as_str()), Some("pptx"));
    }

    #[test]
    fn synonyms_do_not_match_inside_words() {
        let rows = vec![fixture("docx", "create word documents")];
        let hits = bm25_rank("use docker", &rows);
        assert!(
            hits.is_empty(),
            "unexpected hits: {:?}",
            hits.iter().map(|h| &h.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn coverage_counts_words_not_inflections() {
        let plain = score_of("bug", "bug-skill", "bug tracking");
        let plural = score_of("bugs", "bug-skill", "bug tracking");
        assert!(
            (plain - plural).abs() < 1e-9,
            "plain={plain} plural={plural}"
        );
    }

    #[test]
    fn coverage_groups_hangul_word_and_bigrams() {
        let short = score_of("코드", "korean-skill", "코드 품질");
        let long = score_of("코드베이스", "korean-skill", "코드 품질");
        assert!(
            (short - long - 3.5).abs() < 1e-9,
            "short={short} long={long}"
        );
    }

    #[test]
    fn synonym_matches_count_toward_coverage() {
        let ko = score_of("코드베이스 구조", "arch", "codebase architecture");
        let en = score_of("architecture codebase", "arch", "codebase architecture");
        assert!(ko / en > 0.5, "ko={ko} en={en}");
    }

    #[test]
    fn english_stems_handle_doubled_consonants_and_silent_e() {
        assert!(tokenize("debugging").contains(&"debug".to_string()));
        assert!(tokenize("running").contains(&"run".to_string()));
        assert!(tokenize("planning").contains(&"plan".to_string()));
        assert!(tokenize("parsing").contains(&"parse".to_string()));
        assert!(!tokenize("using").contains(&"us".to_string()));
        assert!(tokenize("vulnerabilities").contains(&"vulnerability".to_string()));
        assert!(!tokenize("vulnerabilities").contains(&"vulnerabilitie".to_string()));
    }

    #[test]
    fn korean_synonyms_use_the_longest_word_prefix() {
        let login = build_query("로그인").weights;
        assert!(login.contains_key("login"));
        assert!(!login.contains_key("log"));

        let blog = build_query("블로그").weights;
        assert!(!blog.contains_key("log"));
        assert!(!blog.contains_key("logging"));
    }

    #[test]
    fn short_korean_content_words_still_match() {
        assert!(build_query("글").weights.contains_key("writing"));
        assert!(build_query("폼").weights.contains_key("form"));
    }

    #[test]
    fn stopword_stems_add_weight_but_not_coverage() {
        let q = build_query("만들어줘");
        assert!(q.weights.contains_key("create"));
        assert!(q.units.is_empty());
    }

    #[test]
    fn generic_use_is_a_stopword() {
        let q = build_query("use docker").weights;
        assert!(!q.contains_key("use"));
        assert!(q.contains_key("docker"));
    }

    #[test]
    fn korean_launch_synonym_maps_to_launch() {
        let q = build_query("론칭 계획").weights;
        assert!(q.contains_key("launch"));
    }

    #[test]
    fn git_workflow_aliases_cover_squash() {
        let aliases = load_aliases();
        assert!(aliases
            .get("git-workflow-and-versioning")
            .map(|list| list.iter().any(|a| a.contains("squash")))
            .unwrap_or(false));
    }

    fn temp_root(tag: &str) -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "byeoljari-{tag}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_skill(root: &Path, rel: &str, name: &str, desc: &str) {
        let dir = root.join(rel);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {desc}\n---\n"),
        )
        .unwrap();
    }

    #[test]
    fn discovers_flat_nested_and_skips_special_dirs() {
        let root = temp_root("discover");
        std::fs::write(
            root.join("flat.md"),
            "---\nname: flat\ndescription: flat skill\n---\n",
        )
        .unwrap();
        write_skill(&root, "group/nested", "nested", "nested skill");
        write_skill(&root, "with-child", "with-child", "parent skill");
        write_skill(&root, "with-child/inner", "inner", "inner skill");
        write_skill(&root, ".hidden", "hidden", "hidden skill");
        write_skill(&root, "node_modules/pkg", "pkg", "pkg skill");

        let ids: Vec<String> = discover_skill_files(&root)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert!(ids.contains(&"flat".to_string()));
        assert!(ids.contains(&"nested".to_string()));
        assert!(ids.contains(&"with-child".to_string()));
        assert!(!ids.contains(&"inner".to_string()));
        assert!(!ids.contains(&"hidden".to_string()));
        assert!(!ids.contains(&"pkg".to_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn later_roots_override_duplicate_ids() {
        let a = temp_root("root-a");
        let b = temp_root("root-b");
        write_skill(&a, "dup", "dup", "from a");
        write_skill(&b, "dup", "dup", "from b");

        let rows = load_skills(&[a.clone(), b.clone()]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].description, "from b");

        let rows = load_skills(&[b.clone(), a.clone()]);
        assert_eq!(rows[0].description, "from a");

        std::fs::remove_dir_all(a).unwrap();
        std::fs::remove_dir_all(b).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinked_skill_directories() {
        use std::os::unix::fs::symlink;
        let root = temp_root("symlink-root");
        let target = temp_root("symlink-target");
        write_skill(&target, "real", "real", "real skill");
        symlink(target.join("real"), root.join("linked")).unwrap();

        let ids: Vec<String> = discover_skill_files(&root)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert!(!ids.contains(&"linked".to_string()));

        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn frontmatter_allows_trailing_space_on_closing_delimiter() {
        let text = "---\nname: x\ndescription: y\n---  \n\n# body\n";
        assert_eq!(
            parse_frontmatter(text),
            Some("name: x\ndescription: y\n")
        );
    }

    #[test]
    fn frontmatter_closes_only_on_a_delimiter_line() {
        assert_eq!(
            parse_frontmatter("---\ndescription: |\n  ---\n  body\n---\n"),
            Some("description: |\n  ---\n  body\n")
        );
        assert_eq!(
            parse_frontmatter("---\nname: x\n---extra\n---\n"),
            Some("name: x\n---extra\n")
        );
    }

    #[test]
    fn plain_multiline_description_folds_indented_lines() {
        let root = temp_root("multiline");
        std::fs::create_dir_all(root.join("x")).unwrap();
        std::fs::write(
            root.join("x").join("SKILL.md"),
            "---\nname: x\ndescription: line one\n  line two\n  line three\n---\n",
        )
        .unwrap();
        let rows = load_skills(&[root.clone()]);
        assert_eq!(rows[0].description, "line one line two line three");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn frontmatter_body_skips_the_closing_delimiter() {
        let text = "---\nname: x\ndescription: y\n---  \n\n# Body\n";
        assert_eq!(frontmatter_body(text), Some("\n# Body\n"));
    }

    #[test]
    fn load_skill_returns_body_base_and_files() {
        let root = temp_root("load");
        std::fs::create_dir_all(root.join("demo").join("references")).unwrap();
        std::fs::write(
            root.join("demo").join("SKILL.md"),
            "---\nname: Demo\ndescription: demo skill\n---\n\n# Demo\n\nFollow me.\n",
        )
        .unwrap();
        std::fs::write(
            root.join("demo").join("references").join("guide.md"),
            "guide",
        )
        .unwrap();

        let loaded = load_skill("demo", &[root.clone()]).unwrap();
        assert_eq!(loaded.id, "demo");
        assert_eq!(loaded.name, "Demo");
        assert_eq!(loaded.base, root.join("demo"));
        assert!(!loaded.hidden);
        assert!(loaded.body.contains("# Demo"));
        assert!(!loaded.body.contains("description:"));
        assert!(loaded.files.contains(&"references/guide.md".to_string()));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn load_skill_includes_hidden_skills_and_rejects_unknown_ids() {
        let root = temp_root("load-hidden");
        std::fs::create_dir_all(root.join("hidden")).unwrap();
        std::fs::write(
            root.join("hidden").join("SKILL.md"),
            "---\nname: Hidden\ndescription: hidden\ndisable-model-invocation: true\n---\nbody\n",
        )
        .unwrap();

        let loaded = load_skill("hidden", &[root.clone()]).unwrap();
        assert!(loaded.hidden);
        assert!(load_skill("missing", &[root.clone()]).is_err());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn load_skill_flat_markdown_has_no_supporting_files() {
        let root = temp_root("load-flat");
        std::fs::write(
            root.join("flat.md"),
            "---\nname: Flat\ndescription: flat skill\n---\nbody\n",
        )
        .unwrap();
        let loaded = load_skill("flat", &[root.clone()]).unwrap();
        assert!(loaded.files.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    fn skill_row(id: &str, name: &str, description: &str) -> Skill {
        Skill {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            hidden: false,
            file: PathBuf::from(format!("/tmp/{id}/SKILL.md")),
            id_tokens: tokenize(&id.replace(['-', '_'], " ")).into_iter().collect(),
            name_tokens: tokenize(name).into_iter().collect(),
            alias_tokens: HashSet::new(),
            desc_tokens: tokenize(description).into_iter().collect(),
            desc_lower: description.to_lowercase(),
        }
    }

    #[test]
    fn english_query_passes() {
        assert!(ensure_english("review jwt validation logic").is_ok());
        assert!(ensure_english("PPT").is_ok());
    }

    #[test]
    fn korean_query_is_rejected() {
        let err = ensure_english("이 답변에 대한 의견을 정리해줘").unwrap_err();
        assert_eq!(err, "English keywords only — translate the task first.");
    }

    #[test]
    fn mixed_query_is_rejected() {
        assert!(ensure_english("JWT 검증 리뷰").is_err());
    }

    #[test]
    fn accented_latin_is_not_rejected() {
        assert!(ensure_english("café menu design").is_ok());
    }

    #[test]
    fn empty_query_is_rejected() {
        assert!(ensure_english("   ").is_err());
    }

    #[test]
    fn missing_units_reports_words_no_skill_covers() {
        let rows = vec![
            skill_row("pdf", "pdf", "Extract text from PDF files."),
            skill_row("pptx", "pptx", "Create PowerPoint presentations."),
        ];
        let missing = missing_units("helm pdf deployment", &rows);
        assert!(missing.contains(&"helm".to_string()), "missing={missing:?}");
        assert!(
            missing.contains(&"deployment".to_string()),
            "missing={missing:?}"
        );
        assert!(!missing.contains(&"pdf".to_string()), "missing={missing:?}");
    }
}

