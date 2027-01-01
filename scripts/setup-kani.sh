#!/usr/bin/env bash
# Install the Kani release pinned in toolchain/kani.env, with its Rust toolchain.
#
# Usage: scripts/setup-kani.sh
#
# The release bundle is checked against its SHA-256, and cargo-kani is built
# from the pinned commit. Needs curl, git, sha256sum and rustup. Supported
# platform: x86_64 Linux. After it, run Kani with
# RUSTUP_TOOLCHAIN set to KANI_NIGHTLY from toolchain/kani.env.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=../toolchain/kani.env
source "$root/toolchain/kani.env"

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || { echo "setup-kani: unsupported platform; see the Kani documentation" >&2; exit 1; }
for tool in curl git sha256sum rustup; do
  command -v "$tool" >/dev/null 2>&1 || { echo "setup-kani: $tool is not installed" >&2; exit 1; }
done
if cargo-kani --version 2>/dev/null | grep -qF "$KANI_RELEASE" && [ -d "${KANI_HOME:-$HOME/.kani}/kani-$KANI_RELEASE" ]; then
  echo "setup-kani: Kani $KANI_RELEASE is already installed"
  exit 0
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
bundle="kani-$KANI_RELEASE-x86_64-unknown-linux-gnu.tar.gz"
curl -sSfL --retry 4 -o "$tmp/$bundle" \
  "https://github.com/model-checking/kani/releases/download/kani-$KANI_RELEASE/$bundle"
got="$(sha256sum "$tmp/$bundle" | cut -d' ' -f1)"
if [ "$got" != "$KANI_BUNDLE_SHA256" ]; then
  echo "setup-kani: $bundle has SHA-256 $got; toolchain/kani.env pins $KANI_BUNDLE_SHA256" >&2
  exit 1
fi
rustup toolchain install "$KANI_NIGHTLY" --profile minimal --no-self-update
# An installed stable toolchain is used as it is, not updated.
rustup run stable cargo --version >/dev/null 2>&1 || rustup toolchain install stable --profile minimal --no-self-update
git clone -q --depth 1 --branch "kani-$KANI_RELEASE" https://github.com/model-checking/kani.git "$tmp/src"
commit="$(git -C "$tmp/src" rev-parse HEAD)"
if [ "$commit" != "$KANI_COMMIT" ]; then
  echo "setup-kani: tag kani-$KANI_RELEASE is commit $commit; toolchain/kani.env pins $KANI_COMMIT" >&2
  exit 1
fi
git -C "$tmp/src" submodule update --init --depth 1 -q
cargo +stable install --path "$tmp/src" --locked -q
# Use the checked bundle, not a fresh download by cargo-kani.
cargo kani setup --use-local-bundle "$tmp/$bundle"
cargo-kani --version
