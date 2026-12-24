#!/usr/bin/env bash
# Tests for cdj: every case runs as a snippet in the shell under test (bash, and zsh when installed) with that
# shell's glue sourced, so both glues are held to the same behaviour. Run: bash tests/test_cdj.sh
# Logic shared by both (cache caps, history trim, quoting, paths) is unit-tested in scanner/ (cargo test).
SRC=$(cd -- "$(dirname -- "$0")/.." && pwd)
DIRS=(); trap 'rm -rf "${DIRS[@]}"' EXIT
fail=0
assert() { [ "$2" = "$3" ] || { echo "FAIL[$B] $1: got '$2' want '$3'"; fail=1; }; }
run() { local s=$1; shift; "${X[@]}" -c ". \"\$G\" || exit 9; $s" _ "$@"; }   # snippet in the shell under test
at() { run 'cd "$1" || exit 9; shift; cdj "$@" >/dev/null 2>&1; echo "$? $PWD"' "$@"; }   # dir args… -> "rc pwd"
check() { # name expected-relative-path (or "" = cwd unchanged, rc!=0) cdj-args...   (from $T, HOME=$T)
  local n=$1 want=$2 r; shift 2; r=$(at "$T" "$@"); local rc=${r%% *} got=${r#* }; got=${got#"$T"}; got=${got#/}
  if [ -z "$want" ]; then [ "$rc" != 0 ] && [ -z "$got" ] || { echo "FAIL[$B] $n: rc=$rc cwd=$got"; fail=1; }
  else [ "$rc" = 0 ] && [ "$got" = "$want" ] || { echo "FAIL[$B] $n: rc=$rc got=$got want=$want"; fail=1; }; fi
}
cached() { grep -cxF "$1" "$CDJ_CACHE"; }
complete_core() { (cd "${CROOT:-$T}" && CDJ_PWD=$PWD "$SCAN" complete "$@") | LC_ALL=C sort | paste -sd' '; }

SCAN=${CDJ_SCAN:-$SRC/scanner/target/release/cdj-scan}
[ -x "$SCAN" ] || { echo "FAIL no cdj-scan at $SCAN (cd scanner && cargo build --release)"; exit 1; }
export CDJ_SCAN=$SCAN

suite() { # $1 = shell
  B=$1
  case $B in bash) X=(bash --norc --noprofile); G=$SRC/shell/cdj.bash;; zsh) X=(zsh -f); G=$SRC/shell/cdj.zsh;; esac
  export G T C; T=$(mktemp -d); C=$(mktemp -d); DIRS+=("$T" "$C")
  unset CDJ_ROOT CDJ_TTL; export CDJ_PRINT=0   # quiet runs; the default (print) is tested on its own
  export HOME=$T CDJ_CACHE=$C/dirs CDJ_HISTORY=$C/hist CDJ_IGNORE=$C/ignore CDJ_WALKS=$C/walks
  mkdir -p "$T/a/folder.1" "$T/b/folder.2" "$T/.git/folder.9" "$T/sp ace/folder.3" "$T/x/folderly" \
           "$T/backup_of_x/folder.5" "$T/y/folder.7.egg-info" "$T/z/folder.8.bak"
  touch -d '2026-01-01' "$T/a/folder.1"; touch -d '2026-02-01' "$T/b/folder.2"
  touch -d '2026-03-01' "$T/.git/folder.9"; touch -d '2025-01-01' "$T/sp ace/folder.3"
  touch -d '2026-05-01' "$T/backup_of_x/folder.5" "$T/y/folder.7.egg-info" "$T/z/folder.8.bak"

  # resolution (the last three newest dirs are ignored by the built-in patterns)
  check stem-newest   b/folder.2 folder
  check exact         a/folder.1 folder.1
  check missing       ""         nope
  check pruned        ""         folder.9
  check ignored       ""         folder.5
  check ignored-glob  ""         folder.7.egg-info
  check space         "sp ace/folder.3" folder.3
  # patterns: `*` / `?` matched by cdj (whole name or the part before a dot); smart case
  check pattern       b/folder.2 '*lder'      # folder.2 newer than folder.1; folderly does not end in `lder`
  check pattern-any   x/folderly 'fo*'        # the newest of folder.1 folder.2 folder.3 folderly
  check pattern-q     a/folder.1 'f?lder.1'
  check pattern-none  ""         '*zzz*'
  check pattern-ign   ""         '*.egg-info'  # ignored names stay ignored
  # parts: a/name = name below a directory matching a (any depth, in order); the newer b/folder.2 is not below a
  check part          a/folder.1 a/folder
  check part-pattern  a/folder.1 'a/f*'
  check part-none     ""         c/folder
  assert part-empty   "$(at "$T" a//folder)" "2 $T"
  mkdir -p "$T/cs/Casey.1"
  check case-folds    cs/Casey.1 casey
  check case-exact    cs/Casey.1 Casey
  check case-capital  ""         CASEY
  rm -r "$T/cs"
  check no-prefix     ""         folder.      # must not match folderly
  check no-arg        ""
  # cache
  assert cache-filled  "$(cached "$T/b/folder.2")" 1
  assert cache-pruned  "$(cached "$T/.git/folder.9")" 0
  assert cache-private "$(stat -c %a "$CDJ_CACHE")" 600
  # freshness: a new sibling of a cached match is seen at once (its parent changed since the walk); a new match
  # elsewhere after the background walk of a lookup past CDJ_TTL hours (record aged here), or with -r; CDJ_TTL=0:
  # the cache is never stale
  mkdir "$T/b/folder.4"; touch -d '2026-04-01' "$T/b/folder.4"
  check sibling-seen   b/folder.4 folder
  rmdir "$T/b/folder.4"
  check dead-skipped   b/folder.2 folder
  assert dead-purged   "$(cached "$T/b/folder.4")" 0
  mkdir "$T/b/folder.5"$'\n'x; check sibling-nl-skipped b/folder.2 folder   # S13 on the sibling path too
  assert sibling-nl-not-cached "$(grep -c "^$T/b/folder.5" "$CDJ_CACHE")" 0; rmdir "$T/b/folder.5"$'\n'x
  mkdir -p "$T/n/folder.61"; touch -d '2026-04-02' "$T/n/folder.61"
  check cache-hit-stale b/folder.2 folder      # by design within the TTL
  age() { awk -F'\t' -v OFS='\t' -v t=$(( $(date +%s) - 25 * 3600 )) '$2 == "folder" { $1 = t } 1' "$CDJ_WALKS" >"$C/w" && mv "$C/w" "$CDJ_WALKS"; }
  age; CDJ_TTL=0 check ttl-off b/folder.2 folder
  age; assert ttl-units "$(CDJ_TTL=2d run 'cd "$T"; cdj -v folder 2>&1 >/dev/null' | grep -c 'cache, .*stale')" 0   # 25 h < 2d
  age; check ttl-stale  b/folder.2 folder      # past the TTL: the cache answers at once, a background walk refreshes
  for _ in $(seq 50); do [ "$(cached "$T/n/folder.61")" = 1 ] && break; sleep 0.1; done
  check ttl-refreshed  n/folder.61 folder       # ...so the next lookup sees the match created elsewhere
  walked() { awk -F'\t' -v t=$(( $(date +%s) - 600 )) '$2 == "folder" && $1 > t' "$CDJ_WALKS" | wc -l | tr -d ' '; }
  for _ in $(seq 50); do [ "$(walked)" = 1 ] && break; sleep 0.1; done; assert ttl-recorded "$(walked)" 1
  age; assert ttl-stale-said "$(CDJ_TTL=30m run 'cd "$T"; cdj -v folder 2>&1 >/dev/null' | grep -c 'cache, .*stale')" 1
  for _ in $(seq 50); do [ "$(walked)" = 1 ] && break; sleep 0.1; done   # its background walk ends before we go on
  mkdir -p "$T/m/folder.62"; touch -d '2026-04-03' "$T/m/folder.62"
  check refresh        m/folder.62 -r folder
  rm -r "$T/n" "$T/m"
  check refresh-dead   b/folder.2 folder
  # one walk with many matches must not evict the rest of the cache: only its newest 100 enter
  mkdir -p "$T/mm/many."{1..150}; touch -d '2026-01-01' "$T/mm/many."*; touch -d '2026-02-01' "$T/mm/many.7"
  check many-newest    mm/many.7 many
  assert many-capped   "$(grep -c '/mm/many\.' "$CDJ_CACHE")" 100
  assert many-kept-others "$(cached "$T/a/folder.1")" 1
  rm -r "$T/mm"
  # a newline in a name would split a path in the line-based files into two lines (SECURITY.md S13)
  mkdir -p "$T/evil"$'\n'"$T/q/inj.1" "$T/q/inj.1"; touch -d '2026-01-01' "$T/q/inj.1"
  check nl-skipped     q/inj.1 -r inj
  assert nl-not-cached "$(grep -c "^$T/evil" "$CDJ_CACHE")" 0
  "$SCAN" hist-add "$T/x"$'\n'"$T/q"; assert nl-not-logged "$(grep -cx "$T/q" "$CDJ_HISTORY")" 0
  rm -r "$T/evil"$'\n' "$T/q"
  printf '%s\n' "$T/y/folder.7.egg-info" >>"$CDJ_CACHE"                    # stale entry now covered by an ignore glob
  check ignored-in-cache b/folder.2 folder
  assert ignored-purged "$(cached "$T/y/folder.7.egg-info")" 0
  # search roots: $HOME (default), <from> (explicit dir), -g (git root)
  assert from-pwd        "$(at "$T/b" . folder.2)" "0 $T/b/folder.2"
  assert from-pwd-only   "$(at "$T/b" . folder.1)" "1 $T/b"                 # cached a/folder.1 is not below b/
  assert root-home       "$(at "$T/b" folder.1)" "0 $T/a/folder.1"
  assert from-abs        "$(at "$T/b" "$T/a" folder)" "0 $T/a/folder.1"
  assert env-root        "$(CDJ_ROOT=$T/a at "$T" folder)" "0 $T/a/folder.1"
  assert from-beats-env  "$(CDJ_ROOT=$T/a at "$T/b" "$T/b" folder)" "0 $T/b/folder.2"
  assert env-root-bad    "$(CDJ_ROOT=$T/nope at "$T" folder)" "2 $T"
  assert from-rel        "$(at "$T" a/ folder)" "0 $T/a/folder.1"
  assert from-dotdot     "$(at "$T/a" .. folder.3)" "0 $T/sp ace/folder.3"
  assert from-space      "$(at "$T" "sp ace" folder)" "0 $T/sp ace/folder.3"
  assert from-missing    "$(at "$T" nope folder)" "2 $T"
  assert three-args      "$(at "$T" a b folder)" "2 $T"
  git init -q "$T/repo" && mkdir -p "$T/repo/sub/deep" "$T/repo/other/folder.8"
  assert root-git        "$(at "$T/repo/sub/deep" -g folder.8)" "0 $T/repo/other/folder.8"
  assert root-git-only   "$(at "$T/repo/sub/deep" . folder.8)" "1 $T/repo/sub/deep"
  ln -s repo "$T/repolink"   # git prints the physical top level; cdj keeps the path the user came through
  assert root-git-link   "$(at "$T/repolink/sub/deep" -g folder.8)" "0 $T/repolink/other/folder.8"
  assert git-no-from     "$(at "$T/repo/sub/deep" -g .. folder.8)" "2 $T/repo/sub/deep"
  assert not-a-repo      "$(at "$T" -g x)" "2 $T"
  assert u-no-installer  "$(at "$T" -u x)" "1 $T"   # a glue sourced from a checkout has no install.sh beside it
  assert bad-option      "$(at "$T" -x)" "2 $T"
  # history: shared log, per-shell cursor
  rm -f "$CDJ_HISTORY"
  (umask 022; check h0 a/folder.1 folder.1); assert hist-private "$(stat -c %a "$CDJ_HISTORY")" 600
  rm -f "$CDJ_HISTORY"
  assert nav "$(run 'cd "$T"; for a in folder.1 folder.2 folder.3; do cdj "$a" >/dev/null; done
      for s in - - - + + + - X +; do if [ "$s" = X ]; then cdj folder.1 >/dev/null; else cdj "$s" >/dev/null 2>&1; fi
        echo "$? ${PWD#"$T"/}"; done' | paste -sd'|')" \
    "0 b/folder.2|0 a/folder.1|1 a/folder.1|0 b/folder.2|0 sp ace/folder.3|1 sp ace/folder.3|0 b/folder.2|0 a/folder.1|1 a/folder.1"
  run 'cd "$T" && cdj . folder.2' >/dev/null   # another shell, same log
  assert shared-log "$(at "$T/x" -)" "0 $T/b/folder.2"
  # prompt hook: plain cd is logged once, navigation is not logged
  n0=$(wc -l <"$CDJ_HISTORY")
  assert hook "$(run 'cd "$T/a"; _cdj_prompt; cd "$T/x"; _cdj_prompt; _cdj_prompt; cdj - >/dev/null; _cdj_prompt; echo ok')" ok
  assert hook-logs "$(( $(wc -l <"$CDJ_HISTORY") - n0 ))" 2
  assert hook-entry "$(tail -n1 "$CDJ_HISTORY" | cut -f2)" "$T/x"
  assert history-show "$(run 'cdj -H 2 2>/dev/null' | grep -c "^[ >] [0-9-]* [0-9:]*  $T/")" 2
  assert history-cursor "$(run 'cdj - >/dev/null; cdj -H 50' | grep -c '^>')" 1
  # n is a count: older lines left out -> a header on stderr; a non-number warns and shows the default
  assert history-header "$(run 'cdj -H 2' 2>&1 >/dev/null | grep -c '^cdj: the last 2 of [0-9]* history entries')" 1
  assert history-all-quiet "$(run 'cdj -H 999' 2>&1 >/dev/null | wc -l | tr -d ' ')" 0
  assert history-not-count "$(run 'cdj -H "Drop Box"' 2>&1 >/dev/null | grep -c "^cdj: -H takes a count: 'Drop Box'")" 1
  assert history-not-count-shows "$(run 'cdj -H "Drop Box"' 2>/dev/null | wc -l | tr -d ' ')" "$(run 'cdj -H' 2>/dev/null | wc -l | tr -d ' ')"
  # hook registration in interactive shells: once
  if [ "$B" = bash ]; then
    for pc in 'PROMPT_COMMAND="echo hi"' 'PROMPT_COMMAND=(echo)'; do
      assert "hook-once[$pc]" "$(bash --norc -ic "$pc; . '$G'; . '$G'; printf '%s\n' \"\${PROMPT_COMMAND[@]}\"" 2>/dev/null | grep -o _cdj_prompt | wc -l)" 1
    done
  else assert hook-once "$(zsh -f -ic ". '$G'; . '$G'; print -l \$precmd_functions" 2>/dev/null | grep -c _cdj_prompt)" 1; fi
  # eval "$(cdj-scan init SHELL)" (packages, cargo): no file to source, no CDJ_SCAN; the engine and the man page are
  # found next to the binary, whose directory is quoted into the glue (here it holds a space and a quote)
  I="$C/i n'it"; mkdir -p "$I/man/man1"; cp "$SCAN" "$I/cdj-scan"; : >"$I/man/man1/cdj.1"
  assert init "$(cd "$T" && env -u CDJ_SCAN -u MANPATH "${X[@]}" -c 'eval "$("$1" init "$2")"; cdj folder.1 >/dev/null; echo "$? $PWD|$_CDJ_SCAN|$MANPATH"' _ "$I/cdj-scan" "$B")" \
    "0 $T/a/folder.1|$I/cdj-scan|$I/man:"
  # --cmd j: the command is j (completion, alias, its messages), cdj stays free; internals and files keep their names
  assert init-cmd "$(cd "$T" && env -u CDJ_SCAN "${X[@]}" -c 'eval "$("$1" init "$2" --cmd j)"; shopt -s expand_aliases 2>/dev/null
    eval "j '\''*lder.1'\''" >/dev/null; echo "$? $PWD $_CDJ_CMD $(type cdj >/dev/null 2>&1 && echo cdj-too)"' _ "$I/cdj-scan" "$B")" "0 $T/a/folder.1 j "
  assert init-cmd-bad "$("$I/cdj-scan" init "$B" --cmd 'a;b' >/dev/null 2>&1; echo $?)" 2
  rm -r "$I"
  # ordering: sub-second mtimes count in any locale; equal mtimes -> smaller path
  mkdir -p "$T/s1/subsec.1" "$T/s2/subsec.2" "$T/t1/tie" "$T/t2/tie"
  touch -d '2026-01-01 00:00:00.7' "$T/s1/subsec.1"; touch -d '2026-01-01 00:00:00.2' "$T/s2/subsec.2"
  touch -d '2026-01-01 00:00:00' "$T/t1/tie" "$T/t2/tie"
  for loc in C hu_HU.UTF-8; do
    LC_ALL=$loc check "subsecond-walk[$loc]" s1/subsec.1 -r subsec; LC_ALL=$loc check "subsecond-cache[$loc]" s1/subsec.1 subsec
  done 2>/dev/null
  check tie-walk t1/tie -r tie; check tie-cache t1/tie tie
  # unreadable dir: skipped silently; symlinks: not followed; non-UTF-8 names: reachable (where the FS has them:
  # APFS refuses them with EILSEQ)
  mkdir -p "$T/np/tie.9" "$T/real/linked.1"; ln -s "$T/real/linked.1" "$T/s1/linked.2"
  nonutf=; mkdir -p "$T/$(printf '\xff')/nonutf.1" 2>/dev/null && nonutf=1
  touch -d 2026-09-01 "$T/np/tie.9"; chmod 000 "$T/np"
  assert eacces-quiet "$(run 'cd "$T"; cdj -q -r tie 2>&1 >/dev/null; echo "$? $PWD"')" "0 $T/t1/tie"
  if [ -n "$nonutf" ]; then check nonutf-walk "$(printf '\xff')/nonutf.1" -r nonutf
    check nonutf-cache "$(printf '\xff')/nonutf.1" nonutf; else echo "note: no non-UTF-8 names on this FS: nonutf tests skipped"; fi
  check symlink-not-followed real/linked.1 -r linked
  # a name stored decomposed (NFD: a + U+0301) is found by the precomposed query a terminal sends (NFC: U+00E1)
  mkdir -p "$T/nfd/$(printf 'a\xcc\x81rv\xc3\xadz.1')"
  check nfd-walk "nfd/$(printf 'a\xcc\x81rv\xc3\xadz.1')" -r "$(printf '\xc3\xa1rv\xc3\xadz')"
  check nfd-cache "nfd/$(printf 'a\xcc\x81rv\xc3\xadz.1')" "$(printf '\xc3\xa1rv\xc3\xadz')"; rm -rf "${T:?}/nfd"
  chmod 755 "$T/np"; rm -rf "${T:?}/np" "$T/real" "${T:?}/$(printf '\xff')" "$T/s1" "$T/s2" "$T/t1" "$T/t2"
  # a directory name carrying an escape sequence is shown quoted, never raw, in -l and -H (SECURITY.md S5)
  e=$'evil.\e]0;pwned\a'; mkdir -p "$T/$e"; check esc-reachable "$e" -r evil
  assert esc-list "$(run 'cdj -l evil' | grep -c $'\e')" 0; assert esc-hist "$(run 'cdj -H 1 2>/dev/null' | grep -c $'\e')" 0
  assert esc-list-quoted "$(run 'cdj -l evil')" "$(printf '%q' "$T/$e")"
  # the timestamp field of a history line is printed as a number, whatever the file holds
  cp "$CDJ_HISTORY" "$T/.hk"; printf '17\e]0;pwned\a000000\t%s\n' "$T" >>"$CDJ_HISTORY"
  assert esc-hist-ts "$(run 'cdj -H 1' 2>&1 | grep -c $'\e')" 0; mv "$T/.hk" "$CDJ_HISTORY"
  assert esc-print-quoted "$(run 'cd "$T"; cdj -p evil 2>&1')" "$(printf '%q' "$T/$e")"
  assert esc-where-raw "$(run 'cdj -w evil')" "$T/$e"   # captured: the bytes, for $(cdj -w …)
  if script -qec true /dev/null >/dev/null 2>&1; then   # on a terminal: quoted, never raw (util-linux script)
    assert esc-where-tty "$(script -qec "${X[*]} -c '. \"\$G\"; cdj -w evil'" /dev/null | grep -c $'\e')" 0
  fi
  rm -rf "${T:?}/$e"
  assert list-missing "$(run 'cdj -l evil')" "$(printf '%q' "$T/$e")  [missing]"
  # names starting with '-' need --
  mkdir -p "$T/-dash"; check dashdash -dash -- -dash; rmdir "$T/-dash"
  # CDJ_XDEV (SECURITY.md S8): /dev/shm is its own mount below /dev (host and Docker). Default: entered; CDJ_XDEV=1:
  # not walked into, a cached entry there is skipped but kept, the mount point itself still matches
  if [ -w /dev/shm ] && [ "$(stat -c %d /dev)" != "$(stat -c %d /dev/shm)" ]; then
    D=$(mktemp -d /dev/shm/cdjx.XXXXXX); mkdir "$D/xdevp.1"
    assert xdev-off            "$(at / -r /dev xdevp)" "0 $D/xdevp.1"
    assert xdev-cache-skipped  "$(CDJ_XDEV=1 at / /dev xdevp)" "1 /"
    assert xdev-0-is-off       "$(CDJ_XDEV=0 at / /dev xdevp)" "0 $D/xdevp.1"
    assert xdev-cache-kept     "$(cached "$D/xdevp.1")" 1
    assert xdev-walk           "$(CDJ_XDEV=1 at / -r /dev xdevp)" "1 /"
    assert xdev-mountpoint     "$(CDJ_XDEV=1 at / -r /dev shm)" "0 /dev/shm"
    rm -rf "$D"
  else echo "note: no separate /dev/shm mount: xdev tests skipped"; fi
  assert verbose "$(run 'cd "$T"; cdj -r -v folder.1 2>&1 >/dev/null' | grep -c '^cdj-scan: ')" 1
  assert verbose-cache "$(run 'cd "$T"; cdj -v folder.1 2>&1 >/dev/null' | grep -c '^cdj-scan: cache, ')" 1   # no walk ran
  # the dir landed in goes to stderr, like pwd: by default; -q / CDJ_PRINT=0 not; -p anyway; -s nothing at all
  assert print-default "$(env -u CDJ_PRINT "${X[@]}" -c '. "$G"; cd "$T"; cdj folder.1 2>&1; echo "$PWD"' | paste -sd'|')" "$T/a/folder.1|$T/a/folder.1"
  assert print-env-0   "$(CDJ_PRINT=0 run 'cd "$T"; cdj folder.1 2>&1')" ""
  assert print-flag    "$(CDJ_PRINT=0 run 'cd "$T"; cdj -p folder.1 2>&1')" "$T/a/folder.1"
  assert quiet         "$(CDJ_PRINT=1 run 'cd "$T"; cdj -q folder.1 2>&1; cdj --quiet folder.2 2>&1; echo "$PWD"')" "$T/b/folder.2"
  assert silent        "$(run 'cd "$T"; cdj -s -r -v folder.1 2>&1; cdj -s nope 2>&1; echo "$?"; cdj --silent -x 2>&1
      echo "$?"; cdj -g -s x 2>&1; echo "$? $PWD"' | paste -sd'|')" "1|2|2 $T/a/folder.1"
  assert silent-p-loses "$(run 'cd "$T"; cdj -p -s folder.1 2>&1')" ""
  n0=$(wc -l <"$CDJ_HISTORY")   # -w: where, not there; stdout, not logged, not printed twice
  assert where "$(run 'cd "$T"; cdj -w folder.1 2>&1; cdj --where -r -q folder.2; echo "$PWD"' | paste -sd'|')" \
    "$T/a/folder.1|$T/b/folder.2|$T"
  assert where-not-logged "$(wc -l <"$CDJ_HISTORY")" "$n0"
  mkdir -p "$T/al/all.1" "$T/al/all.2"; TZ=UTC touch -d '2026-01-01 10:00' "$T/al/all.1"; TZ=UTC touch -d '2026-01-02 11:00' "$T/al/all.2"
  n0=$(wc -l <"$CDJ_HISTORY")   # -a: every match newest first with its mtime; stays, not logged
  assert all "$(TZ=UTC run 'cd "$T"; cdj -a all; cdj --all -r all | wc -l; echo "$PWD"' | paste -sd'|')" \
    " 1  2026-01-02 11:00  $T/al/all.2| 2  2026-01-01 10:00  $T/al/all.1|2|$T"
  assert all-not-logged "$(wc -l <"$CDJ_HISTORY")" "$n0"
  assert all-not-nav "$(at "$T" -a -)" "2 $T"
  # where you are is not where you want to go: the newest match that is not $PWD (below it: up to it); the only one
  mkdir -p "$T/al/all.2/sub/deep" "$T/one/only.1"
  assert skip-here      "$(at "$T/al/all.2" all)" "0 $T/al/all.1"
  assert below-goes-up  "$(at "$T/al/all.2/sub" all)" "0 $T/al/all.2"
  assert only-stays     "$(at "$T/one/only.1" only)" "0 $T/one/only.1"
  # here through a symlink (lnk -> al): the walk and the history name it al/all.2, it is still here
  ln -s al "$T/lnk"
  assert skip-here-link "$(at "$T/lnk/all.2" all)" "0 $T/al/all.1"
  assert nav-here-link  "$(run 'cdj -q folder.1; cdj -q all.2; cd "$T/lnk/all.2"; cdj -q -; echo "$PWD"')" "$T/a/folder.1"
  rm "$T/lnk"
  # -N: the N-th newest, as -a numbers them; the current dir counts there
  assert nth            "$(at "$T/al/all.2" -2 all) $(at "$T" -1 all)" "0 $T/al/all.1 0 $T/al/all.2"
  assert nth-missing    "$(at "$T" -3 all) $(at "$T" -0 all)" "1 $T 2 $T"
  # -c: fzf over the matches (stub: the second line; Esc: nothing), one match needs no fzf
  mkdir -p "$C/pick2" "$C/esc"; printf '#!/bin/sh\nsed -n 2p\n' >"$C/pick2/fzf"; printf '#!/bin/sh\ncat >/dev/null; exit 130\n' >"$C/esc/fzf"
  chmod +x "$C/pick2/fzf" "$C/esc/fzf"
  assert choose         "$(PATH=$C/pick2:$PATH at "$T" -c all)" "0 $T/al/all.1"
  assert choose-esc     "$(PATH=$C/esc:$PATH at "$T" -c all)" "1 $T"
  assert choose-one     "$(PATH=$C/esc:$PATH at "$T" -c only)" "0 $T/one/only.1"   # fzf would say Esc
  # a path is a path (plain cd, logged); ^name: the nearest directory above here that matches; ^: the parent
  assert path-dotdot    "$(at "$T/al/all.2/sub" ..)" "0 $T/al/all.2"
  assert path-rel       "$(at "$T/al" ./all.1) $(at "$T" "$T/one")" "0 $T/al/all.1 0 $T/one"
  assert path-missing   "$(at "$T" ./nope) $(at "$T" -r ..)" "1 $T 2 $T"
  assert path-logged    "$(run 'cd "$T"; cdj ./al; tail -n1 "$CDJ_HISTORY" | cut -f2')" "$T/al"
  assert up-name        "$(at "$T/al/all.2/sub/deep" '^all*') $(at "$T/al/all.2/sub/deep" ^sub)" "0 $T/al/all.2 0 $T/al/all.2/sub"
  assert up-parent      "$(at "$T/al/all.2/sub" ^) $(at "$T/al/all.2/sub" ^zzz)" "0 $T/al/all.2 1 $T/al/all.2/sub"
  rm -r "$T/al" "$T/one"
  assert where-fails "$(run 'cd "$T"; cdj -w nope 2>/dev/null; echo "$?"')" 1
  r=$(CDJ_PRINT=1 run 'cd "$T"; cdj -q folder.2; cdj - 2>&1; echo "$? $PWD"')
  assert print-nav   "${r#*$'\n'}" "0 ${r%%$'\n'*}"
  assert quiet-nav   "$(CDJ_PRINT=1 run 'cd "$T"; cdj -q folder.2; cdj -q - 2>&1; echo "$?"')" 0
  # interactive use: the glue's alias keeps the shell from expanding a pattern (*lder.2 would match the file
  # xlder.2), and globbing is back afterwards, also after `cdj … | cat` (a subshell: the prompt hook restores it).
  # eval: an alias applies to lines parsed after it is defined (zsh -c parses the whole string at once)
  : >"$T/xlder.2"; pre=:; [ "$B" = zsh ] || pre='shopt -s expand_aliases'
  assert alias-noglob "$(run "$pre"'; eval "cd \"\$T\"; cdj *lder.2; echo \$PWD; cd \"\$T\"; echo *lder.2
    cdj -w *lder.2 | cat; _cdj_prompt; echo *lder.2"' | paste -sd'|')" "$T/b/folder.2|xlder.2|$T/b/folder.2|xlder.2"
  [ "$B" = zsh ] || assert alias-keeps-own-noglob "$(run "$pre"'; set -f; eval "cdj folder.1"; echo "$-" | grep -c f')" 1
  rm "$T/xlder.2"
  assert flags-then-nav "$(run 'cd "$T"; cdj folder.2 >/dev/null; cdj -v - >/dev/null 2>&1; echo $?')" 0   # was: a dir named '-'
  assert nav-no-rescan  "$(at "$T" -r -)" "2 $T"
  # picker (fzf stub on PATH: takes the first candidate; a vanished newest history entry must not be offered)
  mkdir -p "$C/bin"; printf '#!/bin/sh\nhead -n1\n' >"$C/bin/fzf"; chmod +x "$C/bin/fzf"
  printf '%s\t%s\n' "$(date +%s%6N)" "$T/gone" >>"$CDJ_HISTORY"
  assert pick-newest-existing "$(PATH=$C/bin:$PATH at "$T")" "0 $(grep -av "$T/gone" "$CDJ_HISTORY" | tail -n1 | cut -f2)"
  # an fzf installed after the shell looked for it once is used at once (zsh: no rehash needed)
  mkdir -p "$C/late"; printf '#!/bin/sh\nIFS= read -r l; printf "%%s\\n" "$l"\n' >"$C/fzf.late"; chmod +x "$C/fzf.late"
  assert fzf-late "$(run 'PATH=$1/late; cd "$T"; cdj >/dev/null 2>&1; a=$?; /bin/cp "$1/fzf.late" "$1/late/fzf"
    cdj >/dev/null 2>&1; echo "$a $? $PWD"' "$C")" "2 0 $(grep -av "$T/gone" "$CDJ_HISTORY" | tail -n1 | cut -f2)"
  # list / ignore / help / options
  assert list "$(run 'cdj -l folder.1')" "$T/a/folder.1"
  assert ignores-literal "$(run 'cd "$T"; touch x.bak; cdj -i; rm x.bak' | grep -cxF -e '*.bak' -e '*.egg-info' -e node_modules -e .gradle -e _build)" 5
  assert ignores-unique "$(run 'cdj -i' | LC_ALL=C sort | LC_ALL=C uniq -d)" ""
  mkdir -p "$T/j/.gradle/folder.6" "$T/e/_build/folder.6"; touch -d '2026-06-01' "$T/j/.gradle/folder.6" "$T/e/_build/folder.6"
  check lang-ignored   ""  -r folder.6                       # JVM and Elixir caches are pruned like node_modules
  printf '# mine\nfolder.3   # trailing\n.git\n\n' >"$CDJ_IGNORE"
  assert ignore-file "$(run 'cdj -i' | tail -n1)" "folder.3"
  assert ignore-dedup "$(run 'cdj -i' | grep -cxF .git)" 1
  check custom-ignore  ""  -r folder.3
  printf '!.gradle\n' >"$CDJ_IGNORE"                         # '!' drops a built-in
  assert unignore "$(run 'cdj -i' | grep -cxF .gradle)" 0
  check unignored      j/.gradle/folder.6 -r folder.6
  : >"$CDJ_IGNORE"; rm -rf "$T/j" "$T/e"
  # hidden dirs of $HOME (built-in ~/.*) and agent session stores (.claude anywhere) are skipped; a <from> inside
  # one is searched; a path glob of one's own prunes one tree; !~/.* drops the built-in
  mkdir -p "$T/.hid/hidn.1" "$T/w/.claude/hidn.2" "$T/big/hidn.3"
  touch -d 2026-07-01 "$T/.hid/hidn.1"; touch -d 2026-07-02 "$T/w/.claude/hidn.2"; touch -d 2026-06-01 "$T/big/hidn.3"
  # shellcheck disable=SC2088  # a literal ~ is what the ignore file holds
  assert ignores-home "$(run 'cdj -i' | grep -cxF -e '~/.*' -e .claude -e .codex)" 3
  check hidden-skipped   big/hidn.3 -r hidn
  assert hidden-from     "$(at "$T" "$T/.hid" hidn)" "0 $T/.hid/hidn.1"
  check hidden-cache     big/hidn.3 hidn               # the cached .hid match is not the answer from $HOME
  # shellcheck disable=SC2088
  printf '~/big/\n' >"$CDJ_IGNORE"; check path-ignore "" -r hidn
  printf '!~/.*\n' >"$CDJ_IGNORE";  check hidden-unignored .hid/hidn.1 -r hidn   # .claude stays ignored
  : >"$CDJ_IGNORE"; rm -rf "$T/.hid" "$T/w" "$T/big"
  H=$(run 'cdj -h')
  grep -q 'fzf' <<<"$H" || { echo "FAIL[$B] help lacks fzf"; fail=1; }
  for o in -r -g -v -p -q -s -w -a -u -l -H -i -h -- '+' '[from]' '--quiet' '--silent' '--where' '--all'; do
    grep -qF -- "$o" <<<"$H" || { echo "FAIL[$B] help lacks $o"; fail=1; }; done
  grep -qF CDJ_ROOT <<<"$H" || { echo "FAIL[$B] help lacks CDJ_ROOT"; fail=1; }
  # shell completion through the glue (bash: COMP_WORDS; zsh's completion system needs a terminal: core tested below)
  if [ "$B" = bash ]; then
    assert complete-glue "$(run 'cd "$T"; COMP_WORDS=(cdj fold); COMP_CWORD=1; _cdj_complete; printf "%s\n" "${COMPREPLY[@]}"' | LC_ALL=C sort | paste -sd' ')" \
      "folder.1 folder.2 folder.3 folder.8 folderly"
    assert complete-path-space "$(run 'cd "$T"; COMP_WORDS=(cdj ./sp); COMP_CWORD=1; _cdj_complete; echo "${#COMPREPLY[@]}:${COMPREPLY[0]}"')" "1:./sp ace"
    assert complete-part "$(run 'cd "$T"; COMP_WORDS=(cdj a/fol); COMP_CWORD=1; _cdj_complete; printf "%s\n" "${COMPREPLY[@]}"')" "a/folder.1"
    assert complete-pattern "$(run 'cd "$T"; COMP_WORDS=(cdj "*lder.2"); COMP_CWORD=1; _cdj_complete; printf "%s\n" "${COMPREPLY[@]}"')" "folder.2"
    mkdir "$T/b/sp ace.9"; assert complete-quoted "$(run 'cd "$T"; COMP_WORDS=(cdj "sp a"); COMP_CWORD=1; _cdj_complete; echo "${COMPREPLY[0]}"')" 'sp\ ace.9'; rmdir "$T/b/sp ace.9"
  fi
}

