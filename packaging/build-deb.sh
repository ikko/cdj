#!/usr/bin/env bash
# Debian packages from the glibc release binaries in dist/ (first: bash packaging/build-release.sh). Local only.
#   bash packaging/build-deb.sh [OUTDIR [VERSION]]   -> OUTDIR (default dist/)/cdj_VERSION_{amd64,arm64}.deb
# The package holds the engine, the man page, licence and changelog (lintian-clean). An apt package cannot edit ~/.bashrc, so the shell
# function comes from one line the user adds: eval "$(cdj-scan init bash)" (or zsh in ~/.zshrc).
set -euo pipefail
R=$(cd -- "$(dirname -- "$0")/.." && pwd)
V=$(cat "$R/VERSION"); OUT=${1:-$R/dist}; PV=${2:-$V}
command -v dpkg-deb >/dev/null || { echo "build-deb: needs dpkg-deb (Debian/Ubuntu, or the Docker test)" >&2; exit 1; }
mkdir -p "$OUT"; umask 022; MAINT="Miklos Beky <miklos.beky@gmail.com>"
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$R" log -1 --format=%ct 2>/dev/null || date +%s)}  # reproducible
for a in x86_64:amd64 aarch64:arm64; do
  bin=$R/dist/cdj-scan-$V-${a%%:*}-unknown-linux-gnu
  [ -x "$bin" ] || { echo "build-deb: missing $bin (run packaging/build-release.sh)" >&2; exit 1; }
  w=$(mktemp -d); trap 'rm -rf "$w"' EXIT; chmod 755 "$w"
  install -D -m755 "$bin" "$w/usr/bin/cdj-scan"
  install -d -m755 "$w/usr/share/man/man1" "$w/DEBIAN"
  gzip -9n <"$R/man/man1/cdj.1" >"$w/usr/share/man/man1/cdj.1.gz"; chmod 644 "$w/usr/share/man/man1/cdj.1.gz"
  ln -s cdj.1.gz "$w/usr/share/man/man1/cdj-scan.1.gz"
  # machine-readable copyright (DEP-5); Debian ships the Apache-2.0 text itself, a package refers to it
  install -d -m755 "$w/usr/share/doc/cdj"
  cat >"$w/usr/share/doc/cdj/copyright" <<CPY
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: cdj
Source: https://github.com/ikko/cdj

Files: *
Copyright: 2026 Miklos Beky <miklos.beky@gmail.com>
License: Apache-2.0
 On Debian systems, the full text of the Apache License, Version 2.0 can be
 found in /usr/share/common-licenses/Apache-2.0.
CPY
  chmod 644 "$w/usr/share/doc/cdj/copyright"
  printf 'cdj (%s) stable; urgency=medium\n\n  * Upstream release: https://github.com/ikko/cdj/releases\n\n -- %s  %s\n' \
    "$PV" "$MAINT" "$(LC_ALL=C date -u -R -d "@$SOURCE_DATE_EPOCH")" | gzip -9n >"$w/usr/share/doc/cdj/changelog.gz"
  chmod 644 "$w/usr/share/doc/cdj/changelog.gz"
  # libc6 >= 2.31: the floor of the Debian 11 build (the binary needs GLIBC_2.30); libgcc-s1: Rust's unwinder
  cat >"$w/DEBIAN/control" <<CTL
Package: cdj
Version: $PV
Architecture: ${a#*:}
Maintainer: $MAINT
Installed-Size: $(du -sk --exclude=DEBIAN "$w" | cut -f1)
Depends: libc6 (>= 2.31), libgcc-s1
Suggests: fzf, git
Section: utils
Priority: optional
Homepage: https://github.com/ikko/cdj
Description: cd to the most recently modified directory with a given name
 cdj name jumps to the most recently modified directory called name or name.*
 below your home: of project, project.1, project.2 the one you worked in last.
 No training: it finds what exists, not where you went. Lookups are cached;
 a miss walks the tree in parallel.
 .
 Setup: add one line to ~/.bashrc, ~/.zshrc or fish's config.fish and open a
 new shell:
   eval "\$(cdj-scan init bash)"
   eval "\$(cdj-scan init zsh)"
   cdj-scan init fish | source
CTL
  dpkg-deb --root-owner-group -Zxz --build "$w" "$OUT/cdj_${PV}_${a#*:}.deb" >/dev/null
  rm -rf "$w"; trap - EXIT
done
ls "$OUT"/cdj_"$PV"_*.deb
