# OpenCode adapter

Calls `byeol hook` on every user prompt and injects up to three **metadata-only**
candidate skills into the session instructions. The model decides whether to
load one with `byeol load <id>` or the host's native skill tool.

The V2 hook path is verified on OpenCode 2.4.5:

- `ctx.session.hook("prompt", handler)`
- `event.prompt.text`, `event.sessionID`
- `ctx.session.instructions.entry.put(...)`

## Requirements

- `byeol` on `PATH`, or set `BYEOL_BIN=/absolute/path/to/byeol`.
- Skills installed under a root `byeol` discovers (for example `~/.agents/skills`).
- `byeol hide` applied once, so non-core skills stay out of the always-on catalog.

## Install

```bash
mkdir -p ~/.config/opencode/plugins
ln -sf "$PWD/adapters/opencode/byeol-skills.js" ~/.config/opencode/plugins/byeol-skills.js
```

OpenCode reloads plugins on save. If it does not pick it up, run `/reload` or
restart the app.

## What it does

On each prompt:

1. Calls `byeol hook --agent opencode --json` with the prompt and recent context.
2. If the gate injects, writes a `byeol-skills` context entry with `id`, one-line
   description, `path`, and `byeol load <id>`.
3. If the gate skips, keeps the previous entry for up to 10 minutes unless the
   prompt is smalltalk or the skill is already visible/loaded.
4. Remembers recently recommended IDs per session for 10 minutes to avoid
   repeating the same candidates.

It never injects a skill body and never auto-loads a skill. Hidden skills are
still available on demand; the block says so explicitly so the model does not
treat them as inactive.

## Test

In an OpenCode session:

1. `안녕?` → no `byeol-skills` context.
2. `보안 취약점 감사해줘` → candidates such as `security-audit`.
3. `이 프로젝트 구조를 분석해줘` → a codebase/architecture candidate if the gate is confident.

Logs:

```bash
tail -50 ~/.local/share/byeoljari/opencode-skills.log
```

Expected fields: `visible`, `recent`, `inject`, `reason`, `ids`.

## Debug

- `BYEOLJARI_LOG_PROMPT=1` includes a truncated prompt in the adapter log.
- `BYEOL_BIN=/path/to/byeol` overrides the binary.
- Hook errors/timeouts fail closed: no context is injected.

## Spike

`spike.js` is the original throwaway check for the V2 hook API. Remove its symlink
after verifying the full adapter:

```bash
rm ~/.config/opencode/plugins/byeol-skills-spike.js
```

## Remove

```bash
rm ~/.config/opencode/plugins/byeol-skills.js
```
