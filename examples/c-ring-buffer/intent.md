# Intent: ring buffer (C example)

Status: generic open-pdd/FVA example. Neutral domain; nothing here is based
on any industry standard.

## Requirements

### RB-001
Capacity. A ring buffer stores at most its capacity bytes; the stored count
and head never exceed capacity, and a fresh buffer is empty.

Evidence: proved

### RB-002
Write. Appending a byte to a non-full buffer stores it and increases the
count by one; appending to a full buffer is refused and changes nothing.

Evidence: proved

### RB-003
Read. Removing a byte from a non-empty buffer returns the oldest byte and
decreases the count by one; reading an empty buffer returns false and
changes nothing.

Evidence: proved
