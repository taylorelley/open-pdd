# Intent: transition level calculator (example)

Status: draft for review R1. Example for open-pdd. The rule, limits and formats here are **synthetic** (the request says so: "a made-up rule for an example, not an operational procedure"). They must not be used as, or mistaken for, an operational procedure.

Assurance level: not assigned. This is an example only; no safety assessment has been done. The applicant's safety assessment sets the assurance level; open-pdd does not.

## 1. Intent items (the person's own words, verbatim)

**INT-01.** The request:
> "I need a function that works out the transition level for an aerodrome. Inputs are the QNH in whole hectopascals and the transition altitude in feet. Use the simple rule that each hectopascal below 1013 raises the pressure altitude by 30 feet, and each hectopascal above 1013 lowers it by 30 feet. The transition level is the lowest flight level, in steps of 5 (FL50, FL55, FL60 and so on), that gives at least 1000 feet above the transition altitude once corrected for pressure. QNH comes in as typed text from a form, so be forgiving about spaces but reject anything that is not a number. Reject QNH outside a sensible range. This is a made-up rule for an example, not an operational procedure."

The person's full reply to the clarifying questions was:
> "Answers: 1. Use 950 to 1050 hPa inclusive. 2 to 6: yes, as you recommend. Please draft the requirements now."

Each answer is recorded below with the question that prompted it. Where the answer was "yes, as you recommend", the recommendation the person accepted is quoted so the item can be read on its own.

**INT-02.** Question 1, QNH range: "What is the 'sensible range'? Recommended: accept 900 to 1060 hPa inclusive; reject anything outside."
Answer:
> "1. Use 950 to 1050 hPa inclusive."

**INT-03.** Question 2, transition altitude input: "Is the transition altitude already a whole number (not typed text), and what range is valid?"
Answer:
> "2 to 6: yes, as you recommend."

Recommendation accepted: "a whole number of feet, accepted from 1000 to 20000 ft inclusive; reject anything outside. No requirement that it be a multiple of 1000 ft."

**INT-04.** Question 3, the correction formula.
Answer:
> "2 to 6: yes, as you recommend."

Recommendation accepted: "flight level FLn is at pressure altitude n x 100 ft, and its altitude on QNH is n x 100 - (1013 - QNH) x 30 ft. The transition level is the lowest FLn, n a multiple of 5, with n x 100 - (1013 - QNH) x 30 >= transition altitude + 1000 ft. So a low QNH gives a higher transition level. Exactly 1000 ft counts as enough."

**INT-05.** Question 4, lower and upper bounds on the answer: "Is FL50 a floor (never return below FL50), or just an example of the steps?"
Answer:
> "2 to 6: yes, as you recommend."

Recommendation accepted: "just an example; no floor or cap beyond what the rule gives over the accepted input ranges." (The recommendation gave the resulting span as roughly FL10 to FL245 for the QNH range then proposed. With the 950 to 1050 hPa range in INT-02 the span is FL10 to FL230; see TLC-05.)

**INT-06.** Question 5, what "forgiving about spaces" covers.
Answer:
> "2 to 6: yes, as you recommend."

Recommendation accepted: "ignore leading and trailing spaces and tabs only. Reject empty or all-space text, spaces inside the number ("10 13"), signs ("+1013", "-5"), decimal points ("1013.0"), units ("1013hPa"), and any non-ASCII character, including non-ASCII digits. Leading zeros are allowed ("0998" is 998). Reject more than 4 digits."

**INT-07.** Question 6, how rejection is reported.
Answer:
> "2 to 6: yes, as you recommend."

Recommendation accepted: "a result that is either the transition level or one of three distinct errors: QNH not a number, QNH out of range, transition altitude out of range. If both inputs are bad, report the QNH error."

## 2. Requirements

Each requirement has an ID and one evidence label. Spec clauses, tests and the receipt cite these IDs, and the `trace` gate checks the links.

Terms used below:
- **QNH text**: the QNH as a sequence of characters typed into a form.
- **Padding**: the ASCII space (U+0020) and ASCII horizontal tab (U+0009) characters, and no others.
- **Digit**: an ASCII decimal digit `0` to `9` (U+0030 to U+0039), and no others.
- **TA**: the transition altitude, a whole number of feet.
- **Transition level**: the flight level number n (hundreds of feet of pressure altitude), so FL75 is returned as 75.

### TLC-01
QNH text, well formed. When the QNH text, after removing all padding at its start and its end, consists of 1 to 4 digits and nothing else, the QNH value is that sequence of digits read as a base-10 whole number of hectopascals. Leading zeros are allowed and do not change the value (`0998` gives 998 hPa; `  1013\t` gives 1013 hPa).
Traces to: INT-01, INT-06.

Evidence: proved

