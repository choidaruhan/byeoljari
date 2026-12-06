// Core search logic for byeoljari. Pure functions + a filesystem loader.
import fs from "node:fs";
import path from "node:path";

export const DEFAULT_ROOT =
  process.env.BYEOLJARI_SKILLS || path.join(process.env.HOME || "", ".agents", "skills");

// Korean/English bridge: map query words to likely English skill vocabulary.
export const SYNONYMS = {
  버그: "bug error fault defect debug",
  오류: "error bug fault debug",
  디버깅: "debug debugging diagnose",
  디자인: "design ui ux style visual",
  리디자인: "redesign design refresh",
  화면: "ui screen page frontend",
  레이아웃: "layout grid spacing",
  애니메이션: "animation motion transition animate",
  모션: "motion animation transition",
  리뷰: "review critique audit",
  검토: "review audit check",
  테스트: "test testing tdd",
  문서: "docs documentation writing prose",
  글: "writing copy prose",
  카피: "copy copywriting",
  계획: "plan planning roadmap",
  기획: "plan spec product",
  배포: "deploy deployment release ship",
  보안: "security audit vulnerability",
  성능: "performance perf optimize speed",
  최적화: "optimize optimization performance",
  접근성: "accessibility a11y wcag",
  엑셀: "xlsx spreadsheet excel",
  스프레드시트: "xlsx spreadsheet",
  피피티: "pptx slides presentation deck",
  프레젠테이션: "pptx slides presentation",
  슬라이드: "slides pptx deck",
  피디에프: "pdf",
  워드: "docx word document",
  이미지: "image photo picture",
  사진: "photo image photograph",
  영상: "video",
  마케팅: "marketing growth seo ads",
  광고: "ads advertising",
  카피라이팅: "copywriting copy",
  과학: "science scientific research",
  논문: "paper literature research",
  데이터: "data analysis dataframe",
  통계: "statistics statistical analysis",
  옵시디언: "obsidian vault note markdown",
  노트: "note markdown obsidian",
  브라우저: "browser web page automation",
  자동화: "automation browser workflow",
  스크래핑: "scrape scraping extract",
  리서치: "research lookup search",
  번역: "translation translate",
  회고: "retro retrospective",
  인수인계: "handoff",
  설계: "design architecture spec",
  아키텍처: "architecture design",
  리팩터링: "refactor refactoring simplify",
  단순화: "simplify simplification",
  명세: "spec specification requirements",
  티켓: "ticket tickets issue",
  이슈: "issue ticket triage",
  온보딩: "onboarding activation",
  결제: "payment billing checkout",
  실패: "failure fail error exception",
  원인: "cause root reason diagnosis",
  코드: "code coding implementation",
  코드베이스: "codebase architecture structure",
  구조: "structure architecture",
  파악: "understand overview analyze",
  이해: "understand explain",
  파일: "file files",
  추출: "extract extraction parse",
  정리: "organize clean format",
  가격: "pricing price",
  랜딩: "landing page hero",
  로고: "logo brand identity",
  브랜드: "brand identity guidelines",
  배너: "banner design",
  아이콘: "icon icons",
  폼: "form forms input",
  로그인: "auth login signup",
  데이터베이스: "database sql query",
  쿼리: "query sql",
  서버: "server backend api",
  api: "api endpoint rest graphql",
  클라우드: "cloud deployment infrastructure",
  도커: "docker container",
  쿠버네티스: "kubernetes k8s",
  깃: "git version control commit",
  커밋: "commit git",
  브랜치: "branch git worktree",
  // Acronyms / file formats (also matched case-insensitively).
  ppt: "pptx slides presentation deck",
  pptx: "pptx slides presentation deck",
  pdf: "pdf document",
  excel: "xlsx spreadsheet",
  xls: "xlsx spreadsheet",
  word: "docx document",
  doc: "docx document",
  tdd: "tdd test-driven testing test",
  ui: "ui design interface",
  ux: "ux design usability",
  seo: "seo search optimization",
  mcp: "mcp server protocol",
  // Task vocabulary that otherwise falls through.
  기능: "feature functionality",
  구현: "implement implementation",
  개선: "improve improvement optimize",
  아이디어: "ideas ideation",
  전환율: "conversion cro conversion-rate",
  단일세포: "single-cell scrna scrna-seq",
  세포: "cell cells",
  분석: "analysis analyze",
  분자: "molecule molecular",
  도킹: "docking dock",
  요구사항: "requirements spec specification",
  스펙: "spec specification",
  깨졌: "broken broke fail failing",
  갑자기: "sudden suddenly regression",
  왜: "why cause root",
  찾: "find diagnose",
  만들어: "create creator build make author",
  새: "new",
  스킬: "skill skills",
  변환: "convert conversion",
  컴포넌트: "component components",
  설정: "settings config",
  에러: "error exception",
  로그: "log logging",
  감사: "audit review",
  작성: "write create document",
  파이프라인: "pipeline ci-cd automation",
  최근: "recent last latest",
  뉴스: "news",
  검색: "search find",
  수정: "fix edit modify",
  문제: "problem issue bug",
  해결: "solve resolve fix",
};

