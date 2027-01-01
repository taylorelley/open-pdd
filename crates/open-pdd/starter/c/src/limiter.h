/* What the code must do. Read this file at review R2. */
#ifndef LIMITER_H
#define LIMITER_H

#include <stdint.h>

/* How far apart two values are. */
/*@ logic integer distance(integer a, integer b) = a > b ? a - b : b - a; */

/* [REQ-01] [REQ-02] What next_value promises: the requested value when it is
 * no more than max_step away, and otherwise max_step from the current value,
 * towards the requested one. */
/*@ predicate next_value_post(integer current, integer requested,
                              integer max_step, integer r) =
      distance(current, requested) <= max_step ? r == requested
      : (requested > current ? r == current + max_step
                             : r == current - max_step); */

/*@ assigns \nothing;
    ensures next_value_post(current, requested, max_step, \result); */
uint32_t next_value(uint32_t current, uint32_t requested, uint32_t max_step);

#endif /* LIMITER_H */
