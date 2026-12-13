#!/usr/bin/env bash
# Install the pinned Verus release and the Rust toolchain it needs.
#
# Usage: scripts/setup-verus.sh [install-dir]
#   install-dir defaults to .verus in the repository root.
#
# Reads toolchain/verus.env. Prints the paths to add to PATH on the last line
# as "VERUS_HOME=<dir>". Supported platform: x86_64 Linux (Verus publishes
# binaries for Ubuntu 24.04 x86_64; other systems need a source build).
#
# Reproducibility: the release tag is pinned; if VERUS_SHA256_X86_LINUX is set
# the download is checked against it and the script stops on a mismatch.
#
# Before downloading anything, it checks that the tools it needs (curl, unzip,
# sha256sum, rustup) are installed and that there is room for Verus and the
# Rust toolchain, and stops with a message saying what to fix. Set
# SETUP_VERUS_MIN_FREE_MB to change the space it asks for (default 500 MB for
# Verus, 1500 MB for the toolchain, added up where they share a filesystem;
# 0 skips the space checks).
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=../toolchain/verus.env
source "$repo_root/toolchain/verus.env"

install_dir="${1:-$repo_root/.verus}"
release="${VERUS_RELEASE:?VERUS_RELEASE not set in toolchain/verus.env}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) platform="x86-linux"; expected_sha="${VERUS_SHA256_X86_LINUX:-}";;
  *) echo "setup-verus: unsupported platform $(uname -s)-$(uname -m); see Verus BUILD.md" >&2; exit 1;;
esac

zip_name="verus-${release}-${platform}.zip"
url="https://github.com/verus-lang/verus/releases/download/release/${release}/${zip_name}"
verus_home="$install_dir/verus-${platform}"

# ---- Preflight: fail fast, before any download ----
problems=()
verus_installed=false
if [[ -x "$verus_home/verus" && -f "$install_dir/.release" && "$(cat "$install_dir/.release")" == "$release" ]]; then
  verus_installed=true
fi
need_tools=(rustup)
$verus_installed || need_tools+=(curl unzip sha256sum)
for tool in "${need_tools[@]}"; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    case "$tool" in
      rustup) problems+=("rustup is not installed. Verus needs a rustup-managed toolchain (a distribution's cargo/rustc is not enough). Install it from https://rustup.rs, then re-run.");;
      sha256sum) problems+=("sha256sum is not installed (it checks the download). On Debian/Ubuntu it is in coreutils.");;
      *) problems+=("$tool is not installed. On Debian/Ubuntu: sudo apt-get install $tool");;
    esac
  fi
done

# The mount point of the filesystem holding $1 (or its nearest existing parent),
# then its free space in MB.
fs_of() {
  local d="$1"
  while [[ ! -e "$d" && "$d" != "/" ]]; do d="$(dirname "$d")"; done
  df -Pm "$d" 2>/dev/null | awk 'NR==2 {print $6; print $4}'
}
toolchain_installed=false
if [[ -n "${VERUS_RUST_TOOLCHAIN:-}" ]] && command -v rustup >/dev/null 2>&1 \
   && rustup toolchain list 2>/dev/null | grep -q "^${VERUS_RUST_TOOLCHAIN}"; then
  toolchain_installed=true
