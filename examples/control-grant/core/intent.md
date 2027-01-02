# Intent: passing control between sectors

Status: draft. **ILLUSTRATIVE ONLY.** The protocol, sector numbers and limits are invented. They are not based on any real procedure, and no operational data is used.

Standards profile: not chosen yet (section 4).

Assurance level: not assigned.

Protocol design: needed, because CG-01, CG-04 and CG-05 are about all sectors and the network together. It is in `../design`.

## 1. Intent items (the person's own words, verbatim)

**INT-01.** The request:
> "Using a simple example, how would verus, kani, and quint with veil work together? Where might Aeneas slot in?"

**INT-02.** After seeing a sketch of control passing between sectors by numbered grants:
> "Build this entirely"

The protocol itself, and so every requirement below, comes from that sketch, which the agent wrote.

## 2. Requirements

"The network" may lose, delay, reorder or repeat a message, but never makes one up (TCB-04).

### CG-01
Never two controllers. At every moment, at most one sector believes it has control, whatever the sectors do and whatever the network does.
Traces to: INT-02. About all sectors together, so no contract of one function can state it.

Evidence: assumed

### CG-02
Giving control. A sector that has control can give it to another known sector (0 to 7). It stops having control at once, and sends a grant that names the receiver and carries an epoch one higher than the highest it has acted on. The request is refused, and nothing changes, if the sector does not have control, or the receiver is itself or not a known sector.
Traces to: INT-02.

Evidence: proved

### CG-03
Taking control. A sector that receives a grant naming it, with an epoch higher than every epoch it has acted on, has control from then on and remembers that epoch. Any other grant is refused and changes nothing.
Traces to: INT-02.

Evidence: proved

### CG-04
Control is never lost. At every moment, either some sector has control, or a grant has been sent that the sector it names would accept.
Derived: yes. CG-01 alone is met by a system where nobody ever has control.
Traces to: INT-02.

Evidence: assumed

### CG-05
Control comes back. If a grant that can still be acted on is always acted on in the end, then whenever nobody has control, some sector has it again later.
Derived: yes. CG-04 allows a lost grant to leave nobody in control for ever, so the sender must be able to send it again.
Traces to: INT-02.

Evidence: assumed

### CG-06
Starting. A sector starts having acted on no grant, with control only if it is told it is the first controller. A number that is not a known sector is refused.
Derived: yes. Needed so that CG-01 holds at the start.
Traces to: INT-02.

Evidence: proved

### CG-07
Limits. For every input, the proved code returns without overflow or panic. A sector that has acted on the highest epoch, 2^64 - 1, cannot give control away: the request is refused, and it keeps control.
Derived: yes. The design's numbers have no limit of their own; a `u64` has one.
Traces to: INT-02.

Evidence: proved

### CG-08
Messages. Grants travel as the bytes that `control-grant-codec` defines. Bytes of another length, or that are not a grant, are refused and change nothing. A sector can send its last grant again until it has control back.
Derived: yes.
Traces to: INT-02.

Evidence: tested

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| CG-02, CG-03, CG-06, CG-07 | Prove with Verus | Small pure functions over integers |
| CG-01, CG-04 | Labelled assumed here. The `design` gate proves them of the design; `PROOF-0001` carries them to this code (TCB-07) | They are about all sectors and the network. In `../link` they are proved for this code as Aeneas translates it, but open-pdd's gates do not run that proof, so they cannot count it as proved |
| CG-05 | Labelled assumed here. The `design` gate model checks it (TCB-05) | It is about what happens in the end. Checked for 3 sectors and 4 handovers only |
| CG-08 | Trusted shell + tests | Slices and byte handling; the 12-byte format itself is proved in `../codec` |

Assumptions the core relies on: TCB-04 (storage, start-up, no forged messages) and TCB-05 (delivery).

## 4. Open questions

1. Which standards profile should this example follow? Recommended: `generic`. Until it is chosen the gates use `generic` and `trace` warns.
2. Is it right that a sector holding the highest epoch keeps control for ever (CG-07)? Recommended: yes, since 2^64 handovers cannot happen in practice.

## 5. Sign-off

Filled in by people only.

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements (R1) | Requirement owner | _pending_ | |
| Spec review (R2) | Independent reviewer | _pending_ | |
| Trusted register (R3) | Independent reviewer | _pending_ | |
