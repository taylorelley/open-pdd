#include "rb.h"

/*@ assigns *r;
    ensures rb_invariant(r);
    ensures r->count == 0; */
void rb_init(rb_t *r) {
  r->head = 0;
  r->count = 0;
}

/*@ requires rb_invariant(r) && r->count < RB_CAP;
    assigns *r;
    ensures \result == true;
    ensures r->count == \old(r->count) + 1;
    ensures rb_invariant(r); */
bool rb_write(rb_t *r, unsigned char b) {
  if (r->count < RB_CAP) {
    size_t tail = (r->head + r->count) % RB_CAP;
    r->buf[tail] = b;
    r->count = r->count + 1;
    return true;
  }
  return false;
}

/*@ requires rb_invariant(r) && r->count > 0;
    assigns *r, *out;
    ensures \result == true;
    ensures r->count == \old(r->count) - 1;
    ensures rb_invariant(r); */
bool rb_read(rb_t *r, unsigned char *out) {
  if (r->count > 0) {
    *out = r->buf[r->head];
    r->buf[r->head] = 0;
    r->head = (r->head + 1) % RB_CAP;
    r->count = r->count - 1;
    return true;
  }
  return false;
}

/*@ requires rb_invariant(r);
    assigns \nothing;
    ensures \result == r->count;
    ensures rb_invariant(r); */
size_t rb_count(const rb_t *r) {
  return r->count;
}
