# Changelog

## 0.2.1 – 2026-12-24

- Where you are is recognised through a symlink: after `cd ~/proj/app.2` with `~/proj -> ~/code`, `cdj app` takes
  the next newest instead of staying (the walk names the directory `~/code/app.2`), and `cdj -` no longer "goes" to
  the same directory by its other path. Compared by `st_dev`/`st_ino`, not by the string.
- README: the apt setup lines are one block per shell (bash, zsh, fish). The 0.2.0 lines failed when pasted into
  zsh: without `interactive_comments` (its default) a `#` starts a command, and an apostrophe in a comment left a
  quote open. `tests/e2e/apt.sh` pastes each block into its shell.
- LICENSE: the copyright line names Miklos Beky.

## 0.2.0 – 2026-12-19

**Renamed: cdc is now cdj** (command, engine `cdj-scan`, `CDJ_*` variables, `~/.local/cdj.*`, `~/.cdjignore`,
package, repository `ikko/cdj`, apt repository `https://ikko.github.io/cdj`). Nothing is migrated: an 0.1.0
install is removed with `bash ~/.local/share/cdc/install.sh --uninstall`; its state files can be renamed by hand.

Lookups
- Patterns: `cdj *dmz*`, `?` is one letter; matched by cdj, not the shell (bash, zsh; fish from 4.0). Smart case.
- Parts: `cdj code27/*dmz*`, `cdj app/src`: below a directory matching each earlier part, at any depth.
- Where you are is skipped: the next newest is taken; the only match stays.
- `-N` (`cdj -2 app`): the N-th newest. `-a`: every match, numbered, with its time. `-c`: choose with fzf.
- `^name`: up to the nearest directory above that matches; `^` the parent. A path (`/x`, `./x`, `../x`) is a cd.
- `-w`: the path on stdout instead of going there (quoted on a terminal if it holds control characters).

Output
- The directory landed in is printed (stderr) by default: `-q` / `CDJ_PRINT=0` turn it off, `-s` silences stderr.

Cache and ignores
- Past `CDJ_TTL` (default now 1h; `30m`, `2h`, `7d`) the cache answers at once and walks again in the background.
- Ignored by default: the hidden directories of your home (`~/.*`; `!~/.*` brings them back), `.claude`, `.codex`.
  Path globs in `~/.cdjignore` (`~/datasets`, `/data/old*`).

Shells
- fish (>= 3.6): `shell/cdj.fish`; the installer writes `~/.config/fish/conf.d/cdj.fish`.
- `cdj-scan init SHELL --cmd NAME`: the command under another name (`j app`).
- Times (`-H`, `-a`, `-c`) are local time, formatted by the engine.

## 0.1.0 – 2026-11-27

First release.
