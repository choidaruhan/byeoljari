import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  planVisibility,
  applyVisibility,
  visibilityStatus,
} from "../src/visibility.mjs";

function makeRoot() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "byeoljari-"));
  const write = (id, extra = "") => {
    fs.mkdirSync(path.join(root, id), { recursive: true });
    fs.writeFileSync(
      path.join(root, id, "SKILL.md"),
      `---\nname: ${id}\ndescription: ${id} skill\n${extra}---\n\n# ${id}\n`,
    );
  };
  write("core-skill");
  write("other-skill");
  write("native-hidden", "disable-model-invocation: true\n");
  return root;
}

test("plan keeps core visible and hides the rest", () => {
  const root = makeRoot();
  const plan = planVisibility(root, { core: ["core-skill"] });
  const byId = Object.fromEntries(plan.map((p) => [p.id, p]));

  assert.equal(byId["core-skill"].changed, false);
  assert.equal(byId["other-skill"].changed, true);
  assert.match(byId["other-skill"].after, /disable-model-invocation: true/);
  // A skill that already hid itself for its own reason is left alone.
  assert.equal(byId["native-hidden"].changed, false);
  fs.rmSync(root, { recursive: true, force: true });
});

test("apply then show restores the original text", () => {  const root = makeRoot();
  const original = fs.readFileSync(path.join(root, "other-skill", "SKILL.md"), "utf8");

  applyVisibility(root, { core: ["core-skill"] });
  assert.match(
    fs.readFileSync(path.join(root, "other-skill", "SKILL.md"), "utf8"),
    /byeoljari/,
  );

  const status = visibilityStatus(root, { core: ["core-skill"] });
  assert.equal(status.hiddenByRouter, 1);
  assert.equal(status.nativeHidden, 1);
  assert.equal(status.visible, 1);

  applyVisibility(root, { off: true });
  assert.equal(
    fs.readFileSync(path.join(root, "other-skill", "SKILL.md"), "utf8"),
    original,
  );
  fs.rmSync(root, { recursive: true, force: true });
});

test("legacy prototype markers are migrated to the new marker", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "byeoljari-"));
  fs.mkdirSync(path.join(root, "legacy"), { recursive: true });
  fs.writeFileSync(
    path.join(root, "legacy", "SKILL.md"),
    "---\nname: legacy\ndescription: legacy\ndisable-model-invocation: true  # skill-router\n---\n\n# legacy\n",
  );

  applyVisibility(root, { core: [] });
  const text = fs.readFileSync(path.join(root, "legacy", "SKILL.md"), "utf8");
  assert.match(text, /# byeoljari/);
  assert.doesNotMatch(text, /# skill-router/);

  applyVisibility(root, { off: true });
  assert.doesNotMatch(
    fs.readFileSync(path.join(root, "legacy", "SKILL.md"), "utf8"),
    /disable-model-invocation/,
  );
  fs.rmSync(root, { recursive: true, force: true });
});
