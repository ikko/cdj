#!/usr/bin/env bash
# The fish glue in Docker: tests/test_fish.sh on fish 3.6 (Debian 12), 3.7 (Ubuntu 24.04) and 4.0 (Debian 13), the
# installer's conf.d file included. Engine: the static musl build (CDJ_SCAN=…, default dist/ of this VERSION).
#   bash tests/e2e/fish.sh        (first: bash packaging/build-release.sh)
R=$(cd -- "$(dirname -- "$0")/../.." && pwd); rc=0
SCAN=${CDJ_SCAN:-$R/dist/cdj-scan-$(cat "$R/VERSION")-x86_64-unknown-linux-musl}
[ -x "$SCAN" ] || { echo "FAIL no engine at $SCAN (bash packaging/build-release.sh)"; exit 1; }
for b in debian:12 ubuntu:24.04 debian:13; do
  out=$(docker run --rm -v "$R:/r:ro" -v "$SCAN:/scan:ro" "$b" sh -c 'apt-get update -qq >/dev/null
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq fish python3 >/dev/null 2>&1; useradd -m u
    cp -r /r /home/u/c; rm -rf /home/u/c/dist; mkdir -p /home/u/c/scanner/target/release
    cp /scan /home/u/c/scanner/target/release/cdj-scan; chown -R u /home/u/c
    su u -c "cd ~/c && CDJ_SCAN=\$PWD/scanner/target/release/cdj-scan bash tests/test_fish.sh"' 2>&1)
  if tail -1 <<<"$out" | grep -q 'all tests passed'; then echo "PASS $b: $(tail -1 <<<"$out")"; else echo "FAIL $b"; tail -15 <<<"$out"; rc=1; fi
done
exit $rc
