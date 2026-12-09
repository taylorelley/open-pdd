# Intent: flight plan field validator (example)

Status: example for open-pdd. All data, limits and formats here are **synthetic**. They are loosely modelled on ICAO flight plan fields but are not taken from, and must not be used as, any operational standard.

Assurance level (illustrative): AL4. This is an example only; no safety assessment has been done.

## 1. What the user asked for (in their words)

> "Before a flight plan goes into the system, check the transponder code, the cruising level and the callsign are well formed. Codes are four octal digits. Flag the emergency codes. Levels are F or A and three digits, with sensible limits. Callsigns are short, letters and digits, starting with a letter. People type these by hand, so be forgiving about spaces and lower case, but never let odd characters through."

## 2. Requirements

Each requirement has an ID and one evidence label (`proved`, `tested` or `assumed`), set here and reviewed with the requirement. The spec in `src/spec.rs`, the tests and the generated `receipt.md` cite these IDs, and `open-pdd check` (the `trace` gate) checks the links.

### FPV-01
SSR code. Accept text that is exactly four characters, each `0` to `7`, and give its value as an octal number. Reject anything else.

Evidence: proved

### FPV-02
Emergency codes. Report whether an accepted SSR code is octal 7500, 7600 or 7700, and no other code.

Evidence: proved

### FPV-03
Cruising level. Accept `F` followed by three decimal digits as a flight level from 1 to 600, and `A` followed by three decimal digits as an altitude from 1 to 150 (hundreds of feet). Reject anything else, including other level types such as `S`, `M` or `VFR`.

Evidence: proved

### FPV-03a
Derived requirement: a level of zero (`F000`, `A000`) is rejected. Not stated by the user; added when formalising FPV-03 because a zero level has no sensible meaning here. Derived requirements go back to the safety assessment for review (DO-278A expects this **[verify clause]**).

Evidence: proved

### FPV-04
Aircraft identification. Accept two to seven characters, where the first is a letter `A` to `Z` and every character is a letter `A` to `Z` or a digit. Reject anything else. (Synthetic rule.)

Evidence: proved

### FPV-05
Robustness. For every possible input, the validators never panic, never overflow and never read outside the input.

Evidence: proved

### FPV-06
Typed text. Ignore leading and trailing whitespace, treat lower case letters as upper case, and reject any text containing non-ASCII characters (for example look-alike letters from other alphabets).

Evidence: tested

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| FPV-01 to FPV-05 | Prove with Verus | Pure byte-level logic; fits Verus well. |
| FPV-06 | Trusted shell + tests | Uses Rust string handling (`trim`, Unicode, case folding) that Verus does not model. |

## 4. Open decisions

None for the example. In a real project these would be decision cards answered by the requirement owner before formalising.

## 5. Sign-off

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements | Requirement owner | _pending_ | |
| Spec review (clauses match intent) | Independent reviewer | _pending_ | |
| TCB register (`trusted.md`) | Independent reviewer | _pending_ | |
