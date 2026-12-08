---
title: "ADR-0003: Recommend metadata, do not auto-load"
type: adr
status: accepted
---

# ADR-0003: Recommend metadata, do not auto-load

- Date: 2026-12-08
- Status: accepted

## Context

The system could load the top skill automatically, or inject metadata and let
the model decide. Auto-load is more invisible but creates conflict, trust, and
context-budget risks.

## Decision Drivers

- Prompt token cost.
- Multi-skill conflict risk.
- Security boundary around skill bodies and scripts.
- A usable adoption signal.

## Options Considered

### Option A: Auto-load the top candidate

Benefits: least user/model effort.
Costs: conflicts, forced context, harder trust boundary, no clear adoption
signal.

### Option B: Inject metadata; model loads

Benefits: model judgment, lower risk, natural adoption signal.
Costs: the model may ignore the recommendation.

### Option C: Ask the user every time

Benefits: maximum control.
Costs: breaks the invisible experience.

## Decision

M0 injects up to three candidates as metadata only: `id`, one-line description,
`path`, and `byeol load <id>`. The model decides whether to load. Auto-load is
deferred until trusted skills and outcome data justify it.

## Consequences

### Positive

- A wrong recommendation costs a small metadata block, not a forced body.
- The model can resolve the skill through the host or the CLI.
- `load` becomes a natural adoption signal.

### Negative / Trade-offs

- Recommendations can be ignored.
- The experience is less automatic than auto-load.

### Risks and Follow-up

- Measure recommendation-to-load rate before considering auto-load.
- Revisit with an opt-in trusted subset in M4.

## Related Decisions

- [ADR-0002: Local-first M0](0002-local-first-m0.md)
- [M0 plan](../../plans/m0-invisible-router/README.md)