suite bash
if command -v zsh >/dev/null; then suite zsh
elif [ -n "$CDJ_REQUIRE_ZSH" ]; then echo "FAIL no zsh but CDJ_REQUIRE_ZSH is set"; fail=1
else echo "note: zsh not installed, only the bash glue was tested (tests/e2e/run.sh tests both)"; fi

# shell-independent: the documented surface, completion in the engine, the raw walk
B=core; T=$(mktemp -d); DIRS+=("$T"); export HOME=$T CDJ_CACHE=$T/.c CDJ_HISTORY=$T/.h CDJ_IGNORE=$T/.i
mkdir -p "$T/a/folder.1" "$T/b/folder.2" "$T/x/folderly" "$T/repo/other/folder.8"; git init -q "$T/repo"
for o in -r -g -v -p -q -s -w -a -u -l -H -i -h -- '+' '[from]'; do grep -qF -- "cdj $o" "$SRC/README.md" || { echo "FAIL[$B] README lacks $o"; fail=1; }; done
for v in CDJ_ROOT CDJ_PRINT; do grep -qF $v "$SRC/README.md" || { echo "FAIL[$B] README lacks $v"; fail=1; }; done
# man page: every option and variable of `cdj -h` is in a .B* line (troff escapes stripped); groff lint if present
M=$(sed 's/\\-/-/g; s/\\f[BIRP]//g; s/\\ / /g' "$SRC/man/man1/cdj.1" | grep '^\.B')
for o in -r -g -v -p -q -s -w -a --quiet --silent --where --all -u -l -H -i -h -- + CDJ_ROOT CDJ_SCAN CDJ_ANY_OWNER CDJ_CACHE CDJ_HISTORY CDJ_IGNORE CDJ_XDEV CDJ_TTL CDJ_WALKS CDJ_PRINT; do
  grep -qwF -- "$o" <<<"$M" || { echo "FAIL[$B] man lacks $o"; fail=1; }; done
