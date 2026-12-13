#!/usr/bin/env bash
# The `test` gate runner: compile and run the requirements-based C tests.
# Each run builds into its own temporary directory, so concurrent runs (for
# example the mutate-tested gate's workspace copy) cannot replace each
# other's executable.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(mktemp -d "${TMPDIR:-/tmp}/c-ring-test.XXXXXX")"
trap 'rm -rf "$out"' EXIT
cc -std=c11 -Wall -Wextra -I src -o "$out/c-ring-test" tests/test_rb.c src/rb.c
"$out/c-ring-test"
