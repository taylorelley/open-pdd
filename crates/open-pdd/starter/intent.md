# Intent: __NAME__

Status: draft. These are example requirements so that every gate has something to check. Replace them with yours.

Standards profile: __PROFILE__.

## 1. Intent items

**INT-01.** The request:
> "Move a setting towards the value someone asks for, but never by more than a fixed step at a time."

## 2. Requirements

### REQ-01
When the requested value is no more than the step limit away from the current value, the next value is the requested value.
Traces to: INT-01.

Evidence: proved

### REQ-02
When the requested value is further away than the step limit, the next value is the current value moved by exactly the step limit towards the requested value.
Traces to: INT-01.

Evidence: proved

### REQ-03
For every possible input, no arithmetic overflows.
Derived: yes. A wrapped number would be a jump, which the request rules out.
Traces to: INT-01.

Evidence: proved
__REQ04__
## 3. Open questions

None.
