#!/usr/bin/env bash
# Install the Quint release pinned in toolchain/quint.env, with its simulator,
# TLC and Veil (and the Lean that Veil needs).
#
# Usage: scripts/setup-quint.sh [dir]     (default: .quint beside scripts/)
#
# Needs node 18 or newer with npm, java 17 or newer, curl and git. Downloads
# about 5 GB, most of it Lean and Veil. Quint goes into [dir]; what Quint
# downloads goes into ~/.quint and ~/.elan. Platforms: Linux and macOS.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=../toolchain/quint.env
source "$root/toolchain/quint.env"
dir="${1:-$root/.quint}"

die() { echo "setup-quint: $*" >&2; exit 1; }
for tool in node npm java curl git; do
  command -v "$tool" >/dev/null 2>&1 || die "$tool is not installed"
done
node -e 'process.exit(parseInt(process.versions.node) >= 18 ? 0 : 1)' || die "node $(node --version) is too old; 18 or newer is needed"
java="$(java -version 2>&1 | sed -nE 's/.*version "([0-9]+).*/\1/p' | head -n1)"
[ "${java:-0}" -ge 17 ] || die "java ${java:-of an unknown version} is too old; 17 or newer is needed"

export PATH="$dir/node_modules/.bin:$HOME/.elan/bin:$PATH"
if [ "$("$dir/node_modules/.bin/quint" --version 2>/dev/null)" != "$QUINT_VERSION" ]; then
  mkdir -p "$dir"
  cp "$root/toolchain/quint/package.json" "$root/toolchain/quint/package-lock.json" "$dir/"
  npm ci --prefix "$dir" --no-audit --no-fund
fi
got="$(quint --version)"
[ "$got" = "$QUINT_VERSION" ] || die "installed Quint $got, but toolchain/quint.env pins $QUINT_VERSION"

# Use the simulator and TLC once, so that they are here before a gate needs
# them, and known to work.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/probe.qnt" <<'Q'
module probe {
  var x: bool
  action init = x' = true
  action step = x' = not(x)
  val fine = x or not(x)
}
Q
(cd "$tmp" && quint run probe.qnt --invariant=fine >run.log 2>&1) || { cat "$tmp/run.log" >&2; die "the simulator does not work"; }
(cd "$tmp" && quint verify probe.qnt --backend=tlc --invariants fine >tlc.log 2>&1) || { cat "$tmp/tlc.log" >&2; die "TLC does not work"; }

quint veil status >/dev/null 2>&1 || quint veil install
quint veil status
echo "setup-quint: Quint $QUINT_VERSION with its simulator, TLC and Veil is ready"
echo "QUINT_BIN=$dir/node_modules/.bin"
