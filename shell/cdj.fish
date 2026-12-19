# cdj – cd, jump to the most recently modified one: fish glue (fish >= 3.5). In ~/.config/fish/config.fish:
#   cdj-scan init fish | source        (or source this file)
# All logic (lookup, cache, history, completion) is in cdj-scan (scanner/, Rust); this file only changes directory,
# keeps this shell's history cursor ($_CDJ_TS) and logs plain `cd` from a fish_prompt hook. Full help: cdj -h

set -g _CDJ_DIR (path dirname (path resolve (status filename)))   # @init: `cdj-scan init` puts its own directory here
# engine: $CDJ_SCAN, else installed next to this file, else the dev build
set -g _CDJ_SCAN ''
if test -n "$CDJ_SCAN"
    set _CDJ_SCAN $CDJ_SCAN
else
    for s in $_CDJ_DIR/cdj-scan $_CDJ_DIR/../scanner/target/release/cdj-scan
        test -x $s; and set _CDJ_SCAN $s; and break
    end
end
test -x "$_CDJ_SCAN"; or echo "cdj: cdj-scan not found (run install.sh, or set CDJ_SCAN)" >&2
# man page: installed next to this file, else in the checkout. An empty element (a trailing ':') keeps man's default.
for m in $_CDJ_DIR/man $_CDJ_DIR/../man
    test -r $m/man1/cdj.1; or continue
    if not contains -- $m $MANPATH
        set -q MANPATH; or set -gx MANPATH ''
        set -gx MANPATH $m $MANPATH
    end
    break
end
set -g _CDJ_CMD cdj   # this command's name (cdj-scan init fish --cmd NAME renames it; -u reloads it so)
set -q _CDJ_LAST; or set -g _CDJ_LAST $PWD   # last dir recorded by this shell (the prompt hook compares against it)
set -q _CDJ_TS; or set -g _CDJ_TS ''         # history cursor

function _cdj
    CDJ_PWD=$PWD CDJ_TS=$_CDJ_TS command $_CDJ_SCAN $argv
end

function cdj --description 'cd, jump to the most recently modified one (cdj -h)'
    switch "$argv[1]"
        case -h --help
            _cdj help; return
        case -l
            _cdj list $argv[2..]; return
        case -i
            _cdj ignores; return
        case -H
            _cdj hist $argv[2..]; return
        case -u # update from where install.sh installed it, load the new glue here, then go on with the rest
            if not test -r $_CDJ_DIR/install.sh
                echo "cdj: -u: not installed by install.sh (a package: update with its manager)" >&2; return 1
            end
            _CDJ_RELOAD=1 command bash $_CDJ_DIR/install.sh --update --prefix $_CDJ_DIR; or return
            if test "_$_CDJ_CMD" = _cdj
                source $_CDJ_DIR/cdj.fish
            else
                command $_CDJ_SCAN init fish --cmd $_CDJ_CMD | source
            end; or return
            set -e argv[1]; test (count $argv) -eq 0; or cdj $argv; return
    end
    if test (count $argv) -eq 0; and command -q fzf # pick: history newest first, then the cache
        set -l p (_cdj pick | fzf --height=40% --reverse --prompt='cdj> '); and test -n "$p"; or return 1
        cd $p; and _cdj hist-add $PWD; and set -g _CDJ_LAST $PWD; and set -g _CDJ_TS ''; return
    end
    set -l w
    for p in $argv
        switch $p
            case -w --where
                set w 1
            case -a --all
                set w a; break
            case -- -
                break
            case '-*'
            case '*'
                break
        end
    end
    if test "$w" = a # -a: the list, as cdj-scan formats it
        _cdj go $argv; return
    end
    set -l o (_cdj go $argv); or return # "<cursor>\t<dir>"; Ctrl-C here leaves $PWD untouched
    set o (string split -m1 \t -- $o)
    if test -n "$w" # -w: where, not there. Raw for (…); quoted on a terminal if it holds control characters (S5)
        if isatty stdout; and string match -qr '[[:cntrl:]]' -- $o[2]
            string escape -- $o[2]
        else
            printf '%s\n' $o[2]
        end
        return
    end
    cd $o[2]; or return # fish's cd: keeps prevd/nextd and `cd -`; the path is absolute, never an option
    set -g _CDJ_TS $o[1]; set -g _CDJ_LAST $PWD
end

function _cdj_complete
    set -l w (commandline -opc); set -e w[1]
    set -l t (commandline -ct)
    set -l out (_cdj complete $w $t); set -l rc $status
    if test $rc -eq 3 # the word may be <from>: complete directories
        __fish_complete_directories $t; return
    end
    printf '%s\n' $out
end
complete -c cdj -f -a '(_cdj_complete)'

if status is-interactive
    function _cdj_prompt --on-event fish_prompt # log directory changes made by plain `cd` (cdj sets _CDJ_LAST itself)
        test "$PWD" = "$_CDJ_LAST"; and return
        set -g _CDJ_LAST $PWD; set -g _CDJ_TS ''; _cdj hist-add $PWD
    end
    # `cdj *dmz*`: fish would expand the pattern against the files here, and refuse the line if none matches. After
    # cdj, a word with a * is quoted as it is typed (at the space or Enter; fish >= 4.0, abbr --command); older fish:
    # quote it yourself, cdj '*dmz*'
    function _cdj_quote
        string escape -- $argv[1]
    end
    abbr --add _cdj_pattern --position anywhere --command cdj --regex '.*[*?].*' --function _cdj_quote 2>/dev/null
end
