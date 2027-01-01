/* The code, and the contract Frama-C proves it against.
 *
 * [REQ-03] verify.sh also has Frama-C prove that no arithmetic here overflows,
 * for every input. */
#include "limiter.h"

/*@ assigns \nothing;
    ensures next_value_post(current, requested, max_step, \result); */
uint32_t next_value(uint32_t current, uint32_t requested, uint32_t max_step) {
  uint32_t gap = requested > current ? requested - current : current - requested;
  if (gap <= max_step) {
    return requested;
  }
  if (requested > current) {
    return current + max_step;
  }
  return current - max_step;
}
