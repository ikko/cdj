#!/usr/bin/env bash
# The release archive: the committed tree (git archive HEAD) plus the binaries in dist/, under cdj/. install.sh
# fetches it (curl ... | bash, cdj -u: releases/latest/download/cdj.tar.gz) and installs from it without Rust.
#   bash packaging/build-archive.sh [OUT]   (default: cdj.tar.gz in the checkout; after build-release.sh/build-macos.sh)
set -euo pipefail
R=$(cd -- "$(dirname -- "$0")/.." && pwd); OUT=${1:-$R/cdj.tar.gz}
die() { echo "build-archive.sh: $*" >&2; exit 1; }
ls "$R"/dist/cdj-scan-* >/dev/null 2>&1 && [ -f "$R/dist/SHA256SUMS" ] || die "dist/ holds no binaries (packaging/build-release.sh)"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
git -C "$R" archive --prefix=cdj/ HEAD | tar -xf - -C "$T"
mkdir -p "$T/cdj/dist"; cp "$R"/dist/cdj-scan-* "$R/dist/SHA256SUMS" "$T/cdj/dist/"
if [ -f "$R/dist/SOURCES" ]; then   # binaries built from the committed sources, else the installer would skip them
  h=$( (cd "$T/cdj" && cat scanner/Cargo.toml scanner/Cargo.lock scanner/src/*.rs shell/cdj.bash shell/cdj.zsh shell/cdj.fish) |
    if command -v sha256sum >/dev/null; then sha256sum; else shasum -a 256; fi | cut -d' ' -f1)
  [ "$h" = "$(cat "$R/dist/SOURCES")" ] || die "dist/ was built from other sources than HEAD (uncommitted changes?)"
  cp "$R/dist/SOURCES" "$T/cdj/dist/"
fi
tar -czf "$OUT" -C "$T" cdj
echo "$OUT"
