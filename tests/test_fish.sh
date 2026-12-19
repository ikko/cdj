#!/usr/bin/env bash
# fish glue (shell/cdj.fish) against the engine: lookups, options, completion, init --cmd, the installer's conf.d
# file, and (fish >= 4.0, in a pty) a bare pattern quoted as it is typed.
#   bash tests/test_fish.sh   (skipped without fish; tests/e2e/fish.sh runs it in Docker on fish 3.6, 3.7 and 4.0)
R=$(cd -- "$(dirname -- "$0")/.." && pwd)
command -v fish >/dev/null || { echo "fish: not installed, skipped"; exit 0; }
SCAN=${CDJ_SCAN:-$R/scanner/target/release/cdj-scan}; [ -x "$SCAN" ] || { echo "FAIL build cdj-scan first"; exit 1; }
T=$(mktemp -d); trap 'rm -rf -- "$T"' EXIT
export HOME=$T/h CDJ_CACHE=$T/c CDJ_HISTORY=$T/hi CDJ_WALKS=$T/w CDJ_PRINT=0 CDJ_SCAN=$SCAN XDG_CONFIG_HOME=$T/h/.config
fails=0
ok() { [ "$2" = "$3" ] || { echo "FAIL $1: got '$2' want '$3'"; fails=1; }; }
f() { fish --no-config -c "source '$R/shell/cdj.fish'; $1" 2>&1; }   # a fish snippet with the glue loaded
H=$HOME; mkdir -p "$H/p/app.1" "$H/q/app.2/sub" "$H/q/lab-dmz-config"; touch -d '2026-01-01 00:00' "$H/p/app.1"

ok lookup      "$(f 'cd ~; cdj app; echo $PWD')" "$H/q/app.2"
ok skip-here   "$(f 'cd ~/q/app.2; cdj app; echo $PWD')" "$H/p/app.1"
ok nth         "$(f 'cd ~; cdj -2 app; echo $PWD')" "$H/p/app.1"
ok pattern     "$(f "cd ~; cdj '*dmz*'; echo \$PWD")" "$H/q/lab-dmz-config"
ok not-found   "$(f 'cd ~; cdj nope; echo $status $PWD')" "cdj: 'nope' not found
1 $H"
ok where       "$(f 'cd ~; set p (cdj -w app); echo $p $PWD')" "$H/q/app.2 $H"
ok all         "$(f 'cdj -a app' | cut -c1-4 | paste -sd' ')" " 1    2  "
ok all-stays   "$(f 'cd ~; cdj -a app >/dev/null; echo $PWD')" "$H"
ok up-name     "$(f "cd ~/q/app.2/sub; cdj '^app*'; echo \$PWD")" "$H/q/app.2"
ok up-parent   "$(f 'cd ~/q/app.2/sub; cdj ^; echo $PWD')" "$H/q/app.2"
ok path        "$(f 'cd ~/q; cdj ./app.2; cdj ..; echo $PWD')" "$H/q"
ok print       "$(CDJ_PRINT=1 f 'cd ~; cdj app')" "$H/q/app.2"
ok quiet       "$(CDJ_PRINT=1 f 'cd ~; cdj -q app')" ""
ok history     "$(f 'cdj -H 2 2>/dev/null' | grep -c "^[ >] [0-9-]* [0-9:]*  $H/")" 2
ok nav-back    "$(f 'cd ~; cdj app; cdj -2 app; cdj -; echo $PWD')" "$H/q/app.2"
ok help        "$(f 'cdj -h' | head -1 | cut -d' ' -f1)" "cdj"
ok complete    "$(f 'complete -C "cdj ap"' | paste -sd' ')" "app.1 app.2"
ok complete-up "$(f 'cd ~/q/app.2/sub; complete -C "cdj ^a"')" "^app.2"
ok complete-opt "$(f 'complete -C "cdj --wh"')" "--where"
# cdj-scan init fish | source: the engine is found next to the binary, whose directory is quoted into the glue
I="$T/i n'i\\t"; mkdir -p "$I"; cp "$SCAN" "$I/cdj-scan"
ok init        "$(CDJ_SCAN='' fish --no-config -c '$argv[1] init fish | source; cd ~; cdj app; echo $PWD $_CDJ_SCAN' "$I/cdj-scan" 2>&1)" \
  "$H/q/app.2 $I/cdj-scan"
ok init-cmd    "$(fish --no-config -c '$argv[1] init fish --cmd j | source; cd ~; j app; echo $PWD; functions -q cdj; and echo cdj-too; complete -C "j ap"' "$I/cdj-scan" 2>&1 | paste -sd' ')" \
  "$H/q/app.2 app.1 app.2"

# the installer: a conf.d file of ours that fish reads at start; removed with the install
if [ -x "$R/scanner/target/release/cdj-scan" ] || [ -n "${CDJ_INSTALL_SCAN-}" ]; then
  ih=$T/ih; mkdir -p "$ih/p/x.1"; cf=$ih/.config/fish/conf.d/cdj.fish
  HOME=$ih XDG_CONFIG_HOME=$ih/.config CDJ_SCAN='' bash "$R/install.sh" -y >"$T/iout" 2>&1; ok install "$? $(grep -c 'source' "$cf")" "0 1"
  ok install-works "$(cd / && HOME=$ih XDG_CONFIG_HOME=$ih/.config CDJ_SCAN='' fish -c 'cdj x; echo $PWD' 2>&1)" "$ih/p/x.1"
  HOME=$ih XDG_CONFIG_HOME=$ih/.config bash "$R/install.sh" -y >/dev/null 2>&1; ok install-again "$(grep -c '>>> cdj' "$cf")" 1
  HOME=$ih XDG_CONFIG_HOME=$ih/.config bash "$R/install.sh" --uninstall >/dev/null 2>&1; ok uninstall "$? $([ -e "$cf" ] && echo left)" "0 "
fi

# fish >= 4.0: `cdj *dmz*` typed bare is quoted at Enter (abbr --command), so the pattern reaches cdj, not the files here
if [ "$(fish -c 'echo $version' | cut -d. -f1)" -ge 4 ] && command -v python3 >/dev/null; then
  mkdir -p "$H/w"; touch "$H/w/notdmz"
  out=$(python3 - "$R/shell/cdj.fish" <<'EOF'
import os, pty, select, sys, time
pid, fd = pty.fork()
if pid == 0:
    os.environ['TERM'] = 'xterm'
    os.execvp('fish', ['fish', '-i', '--no-config', '-C', f"source '{sys.argv[1]}'; function fish_prompt; echo '> '; end; cd ~/w"])
out = b''
def read(t):
    global out
    end = time.time() + t
    while time.time() < end:
        if select.select([fd], [], [], 0.1)[0]:
            try: out += os.read(fd, 65536)
            except OSError: return
read(2)
for k in (b'cdj *dmz*\r', b'echo "PWD=$PWD"\r', b'exit\r'):
    os.write(fd, k); read(1.5)
import re
print('\n'.join(re.findall(r'PWD=/[^\s\x1b]*', out.decode(errors='replace'))))
EOF
)
  ok abbr-quotes "$out" "PWD=$H/q/lab-dmz-config"
fi

[ "$fails" = 0 ] && echo "fish $(fish -c 'echo $version'): all tests passed"
exit "$fails"
