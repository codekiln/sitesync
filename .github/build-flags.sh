#!/usr/bin/env bash
# Print the environment for a release build of the checkout in the given
# folder, as KEY=VALUE lines: RUSTFLAGS with --remap-path-prefix for the
# checkout, CARGO_HOME and the toolchain folder, and SOURCE_DATE_EPOCH from
# the checked-out commit. rustc writes source and dependency paths into panic
# messages and debug data; the remap flags replace those folders with fixed
# names, so two builds of one commit in different folders make the same
# programs.
#
# The release build setup (.github/build-setup.yml) appends these lines to
# $GITHUB_ENV, and `mise run dist:repro` passes them to each of its builds.
set -euo pipefail

workspace="${1:?usage: build-flags.sh <checkout folder>}"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
# On Windows, bash's $HOME is a /c/... path; rustc sees C:\... paths.
if command -v cygpath > /dev/null 2>&1; then
  workspace="$(cygpath -w "$workspace")"
  cargo_home="$(cygpath -w "$cargo_home")"
fi
sysroot="$(cd "$workspace" && rustc --print sysroot)"
for dir in "$workspace" "$cargo_home" "$sysroot"; do
  case "$dir" in
    *[[:space:]]*) echo "RUSTFLAGS cannot hold a path with a space: $dir" >&2; exit 1 ;;
  esac
done
flags="--remap-path-prefix=$workspace=/sitesync --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$sysroot=/rustc"
echo "RUSTFLAGS=${RUSTFLAGS:+$RUSTFLAGS }$flags"
echo "SOURCE_DATE_EPOCH=$(git -C "$workspace" log -1 --format=%ct)"