if command -v groff >/dev/null; then assert man-lint "$(groff -man -ww -z "$SRC/man/man1/cdj.1" 2>&1)" ""; fi
"$SCAN" go folder.1 >/dev/null 2>&1   # fill the cache
assert complete-prefix "$(complete_core fold)" "folder.1 folder.2 folder.8 folderly"
assert complete-exact  "$(complete_core folder.2)" 'folder.2'
assert complete-flag   "$(complete_core -)" "-- --all --choose --help --quiet --silent --where -H -a -c -g -h -i -l -p -q -r -s -u -v -w"
assert complete-pattern "$(complete_core '*lder.')" "folder.1 folder.2 folder.8"
assert complete-part "$(complete_core 'repo/*.8')" "repo/folder.8"
mkdir -p "$T/al/all.2/sub"; assert complete-up "$(CROOT=$T/al/all.2/sub complete_core '^a')" "^al ^all.2"; rm -r "$T/al"
assert complete-smart-case "$(mkdir -p "$T/F/FOLDX"; complete_core foldx; rm -r "$T/F")" "FOLDX"
assert complete-after-flag "$(complete_core -r folder.2)" "folder.2"
assert complete-empty-cached "$(complete_core "")" "folder.1"
assert complete-env-root "$(CDJ_ROOT=$T/b complete_core fold)" "folder.2"
assert complete-root-g "$(CROOT=$T/repo complete_core -g fold)" "folder.8"
assert complete-from "$(complete_core "$T/b" fold)" "folder.2"
# shellcheck disable=SC2088  # a literal ~ is what the shell hands to completion
assert complete-from-tilde "$(complete_core '~/b' fold)" "folder.2"
(cd "$T" && "$SCAN" complete ./a >/dev/null); assert complete-path "$?" 3
assert scan-version "$("$SCAN" --version)" "cdj-scan $(cat "$SRC/VERSION")"
mkdir -p "$T/k/folder.1"; assert scan-names-dedup "$("$SCAN" --root "$T" --stem folder.1 --names | tr '\0' ' ')" "folder.1 "; rm -r "$T/k"
for o in "--bogus" "--root" "--root $T" "--root $T --stem x --limit q" "--root $T --stem x --uid q" "hist-add"; do
  "$SCAN" $o >/dev/null 2>&1; assert "scan-usage[$o]" "$?" 2; done
