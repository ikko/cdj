# cdc – change directory to the Current one

**cd by name to the newest copy:** `project`, `project.1`, `project.2` → the one you work in now.

- `cdc name` jumps to the **newest** directory called `name` or `name.*` anywhere below your home.
- No training, no database to warm up: it works on the first call.

```
~$ cdc project            # -> ~/code/project.2   (newest of project, project.1, project.2)
~$ cdc project.1          # -> ~/code/project.1   (exact name)
~$ cdc . build            # search only below the current directory
~$ cdc -g src             # search from the git root
~$ cdc -                  # back in history;  cdc +  forward
~$ cdc pro<TAB>           # complete names from a live scan
```

**Why not [zoxide](https://github.com/ajeetdsouza/zoxide), [autojump](https://github.com/wting/autojump), [z](https://github.com/rupa/z)?**

- They return where you *went* most often.
- `cdc` returns what *exists*, newest first, so
  - a fresh clone or `project.3` wins immediately, and
  - a tree you never visited works too.
- Both kinds can coexist.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/ikko/cdc/main/install.sh | bash
```

Then open a new shell.
- Works in **bash** (≥ 4.4) and **zsh**: the [installer](install.sh) sets up each one you have.
- It tells you if something else in your shell is already called `cdc`.
- It installs the latest [release](https://github.com/ikko/cdc/releases):
  - [prebuilt](#platforms) for Linux and macOS, no Rust needed;
  - where no binary fits, it builds with cargo.
- Updating and removing: [below](#update-and-uninstall).

With `apt` on **Debian, Ubuntu** (amd64, arm64):
- the package holds the engine and the man page;
- a package cannot edit your rc file, so the last lines are yours: they add the `init` line once and load it into
  the open shell.

Either the `.deb`:

```bash
f=$(mktemp --suffix=.deb) && chmod 644 "$f"   # in /tmp: apt's _apt user cannot read a private home
curl -fsSLo "$f" "https://github.com/ikko/cdc/releases/latest/download/cdc_$(dpkg --print-architecture).deb"
sudo apt install "$f"; rm -f "$f"
grep -qsF 'cdc-scan init bash' ~/.bashrc || echo 'eval "$(cdc-scan init bash)"' >>~/.bashrc
eval "$(cdc-scan init bash)"   # this shell too; new ones read ~/.bashrc
# zsh: grep -qsF 'cdc-scan init zsh' ~/.zshrc || echo 'eval "$(cdc-scan init zsh)"' >>~/.zshrc; eval "$(cdc-scan init zsh)"
```

or the signed apt repository, which `apt upgrade` then keeps current:

```bash
sudo install -d /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/cdc.asc https://ikko.github.io/cdc/cdc.asc
printf 'Types: deb\nURIs: https://ikko.github.io/cdc\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/cdc.asc\n' | sudo tee /etc/apt/sources.list.d/cdc.sources
sudo apt update && sudo apt install cdc
grep -qsF 'cdc-scan init bash' ~/.bashrc || echo 'eval "$(cdc-scan init bash)"' >>~/.bashrc
eval "$(cdc-scan init bash)"   # this shell too; new ones read ~/.bashrc
# zsh: grep -qsF 'cdc-scan init zsh' ~/.zshrc || echo 'eval "$(cdc-scan init zsh)"' >>~/.zshrc; eval "$(cdc-scan init zsh)"
```

- The key's fingerprint: `C8A3 7DED E5B6 84FC 85EA 32D4 5946 7FD3 DB4B 699D`;
  check it after the download with `gpg --show-keys /etc/apt/keyrings/cdc.asc`.
- `tests/e2e/apt.sh` runs these lines against a local signed repository: install, `apt upgrade`, a wrong key refused.

**From source without the installer:**
- `cargo build --release` in `scanner/` (Rust ≥ 1.80, no dependencies);
- put `cdc-scan` on your `PATH`;
- add `eval "$(cdc-scan init bash)"` to `~/.bashrc` (zsh: `eval "$(cdc-scan init zsh)"` to `~/.zshrc`).

## Usage

| Command | Effect |
|---|---|
| `cdc <name>` | cd to the newest dir named `<name>` or `<name>.*` below `$CDC_ROOT` (default `$HOME`), and print it |
| `cdc *dmz*` | the same for a pattern (`*`, `?`), matched by cdc, not the shell; `cdc *dmz<TAB>` completes it |
| `cdc app/src` | the newest `src` below a directory named `app` (any depth; each part a name or a pattern) |
| `cdc [from] <name>` | search below `from` instead (`.`, `..`, `~/code`, any path) |
| `cdc -r <name>` | rescan: ignore the cache (finds dirs created since the last lookup) |
| `cdc -g <name>` | search from the git repository root |
| `cdc -v ...` | say how the answer was found: from the cache, or by a walk (threads, dirs, time) |
| `cdc -q ...` · `cdc -s ...` | quiet: do not print the directory · silent: nothing on stderr, only the exit code |
| `cdc -w ...` | print the directory on stdout instead of going there: `vim "$(cdc -w app)/README"` |
| `cdc -a ...` | list every match, newest first, with its time; stays where you are (`-r -a`: walk afresh) |
| `cdc -p ...` | print the directory even with `CDC_PRINT=0` |
| `cdc -u [...]` | update cdc, then run the rest (see [Update](#update-and-uninstall)) |
| `cdc` | pick from history and cache with `fzf` |
| `cdc -` / `cdc +` | back / forward in history (shared by all shells) |
| `cdc -l [substr]` · `cdc -H [n]` · `cdc -i` | list cache · history · ignore globs |
| `cdc -h` · `man cdc` | full reference |
| `cdc -- <name>` | a name starting with `-` |

**fzf is optional.** Only a bare `cdc` (the picker) needs it; without fzf it prints the usage line. cdc does not
install it; when fzf is missing, the installer prints the command for your system (e.g. `sudo apt install fzf`, `brew install fzf`).
It works at once, also in shells already open (test `fzf-late`).

Lookups are cached (milliseconds); a miss walks the tree in parallel. A name not walked for an hour (`CDC_TTL`) is
answered from the cache at once and walked again in the background, for the next lookup. A new
sibling of a cached match (`project.3` next to `project.2`) is seen at once. `node_modules`, `.git`, `.venv` and other
package and build caches are skipped, and so are the hidden directories of your home (`~/.*`: application state;
`!~/.*` in `~/.cdcignore` brings them back, `cdc ~/.config nvim` searches one anyway); add your own globs, or paths
like `~/datasets`, to `~/.cdcignore`. Only directories owned by you or root can
be the answer, so nobody can plant a newer `build` in a shared tree for you; yours below a colleague's directory
count when its group is one of your supplementary groups. Ctrl-C leaves you where you were.

| Setting | Effect |
|---|---|
| `CDC_ROOT` | default search root (default `$HOME`) |
| `CDC_XDEV=1` | do not enter other filesystems (NFS, sshfs) |
| `CDC_TTL` | age of a walk at which a lookup also walks again, in the background: `30m`, `2h`, `7d` (default `1h`, `0` = never) |
| `CDC_ANY_OWNER=1` | accept directories of other users |
| `CDC_PRINT=0` | do not print the directory landed in (as `-q`) |

Switches (`=1`) are off when unset, empty or `0`. A word without capitals matches any case (`dmz` finds `DMZ`).
In scripts aliases are off, so quote a pattern there: `cdc -s '*dmz*'`.

## cdc in five lines of bash

The whole idea fits in a shell function (GNU find; the test suite checks that it lands where cdc does).
The table below shows what the real tool adds.

```bash
cdc() {   # the core of cdc: the newest dir named $1 or $1.* below $HOME
  local d; d=$(find ~ -type d \( -name "$1" -o -name "$1.*" \) -printf '%T@\t%p\n' 2>/dev/null |
               sort -rn | head -n1 | cut -f2-)
  [ -n "$d" ] && cd -- "$d"
}
```

| The five lines | cdc |
|---|---|
| walk all of `~` on every call (cdc's `find` predecessor: 2.5 s) | cache: milliseconds; a miss walks in parallel: 0.2 s ([speed](docs/DETAILS.md#speed)) |
| enter `node_modules`, `.git`, `.venv`, … | skip package stores and build caches; your globs in `~/.cdcignore` |
| `cdc *dmz*` is expanded by the shell first: a file `x-dmz` here takes its place | the pattern reaches cdc as typed; `?` is one letter, also an accented one |
| anyone's directory can win (`/tmp/build`) | only yours or root's, and not below a stranger's directory (a shared project group makes a colleague's fine) |
| GNU only; equal times: any order; `cdc café` misses a `café` whose `é` is stored as `e` + accent (macOS copies) | macOS too; equal times: by path; an accented letter matches in both stored forms |
| that is all | history `-`/`+` across shells, fzf picker, TAB completion, `-g`, `-r`, `-u` |

## Platforms

Prebuilt, checksummed binaries for
- Linux
  - x86_64, aarch64: glibc and static musl;
  - armv7 (32-bit Raspberry Pi OS) and riscv64: tested under emulation only;
- macOS
  - x86_64, arm64: tested on macOS 15 (Intel) and macOS 26 (Apple Silicon).

Elsewhere the installer builds with cargo. On Windows use WSL.

## Update and uninstall

**Update**
- `cdc -u` fetches the latest release (with curl or wget), installs it in place and loads it into the running shell;
  `cdc -u <name>` then jumps.
- Rerunning the install line does the same: it finds the existing install (also one made with `--prefix`) and
  updates it, never a second copy beside it.
- A package updates with its manager.

**Uninstall**
- `bash ~/.local/share/cdc/install.sh --uninstall` removes the install directory and cdc's block from your rc
  files. Nothing else was written.
- It keeps your data and names it: the cache, history and walk records (`~/.local/cdc.dirs`, `cdc.history`,
  `cdc.walks`) and `~/.cdcignore`.
  - `--uninstall --purge` removes these four as well.
  - Later, when `install.sh` is gone:
    `curl -fsSL https://raw.githubusercontent.com/ikko/cdc/main/install.sh | bash -s -- --uninstall --purge`
- A package:
  - `sudo apt remove cdc`, then delete the `eval "$(cdc-scan init …)"` line from your rc file;
  - with the repository also `sudo rm /etc/apt/sources.list.d/cdc.sources /etc/apt/keyrings/cdc.asc`;
  - a package never touches a home directory, so the four files stay until you delete them.

Details: [docs/DETAILS.md#installsh](docs/DETAILS.md#installsh).

## More

- [docs/DETAILS.md](docs/DETAILS.md) (semantics, platforms, speed, tests)
- [CONTRIBUTING.md](CONTRIBUTING.md)
- [SECURITY.md](SECURITY.md) (reporting a vulnerability)
- [releases](https://github.com/ikko/cdc/releases) (binaries, `.deb`, `cdc.tar.gz`);
  verify with `gh attestation verify cdc.tar.gz -R ikko/cdc`

Licence: [Apache-2.0](LICENSE), © 2026 Miklos Beky <miklos.beky@gmail.com> ([NOTICE](NOTICE)).
