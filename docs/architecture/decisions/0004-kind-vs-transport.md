---
title: "ADR-0004: Separate capability kind from transport"
type: adr
status: accepted
---

# ADR-0004: Separate capability kind from transport

- Date: 2026-12-08
- Status: accepted

## Context

The Universal Skill Engine will eventually cover skills, tools, MCP servers,
plugins, and knowledge sources. Treating all of these as one `type` list mixes
what a capability is with how it is delivered.

## Decision Drivers

- Clear catalog schema.
- Different execution models for instructions and callable tools.
- Extensibility without a rewrite.

## Options Considered

### Option A: One `type` list including MCP and Plugin

Benefits: simple at first glance.
Costs: category errors; MCP is a transport, Plugin is packaging.

### Option B: `kind` plus `transport`

Benefits: separates capability semantics from delivery.
Costs: slightly larger manifest.

### Option C: Separate database per capability type

Benefits: no shared schema.
Costs: duplication and no unified search.

## Decision

Use `kind` for `skill`, `tool`, `workflow`, and `knowledge`; use `transport` for
`local`, `git`, `mcp`, `http`, and `plugin`. M0 implements only
`kind=skill, transport=local`.

## Consequences

### Positive

- The catalog can grow without redefining MCP as a capability type.
- Execution logic can branch on `kind`, not on a mixed list.

### Negative / Trade-offs

- The manifest is more explicit.
- Some providers may need both fields to be meaningful.

### Risks and Follow-up

- Do not implement unused kinds until M6.
- Revisit if a real provider cannot be expressed cleanly.

## Related Decisions

- [ADR-0001: Keep the core in Rust](0001-rust-core.md)
- [Universal Skill Engine](../../design/universal-skill-engine.md)
