# cdj – cd, jump to the most recently modified one: bash glue. Source it (a child process cannot cd the caller), or:
# eval "$(cdj-scan init bash)".
# All logic (lookup, cache, history, completion) is in cdj-scan (scanner/, Rust); this file only changes directory,
# keeps this shell's history cursor ($_CDJ_TS) and logs plain `cd` from the prompt hook. Full help: cdj -h

if [ "${BASH_VERSINFO[0]:-0}" -lt 4 ] || { [ "${BASH_VERSINFO[0]}" -eq 4 ] && [ "${BASH_VERSINFO[1]}" -lt 4 ]; }; then
  case $- in *i*) # the hint is for people: `bash -lc` run by tools (macOS /bin/bash reads ~/.bash_profile) stays quiet
    echo "cdj: needs bash >= 4.4 (this is ${BASH_VERSION:-not bash}; macOS: use zsh, or brew install bash)" >&2;; esac
  return 1 2>/dev/null || exit 1
fi
_CDJ_DIR=$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")   # @init: `cdj-scan init` puts its own directory here
# engine: $CDJ_SCAN, else installed next to this file, else the dev build
if [ -n "${CDJ_SCAN-}" ]; then _CDJ_SCAN=$CDJ_SCAN
else for _CDJ_SCAN in "$_CDJ_DIR/cdj-scan" "$_CDJ_DIR/../scanner/target/release/cdj-scan" ""; do [ -x "$_CDJ_SCAN" ] && break; done; fi
[ -x "$_CDJ_SCAN" ] || echo "cdj: cdj-scan not found (run install.sh, or set CDJ_SCAN)" >&2
# man page: installed next to this file, else in the checkout. A trailing ':' keeps man's default search path.
for _CDJ_MAN in "$_CDJ_DIR/man" "$_CDJ_DIR/../man"; do
  [ -r "$_CDJ_MAN/man1/cdj.1" ] || continue
  case ":${MANPATH-}:" in *":$_CDJ_MAN:"*) ;; *) export MANPATH="$_CDJ_MAN:${MANPATH-}";; esac; break
done; unset _CDJ_MAN
_CDJ_CMD=cdj   # this command's name (cdj-scan init bash --cmd NAME renames it; -u reloads it so)
: "${_CDJ_LAST=$PWD}"   # last dir recorded by this shell (the prompt hook compares against it)

_cdj() { CDJ_PWD=$PWD CDJ_TS=${_CDJ_TS-} command "$_CDJ_SCAN" "$@"; }

_cdj_noglob_end() { [[ ${_CDJ_F-f} == *f* ]] || set +f; unset _CDJ_F; }   # undo the alias's `set -f`

_cdj_prompt() { # PROMPT_COMMAND hook: log directory changes made by plain `cd` (cdj sets _CDJ_LAST itself)
  [ -z "${_CDJ_F+x}" ] || _cdj_noglob_end   # `cdj … | x` ran cdj in a subshell: globbing is still off here
  [ "$PWD" = "$_CDJ_LAST" ] && return 0
  _CDJ_LAST=$PWD; _CDJ_TS=; _cdj hist-add "$PWD"
}

function cdj {   # `function` form: the `alias cdj` below would otherwise expand here and break sourcing
  _cdj_noglob_end   # the arguments arrived unexpanded (`*dmz*` is cdj's pattern); globbing is back for the body
  local o p w=
  case $1 in
    -h|--help) _cdj help; return;;
    -l) _cdj list "${@:2}"; return;;
    -i) _cdj ignores; return;;
    -u) # update from where install.sh installed it, load the new glue here, then go on with the rest
        [ -r "$_CDJ_DIR/install.sh" ] || { echo "cdj: -u: not installed by install.sh (a package: update with its manager)" >&2; return 1; }
        _CDJ_RELOAD=1 command bash "$_CDJ_DIR/install.sh" --update --prefix "$_CDJ_DIR" || return
        if [ "_$_CDJ_CMD" = _cdj ]; then . "$_CDJ_DIR/cdj.bash"; else eval "$(command "$_CDJ_SCAN" init bash --cmd "$_CDJ_CMD")"; fi || return
        shift; [ $# -eq 0 ] || cdj "$@"; return;;
    -H) _cdj hist "${@:2}"; return;;
  esac
  if [ $# -eq 0 ] && command -v fzf >/dev/null; then   # pick: history newest first, then the cache
    p=$(_cdj pick | fzf --height=40% --reverse --prompt='cdj> ') && [ -n "$p" ] || return 1
    cd -- "$p" && _cdj hist-add "$PWD" && _CDJ_LAST=$PWD && _CDJ_TS=; return
  fi
  for p; do case $p in -w|--where) w=1;; -a|--all) w=a; break;; --) break;; -?*) ;; *) break;; esac; done
  [ "$w" != a ] || { _cdj go "$@"; return; }   # -a: the list, as cdj-scan formats it
  o=$(_cdj go "$@") || return   # "<cursor>\t<dir>"; Ctrl-C here leaves $PWD untouched
  if [ -n "$w" ]; then   # -w: where, not there. Raw for $(…); quoted on a terminal if it holds control characters (S5)
    p=${o#*$'\t'}; if [ -t 1 ] && [[ $p == *[[:cntrl:]]* ]]; then printf '%q\n' "$p"; else printf '%s\n' "$p"; fi; return
  fi
  cd -- "${o#*$'\t'}" || return
  _CDJ_TS=${o%%$'\t'*}; _CDJ_LAST=$PWD
}

_cdj_complete() {
  local out rc n cur=${COMP_WORDS[COMP_CWORD]}
  COMPREPLY=()
  out=$(_cdj complete "${COMP_WORDS[@]:1:COMP_CWORD}"); rc=$?
  if [ $rc -eq 3 ]; then   # the word may be <from>: complete directories, one entry per path, spaces kept
    compopt -o filenames 2>/dev/null; mapfile -t COMPREPLY < <(compgen -d -- "$cur"); return
  fi
  while IFS= read -r n; do   # ^name: the caret needs no quoting (%q would write \^)
    [ -z "$n" ] || if [[ $n == ^* ]]; then COMPREPLY+=("^$(printf '%q' "${n#^}")"); else COMPREPLY+=("$(printf '%q' "$n")"); fi
  done <<<"$out"
}
complete -F _cdj_complete cdj
# `cdj *dmz*` reaches cdj as typed: globbing is off for the arguments, back on in the function (or at the next
# prompt, if cdj ran in a subshell). Recorded ($-) so a user's own `set -f` stays. Aliases expand only interactively.
alias cdj='_CDJ_F=$-; set -f; cdj'

if [[ $- == *i* ]]; then   # interactive: log plain `cd` too (idempotent registration)
  if [[ ${PROMPT_COMMAND@a} == *a* ]]; then
    [[ " ${PROMPT_COMMAND[*]} " == *" _cdj_prompt "* ]] || PROMPT_COMMAND+=(_cdj_prompt)
  else   # shellcheck disable=SC2128,SC2178  # string form of PROMPT_COMMAND (bash < 5.1 or user choice)
    case "$PROMPT_COMMAND" in *_cdj_prompt*) ;; *) PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND;}_cdj_prompt";; esac
  fi
fi