const STOP = new Set(  ("the a an and or of to in on for with is are be it this that my me i you we they " +
    "좀 이 그 저 것 수 등 및 그리고 하지만 하는 하게 해서 으로 에서 에게 부터 까지 " +
    "해줘 해주세요 알려줘 보여줘 만들어줘 찾아줘 도와줘 어때 어떤 어떻게")
    .split(/\s+/)
    .filter(Boolean),
);

// Korean particles/suffixes commonly glued to the word they modify.
const PARTICLES = [
  "으로",
  "에서",
  "에게",
  "부터",
  "까지",
  "해주세요",
  "해줘",
  "입니다",
  "이다",
  "로",
  "를",
  "을",
  "의",
  "가",
  "이",
  "은",
  "는",
  "도",
  "와",
  "과",
  "만",
];

// Intent words that should outweigh incidental domain words.
const STRONG_SYNONYMS = new Set(["버그", "오류", "디버깅", "에러", "실패", "깨졌", "문제", "해결"]);

function stripParticle(word) {  if (!/[가-힣]/.test(word)) return word;
  for (const p of PARTICLES) {
    if (word.length > p.length + 1 && word.endsWith(p)) {
      return word.slice(0, -p.length);
    }
  }
  return word;
}

export function tokenize(text) {
  const norm = String(text)
    .toLowerCase()
    // Split script boundaries so "PPT를" and "TDD로" yield usable tokens.
    .replace(/([a-z0-9])([가-힣])/g, "$1 $2")
    .replace(/([가-힣])([a-z0-9])/g, "$1 $2")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
  const words = norm.split(/\s+/).filter((w) => w && w.length > 1 && !STOP.has(w));
  const out = new Set();
  for (const raw of words) {
    const w = stripParticle(raw);
    if (!w || w.length < 2 || STOP.has(w)) continue;
    out.add(w);
    if (/[가-힣]/.test(w)) {
      // Hangul bigrams so 조사/합성어 partially match.
      for (let i = 0; i + 2 <= w.length; i++) out.add(w.slice(i, i + 2));
    } else {
      if (w.length > 4 && w.endsWith("ies")) out.add(w.slice(0, -3) + "y");
      if (w.length > 4 && w.endsWith("ing")) out.add(w.slice(0, -3));
      if (w.length > 3 && w.endsWith("s")) out.add(w.slice(0, -1));
      if (w.length > 5 && w.endsWith("ed")) out.add(w.slice(0, -2));
      // Split mixed tokens: "last30days" -> last, 30, days.
      if (/\d/.test(w)) {
        for (const part of w.match(/[a-z]+|\d+/g) || []) {
          if (part.length > 1) out.add(part);
        }
      }
    }
  }
  return [...out];
}

export function buildQueryWeights(text) {
  const direct = tokenize(text);
  const weights = new Map();
  for (const t of direct) weights.set(t, 1.0);
  for (const [ko, en] of Object.entries(SYNONYMS)) {
    if (text.includes(ko)) {
      // Words that name an intent outright (버그, 오류, 디버깅) should steer
      // harder than incidental domain words (결제, 화면).
      const weight = STRONG_SYNONYMS.has(ko) ? 0.85 : 0.55;
      for (const t of tokenize(en)) {
        if (!weights.has(t)) weights.set(t, weight);
      }
    }
  }
  return weights;
}

