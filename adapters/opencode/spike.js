// Throwaway OpenCode V2 spike for byeoljari.
// Goal: verify session.hook("prompt") + instructions.entry on the installed version.
// Remove this plugin after the spike.

import { appendFile, mkdir } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";

const LOG_DIR = join(homedir(), ".local", "share", "byeoljari");
const LOG_PATH = join(LOG_DIR, "opencode-spike.log");

async function log(message) {
  const line = `${new Date().toISOString()} ${message}\n`;
  try {
    await mkdir(LOG_DIR, { recursive: true });
    await appendFile(LOG_PATH, line, "utf8");
  } catch {
    // The spike must never break the host.
  }
  console.error(`[byeol-spike] ${message}`);
}

export const ByeolSkillsSpike = async (ctx) => {
  await log(`setup app=${ctx?.app?.version ?? "unknown"}`);

  if (typeof ctx?.session?.hook !== "function") {
    await log("ctx.session.hook is not a function");
    return;
  }

  try {
    const registration = await ctx.session.hook("prompt", async (event) => {
      const prompt = event?.prompt?.text ?? "";
      const sessionID = event?.sessionID;
      const keys = event ? Object.keys(event).join(",") : "no-event";
      await log(
        `prompt session=${sessionID ?? "none"} keys=${keys} text=${JSON.stringify(prompt).slice(0, 300)}`,
      );

      if (!sessionID) {
        await log("no sessionID; skipping instructions.entry");
        return;
      }

      try {
        await ctx.session.instructions.entry.put({
          sessionID,
          key: "byeol-spike",
          value: "BYEOL_SPIKE_OK",
        });
        await log("instructions.entry.put ok");
      } catch (error) {
        await log(`instructions.entry.put failed: ${error?.stack ?? error}`);
      }
    });

    await log("session.hook registered");
    return async () => {
      try {
        await registration?.dispose?.();
        await log("session.hook disposed");
      } catch {
        // ignore cleanup errors
      }
    };
  } catch (error) {
    await log(`session.hook failed: ${error?.stack ?? error}`);
  }
};

export default {
  id: "byeol.skills.spike",
  server: async () => ({}),
  setup: ByeolSkillsSpike,
};
