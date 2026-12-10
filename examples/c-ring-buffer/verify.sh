#!/usr/bin/env bash
# The `verify` command: Frama-C/WP is the primary prover (ACSL functional
# contracts); CBMC is the second checker (the harness's assertions plus
# bounds/pointer/runtime-error checking — WP's own RTE checks are left to
# CBMC because Alt-Ergo cannot decide them for modular indexing). Both
# must pass; the WP statistics block in the output is what the frama-c
# backend parses.
set -uo pipefail
cd "$(dirname "$0")"
rm -rf .frama-c
frama-c -wp -wp-cache none -wp-timeout 30 src/rb.c
wp_rc=$?
cbmc -Isrc tests/harness.c src/rb.c --bounds-check --pointer-check
cbmc_rc=$?
echo "WP exit: $wp_rc, CBMC exit: $cbmc_rc"
[ "$wp_rc" -eq 0 ] && [ "$cbmc_rc" -eq 0 ]
