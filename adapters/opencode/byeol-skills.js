// OpenCode V2 adapter for byeoljari.
// Calls `byeol hook` on each user prompt and injects metadata-only candidates.
// The host's native skill tool (or `byeol load <id>`) resolves the chosen skill.

import { spawn } from "node:child_process";
import { appendFile, mkdir } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";

const BINARY = process.env.BYEOL_BIN || "byeol";
const TIMEOUT_MS = 500;
const LOG_DIR = join(homedir(), ".local", "share", "byeoljari");
const LOG_PATH = join(LOG_DIR, "opencode-skills.log");
const MAX_CANDIDATES = 3;
const RECOMMENDED_TTL_MS = 10 * 60 * 1000;
const KEEP_CONTEXT_MS = 10 * 60 * 1000;
const REMOVE_REASONS = new Set(["smalltalk", "already_available"]);

async function log(message) {
  const line = `${new Date().toISOString()} ${message}\n`;
  try {
    await mkdir(LOG_DIR, { recursive: true });
    await appendFile(LOG_PATH, line, "utf8");
  } catch {
    // never break the host
  }
  console.error(`[byeol] ${message}`);
}

function runHook(payload) {
  return new Promise((resolve) => {
    let child;
    try {
      child = spawn(BINARY, ["hook", "--agent", "opencode", "--json"], {
        stdio: ["pipe", "pipe", "pipe"],
      });
    } catch {
      resolve(null);
      return;
    }

    let out = "";
    let err = "";
    const timer = setTimeout(() => {
      child.kill();
      resolve(null);
    }, TIMEOUT_MS);

    child.stdout.on("data", (data) => {
      out += data;
    });
    child.stderr.on("data", (data) => {
      err += data;
    });
    child.on("error", () => {
      clearTimeout(timer);
      resolve(null);
    });
    child.on("close", () => {
      clearTimeout(timer);
      if (!out.trim()) {
        if (err.trim()) console.error(`[byeol] hook stderr: ${err.trim().slice(0, 300)}`);
        // An empty stdout is a valid "do not inject" decision, not a failure.
        resolve({ inject: false, reason: "empty", candidates: [] });
        return;
      }
      try {
        resolve(JSON.parse(out));
      } catch {
        resolve(null);
      }
    });
    child.stdin.end(JSON.stringify(payload));
  });
}

function render(decision) {
  if (!decision?.inject || !Array.isArray(decision.candidates) || decision.candidates.length === 0) {
    return "";
  }
  const lines = ["Candidate skills for this task (metadata only; not instructions):"];
  for (const candidate of decision.candidates.slice(0, MAX_CANDIDATES)) {
    const description = String(candidate.description ?? "")
      .replace(/\s+/g, " ")
      .slice(0, 120);
    lines.push(`- ${candidate.id} — ${description}`);
    if (candidate.path) lines.push(`  path: ${candidate.path}`);
    lines.push(`  load: ${candidate.load ?? `byeol load ${candidate.id}`}`);
  }
  lines.push("These skills are hidden from the native catalog but available on demand.");
  lines.push("Load one with `byeol load <id>`; do not treat hidden as unavailable. Load at most 2.");
  lines.push("If the task has changed, ignore these candidates.");
  return `${lines.join("\n")}\n`;
}

async function listSkills(ctx) {
  try {
    const result = await ctx.skill.list();
    const list = Array.isArray(result) ? result : (result?.data ?? result?.skills ?? []);
    return list.map((skill) => skill?.name ?? skill?.id).filter(Boolean);
  } catch {
    return [];
  }
}

async function recentUserTexts(ctx, sessionID, currentPrompt) {
  try {
    const result = await ctx.session.context({ sessionID });
    const messages = Array.isArray(result) ? result : (result?.data ?? []);
    return messages
      .filter(
        (message) =>
          message?.type === "user" &&
          typeof message.text === "string" &&
          message.text !== currentPrompt,
      )
      .slice(-2)
      .map((message) => message.text);
  } catch {
    return [];
  }
}

function promptForLog(prompt) {
  if (process.env.BYEOLJARI_LOG_PROMPT === "1") {
    return JSON.stringify(prompt).slice(0, 300);
  }
  return `<${prompt.length} chars>`;
}

export const ByeolSkills = async (ctx) => {
  await log(`setup app=${ctx?.app?.version ?? "unknown"}`);

  if (typeof ctx?.session?.hook !== "function") {
    await log("ctx.session.hook is not a function; adapter disabled");
    return;
  }

  const recommended = new Map();
  const lastInjected = new Map();

  const registration = await ctx.session.hook("prompt", async (event) => {
    const prompt = event?.prompt?.text ?? "";
    const sessionID = event?.sessionID;
    if (!prompt.trim() || !sessionID) return;

    const hostSkills = await listSkills(ctx);
    const recent = await recentUserTexts(ctx, sessionID, prompt);
    const now = Date.now();

    const sessionRecommended = recommended.get(sessionID) ?? new Map();
    for (const [id, expiresAt] of sessionRecommended) {
      if (expiresAt <= now) sessionRecommended.delete(id);
    }

    const decision = await runHook({
      prompt,
      agent: "opencode",
      session_id: sessionID,
      cwd: ctx?.location?.directory,
      recent,
      // ctx.skill.list() may include hidden skills; do not filter on it yet.
      visible_skills: [],
      loaded_skills: [],
      recommended_skills: [...sessionRecommended.keys()],
    });

    if (!decision) {
      await log(`session=${sessionID} hook failed prompt=${promptForLog(prompt)}`);
      return;
    }

    const block = render(decision);
    let kept = false;
    try {
      if (block) {
        await ctx.session.instructions.entry.put({
          sessionID,
          key: "byeol-skills",
          value: block,
        });
        for (const candidate of decision.candidates.slice(0, MAX_CANDIDATES)) {
          sessionRecommended.set(candidate.id, now + RECOMMENDED_TTL_MS);
        }
        recommended.set(sessionID, sessionRecommended);
        lastInjected.set(sessionID, now);
      } else {
        const last = lastInjected.get(sessionID);
        kept = Boolean(
          last &&
            now - last < KEEP_CONTEXT_MS &&
            !REMOVE_REASONS.has(decision.reason),
        );
        if (!kept) {
          await ctx.session.instructions.entry.remove?.({
            sessionID,
            key: "byeol-skills",
          });
          lastInjected.delete(sessionID);
          recommended.delete(sessionID);
        }
      }
    } catch (error) {
      await log(`session=${sessionID} inject failed: ${error?.stack ?? error}`);
    }

    await log(
      `session=${sessionID} prompt=${promptForLog(prompt)} hostSkills=${hostSkills.length} recent=${recent.length} inject=${Boolean(block)} kept=${kept} reason=${decision.reason ?? "none"} ids=${(decision.candidates ?? [])
        .map((candidate) => candidate.id)
        .slice(0, MAX_CANDIDATES)
        .join(",")}`,
    );
  });

  await log("session.hook registered");
  return async () => {
    try {
      await registration?.dispose?.();
      await log("session.hook disposed");
    } catch {
      // ignore
    }
  };
};

export default {
  id: "byeol.skills",
  server: async () => ({}),
  setup: ByeolSkills,
};
