# cdj – cd, jump to the most recently modified one

**cd by name to the newest copy:** `project`, `project.1`, `project.2` → the one you work in from now on.

- `cdj name` jumps to the **newest** directory called `name` or `name.*` anywhere below your home.
- No training, no database to warm up: it works on the first call.

```
~$ cdj project            # -> ~/code/project.2   (newest of project, project.1, project.2)
~$ cdj project.1          # -> ~/code/project.1   (exact name)
~$ cdj . build            # search only below the current directory
~$ cdj -g src             # search from the git root
~$ cdj ^code              # up to the nearest directory above here named code*
~$ cdj -                  # back in history;  cdj +  forward
~$ cdj pro<TAB>           # complete names from a live scan
```

**Why not [zoxide](https://github.com/ajeetdsouza/zoxide), [autojump](https://github.com/wting/autojump), [z](https://github.com/rupa/z)?**

- They return where you *went* most often.
- `cdj` returns what *exists*, newest first, so
  - a fresh clone or `project.3` wins immediately, and
  - a tree you never visited works too.
- Both kinds can coexist.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/ikko/cdj/main/install.sh | bash
```

Then open a new shell.
- Works in **bash** (≥ 4.4), **zsh** and **fish** (≥ 3.6): the [installer](install.sh) sets up each one you have
  (fish: a file in `~/.config/fish/conf.d/`).
- It tells you if something else in your shell is already called `cdj`.
- It installs the latest [release](https://github.com/ikko/cdj/releases):
  - [prebuilt](#platforms) for Linux and macOS, no Rust needed;
  - where no binary fits, it builds with cargo.
- Updating and removing: [below](#update-and-uninstall).

With `apt` on **Debian, Ubuntu** (amd64, arm64):
- the package holds the engine and the man page;
- a package cannot edit your rc file: the [setup lines](#shell-setup-after-apt) below are yours.

Either the `.deb` (bash, zsh; a file in `/tmp`, mode 644: apt's `_apt` user cannot read a private home):

```bash
f=$(mktemp --suffix=.deb) && chmod 644 "$f"
curl -fsSLo "$f" "https://github.com/ikko/cdj/releases/latest/download/cdj_$(dpkg --print-architecture).deb"
sudo apt install "$f"; rm -f "$f"
```

or the signed apt repository, which `apt upgrade` then keeps current:

```bash
sudo install -d /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/cdj.asc https://ikko.github.io/cdj/cdj.asc
printf 'Types: deb\nURIs: https://ikko.github.io/cdj\nSuites: stable\nComponents: main\nSigned-By: /etc/apt/keyrings/cdj.asc\n' | sudo tee /etc/apt/sources.list.d/cdj.sources
sudo apt update && sudo apt install cdj
```

The key's fingerprint: `C8A3 7DED E5B6 84FC 85EA 32D4 5946 7FD3 DB4B 699D`; check it after the download with
`gpg --show-keys /etc/apt/keyrings/cdj.asc`.

<a id="shell-setup-after-apt"></a>Then the block of your shell: its first line adds the `init` line to the rc file
once, the second loads it into the open shell (pasting it twice is harmless).

```bash
grep -qsF 'cdj-scan init bash' ~/.bashrc || echo 'eval "$(cdj-scan init bash)"' >>~/.bashrc
eval "$(cdj-scan init bash)"
```

```zsh
grep -qsF 'cdj-scan init zsh' ~/.zshrc || echo 'eval "$(cdj-scan init zsh)"' >>~/.zshrc
eval "$(cdj-scan init zsh)"
```

```fish
grep -qsF 'cdj-scan init fish' $__fish_config_dir/config.fish || echo 'cdj-scan init fish | source' >>$__fish_config_dir/config.fish
cdj-scan init fish | source
```

`tests/e2e/apt.sh` pastes these blocks verbatim, twice, into open shells (zsh without `interactive_comments`, its
default) against a local signed repository: one rc line, a working `cdj`; then `apt upgrade`, a wrong key refused.

**From source without the installer:**
- `cargo build --release` in `scanner/` (Rust ≥ 1.80, no dependencies);
- put `cdj-scan` on your `PATH`;
- the [setup lines](#shell-setup-after-apt) of your shell;
- another name for the command: `init bash --cmd j` (then `j app`), for when `cdj` is taken (npm has a `cdj` too).

## Usage

| Command | Effect |
|---|---|
| `cdj <name>` | cd to the newest dir named `<name>` or `<name>.*` below `$CDJ_ROOT` (default `$HOME`), and print it; if that is where you are, the next newest |
| `cdj *dmz*` | the same for a pattern (`*`, `?`), matched by cdj, not the shell; `cdj *dmz<TAB>` completes it |
| `cdj app/src` | the newest `src` below a directory named `app` (any depth; each part a name or a pattern) |
| `cdj [from] <name>` | search below `from` instead (`.`, `..`, `~/code`, any path) |
| `cdj -r <name>` | rescan: ignore the cache (finds dirs created since the last lookup) |
| `cdj -g <name>` | search from the git repository root |
| `cdj -v ...` | say how the answer was found: from the cache, or by a walk (threads, dirs, time) |
| `cdj -q ...` · `cdj -s ...` | quiet: do not print the directory · silent: nothing on stderr, only the exit code |
| `cdj -w ...` | print the directory on stdout instead of going there: `vim "$(cdj -w app)/README"` |
| `cdj -a ...` | list every match, numbered, newest first, with its time; stays where you are (`-r -a`: walk afresh) |
| `cdj -2 ...` | the second newest match (`-N`: the N-th, as `-a` numbers them) |
| `cdj -c ...` | choose among the matches with `fzf`; one match: taken without asking |
| `cdj ^[name]` | up to the nearest directory above here whose name matches; `cdj ^`: the parent; `^<TAB>` completes |
| `cdj ../x` · `cdj /x` | a path (`/`, `./`, `../`, `.`, `..`) is a path: plain cd, logged in the history |
| `cdj -p ...` | print the directory even with `CDJ_PRINT=0` |
| `cdj -u [...]` | update cdj, then run the rest (see [Update](#update-and-uninstall)) |
| `cdj` | pick from history and cache with `fzf` |
| `cdj -` / `cdj +` | back / forward in history (shared by all shells) |
| `cdj -l [substr]` · `cdj -H [n]` · `cdj -i` | list cache · history · ignore globs |
| `cdj -h` · `man cdj` | full reference |
| `cdj -- <name>` | a name starting with `-` |

**fzf is optional.** Only a bare `cdj` (the picker) and `cdj -c` need it; without fzf they say so. Both take
your `FZF_DEFAULT_OPTS`. cdj does not
install it; when fzf is missing, the installer prints the command for your system (e.g. `sudo apt install fzf`, `brew install fzf`).
It works at once, also in shells already open (test `fzf-late`).

Lookups are cached (milliseconds); a miss walks the tree in parallel. A name not walked for an hour (`CDJ_TTL`) is
answered from the cache at once and walked again in the background, for the next lookup. A new
sibling of a cached match (`project.3` next to `project.2`) is seen at once. `node_modules`, `.git`, `.venv` and other
package and build caches are skipped, and so are the hidden directories of your home (`~/.*`: application state;
`!~/.*` in `~/.cdjignore` brings them back, `cdj ~/.config nvim` searches one anyway); add your own globs, or paths
like `~/datasets`, to `~/.cdjignore`. Only directories owned by you or root can
be the answer, so nobody can plant a newer `build` in a shared tree for you; yours below a colleague's directory
count when its group is one of your supplementary groups. Ctrl-C leaves you where you were.

| Setting | Effect |
|---|---|
| `CDJ_ROOT` | default search root (default `$HOME`) |
| `CDJ_XDEV=1` | do not enter other filesystems (NFS, sshfs) |
| `CDJ_TTL` | age of a walk at which a lookup also walks again, in the background: `30m`, `2h`, `7d` (default `1h`, `0` = never) |
| `CDJ_ANY_OWNER=1` | accept directories of other users |
| `CDJ_PRINT=0` | do not print the directory landed in (as `-q`) |

Switches (`=1`) are off when unset, empty or `0`. A word without capitals matches any case (`dmz` finds `DMZ`).
In scripts aliases are off, so quote a pattern there: `cdj -s '*dmz*'`. fish before 4.0 expands `*` itself: quote
patterns there too (fish 4 quotes them as you type, test `abbr-quotes`).

## cdj in five lines of bash

The whole idea fits in a shell function (GNU find; the test suite checks that it lands where cdj does).
The table below shows what the real tool adds.

```bash
cdj() {   # the core of cdj: the newest dir named $1 or $1.* below $HOME
  local d; d=$(find ~ -type d \( -name "$1" -o -name "$1.*" \) -printf '%T@\t%p\n' 2>/dev/null |
               sort -rn | head -n1 | cut -f2-)
  [ -n "$d" ] && cd -- "$d"
}
```

| The five lines | cdj |
|---|---|
| walk all of `~` on every call (cdj's `find` predecessor: 2.5 s) | cache: milliseconds; a miss walks in parallel: 0.2 s ([speed](docs/DETAILS.md#speed)) |
| enter `node_modules`, `.git`, `.venv`, … | skip package stores and build caches; your globs in `~/.cdjignore` |
| `cdj *dmz*` is expanded by the shell first: a file `x-dmz` here takes its place | the pattern reaches cdj as typed; `?` is one letter, also an accented one |
| anyone's directory can win (`/tmp/build`) | only yours or root's, and not below a stranger's directory (a shared project group makes a colleague's fine) |
| GNU only; equal times: any order; `cdj café` misses a `café` whose `é` is stored as `e` + accent (macOS copies) | macOS too; equal times: by path; an accented letter matches in both stored forms |
| that is all | history `-`/`+` across shells, fzf picker, TAB completion, `-g`, `-r`, `-u`, `^up`, bash/zsh/fish |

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
- `cdj -u` fetches the latest release (with curl or wget), installs it in place and loads it into the running shell;
  `cdj -u <name>` then jumps.
- Rerunning the install line does the same: it finds the existing install (also one made with `--prefix`) and
  updates it, never a second copy beside it.
- A package updates with its manager.

**Uninstall**
- `bash ~/.local/share/cdj/install.sh --uninstall` removes the install directory and cdj's block from your rc
  files. Nothing else was written.
- It keeps your data and names it: the cache, history and walk records (`~/.local/cdj.dirs`, `cdj.history`,
  `cdj.walks`) and `~/.cdjignore`.
  - `--uninstall --purge` removes these four as well.
  - Later, when `install.sh` is gone:
    `curl -fsSL https://raw.githubusercontent.com/ikko/cdj/main/install.sh | bash -s -- --uninstall --purge`
- A package:
  - `sudo apt remove cdj`, then delete the `eval "$(cdj-scan init …)"` line from your rc file;
  - with the repository also `sudo rm /etc/apt/sources.list.d/cdj.sources /etc/apt/keyrings/cdj.asc`;
  - a package never touches a home directory, so the four files stay until you delete them.

Details: [docs/DETAILS.md#installsh](docs/DETAILS.md#installsh).

## More

- [docs/DETAILS.md](docs/DETAILS.md) (semantics, platforms, speed, tests)
- [CHANGELOG.md](CHANGELOG.md)
- [CONTRIBUTING.md](CONTRIBUTING.md)
- [SECURITY.md](SECURITY.md) (reporting a vulnerability)
- [releases](https://github.com/ikko/cdj/releases) (binaries, `.deb`, `cdj.tar.gz`);
  verify with `gh attestation verify cdj.tar.gz -R ikko/cdj`

Licence: [Apache-2.0](LICENSE), © 2026 Miklos Beky <miklos.beky@gmail.com> ([NOTICE](NOTICE)).
