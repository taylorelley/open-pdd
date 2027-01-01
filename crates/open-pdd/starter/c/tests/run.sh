#!/usr/bin/env bash
# The `test` gate: build and run the tests in a temporary directory.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT
cc -std=c11 -Wall -Wextra -Werror -I src -o "$out/tests" tests/test_limiter.c src/limiter.c
"$out/tests"