### TLC-02
QNH text, malformed. When the QNH text is not well formed under TLC-01, the result is the error **QNH not a number**. This includes, and is not limited to:
- empty text, or text made only of padding;
- padding between digits (`10 13`);
- a sign (`+1013`, `-5`);
- a decimal point or comma (`1013.0`, `1013,0`);
- letters or units (`1013hPa`, `Q1013`);
- 5 or more digits (`01013`, `10130`);
- any character other than digits and padding, including other whitespace (newline, carriage return, non-breaking space) and any non-ASCII character, including non-ASCII digits (for example full-width `１０１３`).
Traces to: INT-01, INT-06.

Evidence: proved

### TLC-03
QNH range. When the QNH text is well formed under TLC-01 and its value is below 950 hPa or above 1050 hPa, the result is the error **QNH out of range**. Values from 950 to 1050 hPa inclusive are in range (949 and 1051 are rejected; 950 and 1050 are accepted).
Traces to: INT-01, INT-02.

Evidence: proved

### TLC-04
Transition altitude range. The TA is supplied as a whole number of feet, not as text. When the TA is below 1000 ft or above 20000 ft, the result is the error **transition altitude out of range**. This includes zero and negative values, and any value the input type can hold. Values from 1000 to 20000 ft inclusive are in range, whether or not they are a multiple of 1000 ft (999 and 20001 are rejected; 1000, 4500 and 20000 are accepted).
Traces to: INT-01, INT-03.

Evidence: proved

### TLC-05
Transition level. When the QNH is in range (TLC-01, TLC-03) and the TA is in range (TLC-04), the result is the transition level n, where n is the smallest whole number that:
- is a multiple of 5; and
- satisfies n x 100 - (1013 - QNH) x 30 >= TA + 1000, with all quantities in feet and QNH in hectopascals.

Equality counts as enough (exactly 1000 ft above the TA). No floor or cap is applied beyond this rule; over the accepted input ranges the result is from 10 to 230 inclusive. Synthetic worked examples:

| QNH (hPa) | TA (ft) | Required n x 100 (ft) | Transition level |
|---|---|---|---|
| 1013 | 3000 | at least 4000 | 40 |
| 1013 | 3500 | at least 4500 (exact) | 45 |
| 1000 | 3000 | at least 4390 | 45 |
| 1030 | 5000 | at least 5490 | 55 |
| 1050 | 1000 | at least 890 | 10 |
| 950 | 20000 | at least 22890 | 230 |

Traces to: INT-01, INT-04, INT-05.

Evidence: proved

### TLC-06
Error precedence. Exactly one result is given for each pair of inputs, chosen in this order:
1. if the QNH text is malformed (TLC-02), **QNH not a number**;
2. otherwise, if the QNH is out of range (TLC-03), **QNH out of range**;
3. otherwise, if the TA is out of range (TLC-04), **transition altitude out of range**;
4. otherwise, the transition level (TLC-05).

The three errors are distinct from each other and from every transition level.
Traces to: INT-07.

Evidence: proved

### TLC-07
Robustness. For every possible QNH text (of any length, including very long text) and every possible TA value the input type can hold, the function returns a result under TLC-06. It never panics, never overflows or wraps in arithmetic, and never reads outside its input.
Derived: yes. The person did not state this. It is added because the QNH text comes from a form and can be anything, and because a panic or wrapped value in a calculation like this could give a wrong transition level with no error. Goes back to the safety assessment.
Traces to: INT-01, INT-06.

Evidence: proved

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| TLC-01 | Prove with Verus | Parsing is done over the bytes of the text: trimming two padding byte values and reading 1 to 4 digit bytes is pure logic over a byte sequence. |
| TLC-02 | Prove with Verus | Same byte-level logic as TLC-01. Any non-ASCII character is encoded as bytes of value 128 or more, none of which is padding or a digit, so it is rejected by the byte rule (see the assumption below). |
| TLC-03 | Prove with Verus | Integer comparison. |
| TLC-04 | Prove with Verus | Integer comparison over the full range of the input type. |
| TLC-05 | Prove with Verus | Integer arithmetic over bounded values; the "smallest multiple of 5" property can be stated and checked directly. |
| TLC-06 | Prove with Verus | Ordering of checks in the pure core. |
| TLC-07 | Prove with Verus | Verus checks absence of overflow and out-of-bounds access by default; panics are excluded by having no panicking operations in verified code. |

The trusted shell is expected to be a thin entry point that takes the form text as a Rust `&str` and passes its bytes to the verified core. It will be registered in `trusted.md` and covered by requirement-based tests at a later stage, including non-ASCII inputs for TLC-02.

Assumptions the core relies on (each becomes a TCB entry at stage 3):
- Rust's `&str` holds valid UTF-8, so `as_bytes` gives every non-ASCII character as one or more bytes of value 128 or more. TLC-02's rejection of non-ASCII characters depends on this.
- The Verus toolchain and the Rust compiler pinned in `toolchain/` are correct.

## 4. Open questions

None.

## 5. Sign-off

Filled in by people only. Approval is recorded with `pdd_approve.py`, which locks this file.

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements (R1) | Requirement owner | _pending_ | |
| Spec review (R2) | Independent reviewer | _pending_ | |
| Trusted register (R3) | Independent reviewer | _pending_ | |
