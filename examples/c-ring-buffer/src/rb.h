/* Fixed-capacity byte ring buffer. [RB-001]
 *
 * Generic FVA example: neutral domain, no standards. The spec file holds
 * the type and the ACSL spec predicates; the contracts bind to the
 * definitions in src/rb.c. */
#ifndef RB_H
#define RB_H

#include <stdbool.h>
#include <stddef.h>

#define RB_CAP 8

typedef struct {
  unsigned char buf[RB_CAP];
  size_t head;
  size_t count;
} rb_t;

/* [RB-001] The buffer holds no more bytes than it has room for. */
/*@ predicate rb_count_ok(rb_t *r) = r->count <= RB_CAP; */

/* [RB-001] A buffer in a valid state: no more bytes than it has room for, and
 * the next byte to read is inside the array. */
/*@ predicate rb_invariant(rb_t *r) = rb_count_ok(r) && r->head < RB_CAP; */

/*@ assigns *r;
    ensures rb_invariant(r);
    ensures r->count == 0; */
void rb_init(rb_t *r);

/*@ requires rb_invariant(r) && r->count < RB_CAP;
    assigns *r;
    ensures \result == true;
    ensures r->count == \old(r->count) + 1;
    ensures rb_invariant(r); */
bool rb_write(rb_t *r, unsigned char b);

/*@ requires rb_invariant(r) && r->count > 0;
    assigns *r, *out;
    ensures \result == true;
    ensures r->count == \old(r->count) - 1;
    ensures rb_invariant(r); */
bool rb_read(rb_t *r, unsigned char *out);

/*@ requires rb_invariant(r);
    assigns \nothing;
    ensures \result == r->count;
    ensures rb_invariant(r); */
size_t rb_count(const rb_t *r);

#endif /* RB_H */