# a walk longer than 50 ms takes the load-adaptive path; on a TTY the progress line is drawn and erased
BIG=$(mktemp -d); DIRS+=("$BIG"); (cd "$BIG" && for i in {1..40}; do mkdir -p "$i"/{1..40}/{1..40}; done)   # one call with 64000 paths: E2BIG on macOS CI
if [ -r /proc/stat ]; then
  assert scan-adaptive "$("$SCAN" --root "$BIG" --stem none -v 2>&1 >/dev/null | grep -c 'idle cores [0-9]')" 1
else   # no load to sample (macOS): all cores; Apple Silicon (two core kinds): the P-cores
  n=$(getconf _NPROCESSORS_ONLN); p=$n
  [ "$(sysctl -n hw.nperflevels 2>/dev/null)" -gt 1 ] 2>/dev/null && p=$(sysctl -n hw.perflevel0.physicalcpu)
  v=$("$SCAN" --root "$BIG" --stem none -v 2>&1 >/dev/null); echo "note: $v"
  assert scan-all-cores "$(echo "$v" | grep -o '^cdj-scan: [0-9]*/[0-9]*') $(echo "$v" | grep -o '[0-9]* dirs')" "cdj-scan: $p/$n 65641 dirs"
fi
if script -qec true /dev/null >/dev/null 2>&1; then ontty() { script -qec "$*" /dev/null; }   # util-linux
elif script -q /dev/null true >/dev/null 2>&1; then ontty() { script -q /dev/null sh -c "$*"; }   # BSD (macOS)
else ontty() { return 1; }; fi
if ontty true >/dev/null 2>&1; then
  out=$(ontty "'$SCAN' --root '$BIG' --stem none" | od -An -c | tr -d ' \n')
  [[ $out == *scanningwith* && $out == *'\r033[K' ]] && out=drawn-and-erased
  assert scan-tty-progress "$out" drawn-and-erased
