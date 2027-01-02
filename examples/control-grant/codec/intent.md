# Intent: the message bytes of a control grant

Status: draft. **ILLUSTRATIVE ONLY.** The format is invented.

Standards profile: not chosen yet (section 4).

Assurance level: not assigned.

Protocol design: not needed, because this crate only writes and reads bytes. The protocol is designed in `../design` and checked by `../core`.

## 1. Intent items (the person's own words, verbatim)

**INT-01.** The request:
> "Using a simple example, how would verus, kani, and quint with veil work together? Where might Aeneas slot in?"

**INT-02.** After seeing a sketch in which Kani checks the message bytes:
> "Build this entirely"

The format below is the agent's choice.

## 2. Requirements

### GW-01
Layout. A grant is written as 12 bytes: 0x47, version 1, the sector number, the epoch as 8 bytes with the highest first, and a check byte that makes the exclusive or of all 12 bytes zero. Reading those bytes gives the same grant back.
Derived: yes.
Traces to: INT-02.

Evidence: proved

### GW-02
Exact reading. 12 bytes are read as a grant only if they are exactly what writing that grant gives. Every grant's bytes are accepted.
Derived: yes.
Traces to: INT-02.

Evidence: proved

### GW-03
Damage. If any one byte of a written grant is changed in any way, it is refused.
Derived: yes. Damage to two or more bytes may go unnoticed.
Traces to: INT-02.

Evidence: proved

### GW-04
Robustness. Reading any 12 bytes and writing any grant never panics or overflows.
Derived: yes.
Traces to: INT-02.

Evidence: proved

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| GW-01 to GW-04 | Prove with Kani | Fixed-size bit handling with no loops, so the harnesses cover every grant and every 12 bytes with no bound |

## 4. Open questions

1. Which standards profile should this example follow? Recommended: `generic`.

## 5. Sign-off

Filled in by people only.

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements (R1) | Requirement owner | _pending_ | |
| Spec review (R2) | Independent reviewer | _pending_ | |
| Trusted register (R3) | Independent reviewer | _pending_ | |
