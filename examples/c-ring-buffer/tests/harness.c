/* CBMC harness (the second checker, run by verify.sh): exercise the API
 * on concrete calls; CBMC checks the assertions plus runtime errors
 * (bounds, pointer, division). Traces: RB-001, RB-002, RB-003. */
#include "rb.h"
#include <assert.h>

int main(void) {
    rb_t r;
    unsigned char out;
    rb_init(&r);
    assert(rb_count(&r) == 0);
    assert(rb_write(&r, 42));
    assert(rb_count(&r) == 1);
    assert(rb_read(&r, &out));
    assert(out == 42);
    assert(rb_count(&r) == 0);
    for (unsigned char i = 1; i <= RB_CAP; i++) {
        assert(rb_write(&r, i));
    }
    assert(!rb_write(&r, 200));
    assert(rb_count(&r) == RB_CAP);
    for (unsigned char i = 1; i <= RB_CAP; i++) {
        assert(rb_read(&r, &out));
        assert(out == i);
    }
    assert(!rb_read(&r, &out));
    return 0;
}
