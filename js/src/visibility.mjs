// Hide/restore the advertised skill catalog by editing frontmatter flags.
import fs from "node:fs";
import path from "node:path";
import { DEFAULT_ROOT } from "./search.mjs";

export const MARKER = "# byeoljari";
export const DEFAULT_CORE = [
  "skill-router",
  "ponytail",
  "karpathy-guidelines",
  "planning-with-files",
  "graphify",
  "agent-browser",
];

export const FLAG = `disable-model-invocation: true  ${MARKER}`;
const OUR_LINE = /^disable-model-invocation:\s*true\s+#\s*(?:byeoljari|skill-router)\s*$/m;
const LEGACY_LINE = /^disable-model-invocation:\s*true\s+#\s*skill-router\s*$/m;

export function skillIds(root = DEFAULT_ROOT) {
  return fs
    .readdirSync(root)
    .filter((d) => fs.existsSync(path.join(root, d, "SKILL.md")))
    .sort();
}

function hide(text) {
  // Migrate flags written by the pre-project prototype.
  if (LEGACY_LINE.test(text)) {
    return text.replace(LEGACY_LINE, FLAG);
  }
  if (OUR_LINE.test(text)) return text;
  const m = text.match(/^(---\r?\n)([\s\S]*?)(\r?\n---)/);
  if (!m) return text;
  // Do not override a skill that already hides itself for another reason.
  if (/^disable-model-invocation:\s*true/m.test(m[2])) return text;
  if (/opencode\/autoinvoke:\s*false/m.test(m[2])) return text;
  return `${m[1]}${FLAG}\n${m[2]}${m[3]}${text.slice(m[0].length)}`;
}

function unhide(text) {
  return text.replace(
    /^disable-model-invocation:\s*true\s+#\s*(?:byeoljari|skill-router)\s*\r?\n/m,
    "",
  );
}

function normalizeCore(core) {
  return new Set(Array.isArray(core) ? core : DEFAULT_CORE);
}

// Pure plan: returns the intended content for every skill. Nothing is written.
export function planVisibility(root = DEFAULT_ROOT, { off = false, core = DEFAULT_CORE } = {}) {
  const keep = normalizeCore(core);
  return skillIds(root).map((id) => {
    const file = path.join(root, id, "SKILL.md");
    const before = fs.readFileSync(file, "utf8");
    const after = off ? unhide(before) : keep.has(id) ? unhide(before) : hide(before);
    return { id, file, before, after, changed: before !== after };
  });
}

export function applyVisibility(root = DEFAULT_ROOT, options = {}) {
  const plan = planVisibility(root, options);
  let changed = 0;
  for (const item of plan) {
    if (!item.changed) continue;
    fs.writeFileSync(item.file, item.after);
    changed++;
  }
  const keep = normalizeCore(options.core);
  const ids = plan.map((p) => p.id);
  return {
    changed,
    total: ids.length,
    core: ids.filter((id) => keep.has(id)),
  };
}

export function visibilityStatus(root = DEFAULT_ROOT, { core = DEFAULT_CORE } = {}) {
  const ids = skillIds(root);
  let marked = 0;
  let nativeHidden = 0;
  let visible = 0;
  for (const id of ids) {
    const txt = fs.readFileSync(path.join(root, id, "SKILL.md"), "utf8");
    if (OUR_LINE.test(txt)) marked++;
    else if (/^disable-model-invocation:\s*true/m.test(txt) || /opencode\/autoinvoke:\s*false/m.test(txt))
      nativeHidden++;
    else visible++;
  }
  const keep = normalizeCore(core);
  return {
    total: ids.length,
    hiddenByRouter: marked,
    nativeHidden,
    core: ids.filter((id) => keep.has(id)),
    visible,
  };
}