fi
min_override="${SETUP_VERUS_MIN_FREE_MB:-}"
if [[ -n "$min_override" ]]; then
  if [[ "$min_override" =~ ^[0-9]+$ ]]; then
    min_override=$(( 10#$min_override ))  # decimal, even with leading zeros
  else
    problems+=("SETUP_VERUS_MIN_FREE_MB must be a whole number of MB (0 skips the space checks); it is '$min_override'.")
    min_override=0
  fi
fi
if [[ "$min_override" != "0" ]]; then
  rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
  # What goes where. The download is kept in the install directory, so Verus
  # needs space in one place only. Needs on the same filesystem add up.
  where=() need=() what=()
  if ! $verus_installed; then where+=("$install_dir"); need+=("${min_override:-500}"); what+=("Verus"); fi
  if ! $toolchain_installed; then where+=("$rustup_home"); need+=("${min_override:-1500}"); what+=("the Rust toolchain"); fi
  declare -A fs_need=() fs_free=() fs_what=()
  for i in "${!where[@]}"; do
    { read -r mount; read -r free; } < <(fs_of "${where[$i]}")
    [[ -n "${mount:-}" && -n "${free:-}" ]] || continue
    fs_free[$mount]="$free"
    fs_need[$mount]=$(( ${fs_need[$mount]:-0} + ${need[$i]} ))
    fs_what[$mount]="${fs_what[$mount]:+${fs_what[$mount]} and }${what[$i]}"
  done
  for mount in "${!fs_need[@]}"; do
    if (( ${fs_free[$mount]} < ${fs_need[$mount]} )); then
      problems+=("only ${fs_free[$mount]} MB free on $mount for ${fs_what[$mount]}; about ${fs_need[$mount]} MB is needed there. Free some space or set SETUP_VERUS_MIN_FREE_MB.")
    fi
  done
fi
if (( ${#problems[@]} )); then
  echo "setup-verus: cannot install Verus $release yet:" >&2
  for msg in "${problems[@]}"; do echo "  - $msg" >&2; done
  exit 1
fi

if $verus_installed; then
  echo "setup-verus: Verus $release already installed in $verus_home"
else
  mkdir -p "$install_dir"
  # Download into the install directory (checked for space above), not $TMPDIR.
  tmp="$(mktemp -d "$install_dir/.download.XXXXXX")"
  trap 'rm -rf "$tmp"' EXIT
  echo "setup-verus: downloading $url"
  curl --fail --location --retry 4 --retry-delay 5 --silent --show-error -o "$tmp/$zip_name" "$url"

  actual_sha="$(sha256sum "$tmp/$zip_name" | cut -d' ' -f1)"
  if [[ -n "$expected_sha" ]]; then
    if [[ "$actual_sha" != "$expected_sha" ]]; then
      echo "setup-verus: SHA-256 mismatch for $zip_name" >&2
      echo "  expected $expected_sha" >&2
      echo "  actual   $actual_sha" >&2
      exit 1
    fi
    echo "setup-verus: SHA-256 verified ($actual_sha)"
  else
    echo "setup-verus: SHA-256 not pinned; downloaded file is $actual_sha"
    echo "setup-verus: review it, then set VERUS_SHA256_X86_LINUX in toolchain/verus.env"
  fi

  rm -rf "$verus_home"
  unzip -q "$tmp/$zip_name" -d "$install_dir"
  if [[ ! -x "$verus_home/verus" ]]; then
    echo "setup-verus: expected $verus_home/verus after unzip; archive contains:" >&2
    ls -la "$install_dir" >&2
    exit 1
  fi
  echo "$release" > "$install_dir/.release"
fi

# Rust toolchain. Verus is tied to one rustc version. If it is not pinned in
# verus.env, ask the verus binary, which names the toolchain it needs.
toolchain="${VERUS_RUST_TOOLCHAIN:-}"
if [[ -z "$toolchain" ]]; then
  # Strip ANSI colour codes before parsing.
  probe="$("$verus_home/verus" --version 2>&1 | sed 's/\x1b\[[0-9;]*m//g' || true)"
  toolchain="$(grep -oE 'rustup (toolchain )?install [^ `'"'"'"]+' <<<"$probe" | head -1 | awk '{print $NF}' || true)"
  if [[ -z "$toolchain" ]]; then
    echo "setup-verus: verus --version did not ask for a toolchain; output was:"
    echo "$probe"
  fi
fi
if [[ -n "$toolchain" ]]; then
  echo "setup-verus: installing Rust toolchain $toolchain"
  rustup toolchain install "$toolchain" --profile minimal --no-self-update
  echo "setup-verus: pin this in toolchain/verus.env as VERUS_RUST_TOOLCHAIN=$toolchain"
fi

echo "setup-verus: $("$verus_home/verus" --version 2>&1 | head -5)"
echo "VERUS_HOME=$verus_home"
