/* Requirements-based tests for the ring buffer (the `test` gate).
 * Traces: [RB-001] (capacity), [RB-002] (write), [RB-003] (read).
 * RB-002 and RB-003 are labelled tested: these tests are their evidence
 * for the full and empty cases and for which byte is stored and returned,
 * which the WP contracts do not cover. */
#include "rb.h"
#include <stdio.h>

static int failures = 0;
static int passed = 0;

#define CHECK(cond, name)          \
    do {                           \
        if (cond) {                \
            passed++;              \
        } else {                   \
            failures++;            \
            printf("not ok - %s\n", name); \
        }                          \
    } while (0)

int main(void) {
    rb_t r;
    unsigned char out;

    rb_init(&r);                                   /* RB-001 */
    CHECK(rb_count(&r) == 0, "rb001 fresh buffer is empty");

    CHECK(rb_write(&r, 42), "rb002 write to non-full succeeds"); /* RB-002 */
    CHECK(rb_count(&r) == 1, "rb002 count increased");
    CHECK(rb_read(&r, &out) && out == 42, "rb003 read returns the byte"); /* RB-003 */
    CHECK(rb_count(&r) == 0, "rb003 count decreased");
    out = 0xA5;
    CHECK(!rb_read(&r, &out), "rb003 empty read fails");
    CHECK(out == 0xA5, "rb003 empty read leaves the output unchanged");

    for (unsigned char i = 1; i <= RB_CAP; i++) {
        CHECK(rb_write(&r, i), "rb001 fills to capacity");
    }
    CHECK(!rb_write(&r, 200), "rb001 full buffer refuses"); /* RB-001 */
    CHECK(rb_count(&r) == RB_CAP, "rb001 count at capacity");

    for (unsigned char i = 1; i <= RB_CAP; i++) {
        CHECK(rb_read(&r, &out) && out == i, "rb003 FIFO order");
    }
    CHECK(!rb_read(&r, &out), "rb003 empty read after draining fails");
    CHECK(rb_count(&r) == 0, "rb003 empty read changes nothing");

    /* [RB-002] A refused write changes nothing: the stored bytes and the
     * count are as before. */
    for (unsigned char i = 1; i <= RB_CAP; i++) {
        (void)rb_write(&r, i);
    }
    CHECK(!rb_write(&r, 99), "rb002 full buffer refuses");
    CHECK(rb_count(&r) == RB_CAP, "rb002 refused write keeps the count");
    for (unsigned char i = 1; i <= RB_CAP; i++) {
        CHECK(rb_read(&r, &out) && out == i, "rb002 refused write keeps the bytes");
    }

    /* [RB-003] Oldest-first across the wrap-around point. */
    rb_init(&r);
    for (unsigned char i = 0; i < 3; i++) {
        (void)rb_write(&r, i);
        (void)rb_read(&r, &out);
    }
    for (unsigned char i = 10; i < 10 + RB_CAP; i++) {
        CHECK(rb_write(&r, i), "rb002 write after wrap");
    }
    for (unsigned char i = 10; i < 10 + RB_CAP; i++) {
        CHECK(rb_read(&r, &out) && out == i, "rb003 FIFO across wrap");
    }

    if (failures == 0) {
        printf("test result: ok. %d passed; 0 failed\n", passed);
        return 0;
    }
    printf("test result: FAILED. %d passed; %d failed\n", passed, failures);
    return 1;
}
