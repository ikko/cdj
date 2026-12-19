# cdj – cd, jump to the most recently modified one: zsh glue. Source it from ~/.zshrc (after compinit for completion),
# or: eval "$(cdj-scan init zsh)".
# All logic (lookup, cache, history, completion) is in cdj-scan (scanner/, Rust); this file only changes directory,
# keeps this shell's history cursor ($_CDJ_TS) and logs plain `cd` from a precmd hook. Full help: cdj -h

typeset -g _CDJ_DIR=${${(%):-%x}:A:h}   # @init: `cdj-scan init` puts its own directory here
# engine: $CDJ_SCAN, else installed next to this file, else the dev build
typeset -g _CDJ_SCAN
if [[ -n ${CDJ_SCAN-} ]]; then _CDJ_SCAN=$CDJ_SCAN
else for _CDJ_SCAN in $_CDJ_DIR/cdj-scan $_CDJ_DIR/../scanner/target/release/cdj-scan ''; do [[ -x $_CDJ_SCAN ]] && break; done; fi
[[ -x $_CDJ_SCAN ]] || print -u2 "cdj: cdj-scan not found (run install.sh, or set CDJ_SCAN)"
# man page: installed next to this file, else in the checkout. A trailing ':' keeps man's default search path.
() {
  local m
  for m in $_CDJ_DIR/man $_CDJ_DIR/../man; do
    [[ -r $m/man1/cdj.1 ]] || continue
    [[ ":${MANPATH-}:" == *":$m:"* ]] || export MANPATH="$m:${MANPATH-}"; break
  done
}
typeset -g _CDJ_LAST=${_CDJ_LAST-$PWD} _CDJ_TS=${_CDJ_TS-}   # last dir recorded by this shell; history cursor

_cdj() { CDJ_PWD=$PWD CDJ_TS=$_CDJ_TS command $_CDJ_SCAN "$@"; }

_cdj_prompt() { # precmd hook: log directory changes made by plain `cd` (cdj sets _CDJ_LAST itself)
  [[ $PWD == "$_CDJ_LAST" ]] && return 0
  _CDJ_LAST=$PWD; _CDJ_TS=; _cdj hist-add "$PWD"
}

function cdj {   # `function` form: the `alias cdj` below would otherwise expand here when sourced again
  emulate -L zsh
  local o m s p t w=
  case $1 in
    -h|--help) _cdj help; return;;
    -l) _cdj list "${@:2}"; return;;
    -i) _cdj ignores; return;;
    -u) # update from where install.sh installed it, load the new glue here, then go on with the rest
        [[ -r $_CDJ_DIR/install.sh ]] || { print -u2 "cdj: -u: not installed by install.sh (a package: update with its manager)"; return 1; }
        _CDJ_RELOAD=1 command bash $_CDJ_DIR/install.sh --update --prefix $_CDJ_DIR || return
        . $_CDJ_DIR/cdj.zsh || return; shift; (( ! $# )) || cdj "$@"; return;;
    -H) o=$(_cdj hist "${@:2}") || return
        zmodload -F zsh/datetime b:strftime
        while IFS=$'\t' read -r m s p; do strftime -s t '%F %R' $s; print -r -- "$m $t  $p"; done <<<$o; return;;
  esac
  # pick: history newest first, then the cache. `command -v` searches PATH now; $commands is the table zsh filled
  # earlier, so an fzf installed since would be missed until rehash
  if (( ! $# )) && command -v fzf >/dev/null; then
    p=$(_cdj pick | fzf --height=40% --reverse --prompt='cdj> ') && [[ -n $p ]] || return 1
    builtin cd -- "$p" && _cdj hist-add "$PWD" && _CDJ_LAST=$PWD && _CDJ_TS=; return
  fi
  for p; do case $p in -w|--where) w=1;; -a|--all) w=a; break;; --) break;; -?*) ;; *) break;; esac; done
  o=$(_cdj go "$@") || return   # "<cursor>\t<dir>"; Ctrl-C here leaves $PWD untouched
  [[ $w != a ]] || { zmodload -F zsh/datetime b:strftime
    while IFS=$'\t' read -r s p; do strftime -s t '%F %R' $s; print -r -- "$t  $p"; done <<<$o; return; }
  if [[ -n $w ]]; then   # -w: where, not there. Raw for $(…); quoted on a terminal if it holds control characters (S5)
    p=${o#*$'\t'}; if [[ -t 1 && $p == *[[:cntrl:]]* ]]; then print -r -- ${(q+)p}; else print -r -- $p; fi; return
  fi
  builtin cd -- "${o#*$'\t'}" || return
  _CDJ_TS=${o%%$'\t'*}; _CDJ_LAST=$PWD
}

_cdj_complete() {
  local out rc
  out=$(_cdj complete "${(@)words[2,CURRENT-1]}" "$PREFIX"); rc=$?
  if (( rc == 3 )); then _path_files -/; return; fi   # the word may be <from>: complete directories
  local -a names; names=(${(f)out})
  compadd -U -a names   # -U: cdj-scan already matched (a pattern, any case): zsh must not filter by the typed word
}
(( $+functions[compdef] )) && compdef _cdj_complete cdj
alias cdj='noglob cdj'   # `cdj *dmz*` reaches cdj as typed: the pattern is cdj's, not the shell's

if [[ -o interactive ]]; then   # log plain `cd` too (add-zsh-hook registers once)
  autoload -Uz add-zsh-hook && add-zsh-hook precmd _cdj_prompt
  # TAB's default widget, expand-or-complete, expands `cdj *dmz` against the files here before completion runs:
  # on a cdj line, complete only. Only the default binding is wrapped: a Tab of the user's own (fzf-tab) stays.
  _cdj_tab() { if [[ ${${(z)LBUFFER}[1]} == cdj ]]; then zle complete-word; else zle expand-or-complete; fi; }
  if [[ $(bindkey -M main '^I' 2>/dev/null) == *' expand-or-complete' ]]; then
    zle -N _cdj_tab && bindkey -M main '^I' _cdj_tab
  fi
fi
