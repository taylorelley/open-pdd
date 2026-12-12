#!/usr/bin/env bash
# The `coverage` gate runner: build the requirements-based C tests with LLVM
# source-based coverage (line, region, branch and MC/DC instrumentation),
# run them, and write the LLVM JSON export to $OPEN_PDD_COVERAGE_REPORT.
# Needs clang 18 or later and its profile runtime (Ubuntu: clang,
# libclang-rt-18-dev, llvm).
set -euo pipefail
cd "$(dirname "$0")/.."
: "${OPEN_PDD_COVERAGE_REPORT:?set by open-pdd check --gate coverage}"
tool() { command -v "$1" || command -v "$1-18" || { echo "$1 not found" >&2; exit 127; }; }
CLANG=$(tool clang)
PROFDATA=$(tool llvm-profdata)
LLVMCOV=$(tool llvm-cov)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$CLANG" -std=c11 -Wall -Wextra -I src \
  -fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc \
  -o "$work/test" tests/test_rb.c src/rb.c
LLVM_PROFILE_FILE="$work/test.profraw" "$work/test"
"$PROFDATA" merge -sparse "$work/test.profraw" -o "$work/test.profdata"
"$LLVMCOV" export -summary-only -instr-profile "$work/test.profdata" "$work/test" \
  > "$OPEN_PDD_COVERAGE_REPORT"
"$CLANG" --version | head -n 1
"$LLVMCOV" --version | grep -i version
