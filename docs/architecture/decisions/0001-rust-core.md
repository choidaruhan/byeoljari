---
title: "ADR-0001: Keep the core in Rust"
type: adr
status: accepted
---

# ADR-0001: Keep the core in Rust

- Date: 2026-12-08
- Status: accepted

## Context

The repository contains a frozen JavaScript reference port (`js/`, v0.1.0) and
a canonical Rust CLI. The next milestone adds prompt hooks and host adapters.
OpenCode requires a JS/TS plugin; Claude Code uses a shell hook.

## Decision Drivers

- Search latency and predictable startup.
- Existing Rust tests, eval sets, and release binary.
- Minimal runtime dependencies.
- Host-required adapter languages.

## Options Considered

### Option A: Rewrite the engine in TypeScript

Benefits: one language for engine and adapters.
Costs: rewrite risk, slower startup, loss of existing Rust assets.

### Option B: Rust core plus thin host adapters

Benefits: keeps performance and eval assets; adapters stay small.
Costs: two languages; adapter maintenance.

### Option C: Maintain both Rust and JS engines

Benefits: users can choose.
Costs: two sources of truth; double maintenance.

## Decision

Keep the search, ranking, CLI, and gate in Rust. Use JS only where a host
requires it (OpenCode plugin) and shell where it is simpler (Claude Code). The
frozen JS reference port is not a second engine.

## Consequences

### Positive

- Search remains a native binary with no runtime dependencies.
- Existing tests and eval sets stay authoritative.
- Adapters can be replaced without touching the engine.

### Negative / Trade-offs

- Adapter behavior must be tested separately per host.
- The Rust core must expose a stable JSON contract.

### Risks and Follow-up

- Keep adapter shims small and stateless.
- Revisit only if a host cannot call the CLI at all.

## Related Decisions

- [ADR-0002: Local-first M0](0002-local-first-m0.md)
- [Architecture overview](../overview.md)
