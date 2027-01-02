#!/usr/bin/env bash
# Check every part of this example.
#
# Usage: verify.sh [setup|design|traces|link|core|codec|all]
#
#   setup    install the pinned Quint, Veil, Lean and Aeneas (about 12 GB).
#            For Verus and Kani: scripts/setup-verus.sh, scripts/setup-kani.sh.
#   design   the `design` gate: prove, model check and simulate the design
#            (Veil, TLC, Quint), and compare the kept traces
#   traces   write the traces that core/tests/replay.rs replays
#   link     translate the Rust to Lean and prove it follows the design
#   core     Verus gates, tests and mutants of the sector logic
#   codec    Kani gates, tests and mutants of the message bytes
#
# x86_64 Linux. Needs node, java, curl, git, python3 and rustup.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
# shellcheck source=pins.env
source "$here/pins.env"
tools="$here/.tools"
export QUINT_BIN="$root/.quint/node_modules/.bin/quint"
export PATH="$root/.quint/node_modules/.bin:$HOME/.elan/bin:$HOME/.cargo/bin:$PATH"

say() { printf '\n== %s\n' "$*"; }
die() { echo "verify.sh: $*" >&2; exit 1; }

setup() {
  say "Quint and Veil"
  bash "$root/scripts/setup-quint.sh"
  say "Aeneas $AENEAS_RELEASE"
  if [[ "$(cat "$tools/.aeneas" 2>/dev/null)" != "$AENEAS_SHA256" ]]; then
    rm -rf "$tools"; mkdir -p "$tools/aeneas"
    curl -sSfL --retry 4 -o "$tools/aeneas.tgz" \
      "https://github.com/AeneasVerif/aeneas/releases/download/$AENEAS_RELEASE/aeneas-linux-x86_64.tar.gz"
    echo "$AENEAS_SHA256  $tools/aeneas.tgz" | sha256sum --check
    tar xzf "$tools/aeneas.tgz" -C "$tools/aeneas"
    rm "$tools/aeneas.tgz"
    echo "$AENEAS_SHA256" > "$tools/.aeneas"
  fi
  rustup toolchain install "$CHARON_RUST" --profile minimal --no-self-update \
    -c rustc-dev -c llvm-tools -c rust-src
  say "Lean libraries"
  (cd "$here/link" && lake exe cache get && lake build Quint Aeneas)
}

design() {
  say "The design: proved, model checked, simulated, and its traces"
  pdd core --gate design
}

traces() {
  say "Traces of the design"
  open_pdd traces "$here/core"
}

link() {
  say "Translate the Rust to Lean"
  local llbc="$tools/control_grant.llbc"
  (cd "$here/core" && CARGO_TARGET_DIR="$root/target/charon" \
    "$tools/aeneas/charon" cargo --preset=aeneas --start-from control_grant::verified \
      --dest-file "$llbc" -- -p control-grant --lib --locked)
  "$tools/aeneas/aeneas" -backend lean "$llbc" -dest "$here/link" > "$tools/aeneas.log" 2>&1 \
    || { cat "$tools/aeneas.log" >&2; die "Aeneas failed"; }
  say "Prove that it follows the design"
  (cd "$here/link" && lake build Link)
  python3 "$here/tools/record.py" PROOF-0001
}

open_pdd() {
  local bin="$root/target/release/open-pdd"
  [[ -x "$bin" ]] || (cd "$root" && cargo build --release --locked -p open-pdd)
  "$bin" "$@"
}

pdd() { open_pdd check "$here/$1" "${@:2}"; }

gates=(--gate trace --gate escape-hatch --gate contract --gate evidence --gate verify --gate test --gate mutate)

core() {
  say "Sector logic (Verus)"
  pdd core "${gates[@]}"
}

codec() {
  say "Message bytes (Kani)"
  # shellcheck source=../../toolchain/kani.env
  source "$root/toolchain/kani.env"
  RUSTUP_TOOLCHAIN="$KANI_NIGHTLY" pdd codec "${gates[@]}"
}

case "${1:-all}" in
  setup|design|traces|link|core|codec) "$1" ;;
  all) design; link; core; codec; say "All parts passed" ;;
  *) sed -n '2,16p' "${BASH_SOURCE[0]}"; exit 2 ;;
esac
