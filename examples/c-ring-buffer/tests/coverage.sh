#!/usr/bin/env bash
# The `coverage` gate runner: build the requirements-based C tests with LLVM
# source-based coverage (line, region, branch and MC/DC instrumentation),
# run them, and write the LLVM JSON export to $OPEN_PDD_COVERAGE_REPORT.
# Needs clang 18 or later and its profile runtime (Ubuntu: clang,
# libclang-rt-18-dev, llvm).
set -euo pipefail
cd "$(dirname "$0")/.."
: "${OPEN_PDD_COVERAGE_REPORT:?set by open-pdd check --gate coverage}"
# Take clang, llvm-profdata and llvm-cov from one LLVM installation of
# version 18 or later (MC/DC needs 18): the versioned names first, then the
# unversioned ones if their clang is new enough.
pick() {
  for v in 21 20 19 18; do
    if command -v "clang-$v" >/dev/null && command -v "llvm-profdata-$v" >/dev/null \
       && command -v "llvm-cov-$v" >/dev/null; then
      CLANG=clang-$v PROFDATA=llvm-profdata-$v LLVMCOV=llvm-cov-$v; return 0
    fi
  done
  if command -v clang >/dev/null && command -v llvm-profdata >/dev/null && command -v llvm-cov >/dev/null; then
    major=$(clang -dumpversion | cut -d. -f1)
    if [ "$major" -ge 18 ]; then CLANG=clang PROFDATA=llvm-profdata LLVMCOV=llvm-cov; return 0; fi
    echo "clang $major found; LLVM 18 or later is needed (clang, llvm-profdata, llvm-cov)" >&2
  else
    echo "no LLVM 18 or later found (clang, llvm-profdata, llvm-cov)" >&2
  fi
  exit 127
}
pick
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
