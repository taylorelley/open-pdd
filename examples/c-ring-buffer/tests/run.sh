#!/usr/bin/env bash
# The `test` gate runner: compile and run the requirements-based C tests.
set -euo pipefail
cd "$(dirname "$0")/.."
cc -std=c11 -Wall -Wextra -I src -o /tmp/c-ring-test tests/test_rb.c src/rb.c
/tmp/c-ring-test
