---
title: "M0 Task 4: OpenCode adapter"
type: plan
status: approved
updated: 2026-12-08
---

> Part of [M0 Invisible Router](./README.md).

# Task 4: OpenCode V2 adapter (thin JS shim)

> **Implementation note (2026-12-08):** the V2 hook was verified on OpenCode
> 2.4.5 (`setup app=2.4.5`, `session.hook registered`). The full adapter is
> installed; the timeout was raised to 500ms for cold start.

**Files:**
- Create: `adapters/opencode/byeol-skills.js`
- Create: `adapters/opencode/README.md`

**Interfaces:**
- OpenCode plugin `setup(ctx)`에서 `ctx.session.hook("prompt", handler)` 등록.
- handler는 `event.prompt.text`를 `byeol hook --agent opencode`에 stdin으로 전달.
- 출력이 비어 있지 않으면 `ctx.session.instructions.entry.put({ sessionID, key: "byeol-skills", value })`.
- 500ms timeout. 실패/타임아웃 시 아무것도 하지 않는다.

- [ ] **Step 1: OpenCode 2.4.5에서 hook shape 확인 (spike)**

최소 플러그인으로 `event.prompt.text`와 `event.sessionID`가 실제로 오는지 로그를 찍어 확인한다. V2 `setup(ctx)` + `ctx.session.hook("prompt")`가 동작하지 않으면, V1 `chat.message` hook으로 폴백한다. **이 확인 전에는 본 구현을 진행하지 않는다.**

- [ ] **Step 2: shim 구현**

```js
// adapters/opencode/byeol-skills.js
import { spawn } from "node:child_process";

function runHook(prompt) {
  return new Promise((resolve) => {
    const child = spawn("byeol", ["hook", "--agent", "opencode"], {
      stdio: ["pipe", "pipe", "ignore"],
    });
    let out = "";
    const timer = setTimeout(() => { child.kill(); resolve(""); }, 250);
    child.stdout.on("data", (d) => { out += d; });
    child.on("error", () => { clearTimeout(timer); resolve(""); });
    child.on("close", () => { clearTimeout(timer); resolve(out.trim()); });
    child.stdin.end(JSON.stringify({ prompt }));
  });
}

export const ByeolSkillsPlugin = async (ctx) => {
  await ctx.session.hook("prompt", async (event) => {
    const text = event?.prompt?.text ?? "";
    if (!text.trim() || !event?.sessionID) return;
    const block = await runHook(text);
    if (!block) return;
    await ctx.session.instructions.entry.put({
      sessionID: event.sessionID,
      key: "byeol-skills",
      value: block,
    });
  });
};

export default { id: "byeol.skills", setup: ByeolSkillsPlugin };
```

> 실제 export shape는 Step 1에서 확인한 API에 맞춘다. 위 코드는 목표 형태다.

- [ ] **Step 3: 설치 문서 작성**

`adapters/opencode/README.md`:
- `~/.config/opencode/plugins/byeol-skills.js`에 복사 또는 symlink
- OpenCode 재시작 없이 config reload
- `byeol`이 PATH에 있어야 함
- 문제 시 `BYEOLJARI_NO_LOG=1`로 로그 끄고 확인

- [ ] **Step 4: 수동 E2E**

OpenCode 세션에서:
1. "안녕?" → `byeol-skills` 컨텍스트가 없어야 함.
2. "보안 취약점 감사해줘" → 후보 블록이 붙어야 함.
3. "이 코드 리뷰해줘" → `code-review` 후보가 붙어야 함.

- [ ] **Step 5: Commit**

```bash
git add adapters/opencode
git commit -m "feat(adapter): add OpenCode prompt hook for byeol recommendations"
```

---

