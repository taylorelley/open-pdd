#!/usr/bin/env bash
# Check every part of this example.
#
# Usage: verify.sh [setup|design|traces|link|core|codec|all]
#
#   setup    install the pinned Quint, Veil, Lean and Aeneas (about 12 GB).
#            For Verus and Kani: scripts/setup-verus.sh, scripts/setup-kani.sh.
#   design   the design: simulate, model check, and prove (Quint, TLC, Veil)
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
export QUINT_BIN="$here/tools/node_modules/.bin/quint"
export PATH="$here/tools/node_modules/.bin:$HOME/.elan/bin:$HOME/.cargo/bin:$PATH"

say() { printf '\n== %s\n' "$*"; }
die() { echo "verify.sh: $*" >&2; exit 1; }

# Runs a check that must fail, and fails if it passes or breaks some other way.
must_find() {
  local want="$1" out; shift
  if out="$("$@" 2>&1)"; then die "expected a violation from: $*"; fi
  grep -qF -- "$want" <<<"$out" || { echo "$out" >&2; die "failed, but not with '$want': $*"; }
  echo "found, as expected: $want"
}

setup() {
  say "Quint $QUINT_VERSION"
  npm ci --prefix "$here/tools" --no-audit --no-fund
  quint veil status || quint veil install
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
  cd "$here/design"
  say "The naive design: the simulator must find two controllers"
  must_find "neverTwo" quint run naive.qnt --invariant=neverTwo --seed=1
  say "The numbered design: model checked in full for 3 sectors"
  quint verify grant.qnt --main=grant_3 --backend=tlc --invariants neverTwo neverLost
  say "It can do something: control comes back to the first sector, and nobody can have it"
  quint run grant.qnt --main=grant_3 --no-invariant --observation=sawReturn --seed=1
  quint run grant.qnt --main=grant_3 --no-invariant --observation=sawNobody --seed=1
  say "Control comes back if grants are delivered, and only then"
  quint verify grant.qnt --main=grant_3 --backend=tlc --no-invariant --temporal=controlReturns
  must_find "Stuttering" quint verify grant.qnt --main=grant_3 --backend=tlc --no-invariant \
    --temporal=controlReturnsUnfair
  python3 "$here/tools/record.py" RUN-0001
  say "Proved for any number of sectors"
  quint verify grant.qnt --main=grant --backend=veil --proofs grant_proofs.lean \
    --invariants neverTwo neverLost
}

traces() {
  local out="$here/core/tests/traces"
  say "Traces of the design"
  rm -f "$out"/*.itf.json; mkdir -p "$out"
  (cd "$here/design" && quint run grant.qnt --main=grant_8 --mbt --no-invariant --seed=7 \
    --max-samples=10 --n-traces=10 --max-steps=30 --verbosity=1 --out-itf="$out/t{seq}.itf.json")
  python3 "$here/tools/traces.py" "$out"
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

pdd() {
  local bin="$root/target/release/open-pdd"
  [[ -x "$bin" ]] || (cd "$root" && cargo build --release --locked -p open-pdd)
  "$bin" --config "$here/$1" check --gate trace --gate escape-hatch --gate contract \
    --gate evidence --gate verify --gate test --gate mutate
}

core() {
  say "Sector logic (Verus)"
  PATH="$root/.verus/verus-x86-linux:$PATH" pdd core
}

codec() {
  say "Message bytes (Kani)"
  # shellcheck source=../../toolchain/kani.env
  source "$root/toolchain/kani.env"
  RUSTUP_TOOLCHAIN="$KANI_NIGHTLY" pdd codec
}

case "${1:-all}" in
  setup|design|traces|link|core|codec) "$1" ;;
  all) design; traces; link; core; codec; say "All parts passed" ;;
  *) sed -n '2,15p' "${BASH_SOURCE[0]}"; exit 2 ;;
esac
