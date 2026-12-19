#!/usr/bin/env bash
# Ownership filter (SECURITY.md S1). Needs a directory owned by ANOTHER user, so it runs in Docker (tests/e2e/run.sh):
# root prepares $1 = a shared dir with build.1 (ours, older), build.2 (foreign, newer, its group one of ours) holding
# our deep, alien (foreign, no group of ours) holding our far, and prim (foreign, our PRIMARY group) holding our
# near, then runs this as the user.
SH=${1:?shared dir}; R=$(cd -- "$(dirname -- "$0")/.." && pwd)
fail=0; ok() { [ "$2" = "$3" ] || { echo "FAIL[$B] $1: got '$2' want '$3'"; fail=1; }; }
B=bash   # the rule lives in cdj-scan; one glue suffices
{ C=$(mktemp -d); export CDJ_CACHE=$C/dirs CDJ_HISTORY=$C/hist CDJ_IGNORE=$C/ign
  source "$R/shell/cdj.bash"
  cd /; cdj "$SH" build >/dev/null;                       ok own-wins "$PWD" "$SH/build.1"
  cd /; CDJ_ANY_OWNER=1 cdj -r "$SH" build >/dev/null;    ok any-owner "$PWD" "$SH/build.2"
  ok foreign-cached "$(grep -c "$SH/build.2" "$CDJ_CACHE")" 1
  cd /; cdj "$SH" build >/dev/null;                       ok cache-filtered "$PWD" "$SH/build.1"
  ok foreign-purged "$(grep -c "$SH/build.2" "$CDJ_CACHE")" 0
  cd /; cdj "$SH" build.2 >/dev/null 2>&1;                ok foreign-exact "$? $PWD" "1 /"
  # ours, inside a foreign dir: its owner can swap it between the check and the cd (SECURITY.md S18), so it counts
  # only where we share a group with the owner (a shared project), not below a stranger's directory
  ok shared-group-below "$(cd /; cdj "$SH" deep >/dev/null && echo "$PWD")" "$SH/build.2/deep"
  ok shared-group-cache "$(cd /; cdj "$SH" deep >/dev/null && echo "$PWD")" "$SH/build.2/deep"
  cd /; cdj "$SH" far >/dev/null 2>&1;                    ok foreign-below "$? $PWD" "1 /"
  cd /; cdj "$SH" near >/dev/null 2>&1;                   ok primary-group-below "$? $PWD" "1 /"   # one group for all users
  cd /; CDJ_ANY_OWNER=1 cdj "$SH" far >/dev/null;         ok foreign-below-any "$PWD" "$SH/alien/far"
  cd /; cdj "$SH" far >/dev/null 2>&1;                    ok foreign-below-cache "$? $PWD" "1 /"
  rm -rf "$C"
}
[ $fail -eq 0 ] && echo "owner: all tests passed"; exit $fail