function readFrontmatter(file) {
  const txt = fs.readFileSync(file, "utf8");
  const m = txt.match(/^---\r?\n([\s\S]*?)\r?\n---/);
  const fm = m ? m[1] : "";
  const pick = (key) => {
    const r = new RegExp(`^${key}:\\s*(.*)$`, "m").exec(fm);
    return r ? r[1].trim().replace(/^["']|["']$/g, "") : "";
  };
  const hidden =
    /^disable-model-invocation:\s*true/m.test(fm) ||
    /opencode\/autoinvoke:\s*false/m.test(fm);
  return { name: pick("name"), description: pick("description"), hidden };
}

export function loadSkills(root = DEFAULT_ROOT) {
  const rows = [];
  for (const dir of fs.readdirSync(root)) {
    const p = path.join(root, dir, "SKILL.md");
    if (!fs.existsSync(p)) continue;
    let fm;
    try {
      fm = readFrontmatter(p);
    } catch {
      continue;
    }
    const id = dir;
    rows.push({
      id,
      name: fm.name || id,
      description: fm.description || "",
      hidden: fm.hidden,
      idTokens: new Set(tokenize(id.replace(/[-_]/g, " "))),
      nameTokens: new Set(tokenize(fm.name || id)),
      descTokens: new Set(tokenize(fm.description || "")),
      descLower: (fm.description || "").toLowerCase(),
    });
  }
  return rows;
}

export function search(query, { limit = 5, root = DEFAULT_ROOT } = {}) {
  const rows = loadSkills(root);
  const weights = buildQueryWeights(query);
  const q = [...weights.keys()];
  if (q.length === 0) return { rows, results: [] };

  const df = new Map();
  for (const t of q) {
    let n = 0;
    for (const s of rows) {
      if (s.idTokens.has(t) || s.nameTokens.has(t) || s.descTokens.has(t)) n++;
    }
    df.set(t, n);
  }
  const N = rows.length;
  const idf = (t) => Math.log(1 + N / Math.max(1, df.get(t) || 0));
  const primaryTotal = [...weights.values()].filter((w) => w === 1.0).length || 1;

  const phrase = String(query)
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();

  const scored = [];
  for (const s of rows) {
    let idScore = 0;
    let nameScore = 0;
    let descScore = 0;
    let primaryMatched = 0;
    const matched = [];
    for (const t of q) {
      const w = idf(t) * weights.get(t);
      if (s.idTokens.has(t)) {
        idScore += w * (s.id.length <= 3 ? 1.8 : 3.0);
        matched.push(t);
        if (weights.get(t) === 1.0) primaryMatched++;
      } else if (s.nameTokens.has(t)) {
        nameScore += w * 2.6;
        matched.push(t);
        if (weights.get(t) === 1.0) primaryMatched++;
      } else if (s.descTokens.has(t)) {
        descScore += w;
        matched.push(t);
        if (weights.get(t) === 1.0) primaryMatched++;
      }
    }
    // Long descriptions mention many other skills; without normalization they
    // outrank the skill that is actually about the query.
    const lengthNorm = 1 / Math.sqrt(1 + s.descTokens.size / 30);
    let score = idScore + nameScore + descScore * lengthNorm;
    if (phrase.length >= 5 && s.descLower.includes(phrase)) score += 3.5;
    if (phrase.length >= 5 && s.id.replace(/[-_]/g, " ").includes(phrase)) score += 4;
    if (matched.length >= 2) score += 0.6 * (matched.length - 1);
    // A candidate that matches only one incidental query word should not outrank
    // one that covers most of what the user actually asked.
    const coverage = Math.min(1, primaryMatched / primaryTotal);
    score *= 0.55 + 0.45 * coverage;
    // Naming a file format exactly should win; generic ids like "design" must not.
    if (q.includes(s.id) && /^(xlsx|docx|pptx|xls|doc|ppt|pdf)$/.test(s.id)) score += 12;
    // Bundled translations of the same skill (…-zh, …-de) should not outrank the base.
    if (/-(ar|de|es|zh|zht|ja|fr|pt|ru|ko|it|nl|pl|tr|vi|th|id)$/.test(s.id)) score *= 0.25;
    if (score > 0) scored.push({ ...s, score, matched });
  }
  scored.sort((a, b) => b.score - a.score || a.id.localeCompare(b.id));
  return { rows, results: scored.slice(0, limit) };
}
