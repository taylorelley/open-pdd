# Intent: ring buffer (generic example)

Status: generic FVA example. Neutral domain; nothing here is based on any
industry standard.

## Requirements

### RB-001
Capacity. A ring buffer stores at most its capacity bytes; the stored count
never exceeds capacity, and a fresh buffer is empty.

Evidence: tested

Not proved: The proof harnesses start from an empty buffer and run fixed write sequences with no reads, so no proof covers the count over every reachable buffer state, and no proof checks that a fresh buffer is empty (`proof_new` asserts only `count <= CAP`).

### RB-002
Write. Appending a byte to a non-full buffer stores it and increases the
count by one; appending to a full buffer is refused and changes nothing.

Evidence: tested

Not proved: The proof harness starts from an empty buffer, so the refused write on a full buffer is never reached, and no proof says which byte is stored.

### RB-003
Read. Removing a byte from a non-empty buffer returns the oldest byte and
decreases the count by one; reading an empty buffer returns None and
changes nothing.

Evidence: tested

Not proved: No proof covers which byte a read returns for an arbitrary buffer: FIFO order is checked only on concrete values, which is test-level evidence.