fi
if [ "$(uname -s)" = Darwin ]; then   # the firmlinked data volume is not walked a second time from above
  assert scan-firmlink-alias "$("$SCAN" --root /System/Volumes --stem Users --xdev | tr '\0' ' ')" ""
fi
assert scan-threads "$("$SCAN" --root "$T" --stem folder --threads 3 -v 2>&1 >/dev/null | grep -o '^cdj-scan: 3/')" "cdj-scan: 3/"
touch -d 2026-01-01 "$T/a/folder.1"; touch -d 2026-02-01 "$T/b/folder.2"; touch -d 2026-03-01 "$T/repo/other/folder.8"
assert scan-order "$("$SCAN" --root "$T" --stem folder --uid "$UID" | tr '\0' ' ' | sed "s|$T/||g")" "repo/other/folder.8 b/folder.2 a/folder.1 "
# README's "in essence" five lines land where cdj does (the newer x/folderly must lose); GNU find only (-printf)
if find "$T" -maxdepth 0 -printf '' 2>/dev/null; then
  f=$(sed -n '/^cdj() {   # the core of cdj/,/^}/p' "$SRC/README.md")
  assert readme-core "$(bash -c "$f"'
    cdj folder && pwd' 2>&1)" "$T/repo/other/folder.8"
fi
[ $fail -eq 0 ] && echo "cdj: all tests passed"; exit $fail
