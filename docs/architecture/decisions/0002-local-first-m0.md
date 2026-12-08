---
title: "ADR-0002: Local-first M0, remote as background sync"
type: adr
status: accepted
---

# ADR-0002: Local-first M0, remote as background sync

- Date: 2026-12-08
- Status: accepted

## Context

Remote skill discovery is attractive, but task-time network calls add latency,
rate limits, and trust problems. The project needs to prove the invisible
recommendation experience before adding a registry.

## Decision Drivers

- Hook latency under 100ms.
- Offline behavior.
- Reproducibility and trust boundaries.
- M0 scope of 1–2 weeks.

## Options Considered

### Option A: Search remote sources at task time

Benefits: freshest catalog.
Costs: latency, rate limits, network failures, trust decisions on the hot path.

### Option B: Local catalog; background remote sync later

Benefits: fast, offline, deterministic; trust can be handled separately.
Costs: new remote skills are not immediately searchable.

### Option C: Local-only forever

Benefits: simplest.
Costs: no access to the wider ecosystem.

## Decision

M0 searches only the local catalog. Remote discovery becomes a background sync
in M2, writing candidates into the local catalog. Task-time search never waits
on the network.

## Consequences

### Positive

- Hook performance is independent of network conditions.
- Remote failures cannot break a session.
- Installation and execution remain explicit decisions.

### Negative / Trade-offs

- A newly published skill requires a sync before it can be recommended.
- The local catalog needs freshness metadata later.

### Risks and Follow-up

- Add provenance and an allowlist before enabling remote sync.
- Measure cache staleness and sync cost in M2.

## Related Decisions

- [ADR-0001: Keep the core in Rust](0001-rust-core.md)
- [Roadmap](../../project/roadmap.md)
