#!/usr/bin/env node
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { search, DEFAULT_ROOT } from "../src/search.mjs";
import {
  applyVisibility,
  visibilityStatus,
  DEFAULT_CORE,
} from "../src/visibility.mjs";
import { runEval } from "../src/eval.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const pkg = JSON.parse(fs.readFileSync(path.join(here, "..", "package.json"), "utf8"));

function flag(args, name, fallback) {
  const i = args.indexOf(name);
  return i !== -1 ? args[i + 1] : fallback;
}
function has(args, name) {
  return args.includes(name);
}
function optionValue(args, name) {
  const i = args.indexOf(name);
  if (i === -1) return undefined;
  return args[i + 1];
}

const [command = "help", ...rest] = process.argv.slice(2);

if (command === "version" || has(rest, "--version") || command === "-v") {
  console.log(pkg.version);
  process.exit(0);
}

if (command === "help" || command === "--help" || command === "-h") {
  console.log(`byeoljari ${pkg.version} - find the right skill for the task

usage:
  byeol find "<task>" [--limit 5] [--json] [--all]
  byeol hide [--core "a,b,c"]
  byeol show
  byeol status [--core "a,b,c"]
  byeol eval [--verbose] [--json]
  byeol version

library: ${DEFAULT_ROOT}`);
  process.exit(0);
}

if (command === "find" || command === "f") {
  const limitFlag = optionValue(rest, "--limit");
  const limit = limitFlag ? Number(limitFlag) || 5 : 5;
  const showAll = has(rest, "--all");
  const json = has(rest, "--json");
  const query = rest
    .filter((a, i) => !a.startsWith("--") && !(limitFlag && i > 0 && rest[i - 1] === "--limit"))
    .join(" ")
    .trim();

  if (!query) {
    console.error('byeol find: missing query, e.g. byeol find "fix a flaky test"');
    process.exit(2);
  }

  const { rows, results } = search(query, { limit: showAll ? 1000 : limit });

  if (json) {
    console.log(
      JSON.stringify(
        {
          query,
          root: DEFAULT_ROOT,
          totalSkills: rows.length,
          hidden: rows.filter((r) => r.hidden).length,
          results: results.map((r) => ({
            id: r.id,
            name: r.name,
            score: Number(r.score.toFixed(2)),
            matched: [...new Set(r.matched)].slice(0, 8),
            description: r.description.slice(0, 160),
            hidden: r.hidden,
          })),
        },
        null,
        2,
      ),
    );
    process.exit(0);
  }

  console.log(`query: ${query}`);
  console.log(
    `library: ${rows.length} skills (${rows.filter((r) => r.hidden).length} hidden, ${rows.filter((r) => !r.hidden).length} visible)`,
  );
  console.log("");
  if (results.length === 0) {
    console.log("no match. Proceed without a skill.");
    process.exit(0);
  }
  results.forEach((r, i) => {
    console.log(`${i + 1}. ${r.id}  (score ${r.score.toFixed(1)}${r.hidden ? ", hidden" : ""})`);
    console.log(`   ${r.description.replace(/\s+/g, " ").slice(0, 120)}`);
    console.log(`   matched: ${[...new Set(r.matched)].slice(0, 8).join(", ")}`);
  });
  process.exit(0);
}

if (command === "hide") {
  const coreFlag = optionValue(rest, "--core");
  const result = applyVisibility(DEFAULT_ROOT, {
    core: coreFlag ? coreFlag.split(",").map((s) => s.trim()).filter(Boolean) : DEFAULT_CORE,
  });
  console.log(`hidden ${result.total - result.core.length} of ${result.total} skills.`);
  console.log(`visible core: ${result.core.join(", ")}`);
  process.exit(0);
}

if (command === "show" || command === "off") {
  const result = applyVisibility(DEFAULT_ROOT, { off: true });
  console.log(`restored ${result.changed} skill(s). The full catalog is advertised again.`);
  process.exit(0);
}

if (command === "status") {
  const coreFlag = optionValue(rest, "--core");
  const status = visibilityStatus(DEFAULT_ROOT, {
    core: coreFlag ? coreFlag.split(",").map((s) => s.trim()).filter(Boolean) : DEFAULT_CORE,
  });
  console.log(`skills: ${status.total}`);
  console.log(`hidden by byeoljari: ${status.hiddenByRouter}`);
  console.log(`hidden by the skill itself: ${status.nativeHidden}`);
  console.log(`core (visible): ${status.core.join(", ")}`);
  console.log(`visible now: ${status.visible}`);
  process.exit(0);
}

if (command === "eval") {
  const casesPath = path.join(here, "..", "eval", "cases.json");
  const cases = JSON.parse(fs.readFileSync(casesPath, "utf8"));
  const limitFlag = optionValue(rest, "--limit");
  const result = runEval(cases, { limit: limitFlag ? Number(limitFlag) || 5 : 5 });
  const pct = (n) => `${((n / result.total) * 100).toFixed(1)}%`;

  if (has(rest, "--json")) {
    console.log(JSON.stringify(result, null, 2));
    process.exit(0);
  }
  if (has(rest, "--verbose")) {
    for (const r of result.rows) {
      console.log(`${r.r5 ? "✓" : "✗"} ${r.query}`);
      console.log(`   got: ${r.got.join(", ") || "-"}`);
      console.log(`   expected any: ${r.expect.join(", ")}`);
    }
    console.log("");
  }
  console.log(`cases: ${result.total}`);
  console.log(`precision@1: ${result.p1}/${result.total} (${pct(result.p1)})`);
  console.log(`recall@3:    ${result.r3}/${result.total} (${pct(result.r3)})`);
  console.log(`recall@5:    ${result.r5}/${result.total} (${pct(result.r5)})`);
  process.exit(0);
}

console.error(`byeol: unknown command "${command}". Run "byeol help".`);
process.exit(2);
