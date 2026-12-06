# Evaluation labels

`expect` is a set of **acceptable** skills, not one unique answer. A router can
score a skill that genuinely covers the task even if it differs from the first
choice the labels were written with.

Labels are only broadened after a blind end-to-end run, and only when the chosen
skill's description actually covers the task. The strict number (before any
broadening) is reported alongside the current one.

| Query | Added | Why it is acceptable |
| --- | --- | --- |
| dark mode colors wrong theme contrast | `ui-styling` | Covers themes, colors, and design tokens. |
| card spacing alignment layout | `design-system` | Spacing scale and component layout tokens. |
| checkout flow end to end browser test | `browser-testing-with-devtools` | Tests real browser flows via DevTools. |
| mobile viewport browser test | `browser-testing-with-devtools` | Same, with viewport control. |
| prompt injection security review | `security-and-hardening` | Input handling and OWASP-style hardening. |

Deliberately **not** broadened:

- `rollback production deploy after release problem` → AI chose `deploy-to-vercel`,
  which deploys rather than rolls back. A real error, kept.
- `differential gene expression analysis` → `bulk-rnaseq` quantifies counts but
  does not test differential expression. Kept as a retrieval miss.
- `smooth scroll animation motion` → the candidate list did not contain an
  animation-building skill; adding `improve-animations` would hide that gap.
