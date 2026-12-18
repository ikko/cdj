# cdc – change directory to the Current one: zsh glue. Source it from ~/.zshrc (after compinit for completion),
# or: eval "$(cdc-scan init zsh)".
# All logic (lookup, cache, history, completion) is in cdc-scan (scanner/, Rust); this file only changes directory,
# keeps this shell's history cursor ($_CDC_TS) and logs plain `cd` from a precmd hook. Full help: cdc -h

typeset -g _CDC_DIR=${${(%):-%x}:A:h}   # @init: `cdc-scan init` puts its own directory here
# engine: $CDC_SCAN, else installed next to this file, else the dev build
typeset -g _CDC_SCAN
if [[ -n ${CDC_SCAN-} ]]; then _CDC_SCAN=$CDC_SCAN
else for _CDC_SCAN in $_CDC_DIR/cdc-scan $_CDC_DIR/../scanner/target/release/cdc-scan ''; do [[ -x $_CDC_SCAN ]] && break; done; fi
[[ -x $_CDC_SCAN ]] || print -u2 "cdc: cdc-scan not found (run install.sh, or set CDC_SCAN)"
# man page: installed next to this file, else in the checkout. A trailing ':' keeps man's default search path.
() {
  local m
  for m in $_CDC_DIR/man $_CDC_DIR/../man; do
    [[ -r $m/man1/cdc.1 ]] || continue
    [[ ":${MANPATH-}:" == *":$m:"* ]] || export MANPATH="$m:${MANPATH-}"; break
  done
}
typeset -g _CDC_LAST=${_CDC_LAST-$PWD} _CDC_TS=${_CDC_TS-}   # last dir recorded by this shell; history cursor

_cdc() { CDC_PWD=$PWD CDC_TS=$_CDC_TS command $_CDC_SCAN "$@"; }

_cdc_prompt() { # precmd hook: log directory changes made by plain `cd` (cdc sets _CDC_LAST itself)
  [[ $PWD == "$_CDC_LAST" ]] && return 0
  _CDC_LAST=$PWD; _CDC_TS=; _cdc hist-add "$PWD"
}

function cdc {   # `function` form: the `alias cdc` below would otherwise expand here when sourced again
  emulate -L zsh
  local o m s p t w=
  case $1 in
    -h|--help) _cdc help; return;;
    -l) _cdc list "${@:2}"; return;;
    -i) _cdc ignores; return;;
    -u) # update from where install.sh installed it, load the new glue here, then go on with the rest
        [[ -r $_CDC_DIR/install.sh ]] || { print -u2 "cdc: -u: not installed by install.sh (a package: update with its manager)"; return 1; }
        _CDC_RELOAD=1 command bash $_CDC_DIR/install.sh --update --prefix $_CDC_DIR || return
        . $_CDC_DIR/cdc.zsh || return; shift; (( ! $# )) || cdc "$@"; return;;
    -H) o=$(_cdc hist "${@:2}") || return
        zmodload -F zsh/datetime b:strftime
        while IFS=$'\t' read -r m s p; do strftime -s t '%F %R' $s; print -r -- "$m $t  $p"; done <<<$o; return;;
  esac
  # pick: history newest first, then the cache. `command -v` searches PATH now; $commands is the table zsh filled
  # earlier, so an fzf installed since would be missed until rehash
  if (( ! $# )) && command -v fzf >/dev/null; then
    p=$(_cdc pick | fzf --height=40% --reverse --prompt='cdc> ') && [[ -n $p ]] || return 1
    builtin cd -- "$p" && _cdc hist-add "$PWD" && _CDC_LAST=$PWD && _CDC_TS=; return
  fi
  for p; do case $p in -w|--where) w=1;; -a|--all) w=a; break;; --) break;; -?*) ;; *) break;; esac; done
  o=$(_cdc go "$@") || return   # "<cursor>\t<dir>"; Ctrl-C here leaves $PWD untouched
  [[ $w != a ]] || { zmodload -F zsh/datetime b:strftime
    while IFS=$'\t' read -r s p; do strftime -s t '%F %R' $s; print -r -- "$t  $p"; done <<<$o; return; }
  if [[ -n $w ]]; then   # -w: where, not there. Raw for $(…); quoted on a terminal if it holds control characters (S5)
    p=${o#*$'\t'}; if [[ -t 1 && $p == *[[:cntrl:]]* ]]; then print -r -- ${(q+)p}; else print -r -- $p; fi; return
  fi
  builtin cd -- "${o#*$'\t'}" || return
  _CDC_TS=${o%%$'\t'*}; _CDC_LAST=$PWD
}

_cdc_complete() {
  local out rc
  out=$(_cdc complete "${(@)words[2,CURRENT-1]}" "$PREFIX"); rc=$?
  if (( rc == 3 )); then _path_files -/; return; fi   # the word may be <from>: complete directories
  local -a names; names=(${(f)out})
  compadd -U -a names   # -U: cdc-scan already matched (a pattern, any case): zsh must not filter by the typed word
}
(( $+functions[compdef] )) && compdef _cdc_complete cdc
alias cdc='noglob cdc'   # `cdc *dmz*` reaches cdc as typed: the pattern is cdc's, not the shell's

if [[ -o interactive ]]; then   # log plain `cd` too (add-zsh-hook registers once)
  autoload -Uz add-zsh-hook && add-zsh-hook precmd _cdc_prompt
  # TAB's default widget, expand-or-complete, expands `cdc *dmz` against the files here before completion runs:
  # on a cdc line, complete only. Only the default binding is wrapped: a Tab of the user's own (fzf-tab) stays.
  _cdc_tab() { if [[ ${${(z)LBUFFER}[1]} == cdc ]]; then zle complete-word; else zle expand-or-complete; fi; }
  if [[ $(bindkey -M main '^I' 2>/dev/null) == *' expand-or-complete' ]]; then
    zle -N _cdc_tab && bindkey -M main '^I' _cdc_tab
  fi
fi
