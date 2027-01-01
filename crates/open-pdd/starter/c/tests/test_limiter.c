/* Tests written from the requirements. */
#include "limiter.h"
#include <stdio.h>

static int passed = 0, failures = 0;

static void check(int ok, const char *name) {
  if (ok) {
    passed++;
    printf("ok - %s\n", name);
  } else {
    failures++;
    printf("not ok - %s\n", name);
  }
}

int main(void) {
  check(next_value(100, 110, 10) == 110, "req01 a near request is reached");
  check(next_value(100, 111, 10) == 110, "req02 a far request is limited, up");
  check(next_value(100, 0, 10) == 90, "req02 a far request is limited, down");
  check(next_value(0, UINT32_MAX, UINT32_MAX) == UINT32_MAX, "req03 upper extreme");
  check(next_value(UINT32_MAX, 0, 1) == UINT32_MAX - 1, "req03 lower extreme");
  /* The line the `test` gate reads. */
  printf("test result: %s. %d passed; %d failed\n", failures ? "FAILED" : "ok",
         passed, failures);
  return failures ? 1 : 0;
}
