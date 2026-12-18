# cdc – change directory to the Current one: bash glue. Source it (a child process cannot cd the caller), or:
# eval "$(cdc-scan init bash)".
# All logic (lookup, cache, history, completion) is in cdc-scan (scanner/, Rust); this file only changes directory,
# keeps this shell's history cursor ($_CDC_TS) and logs plain `cd` from the prompt hook. Full help: cdc -h

if [ "${BASH_VERSINFO[0]:-0}" -lt 4 ] || { [ "${BASH_VERSINFO[0]}" -eq 4 ] && [ "${BASH_VERSINFO[1]}" -lt 4 ]; }; then
  case $- in *i*) # the hint is for people: `bash -lc` run by tools (macOS /bin/bash reads ~/.bash_profile) stays quiet
    echo "cdc: needs bash >= 4.4 (this is ${BASH_VERSION:-not bash}; macOS: use zsh, or brew install bash)" >&2;; esac
  return 1 2>/dev/null || exit 1
fi
_CDC_DIR=$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")   # @init: `cdc-scan init` puts its own directory here
# engine: $CDC_SCAN, else installed next to this file, else the dev build
if [ -n "${CDC_SCAN-}" ]; then _CDC_SCAN=$CDC_SCAN
else for _CDC_SCAN in "$_CDC_DIR/cdc-scan" "$_CDC_DIR/../scanner/target/release/cdc-scan" ""; do [ -x "$_CDC_SCAN" ] && break; done; fi
[ -x "$_CDC_SCAN" ] || echo "cdc: cdc-scan not found (run install.sh, or set CDC_SCAN)" >&2
# man page: installed next to this file, else in the checkout. A trailing ':' keeps man's default search path.
for _CDC_MAN in "$_CDC_DIR/man" "$_CDC_DIR/../man"; do
  [ -r "$_CDC_MAN/man1/cdc.1" ] || continue
  case ":${MANPATH-}:" in *":$_CDC_MAN:"*) ;; *) export MANPATH="$_CDC_MAN:${MANPATH-}";; esac; break
done; unset _CDC_MAN
: "${_CDC_LAST=$PWD}"   # last dir recorded by this shell (the prompt hook compares against it)

_cdc() { CDC_PWD=$PWD CDC_TS=${_CDC_TS-} command "$_CDC_SCAN" "$@"; }

_cdc_noglob_end() { [[ ${_CDC_F-f} == *f* ]] || set +f; unset _CDC_F; }   # undo the alias's `set -f`

_cdc_prompt() { # PROMPT_COMMAND hook: log directory changes made by plain `cd` (cdc sets _CDC_LAST itself)
  [ -z "${_CDC_F+x}" ] || _cdc_noglob_end   # `cdc … | x` ran cdc in a subshell: globbing is still off here
  [ "$PWD" = "$_CDC_LAST" ] && return 0
  _CDC_LAST=$PWD; _CDC_TS=; _cdc hist-add "$PWD"
}

function cdc {   # `function` form: the `alias cdc` below would otherwise expand here and break sourcing
  _cdc_noglob_end   # the arguments arrived unexpanded (`*dmz*` is cdc's pattern); globbing is back for the body
  local o m s p w=
  case $1 in
    -h|--help) _cdc help; return;;
    -l) _cdc list "${@:2}"; return;;
    -i) _cdc ignores; return;;
    -u) # update from where install.sh installed it, load the new glue here, then go on with the rest
        [ -r "$_CDC_DIR/install.sh" ] || { echo "cdc: -u: not installed by install.sh (a package: update with its manager)" >&2; return 1; }
        _CDC_RELOAD=1 command bash "$_CDC_DIR/install.sh" --update --prefix "$_CDC_DIR" || return
        . "$_CDC_DIR/cdc.bash" || return; shift; [ $# -eq 0 ] || cdc "$@"; return;;
    -H) o=$(_cdc hist "${@:2}") || return
        while IFS=$'\t' read -r m s p; do printf '%s %(%F %R)T  %s\n' "$m" "$s" "$p"; done <<<"$o"; return;;
  esac
  if [ $# -eq 0 ] && command -v fzf >/dev/null; then   # pick: history newest first, then the cache
    p=$(_cdc pick | fzf --height=40% --reverse --prompt='cdc> ') && [ -n "$p" ] || return 1
    cd -- "$p" && _cdc hist-add "$PWD" && _CDC_LAST=$PWD && _CDC_TS=; return
  fi
  for p; do case $p in -w|--where) w=1;; -a|--all) w=a; break;; --) break;; -?*) ;; *) break;; esac; done
  o=$(_cdc go "$@") || return   # "<cursor>\t<dir>"; Ctrl-C here leaves $PWD untouched
  [ "$w" != a ] || { while IFS=$'\t' read -r s p; do printf '%(%F %R)T  %s\n' "$s" "$p"; done <<<"$o"; return; }
  if [ -n "$w" ]; then   # -w: where, not there. Raw for $(…); quoted on a terminal if it holds control characters (S5)
    p=${o#*$'\t'}; if [ -t 1 ] && [[ $p == *[[:cntrl:]]* ]]; then printf '%q\n' "$p"; else printf '%s\n' "$p"; fi; return
  fi
  cd -- "${o#*$'\t'}" || return
  _CDC_TS=${o%%$'\t'*}; _CDC_LAST=$PWD
}

_cdc_complete() {
  local out rc n cur=${COMP_WORDS[COMP_CWORD]}
  COMPREPLY=()
  out=$(_cdc complete "${COMP_WORDS[@]:1:COMP_CWORD}"); rc=$?
  if [ $rc -eq 3 ]; then   # the word may be <from>: complete directories, one entry per path, spaces kept
    compopt -o filenames 2>/dev/null; mapfile -t COMPREPLY < <(compgen -d -- "$cur"); return
  fi
  while IFS= read -r n; do [ -n "$n" ] && COMPREPLY+=("$(printf '%q' "$n")"); done <<<"$out"
}
complete -F _cdc_complete cdc
# `cdc *dmz*` reaches cdc as typed: globbing is off for the arguments, back on in the function (or at the next
# prompt, if cdc ran in a subshell). Recorded ($-) so a user's own `set -f` stays. Aliases expand only interactively.
alias cdc='_CDC_F=$-; set -f; cdc'

if [[ $- == *i* ]]; then   # interactive: log plain `cd` too (idempotent registration)
  if [[ ${PROMPT_COMMAND@a} == *a* ]]; then
    [[ " ${PROMPT_COMMAND[*]} " == *" _cdc_prompt "* ]] || PROMPT_COMMAND+=(_cdc_prompt)
  else   # shellcheck disable=SC2128,SC2178  # string form of PROMPT_COMMAND (bash < 5.1 or user choice)
    case "$PROMPT_COMMAND" in *_cdc_prompt*) ;; *) PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND;}_cdc_prompt";; esac
  fi
fi
