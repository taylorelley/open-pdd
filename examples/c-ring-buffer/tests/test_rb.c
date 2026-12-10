/* Requirements-based tests for the ring buffer (the `test` gate).
 * Traces: RB-001 (capacity), RB-002 (write), RB-003 (read). */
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
    CHECK(!rb_read(&r, &out), "rb003 empty read fails");

    for (unsigned char i = 1; i <= RB_CAP; i++) {
        CHECK(rb_write(&r, i), "rb001 fills to capacity");
    }
    CHECK(!rb_write(&r, 200), "rb001 full buffer refuses"); /* RB-001 */
    CHECK(rb_count(&r) == RB_CAP, "rb001 count at capacity");

    for (unsigned char i = 1; i <= RB_CAP; i++) {
        CHECK(rb_read(&r, &out) && out == i, "rb003 FIFO order");
    }

    if (failures == 0) {
        printf("test result: ok. %d passed; 0 failed\n", passed);
        return 0;
    }
    printf("test result: FAILED. %d passed; %d failed\n", passed, failures);
    return 1;
}
