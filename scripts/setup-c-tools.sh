#!/usr/bin/env bash
# Install the C provers pinned in toolchain/c-tools.env: Frama-C and Alt-Ergo
# (built by opam, which takes a while the first time) and CBMC (a release .deb,
# checked against its SHA-256).
#
# Usage: scripts/setup-c-tools.sh
#
# For Ubuntu 24.04 on x86_64. Uses sudo when not root. Prints the directory to
# add to PATH on the last line as "C_TOOLS_BIN=<dir>".
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=../toolchain/c-tools.env
source "$root/toolchain/c-tools.env"
sudo=""; [ "$(id -u)" = 0 ] || sudo=sudo
[ -n "$sudo" ] || export OPAMROOTISOK=1

$sudo apt-get update -qq
$sudo apt-get install -y -qq opam gcc curl
if ! cbmc --version 2>/dev/null | grep -q "^$CBMC_VERSION"; then
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  chmod 755 "$tmp"
  curl -sSfL --retry 4 -o "$tmp/$CBMC_DEB" \
    "https://github.com/diffblue/cbmc/releases/download/cbmc-$CBMC_VERSION/$CBMC_DEB"
  got="$(sha256sum "$tmp/$CBMC_DEB" | cut -d' ' -f1)"
  if [ "$got" != "$CBMC_DEB_SHA256" ]; then
    echo "setup-c-tools: $CBMC_DEB has SHA-256 $got; toolchain/c-tools.env pins $CBMC_DEB_SHA256" >&2
    exit 1
  fi
  $sudo apt-get install -y -qq "$tmp/$CBMC_DEB"
fi
if ! opam switch list --short 2>/dev/null | grep -qx frama; then
  opam init --disable-sandboxing --bare -q -y
  opam switch create frama "$OCAML_VERSION" -y
fi
bin="$(opam var bin --switch=frama)"
if ! "$bin/frama-c" --version 2>/dev/null | grep -q "^$FRAMA_C_VERSION"; then
  OPAMSWITCH=frama opam install -y --confirm-level=unsafe-yes \
    "frama-c.$FRAMA_C_VERSION" "alt-ergo.$ALT_ERGO_VERSION"
fi
"$bin/frama-c" --version
# alt-ergo reports a git describe string, so ask opam for its version.
[ "$(opam list --switch=frama --installed --short --columns=version alt-ergo)" = "$ALT_ERGO_VERSION" ]
cbmc --version
echo "C_TOOLS_BIN=$bin"
