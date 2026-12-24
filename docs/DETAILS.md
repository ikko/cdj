# cdj – details

Reference for packagers, contributors and the curious. Users: `cdj -h` and `man cdj`.

## Architecture

`cdj` is a shell function (a child process cannot change its caller's directory). All logic is in `cdj-scan`
(Rust, std only): lookup, the parallel walk, cache, history, listing, completion, ignores, help. The glue per shell
(`shell/cdj.bash`, `shell/cdj.zsh`, `shell/cdj.fish`, 80–115 lines each) runs `cdj-scan go …`, reads `<cursor>\t<dir>`
and `cd`s; it keeps this shell's history cursor and logs plain `cd` from a prompt hook. A new shell needs only new
glue: times (`-H`, `-a`, `-c`) are formatted by the engine in local time (libc's `localtime_r`, the one `unsafe`
call), so no glue needs a date tool. The glues are held to the same behaviour: `tests/test_cdj.sh` runs every case
in bash and in zsh, `tests/test_fish.sh` the fish glue's (`tests/e2e/fish.sh`: fish 3.6, 3.7, 4.0 in Docker).
`cdj-scan init SHELL --cmd NAME` renames the command in the glue it prints: every `cdj` that stands alone as a word
(function, alias, completion, messages), not `_cdj_*`, `cdj-scan` or `cdj.bash` (`core::rename_cmd`).

## install.sh

| `install.sh` | |
|---|---|
| (no option) | installs into the existing install (the dir its rc block sources, any prefix), else `${CDJ_PREFIX:-~/.local/share/cdj}`; adds one marked block to `~/.bashrc` (macOS: `~/.bash_profile`) and, if zsh is installed, to `${ZDOTDIR:-~}/.zshrc`; if fish is installed, writes `${XDG_CONFIG_HOME:-~/.config}/fish/conf.d/cdj.fish` (fish reads every file there at start; `--uninstall` removes it when only the block was in it). A new macOS `~/.bash_profile` first sources `~/.bash_login` or `~/.profile` if one exists (login bash reads only the first of the three; rustup writes `~/.profile`) |
| rerun, same version | no change (the rc file is byte-identical, tested) |
| rerun, other version | asks `upgrade X -> Y? [Y/n]`; without a TTY it refuses (exit 3) |
| `-y` | answer yes (scripts, CI) |
| `--update` | fetch the latest cdj from the install's `SOURCE` and install it in place, without asking (`cdj -u` runs this) |
| no checkout around it | `curl … \| bash`, or the installed copy: the same fetch as `--update` (first install: the latest release archive, else a clone of `https://github.com/ikko/cdj.git`); a release download needs curl or wget, a clone git; a failed fetch changes nothing (exit 5) |
| `--prefix DIR` | other install dir; a non-empty non-cdj `DIR` is refused; a newline or a `..` component in it is refused; a `DIR` below a directory that others can write or that belongs to another user (`/tmp/x`) is refused |
| `--rc FILE` | only this rc file; a name containing `zsh` gets the zsh glue, one containing `fish` the fish glue |
| `--uninstall` | remove the dir and the rc blocks; the state files that exist are kept and named: cache, history, walk records, `~/.cdjignore` (the `CDJ_CACHE`, `CDJ_HISTORY`, `CDJ_WALKS`, `CDJ_IGNORE` paths if set) |
| `--uninstall --purge` | remove those state files too (regular files and symlinks only, each named); works after a plain uninstall as well. `--purge` alone is a usage error (exit 2). The `.deb` has no `postrm` for this: a package must not touch home directories |
| no engine | no release binary for this platform and no cargo: refused (exit 4), nothing changed; it prints the steps (rustup, then rerun) |
| fzf missing | after an install (not after `cdj -u`) one note: what fzf adds and this system's install line (apt, dnf, pacman, zypper, apk, brew) |
| installed files | `cdj.bash`, `cdj.zsh`, `cdj.fish`, `cdj-scan`, `man/`, `VERSION`, `install.sh` (for `cdj -u`), `SOURCE`: `git <origin URL>` when installed from a git checkout (updates follow its default branch), else `release <archive URL>` (the latest release); `REVISION`: the commit installed (`-dirty` with local changes) or `v<VERSION>`. A git update asks the remote for its `HEAD` first (`git ls-remote`): equal to `REVISION` → "up to date", no clone, no build; else it shows `old -> new` |
| concurrent runs | one installer per prefix (`<prefix>.lock`, removed at exit); a second one is refused (exit 6) |
| fetched copy | runs as `install.sh -y --prefix <the install>`; it refreshes only the rc files that already hold the block (an update adds no new one) |
| `CDJ_DOWNGRADE=1` | let an update install an older version than the installed one (else exit 7, nothing changed; versions compare as dotted numbers, an equal one is installed) |
| `CDJ_GIT=URL`, `CDJ_URL=URL` | fetch from this git repository / release archive instead (forks, mirrors, tests); it becomes the install's `SOURCE` |
| every run | name check per shell (not fish: its conf.d file is cdj's own): lists what a new bash/zsh (your rc without cdj's block) already calls `cdj`: an executable on its `PATH`, an alias, a function and its file (tested) |

Exit codes of `install.sh` (and of a failed `cdj -u`): `0` ok · `2` usage, refused prefix · `3` upgrade needs `-y` ·
`4` no engine · `5` fetch failed · `6` another install running · `7` the source is older than the install; `cdj -u` without `install.sh` in the install: `1`.

`install.sh` runs on bash ≥ 3.2 (macOS `/bin/bash`); the bash glue needs bash ≥ 4.4 and refuses older, with a hint
in interactive shells (a tool's `bash -lc` stays quiet).

## Engine and platforms

`cdj-scan` is picked in this order: release binary for this platform from `dist/` (SHA-256 checked, must report the
right `--version`; in a checkout also built from these sources, `dist/SOURCES`) → a fresh local build (newer than
`scanner/` and `shell/`) → `cargo build` (Rust ≥ 1.80). `dist/` is not in git: release archives carry
it, so they need no Rust toolchain; a clone builds.

| Platform | Binary | Notes |
|---|---|---|
| Linux x86_64, aarch64, glibc ≥ 2.31 | `*-linux-gnu` | Debian 11+, Ubuntu 20.04+, Fedora, Arch, RHEL 9+, Jetson L4T 35+ |
| Linux x86_64, aarch64, musl (Alpine) | `*-linux-musl`, static | auto threads capped at 2: musl's allocator serialises threads |
| macOS 15 x86_64, macOS 26 arm64 (both tested) | `*-apple-darwin`, built by `release.yml` on GitHub's Apple Silicon runner (`packaging/build-macos.sh`) | zsh (default shell) works with `/bin/bash` 3.2 running the installer; bash glue needs `brew install bash`. Binaries need macOS 11+ (arm64) / 10.12+ (x86_64). A shell under Rosetta still gets the arm64 binary (`sysctl.proc_translated`). Apple Silicon: auto threads capped at the performance cores |
| Linux armv7 (32-bit ARM, hard float), riscv64, glibc ≥ 2.31 | `armv7-*-gnueabihf`, `riscv64gc-*-gnu` | built by `build-release.sh`; run under emulation only (`tests/e2e/arch.sh`, qemu-user), never on hardware. A 32-bit userland on a 64-bit ARM kernel (Raspberry Pi OS 32-bit on a Pi 4) gets the armv7 binary. No `.deb`, no musl build |
| other Unix CPUs (ARMv6: Pi Zero/1; Alpine on armv7/riscv64) | none | `cargo build` |
| Windows | – | use WSL: it is Linux (not tested here) |

Tested (2026-11-09): x86_64 by the Docker e2e (`tests/e2e/run.sh`: Ubuntu 24.04, Debian 12, Fedora 41, Alpine 3.20,
Arch; bash and zsh); aarch64 natively on an NVIDIA DGX Spark, Ubuntu 24.04 (before the zsh port: all suites, both
builds, the same e2e except Arch, which publishes no arm64 image). The other distro names follow from the glibc floor
(Jetson L4T 35 = Ubuntu 20.04, glibc 2.31); they are not tested. macOS (2026-11-20): an Intel MacBook Pro
(i7-8750H, macOS 15.7): all four suites, the real install with `/bin/bash` 3.2, zsh and brew bash 5.3 login shells,
`cdj-scan init zsh`, the install from a `dist/` darwin binary; the Docker e2e (colima) passed there too. Apple Silicon (2026-11-27): a MacBook Air M2, macOS 26.6: all four suites, the install without
Rust from `dist/` and from the release archive, the piped install and `cdj -u` with `/bin/bash` 3.2, zsh.

macOS specifics:
- **Privacy dialogs.** The first walks from a terminal app enter `~/Downloads`, `~/Library/...` and other protected
  folders; macOS asks once per app and folder ("... would like to access ..."), and the walk waits until the dialog
  is answered. Afterwards nothing is asked again; folders that stay denied are skipped silently.
- **`~/Library`** is most of a home's directories (81% on the test Mac): a built-in path ignore on macOS, like
  `~/.*`; `!~/Library` in `~/.cdjignore` brings it back, `cdj ~/Library x` searches it anyway.
- **Firmlinks.** The data volume is mounted at `/System/Volumes/Data` and firmlinked into `/` (`/Users`,
  `/Applications`, ...). A walk from above does not enter it a second time, so `cdj / name` lands in `/Users/...`;
  as an explicit root it works. `CDJ_XDEV=1 cdj / name` still finds `/Users` (same device).

Build the binaries locally: `bash packaging/build-release.sh` (Docker, Debian 11 toolchain; empties `dist/`), then on a
Mac `bash packaging/build-macos.sh` (both darwin targets; one `SHA256SUMS` for all eight). `bash packaging/build-archive.sh`
packs `cdj.tar.gz`: the committed tree (`git archive HEAD`) plus `dist/`; it refuses binaries built from other sources.
`release.yml` does all of this on a pushed tag `v*` and publishes a GitHub release:
the binaries, the `.deb` files and `cdj.tar.gz`, with artifact attestations
(`gh attestation verify cdj.tar.gz -R ikko/cdj`). The steps of a release: [RELEASING.md](RELEASING.md).

`cdj-scan init bash|zsh` prints the glue (embedded at build time) with its engine directory filled in; a package or
`cargo build` needs only `eval "$(cdj-scan init bash)"` in the rc file. `install.sh` sources the files instead (no
process per shell start).

### Debian/Ubuntu packages and an apt repository

| Script | |
|---|---|
| `packaging/build-deb.sh [OUTDIR [VERSION]]` | `cdj_<v>_{amd64,arm64}.deb` from the glibc binaries: `/usr/bin/cdj-scan`, man page, licence, changelog; `Depends: libc6 (>= 2.31), libgcc-s1`; lintian-clean, reproducible (`SOURCE_DATE_EPOCH` = last commit) |
| `CDJ_APT_KEY=ID packaging/apt-repo.sh REPODIR DEB...` | adds the debs to `pool/`, rebuilds `Packages`, `Release`, signs `InRelease` and `Release.gpg`, exports `cdj.asc`; static files for any host (GitHub Pages) |

An apt package cannot edit `~/.bashrc`; the user adds the `init` line (the package description says so).
The client setup is in the README (the `.deb` from the release, or the repository at `https://ikko.github.io/cdj`).
`release.yml` on a tag `v*`: job `publish` adds `cdj_amd64.deb` and `cdj_arm64.deb` (names without the version, so
`releases/latest/download/…` is one URL) to the release; job `apt` builds the repository with `apt-repo.sh`, signs
it with the key in the secret `CDJ_APT_GPG_KEY` and deploys it to GitHub Pages (skipped without the secret). The
repository holds the newest version only. First run: v0.1.0 (2026-11-27); the README's `.deb` and apt lines, the
`curl | bash` install, `cdj -u` and `gh attestation verify` were then run against it in clean containers.

`tests/e2e/apt.sh` runs exactly this against a `file:` repository signed with a throwaway ed25519 key: install;
the README's setup block of each shell, taken from the README and pasted twice into a shell already open, leaves
one rc line, no shell error and a working `cdj` in that shell and in a new one (bash; zsh and fish on Debian 13);
a newer version taken by `apt upgrade`; refusal of a client pinned to another key; clients Debian 11, Debian 13
(apt 3, sqv), Ubuntu 24.04 (x86_64). On Ubuntu 25.10 a sudo user with a 0750 home pastes the README's `.deb` block
(download replaced by a copy) and zsh block into zsh, whose default (no `interactive_comments`) makes a `#` a
command: installed, no shell error, no `_apt` sandbox notice, no `.deb` left in `/tmp`. The arm64 package was
installed and used once on the DGX Spark (Ubuntu 24.04 container, 2026-11-09).

Requirements: bash ≥ 4.4 or zsh, and `cdj-scan`. Optional: git (`-g`; install and `cdj -u` from git), fzf
(picker), curl or wget (install and `cdj -u` from a release).

## Semantics

- **Matching.** `<name>.*` matches at the dot boundary: `folder` matches `folder`, `folder.1`, never `folderly`.
  Newest mtime (nanoseconds) wins across exact and stem matches. A directory's mtime is when an entry directly in it
  was last created, removed or renamed (editors that save by writing a new file and renaming it count; a file
  changed in place, or anything deeper down, does not): "most recently modified" means that; equal mtimes go to the bytewise smaller path, in
  any locale (tested, incl. `hu_HU`). A word with `*` or `?` is a pattern (`walk::glob_stem`): the whole name or
  the part before one of its dots matches, so `lab-*` finds `lab-dmz.2` as `lab-dmz` would. `?` is one letter (a
  UTF-8 character with its combining accents; a non-UTF-8 byte), not one byte. The shell never sees the pattern:
  the glue's `alias cdj` runs `set -f` before the arguments are expanded (bash; the function turns globbing back
  on first thing, the prompt hook if cdj ran in a pipeline's subshell; a user's own `set -f` is kept) or is
  `noglob cdj` (zsh). Aliases are off in scripts: quote the pattern there. Smart case, as in fd and ripgrep: a
  word without capitals matches any case (Unicode lower case), one with a capital only that case. A word with `/`
  has parts (`core::Query`): `code27/*dmz*` is a match of `*dmz*` below a directory matching `code27`, `a/b/src`
  needs `a` and then `b` above it, at any depth below the root. The walk is the one for the last part; its hits
  are filtered before the newest 100 are cached, and the walk record keys the whole word. Accented Latin letters (U+00C0–U+017F) match in either Unicode form: `cdj árvíz`
  (a terminal sends the precomposed NFC form) finds `árvíz.1` stored decomposed (NFD: `a` + U+0301, typical of
  HFS+ copies and some archives), and the other way round; table generated by `packaging/gen-nfd.py`.
- **Which match.** The newest, unless it is `$PWD`: then the next newest (the directory you work in usually has the
  newest mtime itself, so `cdj app` from inside `app.2` would otherwise do nothing); the only match stays (z.lua and
  jump do the same). `-N` takes the N-th newest as `-a` numbers them, `$PWD` included; `-c` hands the numbered list to
  fzf, which draws on `/dev/tty` (so it works inside the glue's `$(…)`) and only the number is read back. An argument
  starting with `/`, `./`, `../`, or `.`/`..` is a path, changed to as given (a name never starts so: the shell has
  made `~/x` absolute). `^name`: the nearest ancestor of `$PWD` whose name matches (as a name does: stem, pattern,
  smart case); `^`: the parent (both along the logical `$PWD`, as `cd ..` goes). Where you are is recognised by the
  directory, not its spelling: after `cd ~/proj/app.2` with `~/proj -> ~/code` the walk and the history name it
  `~/code/app.2` (same `st_dev`/`st_ino`); so for `cdj -`/`+` too.
- **Cache.** Lookups consult `~/.local/cdj.dirs` first (milliseconds), but only for a name walked at or above the
  search root (`~/.local/cdj.walks` records when). Otherwise the root is walked and its **newest 100** matches are
  cached. Past `CDJ_TTL` (default `1h`; `30m`, `2h`, `7d`, a bare number is hours) the cache still answers at once (stale-while-revalidate) and
  `cdj-scan refresh` walks again in the background: its own process group (Ctrl-C at the prompt does not reach
  it), no stdio (the glue's `$(…)` does not wait), cache written before the walk record, so a lookup that sees the
  new record finds the new matches (one walk of `lib`, 11 000 matches in the author's home, must not
  evict every other name). A new sibling of a cached match (`folder.3` next to `folder.2`) is seen at once: its
  parent changed since the walk, so that one directory is read again. A match created elsewhere is seen by the
  first lookup after the TTL's background walk, or at once with `cdj -r <name>`. Misses are not cached. Dead, ignored and foreign-owned entries are purged when
  a lookup touches them; they are judged by the same code as the walk, so cache and walk cannot disagree.
- **Ownership.** Only directories owned by you or root can be the answer. Below a directory of another user
  (under the search root) yours count only if that directory's group is one of your supplementary groups (a shared
  project directory: people you share such a group with are trusted; a stranger's directory in `/tmp` is not, nor
  one that merely has your primary group, which is everyone's on systems with one `users` or `staff` group), because a
  directory's owner can rename or replace what is in it between cdj's check and the `cd`; nor below one that others can write without the sticky bit. This stops
  name squatting in shared trees such as `cdj /tmp build`. `CDJ_ANY_OWNER=1` lifts it. See `SECURITY.md`.
- **Ignore.** Built in: VCS metadata, package stores, build caches and toolchain homes of the common languages
  (`node_modules .venv __pycache__ .cargo .gradle .m2 .stack _build .dart_tool .nuget ...`; `cdj -i` prints them).
  Also built in: `.claude .codex` (coding agents' session stores name directories after project paths,
  `-home-u-code-app`, so any `*app*` found a newer double there) and the path glob `~/.*`: the hidden directories of
  `$HOME`, application state (fd skips every hidden directory; cdj only those of the home, so a project's
  `.github` stays reachable). Generic names (`target build dist vendor deps out bin pkg go`) are not built in: add
  them to `~/.cdjignore` (one glob per line, `*` and `?`, `#` comments); a `!glob` line drops a built-in (`!~/.*`).
  A line with a `/` is a path glob, `~/datasets` or `/data/old*`: the directories it names, and only below the
  search root, so `cdj ~/.config nvim` searches the hidden directory it is given. Ignored dirs are neither entered
  nor offered.
- **History.** `~/.local/cdj.history` (mode 600), one `<epoch µs><TAB><path>` line per visit, shared by all shells;
  plain `cd` is logged by a prompt hook (bash `PROMPT_COMMAND`, zsh `precmd`; interactive shells, registered once).
  `-`/`+` move a per-shell cursor.
- **Limits.** Paths containing a newline are skipped (SECURITY.md S13). Symlinks are not followed. A dead network
  mount below the root can block a walk in the kernel (Ctrl-C cannot interrupt it): use `CDJ_XDEV=1` there. A
  directory with an mtime in the future (a tree copied from a machine with a wrong clock) wins until the clock passes
  it. The TAB completion of a non-empty prefix walks the tree live (0.27 s on the author's home).

| Path / variable | Meaning |
|---|---|
| `${CDJ_CACHE:-~/.local/cdj.dirs}` | cache, newest discovered first, ≤ 5000 lines |
| `${CDJ_HISTORY:-~/.local/cdj.history}` | history, cut to 1000 lines when past 2000 |
| `${CDJ_IGNORE:-~/.cdjignore}` | extra ignore globs, `!glob` drops a built-in |
| `${CDJ_WALKS:-~/.local/cdj.walks}` | `<epoch s><TAB><name><TAB><root>` per walk, newest first, ≤ 1000 lines |
| `CDJ_TTL` | age of a walk at which a cached answer also starts a background walk: `30m`, `2h`, `7d`, a number = hours (default `1h`; `0` = never). An hour, not a day: a stale answer costs no waiting, only one background walk per name and root |
| `CDJ_ROOT` | default search root (a directory), default `$HOME` |
| `CDJ_SCAN` | path of `cdj-scan` (default: next to the sourced glue) |
| `CDJ_ANY_OWNER=1` | accept directories owned by other users |
| `CDJ_XDEV=1` | stay on the search root's filesystem: other mounts (NFS, sshfs) are not entered; their mount points can still match |
| `CDJ_PRINT=0` | do not print the directory landed in (as `-q`). By default it goes to stderr after every lookup and `-`/`+`, `show()`-quoted like `-l` if it holds control characters; the fzf picker stays silent, `-w` prints to stdout instead, `-s` prints nothing at all |

Switches (`CDJ_ANY_OWNER`, `CDJ_XDEV`) are off when unset, empty or `0`; `CDJ_PRINT` is on unless `0`.

Exit codes: `0` ok · `1` not found / nothing to navigate · `2` usage.

## Speed

Full walk of the author's `$HOME` (≈350 000 directories after pruning), 2026-11-05, Intel Core Ultra 5 225
(10 cores), warm cache. Reproduce with `cdj -r -v <name>`; numbers depend on machine and tree.

| Engine | Time |
|---|---|
| glibc, auto threads (10) | 0.21–0.26 s |
| glibc, 1 thread | 1.0 s |
| musl static, 2 threads (auto cap) | 1.3 s |
| (before 0.1.0: the `find` fallback) | 2.5 s |

Cached lookups take milliseconds. The musl build gains from a second thread on x86 and a Raspberry Pi and loses on a DGX Spark, hence its cap of 2.

## Verification

```bash
bash tests/test_cdj.sh            # every case in bash AND zsh (if installed), plus engine-level completion and walk
bash tests/test_install.sh        # install/upgrade/uninstall in a sandbox $HOME, both shells' rc files
bash tests/test_fish.sh           # the fish glue (skipped without fish): options, completion, init --cmd, conf.d, abbr
python3 tests/test_interactive.py # pseudo-terminal, bash and zsh: Ctrl-C, TAB through the shell's completion
(cd scanner && cargo test)        # glob (letter-wise), patterns, smart case, stem, owner, xdev, verdicts, cache cap, history trim, quoting, paths
bash tests/e2e/run.sh             # all of the above (zsh required) + ownership on clean distros in Docker
bash tests/e2e/bash.sh            # bash 3.2: glue refused, installer + zsh work; suite on bash 4.4 and 5.0
bash tests/e2e/fish.sh            # tests/test_fish.sh on fish 3.6 (Debian 12), 3.7 (Ubuntu 24.04), 4.0 (Debian 13)
bash tests/e2e/apt.sh             # .deb + signed apt repo: install, init line, apt upgrade, wrong key refused
bash tests/e2e/arch.sh            # armv7 and riscv64 binaries under qemu emulation (skipped where none is registered)
```

The suite fails if a documented flag disappears from `cdj -h`, the man page or the README.

CI (`.github/workflows/ci.yml`) runs all of this on every push: shellcheck, rustfmt, clippy `-D warnings`, the MSRV
build, the suites on Ubuntu 24.04 (x86_64 and arm64) and macOS, and the Docker e2e. `release.yml` builds the binaries and `.deb` files: a
manual run keeps them as a workflow artifact, a tag `v*` publishes a release (see above). Contributing:
[CONTRIBUTING.md](../CONTRIBUTING.md).
