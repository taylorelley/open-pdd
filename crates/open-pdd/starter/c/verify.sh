#!/usr/bin/env bash
# The `verify` gate. -wp-rte makes WP prove that nothing in the code is
# undefined or overflows, and -warn-unsigned-overflow counts unsigned wrap
# as overflow, which C itself allows.
set -euo pipefail
cd "$(dirname "$0")"
frama-c -wp -wp-rte -warn-unsigned-overflow -wp-cache none -wp-timeout 30 src/limiter.c
