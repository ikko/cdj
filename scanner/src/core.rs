//! The shell-independent part of cdj: lookup (cache, then walk), history, listing, completion, ignores, help.
//! The shell glue (shell/cdj.bash, shell/cdj.zsh) only changes directory and keeps the per-shell cursor; it calls
//! `cdj-scan <command>` with CDJ_PWD (logical $PWD) and CDJ_TS (cursor) in the environment.
//! Files: cache `${CDJ_CACHE:-~/.local/cdj.dirs}` (newest discovered first, ≤ 5000 lines), history
//! `${CDJ_HISTORY:-~/.local/cdj.history}` (`<epoch µs>\t<path>`, 0600, cut to 1000 lines past 2000),
//! ignores `${CDJ_IGNORE:-~/.cdjignore}`, walk records `${CDJ_WALKS:-~/.local/cdj.walks}` (`<epoch s>\t<name>\t<root>`).
//! Paths are bytes; a path containing a newline is skipped.

use crate::walk::{self, Matcher, Rules, Verdict};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CACHE_MAX: usize = 5000;
pub const HIST_MAX: usize = 2000;
pub const HIST_KEEP: usize = 1000;
pub const WALKS_MAX: usize = 1000; // walk records kept (one per root + name)
pub const WALK_KEEP: usize = 100; // newest matches of one walk that enter the cache: `lib` must not evict everything
const USAGE: &str =
    "usage: cdj [-r] [-v] [-p|-q|-s] [-w|-a|-c|-N] [<from> | -g] <name|pattern> | cdj [-q|-s|-w] <path> | ^[name] | - | + | -u | -l | -H | -i | -h";
const OPTIONS: &[&str] = &[
    "-r", "-g", "-v", "-p", "-q", "-s", "-w", "-a", "-c", "-u", "-l", "-H", "-i", "-h", "--quiet", "--silent",
    "--where", "--all", "--choose", "--help", "--",
];

/// Built-in ignores: VCS metadata, package stores, build caches and toolchain homes whose NAME is unambiguous; the
/// session stores of coding agents (.claude/projects/-home-u-code-app mirrors every project's path: a newer double
/// for any `*app*`); `~/.*`, the hidden directories of $HOME (application state: fd skips every hidden one).
/// Generic names (target build dist vendor deps out bin pkg go) are left out: users cd into those.
const BUILTIN_IGNORES: &str = "
.git .hg .svn .bzr
.cache *.bak backup_of_*
node_modules .npm .yarn .pnpm-store bower_components .next .nuxt .svelte-kit .angular .parcel-cache .turbo .nvm .volta .bun
.venv venv __pycache__ __pypackages__ site-packages *.egg-info .mypy_cache .pytest_cache .ruff_cache .tox .nox .hypothesis .ipynb_checkpoints .pyenv .conda
.cargo .rustup
.gradle .m2 .ivy2 .sbt .bloop .metals .sdkman
.bundle .gem .rbenv .rvm
.composer
.stack .stack-work .cabal dist-newstyle .ghcup
_build .hex .mix
.dart_tool .pub-cache
.build .swiftpm DerivedData
.nuget
.zig-cache zig-cache
_opam .opam
.julia
.ccache CMakeFiles
.terraform .direnv .vagrant .asdf
.claude .codex
~/.*
";
/// macOS: ~/Library is application state too, and most of a home's directories (81% on the test Mac).
const BUILTIN_IGNORES_OS: &str = if cfg!(target_os = "macos") { "~/Library" } else { "" };

pub const HELP: &str = r#"cdj – cd, jump to the most recently modified one (shell function + cdj-scan; bash, zsh, fish). man cdj

USAGE
  cdj [from] <name>    cd to the NEWEST (by mtime) directory below <from> named <name> or <name>.*, and print it
                         <from> is an existing directory (default $CDJ_ROOT, else $HOME):  cdj . folder = below $PWD,
                         cdj ~/code app, cdj .. x.   cdj folder.1 -> .../folder.1   cdj folder -> .../folder.2 (newest)
                         Where you are is skipped: the next newest is taken (the directory you work in is usually
                         the newest itself); the only match stays
  cdj [from] <pattern> the same with * (any letters) and ? (one letter), matched by cdj, not the shell:
                         cdj *dmz* -> .../lab-dmz-config.   In scripts (no alias there) quote it: cdj '*dmz*'
  cdj [from] a/b/<name> the same, below a directory matching a and, deeper, one matching b (any depth):
                         cdj code27/*dmz*, cdj app/src (each part a name or a pattern)
  cdj -g <name>        search from the [g]it repository root (takes no <from>)
  cdj -r [from] <name> RESCAN: drop cached matches below the search root, walk the tree again, refresh the cache
  cdj -v ...           say how the answer was found, on stderr: from the cache (matches, last walk) or by a walk
                         (threads, idle cores, dirs, time)
  cdj -q, --quiet ...  do not print the directory landed in (CDJ_PRINT=0: never; cdj -p ...: print anyway)
  cdj -s, --silent ... nothing on stderr: no path, progress, -v summary or error; the exit code tells
  cdj -w, --where ...  print the directory on stdout instead of changing to it (not logged): vim "$(cdj -w app)/x"
  cdj -a, --all ...    list every match, numbered, newest first, with its mtime; stays here
  cdj -N ...           the N-th newest match, as -a numbers them: cdj -2 app (here counts: -1 is the newest)
  cdj -c, --choose ... choose among the matches with fzf (numbered, newest first, with mtime); one match: no fzf
                         Options combine (cdj -r -g -q src) and apply to - and + too; the fzf picker stays silent
  cdj <path>           a path is a path: /x, ./x, ../x, . and .. (and ~/x, which the shell makes /home/you/x) are
                         changed to as given, and logged; -w, -q, -s apply
  cdj ^[name]          up: the nearest directory above here whose name matches (a name or a pattern; smart case);
                         ^ alone: the parent.  cdj ^app from app/src/lib -> app;  ^<TAB> completes the names above
  cdj -u [args]        update cdj from where install.sh installed it (git or the GitHub release), load it in this
                         shell, then run 'cdj args' if given. Rerunning install.sh does the same: it updates in place.
                         A package updates with its manager
  cdj                  (no argument, needs fzf) pick interactively: history newest first, then the cache
  cdj -                back in history (previous existing directory)      cdj +   forward
  cdj -l [substr]      list the cache (all roots); vanished directories are flagged [missing]
  cdj -H [n]           show last n (default 20) history lines; '>' marks this shell's position.
                         A header says when older lines are left out
  cdj -i               list the active ignore globs
  cdj -h, --help       this text            cdj -- <name>   when <name> starts with '-'
  cdj <TAB>            complete dir names: live scan for the typed prefix (or pattern: *dmz<TAB>), cached names for
                         an empty one; 'cdj -<TAB>' offers the options; names come from the default root, from
                         <from>, or after -g from the git root

HOW IT WORKS
  1. Cache lookup (~ms): cached dirs below the root named <name>|<name>.*; vanished or ignored ones are purged;
     newest wins.
     Used if <name> was walked at or above this root. A walk older than CDJ_TTL (default 1h) still answers at
     once, and a background walk refreshes the cache for the next lookup. A new sibling of a cached match
     (folder.3 next to folder.2) is seen at once: its parent changed since that walk.
  2. Otherwise a full walk of the root by cdj-scan (Rust, parallel); its newest 100 matches are cached; newest wins.
     The walk starts with one thread and, if it outlasts 50 ms, samples /proc/stat: it adds as many threads as there
     are idle cores, so a busy machine is not starved and an idle one is used fully (no /proc/stat: all cores, on
     Apple Silicon the performance cores: the efficiency cores slow the walk down). On a TTY a transient line
     shows the thread count while scanning and is erased afterwards; -v keeps a summary.
  Consequence of 1: a match created elsewhere (a new checkout, not next to a cached one) is seen by the first lookup
  after the TTL's background walk, or at once with 'cdj -r <name>'.
  <name>.* matches at the dot boundary: 'folder' never matches 'folderly'. A pattern (a word with * or ?) matches the
  whole name or the part before a dot, like <name>: 'lab-*' finds lab-dmz.2. Smart case: a word without capitals
  matches any case ('dmz' finds DMZ), one with capitals only that case. Accented Latin letters match in either
  Unicode form: 'árvíz' typed (precomposed) finds a directory stored decomposed (a + U+0301, as HFS+ copies are),
  and the other way round; '?' is one letter either way.

IGNORE
  Matching directories are neither entered nor offered. Built-in: VCS metadata (.git ...), package stores, build
  caches and toolchain homes of the common languages (node_modules .venv __pycache__ .cargo .gradle .m2 .stack ...),
  coding agents' session stores (.claude .codex), and ~/.*: the hidden directories of $HOME (macOS: ~/Library too).
  'cdj -i' prints the active list. In ~/.cdjignore: one glob per line adds it, '!glob' drops a built-in ('!~/.*'),
  # comments. Globs support * and ? and match a single name; a line with a / is a path: ~/big or /data/old*
  ignores those directories only. A path glob applies below the search root: cdj ~/.config nvim still looks there.
  Generic names (target build dist vendor deps out bin pkg go) are not built in. A directory reachable only through
  an ignored name cannot be reached with cdj: use cd.

OWNERSHIP
  Only directories owned by you or by root can be the answer. Below another user's directory (under the search
  root) yours count only if its group is one of your supplementary groups (a shared project directory; your
  primary group does not count): a directory's owner can swap what is in it. This stops name squatting in shared
  trees (cdj /tmp build). CDJ_ANY_OWNER=1 lifts it.

HISTORY
  Every successful 'cdj <name>' and, via the prompt hook, every plain 'cd' is appended to a file shared by all
  shells (consecutive duplicates skipped). '-' and '+' walk it with a per-shell cursor, skipping directories that
  no longer exist; they do not append. A new 'cdj <name>' or 'cd' resets the cursor to the end (like a browser
  dropping its forward stack). The hook is installed when cdj is sourced in an interactive shell.

FILES / ENV
  ${CDJ_CACHE:-~/.local/cdj.dirs}       cache, newest discovered first, max 5000 lines
  ${CDJ_HISTORY:-~/.local/cdj.history}  history "<epoch µs><TAB><path>", cut to 1000 lines past 2000
  ${CDJ_IGNORE:-~/.cdjignore}           extra ignore globs
  ${CDJ_WALKS:-~/.local/cdj.walks}      when each name was last walked below which root, max 1000 lines
  CDJ_TTL                               age of a walk at which a lookup also walks again, in the background:
                                        30m, 2h, 7d, a number = hours (default 1h; 0 = never)
  CDJ_ROOT                              default search root, a directory (default $HOME)
  CDJ_SCAN                              path of cdj-scan (default: next to the sourced file)
  CDJ_ANY_OWNER=1                       accept directories owned by other users too
  CDJ_XDEV=1                            stay on the root's filesystem: mounts (NFS, sshfs) are not entered;
                                        recommended when slow or flaky network mounts live below the root
  CDJ_PRINT=0                           do not print the directory landed in (as -q; default: print)
                                        (switches CDJ_ANY_OWNER, CDJ_XDEV: unset, empty or 0 = off)

SETUP  install.sh sources the glue from ~/.bashrc, ~/.zshrc and fish's conf.d/cdj.fish. Without it (a package,
  cargo build), one line:  eval "$(cdj-scan init bash)" in ~/.bashrc,  eval "$(cdj-scan init zsh)" in ~/.zshrc,
  cdj-scan init fish | source  in ~/.config/fish/config.fish.  Another name for the command: init bash --cmd j
  (then j app; for a cdj taken by something else). fish < 4.0 expands * itself: quote patterns there, cdj '*dmz*'.
  The fzf pickers (cdj, cdj -c) take your FZF_DEFAULT_OPTS.
  Remove: install.sh --uninstall (keeps and names the four files above; --purge removes them too).

EXIT  0 ok · 1 not found / nothing to navigate · 2 usage
      cdj -u: 1 not installed by install.sh, else the installer's: 4 no engine, 5 fetch failed, 6 install running,
      7 the source is older than the install
LIMITS  paths containing a newline are skipped (a line-based cache cannot hold them).
"#;

const GLUE_BASH: &str = include_str!("../../shell/cdj.bash");
const GLUE_ZSH: &str = include_str!("../../shell/cdj.zsh");
const GLUE_FISH: &str = include_str!("../../shell/cdj.fish");
const INIT_MARK: &str = "# @init:";

/// The glue for `eval "$(cdj-scan init bash|zsh)"` (fish: `| source`). A sourced glue finds the engine (and man
/// page) from its own path; an eval'd one has none, so the marked line gets this binary's directory, single-quoted:
/// `_CDJ_DIR='…'` (sh: a ' as '\''), or fish's `set -g _CDJ_DIR '…'` (a \ or ' escaped by a \).
pub fn init_glue(glue: &str, dir: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    for l in glue.split_inclusive('\n') {
        let fish = l.starts_with("set -g ");
        let head = if fish { l.match_indices(' ').nth(2).map(|(i, _)| i) } else { l.find('=') };
        match (l.contains(INIT_MARK), head) {
            (true, Some(h)) => {
                o.extend_from_slice(&l.as_bytes()[..=h]);
                o.push(b'\'');
                for &c in dir {
                    match c {
                        b'\'' if fish => o.extend_from_slice(b"\\'"),
                        b'\\' if fish => o.extend_from_slice(b"\\\\"),
                        b'\'' => o.extend_from_slice(b"'\\''"),
                        _ => o.push(c),
                    }
                }
                o.extend_from_slice(b"'\n");
            }
            _ => o.extend_from_slice(l.as_bytes()),
        }
    }
    o
}

/// `init bash|zsh|fish [--cmd NAME]`: the glue, its command named NAME instead of cdj (`--cmd j`: `j app`), as
/// zoxide's `--cmd`; for a name taken by something else (npm's cdj defines one too).
pub fn init(args: Vec<OsString>) -> ! {
    const USE: &str =
        "usage: eval \"$(cdj-scan init bash [--cmd NAME])\"   (or zsh; fish: cdj-scan init fish | source)";
    let a: Vec<&str> = args.iter().map(|s| s.to_str().unwrap_or("")).collect();
    let (sh, cmd) = match a.as_slice() {
        [sh] => (*sh, "cdj"),
        [sh, "--cmd", c] if valid_cmd(c) => (*sh, *c),
        _ => fail(2, USE),
    };
    let glue = match sh {
        "bash" => GLUE_BASH,
        "zsh" => GLUE_ZSH,
        "fish" => GLUE_FISH,
        _ => fail(2, USE),
    };
    let exe = std::env::current_exe().unwrap_or_else(|e| fail(1, &format!("cdj-scan: {e}")));
    let dir = exe.parent().unwrap_or(Path::new("/"));
    let glue = rename_cmd(glue, cmd);
    let _ = std::io::stdout().write_all(&init_glue(&glue, dir.as_os_str().as_bytes()));
    std::process::exit(0);
}

/// A command name the three shells take as a function name without quoting.
pub fn valid_cmd(c: &str) -> bool {
    c.chars().next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.chars().all(|x| x.is_ascii_alphanumeric() || x == '_')
}

/// The glue with its command `cdj` called `cmd`: every `cdj` that stands alone as a word (the function, its alias,
/// completion registration, messages), not the internals (`_cdj_*`, `$_CDJ_*`), the engine (`cdj-scan`) or files
/// (`cdj.bash`).
pub fn rename_cmd(glue: &str, cmd: &str) -> String {
    if cmd == "cdj" {
        return glue.to_string();
    }
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || "_-./$".contains(c));
    let mut o = String::with_capacity(glue.len());
    let mut rest = glue;
    while let Some(i) = rest.find("cdj") {
        let (before, after) = (rest[..i].chars().next_back().or(o.chars().next_back()), rest[i + 3..].chars().next());
        o.push_str(&rest[..i]);
        o.push_str(if word(before) || word(after) { "cdj" } else { cmd });
        rest = &rest[i + 3..];
    }
    o.push_str(rest);
    o
}

/// `-s`: nothing on stderr, the exit code speaks (set before anything could be printed).
static SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn silent() -> bool {
    SILENT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Exit with a message (stderr, unless `-s`) and code.
fn fail(code: i32, msg: &str) -> ! {
    if !msg.is_empty() && !silent() {
        eprintln!("{msg}");
    }
    std::process::exit(code);
}

fn env(k: &str) -> Option<OsString> {
    std::env::var_os(k).filter(|v| !v.is_empty())
}

/// A switch variable (`CDJ_XDEV`, `CDJ_ANY_OWNER`): on unless unset, empty or `0`.
fn flag(k: &str) -> bool {
    on(env(k))
}

fn on(v: Option<OsString>) -> bool {
    v.is_some_and(|v| v != "0")
}

fn home() -> PathBuf {
    env("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn file(var: &str, rel: &str) -> PathBuf {
    env(var).map(PathBuf::from).unwrap_or_else(|| home().join(rel))
}

pub fn cache_file() -> PathBuf {
    file("CDJ_CACHE", ".local/cdj.dirs")
}
pub fn hist_file() -> PathBuf {
    file("CDJ_HISTORY", ".local/cdj.history")
}
pub fn walks_file() -> PathBuf {
    file("CDJ_WALKS", ".local/cdj.walks")
}

fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The default CDJ_TTL: an hour. A stale answer costs no waiting (the walk runs in the background), only that
/// walk, at most once an hour per name and root; the staleness it allows is what the TTL bounds.
const TTL_DEFAULT: u64 = 3600;

/// How long a walk is trusted, in seconds, from CDJ_TTL: `30m`, `2h`, `7d`, a bare number is hours (as before
/// 0.2); `0` = forever (None). Anything else: the default.
pub fn parse_ttl(v: Option<&str>) -> Option<u64> {
    let Some(v) = v.map(str::trim) else { return Some(TTL_DEFAULT) };
    let (n, unit) = match v.char_indices().last() {
        Some((i, 'm')) => (&v[..i], 60),
        Some((i, 'h')) => (&v[..i], 3600),
        Some((i, 'd')) => (&v[..i], 86400),
        _ => (v, 3600),
    };
    match n.parse::<u64>() {
        Ok(0) => None,
        Ok(n) => Some(n.saturating_mul(unit)),
        Err(_) => Some(TTL_DEFAULT),
    }
}

fn ttl() -> Option<u64> {
    parse_ttl(env("CDJ_TTL").as_deref().and_then(OsStr::to_str))
}

/// A walk record line: `<epoch s>\t<name>\t<root>` (the root last: it may contain tabs; names with a tab or
/// newline and roots with a newline are not recorded, so such lookups simply walk every time).
fn walk_key(root: &Path, name: &[u8]) -> Option<Vec<u8>> {
    let r = root.as_os_str().as_bytes();
    if name.iter().any(|&c| c == b'\t' || c == b'\n') || r.contains(&b'\n') {
        return None;
    }
    let mut k = name.to_vec();
    k.push(b'\t');
    k.extend_from_slice(r);
    Some(k)
}

/// Remember that `root` was walked for `name` at `t`: newest first, one line per (name, root), capped.
pub fn walk_record(f: &Path, root: &Path, name: &[u8], t: u64) {
    let Some(key) = walk_key(root, name) else { return };
    let mut line = format!("{t}\t").into_bytes();
    line.extend_from_slice(&key);
    let old = lines(f);
    let kept = std::iter::once(line.as_slice())
        .chain(old.iter().map(|l| l.as_slice()).filter(|l| split_tab(l).1 != key.as_slice()))
        .take(WALKS_MAX);
    write_atomic(f, &join_lines(kept));
}

/// When `name` was last walked at or above `root` (the newest such record), if that is within `ttl` of `now`.
pub fn covered_since(recs: &[Vec<u8>], root: &Path, name: &[u8], now: u64, ttl: Option<u64>) -> Option<u64> {
    let r = root.as_os_str().as_bytes();
    recs.iter()
        .filter_map(|l| {
            let (t, rest) = split_tab(l);
            let (n, above) = split_tab(rest);
            let at_or_above =
                r == above || (r.starts_with(above) && (above.ends_with(b"/") || r.get(above.len()) == Some(&b'/')));
            (n == name && at_or_above).then(|| ts_num(t) as u64)
        })
        .max()
        .filter(|&t| ttl.map_or(true, |l| now.saturating_sub(t) < l))
}

/// Matches next to the valid cached ones that appeared since the walk at `since` (their parent's mtime changed):
/// one `read_dir` per changed parent. The usual case: folder.3 created next to the cached folder.2.
fn new_siblings(valid: &[Vec<u8>], since: u64, root: &Path, q: &Query, r: &Rules) -> Vec<(SystemTime, Vec<u8>)> {
    let known: HashSet<&[u8]> = valid.iter().map(|v| v.as_slice()).collect();
    let mut parents: Vec<&[u8]> = valid.iter().map(|v| &v[..v.iter().rposition(|&c| c == b'/').unwrap_or(0)]).collect();
    parents.sort_unstable();
    parents.dedup();
    let mut out = Vec::new();
    for p in parents {
        let changed = std::fs::metadata(os(p)).map(|md| md.mtime() >= since as i64).unwrap_or(false);
        let Ok(rd) = (if changed { std::fs::read_dir(os(p)) } else { continue }) else { continue };
        for e in rd.flatten() {
            let path = e.path().into_os_string().into_vec();
            let skip = e.file_type().map_or(true, |t| !t.is_dir()) || path.contains(&b'\n'); // S13, like the walk
            if skip || !q.matches(root, &path) || known.contains(&path[..]) {
                continue;
            }
            if let Verdict::Valid(t) = walk::verdict(root, &os(&path), r) {
                out.push((t, path));
            }
        }
    }
    out
}

/// The shell's logical working directory (CDJ_PWD from the glue), else the process cwd.
fn pwd() -> PathBuf {
    env("CDJ_PWD")
        .or_else(|| env("PWD"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")))
}

/// `cd -L` semantics without changing directory: absolute or relative to `base`, `.` and `..` removed lexically.
pub fn normalize(base: &Path, p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    let full = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
    for c in full.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::Normal(n) => out.push(n),
            _ => {}
        }
    }
    out
}

/// A directory argument (`<from>`, CDJ_ROOT) resolved like the shell's `cd`; None if it is not a directory.
fn dir_arg(p: &OsStr) -> Option<PathBuf> {
    let d = normalize(&pwd(), Path::new(p));
    d.is_dir().then_some(d)
}

fn lines(path: &Path) -> Vec<Vec<u8>> {
    std::fs::read(path)
        .map(|b| b.split(|&c| c == b'\n').filter(|l| !l.is_empty()).map(<[u8]>::to_vec).collect())
        .unwrap_or_default()
}

/// Replace `path` atomically (temp file in the same directory, mode 0600, then rename).
fn write_atomic(path: &Path, data: &[u8]) {
    let dir = path.parent().unwrap_or(Path::new("."));
    let _ = std::fs::create_dir_all(dir);
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) ^ std::process::id();
    for i in 0..100u32 {
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(format!(".{:08x}", seed.wrapping_add(i.wrapping_mul(2654435761))));
        let tmp = PathBuf::from(tmp);
        let f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp);
        if let Ok(mut f) = f {
            if f.write_all(data).is_ok() && std::fs::rename(&tmp, path).is_ok() {
                return;
            }
            let _ = std::fs::remove_file(&tmp);
            return;
        }
    }
}

fn join_lines<'a>(it: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    for l in it {
        out.extend_from_slice(l);
        out.push(b'\n');
    }
    out
}

/// New paths go in front; duplicates keep their first (newest) position; capped at CACHE_MAX lines.
pub fn cache_add(cache: &Path, new: &[Vec<u8>]) {
    let old = lines(cache);
    let mut seen = HashSet::new();
    let kept: Vec<&[u8]> = new
        .iter()
        .filter(|l| !l.contains(&b'\n')) // never written: it would read back as two lines (S13, backstop)
        .chain(old.iter())
        .filter(|l| seen.insert(l.as_slice()))
        .take(CACHE_MAX)
        .map(|l| l.as_slice())
        .collect();
    write_atomic(cache, &join_lines(kept));
}

pub fn cache_del(cache: &Path, gone: &[Vec<u8>]) {
    if gone.is_empty() || !cache.exists() {
        return;
    }
    let gone: HashSet<&[u8]> = gone.iter().map(|g| g.as_slice()).collect();
    let old = lines(cache);
    write_atomic(cache, &join_lines(old.iter().map(|l| l.as_slice()).filter(|l| !gone.contains(l))));
}

fn now_us() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0)
}

fn split_tab(l: &[u8]) -> (&[u8], &[u8]) {
    match l.iter().position(|&c| c == b'\t') {
        Some(i) => (&l[..i], &l[i + 1..]),
        None => (l, &[]),
    }
}

fn ts_num(ts: &[u8]) -> u128 {
    std::str::from_utf8(ts).ok().and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Append `p` unless it is the last entry; created private (0600, the history reveals where you work); trimmed.
pub fn hist_add(h: &Path, p: &[u8]) {
    if p.contains(&b'\n') {
        return; // one line per entry (SECURITY.md S13)
    }
    if let Some(d) = h.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let old = lines(h);
    if old.last().map(|l| split_tab(l).1) == Some(p) {
        return;
    }
    let mut line = format!("{}\t", now_us()).into_bytes();
    line.extend_from_slice(p);
    line.push(b'\n');
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(h) {
        let _ = f.write_all(&line); // one write: concurrent shells append whole lines
    }
    if old.len() + 1 > HIST_MAX {
        let all = lines(h);
        write_atomic(h, &join_lines(all[all.len().saturating_sub(HIST_KEEP)..].iter().map(|l| l.as_slice())));
    }
}

/// Active ignore globs: built-ins, then ~/.cdjignore (`#` comments, `!glob` drops a glob), deduplicated.
pub fn ignores() -> Vec<Vec<u8>> {
    let builtin = BUILTIN_IGNORES.split_whitespace().chain(BUILTIN_IGNORES_OS.split_whitespace());
    let mut add: Vec<Vec<u8>> = builtin.map(|g| g.as_bytes().to_vec()).collect();
    let mut drop = HashSet::new();
    for l in lines(&file("CDJ_IGNORE", ".cdjignore")) {
        let l = &l[..l.iter().position(|&c| c == b'#').unwrap_or(l.len())];
        let l = l.trim_ascii();
        if let Some(g) = l.strip_prefix(b"!") {
            drop.insert(g.to_vec());
        } else if !l.is_empty() {
            add.push(l.to_vec());
        }
    }
    let mut seen = HashSet::new();
    add.into_iter().filter(|g| !drop.contains(g) && seen.insert(g.clone())).collect()
}

extern "C" {
    fn getuid() -> u32; // libc, always linked; std has no safe wrapper
    fn getgid() -> u32;
    fn getegid() -> u32;
    fn getgroups(n: i32, list: *mut u32) -> i32;
}

/// Groups whose members are trusted as owners of a directory above a match: the supplementary ones. The primary
/// group is left out: where it is private nobody else is in it, and where it is one group for all (`users`, macOS
/// `staff`) trusting it would trust everyone (SECURITY.md S18).
pub fn trusted_groups(all: &[u32], primary: &[u32]) -> Vec<u32> {
    all.iter().copied().filter(|g| !primary.contains(g)).collect()
}

/// The trusted groups of this process, asked once.
fn my_groups() -> &'static [u32] {
    static G: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        // SAFETY: getgroups(0, _) only counts; the second call writes at most v.len() gids into v
        let n = unsafe { getgroups(0, std::ptr::null_mut()) }.max(0) as usize;
        let mut v = vec![0u32; n];
        let n = unsafe { getgroups(v.len() as i32, v.as_mut_ptr()) }.max(0) as usize;
        v.truncate(n);
        trusted_groups(&v, &[unsafe { getgid() }, unsafe { getegid() }])
    })
}

/// The active ignores as the walk uses them: `~/` expanded.
fn ignores_abs() -> Vec<Vec<u8>> {
    walk::expand_home(&ignores(), home().as_os_str().as_bytes())
}

fn rules_env<'a>(ign: &'a [Vec<u8>], root: &Path) -> Rules<'a> {
    let uid = if flag("CDJ_ANY_OWNER") { None } else { Some(unsafe { getuid() }) };
    let dev = if flag("CDJ_XDEV") { std::fs::metadata(root).ok().map(|m| m.dev()) } else { None };
    Rules { ign, uid, gids: my_groups(), dev }
}

fn basename(p: &[u8]) -> &[u8] {
    &p[p.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1)..]
}

/// What `cdj <word>` looks for. `a/b/name`: a directory matching `name` (a stem or a pattern) below a directory
/// matching `a` and, further down, one matching `b`, at any depth below the search root: `cdj code27/*dmz*`,
/// `cdj app/src`. The parts narrow the answer; the walk is the same as for `name`.
pub struct Query {
    m: Matcher,
    up: Vec<Matcher>,
}

impl Query {
    /// None: an empty part (`a//b`, `/x`, `x/`).
    pub fn new(word: &[u8]) -> Option<Self> {
        let parts: Vec<&[u8]> = word.split(|&c| c == b'/').collect();
        let (last, up) = parts.split_last()?;
        if parts.iter().any(|p| p.is_empty()) {
            return None;
        }
        Some(Query { m: Matcher::name(last.to_vec()), up: up.iter().map(|p| Matcher::name(p.to_vec())).collect() })
    }

    /// `p`, below `root`, has the name and the parts above it in order (greedy: the first fitting ancestor each).
    pub fn matches(&self, root: &Path, p: &[u8]) -> bool {
        self.m.is_match(basename(p)) && self.up_ok(root, p)
    }

    fn up_ok(&self, root: &Path, p: &[u8]) -> bool {
        if self.up.is_empty() {
            return true;
        }
        let p = Path::new(OsStr::from_bytes(p));
        let rel = p.strip_prefix(root).unwrap_or(p);
        let mut want = self.up.iter().peekable();
        for c in rel.parent().into_iter().flat_map(Path::components) {
            if want.peek().is_some_and(|m| m.is_match(c.as_os_str().as_bytes())) {
                want.next();
            }
        }
        want.peek().is_none()
    }
}

/// Cached paths strictly below `root` that match the query.
fn cached_below(cache: &[Vec<u8>], root: &Path, q: &Query) -> Vec<Vec<u8>> {
    let mut pre = root.as_os_str().as_bytes().to_vec();
    if pre.last() != Some(&b'/') {
        pre.push(b'/');
    }
    cache.iter().filter(|l| l.len() > pre.len() && l.starts_with(&pre) && q.matches(root, l)).cloned().collect()
}

fn os(b: &[u8]) -> PathBuf {
    PathBuf::from(OsString::from_vec(b.to_vec()))
}

/// Print `<cursor>\t<path>` for the glue to cd to, then exit 0. `print` (-p, CDJ_PRINT): the path also goes to
/// stderr, quoted like `-l` if it holds control characters (stdout is the glue's channel).
fn goto(ts: &[u8], p: &[u8], print: bool) -> ! {
    if print {
        let mut e = std::io::stderr().lock();
        let _ = e.write_all(&show(p)).and_then(|_| e.write_all(b"\n"));
    }
    let mut o = std::io::stdout().lock();
    let _ =
        o.write_all(ts).and_then(|_| o.write_all(b"\t")).and_then(|_| o.write_all(p)).and_then(|_| o.write_all(b"\n"));
    let _ = o.flush();
    std::process::exit(0);
}

/// `cdj - | +`: nearest existing history entry != $PWD before/after this shell's cursor (CDJ_TS).
fn nav(back: bool, print: bool) -> ! {
    let h = lines(&hist_file());
    if h.is_empty() {
        fail(1, "cdj: no history");
    }
    let cur = env("CDJ_TS").map(|c| ts_num(c.as_bytes()));
    if !back && cur.is_none() {
        fail(1, "cdj: no later existing entry in history");
    }
    let here = Here::new(&pwd());
    let ok = |l: &&Vec<u8>| {
        let (ts, p) = split_tab(l);
        let t = ts_num(ts);
        let side = if back { t < cur.unwrap_or(u128::MAX) } else { t > cur.unwrap() };
        side && os(p).is_dir() && !here.is(p)
    };
    let hit = if back { h.iter().rev().find(ok) } else { h.iter().find(ok) };
    match hit {
        Some(l) => {
            let (ts, p) = split_tab(l);
            goto(ts, p, print)
        }
        None => fail(1, &format!("cdj: no {} existing entry in history", if back { "earlier" } else { "later" })),
    }
}

fn git_root() -> Option<PathBuf> {
    let o = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(pwd())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let mut s = o.stdout;
    while s.last() == Some(&b'\n') {
        s.pop();
    }
    (o.status.success() && !s.is_empty()).then(|| logical_ancestor(&pwd(), &os(&s)))
}

/// git prints the physical top level; the ancestor of the logical `cwd` that is the same directory keeps the path
/// the user cd'd through (macOS: /tmp -> /private/tmp, /var -> /private/var; any symlinked dir). None: `top`.
fn logical_ancestor(cwd: &Path, top: &Path) -> PathBuf {
    let Ok(t) = std::fs::canonicalize(top) else { return top.to_path_buf() };
    cwd.ancestors().find(|a| std::fs::canonicalize(a).is_ok_and(|c| c == t)).unwrap_or(top).to_path_buf()
}

fn default_root() -> PathBuf {
    env("CDJ_ROOT").map(PathBuf::from).unwrap_or_else(home)
}

/// Options before the operands (up to `--` or the first word not starting with `-`).
fn opts(a: &[OsString]) -> impl Iterator<Item = &[u8]> {
    a.iter().map(|o| o.as_bytes()).take_while(|o| o.len() > 1 && o[0] == b'-' && *o != b"--")
}

/// `cdj [-r] [-v] [-p|-q|-s] [-w|-a] [-g] [--] [from] name | - | +`: prints `<cursor>\t<dir>` (cursor empty for a
/// lookup). The landed-in path also goes to stderr unless -q, -s, -w or CDJ_PRINT=0 (-p: print anyway); `-w`
/// (where) leaves history alone: the glue prints the path instead of changing to it.
pub fn go(args: Vec<OsString>) -> ! {
    let mut a = args.as_slice();
    if opts(a).any(|o| o == b"-s" || o == b"--silent") {
        SILENT.store(true, std::sync::atomic::Ordering::Relaxed); // before -g or a usage error could print
    }
    let mut print = env("CDJ_PRINT").map_or(true, |v| v != "0");
    let (mut fresh, mut verbose, mut place, mut every, mut git, mut ended) = (false, false, false, false, None, false);
    let (mut nth, mut choose) = (None::<usize>, false);
    while let Some(f) = a.first() {
        match f.as_bytes() {
            b"-r" => fresh = true,
            b"-v" => verbose = true,
            b"-p" => print = true,
            b"-q" | b"--quiet" => print = false,
            b"-s" | b"--silent" => {}
            b"-w" | b"--where" => place = true,
            b"-a" | b"--all" => every = true,
            b"-c" | b"--choose" => choose = true,
            o if o.len() > 1 && o[0] == b'-' && o[1..].iter().all(u8::is_ascii_digit) => {
                nth = Some(
                    std::str::from_utf8(&o[1..]).ok().and_then(|n| n.parse().ok()).filter(|&n| n > 0).unwrap_or_else(
                        || {
                            fail(
                                2,
                                &format!(
                                    "cdj: '{}': -N counts from 1 (-1 the newest, -2 the next)",
                                    f.to_string_lossy()
                                ),
                            )
                        },
                    ),
                );
            }
            b"-g" => git = Some(git_root().unwrap_or_else(|| fail(2, "cdj: not in a git repository"))),
            b"--" => {
                a = &a[1..];
                ended = true;
                break;
            }
            o if o.len() > 1 && o[0] == b'-' => {
                fail(2, &format!("cdj: unknown option '{}' (cdj -h)", f.to_string_lossy()))
            }
            _ => break,
        }
        a = &a[1..];
    }
    let (print, verbose) = (print && !place && !every && !silent(), verbose && !silent());
    let plain = !(fresh || every || choose || git.is_some() || nth.is_some()); // only -w -q -s -p -v
    if let (false, [d]) = (ended, a) {
        let w = d.as_bytes();
        if w == b"-" || w == b"+" {
            if !plain {
                fail(2, USAGE);
            }
            nav(w == b"-", print);
        }
        // a path is a path: plain cd (`cdj ..`, `cdj ./x`, `cdj ~/x` arrives as /home/u/x); a name never starts so
        if w == b"." || w == b".." || w.starts_with(b"/") || w.starts_with(b"./") || w.starts_with(b"../") {
            if !plain {
                fail(2, USAGE);
            }
            let d = normalize(&pwd(), Path::new(d));
            if !d.is_dir() {
                fail(1, &format!("cdj: '{}' is not a directory", d.display()));
            }
            arrive(d.as_os_str().as_bytes(), place, print);
        }
        if let Some(n) = w.strip_prefix(b"^") {
            if !plain {
                fail(2, USAGE);
            }
            match ancestor(&pwd(), n) {
                Some(d) => arrive(d.as_os_str().as_bytes(), place, print),
                None => fail(1, &format!("cdj: no directory above here matches '{}'", String::from_utf8_lossy(n))),
            }
        }
    }
    let root_arg = git.clone().unwrap_or_else(default_root);
    let mut root = match dir_arg(root_arg.as_os_str()) {
        Some(r) => r,
        None => fail(2, &format!("cdj: root '{}' (CDJ_ROOT) is not a directory", root_arg.display())),
    };
    if a.len() >= 2 {
        if a.len() != 2 || git.is_some() {
            fail(2, USAGE);
        }
        root =
            dir_arg(&a[0]).unwrap_or_else(|| fail(2, &format!("cdj: '{}' is not a directory", a[0].to_string_lossy())));
        a = &a[1..];
    }
    let name = match a.first() {
        Some(n) if !n.is_empty() => n.as_bytes().to_vec(),
        _ => fail(2, USAGE),
    };
    let q = Query::new(&name).unwrap_or_else(|| fail(2, "cdj: an empty part in a/b (cdj -h)"));
    let t0 = std::time::Instant::now();
    let (cf, ign) = (cache_file(), ignores_abs());
    let rules = rules_env(&ign, &root);
    let cached = cached_below(&lines(&cf), &root, &q);
    let (wf, now) = (walks_file(), now_s());
    // the cache answers if this name was walked at or above this root; past CDJ_TTL (stale) it still answers
    // at once, and a background walk refreshes it for the next lookup (stale-while-revalidate)
    let since = if fresh { None } else { covered_since(&lines(&wf), &root, &name, now, None) };
    let stale = since.is_some_and(|t| ttl().is_some_and(|l| now.saturating_sub(t) >= l));
    let mut found: Vec<(SystemTime, Vec<u8>)> = Vec::new(); // every valid match the cache or the walk knows
    if fresh {
        cache_del(&cf, &cached);
    } else if let (Some(since), false) = (since, cached.is_empty()) {
        let (mut dead, mut valid) = (Vec::new(), Vec::new());
        for p in cached {
            match walk::verdict(&root, &os(&p), &rules) {
                Verdict::Valid(t) => {
                    found.push((t, p.clone()));
                    valid.push(p);
                }
                Verdict::Purge => dead.push(p),
                Verdict::Skip => {}
            }
        }
        cache_del(&cf, &dead);
        let new = new_siblings(&valid, since, &root, &q, &rules);
        found.extend(new.iter().cloned());
        if verbose && !found.is_empty() {
            // -v must say how the answer was found also when no walk ran (the walk prints its own summary)
            let age = now.saturating_sub(since);
            let age = if age < 3600 { format!("{} min", age / 60) } else { format!("{} h", age / 3600) };
            eprintln!(
                "cdj-scan: cache, {} cached matches, {} new siblings, walked {age} ago{}, {:.3}s (cdj -r rescans)",
                valid.len(),
                new.len(),
                if stale { " (stale: walking again in the background)" } else { "" },
                t0.elapsed().as_secs_f64()
            );
        }
        if !new.is_empty() {
            cache_add(&cf, &new.into_iter().map(|(_, p)| p).collect::<Vec<_>>());
        }
    }
    if !found.is_empty() {
        if stale {
            refresh_later(&root, &name);
        }
    } else {
        found = walk_store(&root, &q, &name, &rules, now, &walk::Opts { threads: 0, quiet: silent(), verbose });
        if found.is_empty() {
            fail(1, &format!("cdj: '{}' not found", String::from_utf8_lossy(&name)));
        }
    }
    found.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.cmp(&y.1)));
    found.dedup_by(|x, y| x.1 == y.1);
    if every {
        list_found(found);
    }
    let target = if choose {
        choose_one(&found, &name)
    } else if let Some(n) = nth {
        match found.get(n - 1) {
            Some((_, p)) => p.clone(),
            None => {
                fail(1, &format!("cdj: '{}' has {} match(es), not {n} (cdj -a lists them)", show_s(&name), found.len()))
            }
        }
    } else {
        pick_newest(&found, &Here::new(&pwd()))
    };
    arrive(&target, place, print)
}

/// The answer of a lookup: the newest match that is not where you are (you asked to go somewhere: the directory you
/// work in usually has the newest mtime itself), else that one (the only match). `found` is newest first.
pub fn pick_newest(found: &[(SystemTime, Vec<u8>)], here: &Here) -> Vec<u8> {
    found.iter().map(|(_, p)| p).find(|p| !here.is(p)).unwrap_or(&found[0].1).clone()
}

/// Where you are: the logical `$PWD` the shell keeps (`~/proj/app.2` after `cd ~/proj/app.2`, `~/proj -> ~/code`) and
/// the directory's identity, since the walk and the history may name it by another path (`~/code/app.2`).
pub struct Here {
    path: Vec<u8>,
    id: Option<(u64, u64)>,
}

impl Here {
    pub fn new(p: &Path) -> Here {
        Here { path: p.as_os_str().as_bytes().to_vec(), id: dir_id(p) }
    }

    /// `p` is this directory: the same path, else the same (st_dev, st_ino) through symlinks (one `stat`).
    pub fn is(&self, p: &[u8]) -> bool {
        p == self.path || self.id.is_some() && dir_id(&os(p)) == self.id
    }
}

fn dir_id(p: &Path) -> Option<(u64, u64)> {
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}

/// The nearest directory above `here` whose name matches `name` (a name or a pattern, smart case); empty: the parent.
pub fn ancestor(here: &Path, name: &[u8]) -> Option<PathBuf> {
    if name.is_empty() {
        return here.parent().map(Path::to_path_buf);
    }
    let m = Matcher::name(name.to_vec());
    here.ancestors().skip(1).find(|a| a.file_name().is_some_and(|n| m.is_match(n.as_bytes()))).map(Path::to_path_buf)
}

/// Go to `p`: logged in the history unless -w, then printed for the glue.
fn arrive(p: &[u8], place: bool, print: bool) -> ! {
    if !place {
        hist_add(&hist_file(), p);
    }
    goto(b"", p, print)
}

fn show_s(b: &[u8]) -> String {
    String::from_utf8_lossy(&show(b)).into_owned()
}

/// `-c`: fzf over the matches (newest first, numbered as `-a` numbers them, with their time); one match needs no
/// choosing. fzf draws on the terminal itself (/dev/tty), so it works inside the glue's `$(…)`; only the number is
/// read back, so a name that had to be shown quoted still leads to the right directory. (Not a hidden field via
/// --with-nth: fzf 0.60 prints the shortened line with --filter.)
fn choose_one(found: &[(SystemTime, Vec<u8>)], name: &[u8]) -> Vec<u8> {
    use std::process::{Command, Stdio};
    if found.len() == 1 {
        return found[0].1.clone();
    }
    let mut child = Command::new("fzf")
        .args(["--height=40%", "--reverse", "--no-sort", "--prompt"])
        .arg(format!("cdj {}> ", show_s(name)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|_| fail(2, "cdj: -c needs fzf (cdj -a lists the matches, cdj -N takes the N-th)"));
    {
        let mut i = std::io::BufWriter::new(child.stdin.take().unwrap());
        for (n, (t, p)) in found.iter().enumerate() {
            let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let _ = writeln!(i, "{:2}  {}  {}", n + 1, local_hm(s), show_s(p));
        }
    } // closed: fzf sees the end of the list
    let out = child.wait_with_output().unwrap_or_else(|_| fail(1, ""));
    let n = std::str::from_utf8(&out.stdout).ok().and_then(|l| l.split_whitespace().next()?.parse::<usize>().ok());
    match n.and_then(|n| found.get(n.wrapping_sub(1))) {
        Some((_, p)) => p.clone(),
        None => fail(1, ""), // Esc / Ctrl-C in fzf: stay
    }
}

/// libc's `struct tm` up to `tm_gmtoff` (glibc, musl, macOS all have it there; `tm_zone` follows, unread).
#[repr(C)]
struct Tm {
    f: [i32; 9],
    gmtoff: std::ffi::c_long,
    zone: *const std::ffi::c_char,
}

extern "C" {
    // libc, always linked. time_t is a C long on every target we build (glibc armv7 included; musl only 64-bit)
    fn localtime_r(t: *const std::ffi::c_long, tm: *mut Tm) -> *mut Tm;
}

/// Seconds east of UTC at `s` in the local time zone (TZ, /etc/localtime), as `-a` shows it; 0 if unknown.
fn utc_offset(s: u64) -> i64 {
    let t = s as std::ffi::c_long;
    let mut tm = Tm { f: [0; 9], gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: valid pointers to a time_t and a struct tm as libc lays them out (see Tm)
    if unsafe { localtime_r(&t, &mut tm) }.is_null() {
        return 0;
    }
    tm.gmtoff as i64
}

/// `YYYY-MM-DD HH:MM` of epoch seconds in local time, as -H, -a and -c show it (formatted here, not by each shell).
pub fn local_hm(s: u64) -> String {
    ymd_hm(s.saturating_add_signed(utc_offset(s)))
}

/// `YYYY-MM-DD HH:MM` from epoch seconds, already shifted to local time by the caller (std has no calendar).
pub fn ymd_hm(s: u64) -> String {
    let (d, m) = ((s / 86400) as i64, s % 86400);
    // days -> civil date (Howard Hinnant's algorithm)
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", m / 3600, m % 3600 / 60)
}

/// Walk `root` for the query, cache its newest 100 matches, then record the walk (in that order: a lookup that sees
/// the new record must find the new matches); every match, newest first.
fn walk_store(root: &Path, q: &Query, name: &[u8], r: &Rules, now: u64, o: &walk::Opts) -> Vec<(SystemTime, Vec<u8>)> {
    let hits: Vec<(SystemTime, Vec<u8>)> = walk::walk(root, &q.m, r, o)
        .into_iter()
        .map(|(t, p)| (t, p.into_os_string().into_vec()))
        .filter(|(_, p)| q.up_ok(root, p)) // before the newest 100 are cached: they are this query's
        .collect();
    let keep: Vec<Vec<u8>> = hits.iter().take(WALK_KEEP).map(|(_, p)| p.clone()).collect();
    if !keep.is_empty() {
        cache_add(&cache_file(), &keep);
    }
    walk_record(&walks_file(), root, name, now);
    hits
}

/// The cache answered for a walk older than CDJ_TTL: walk again in the background so the next lookup is current
/// and this one did not wait. Detached: its own process group (Ctrl-C at the prompt does not reach it), no stdio
/// (the glue's `$(…)` does not wait for it); it inherits the CDJ_* settings, so it walks by the same rules.
fn refresh_later(root: &Path, name: &[u8]) {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::process::Command::new(exe)
        .arg("refresh")
        .arg(root)
        .arg(OsStr::from_bytes(name))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

/// `cdj-scan refresh ROOT WORD`: the background walk of `refresh_later`.
pub fn refresh(args: Vec<OsString>) -> ! {
    let [root, word] = &args[..] else { fail(2, "usage: cdj-scan refresh ROOT WORD") };
    let q = Query::new(word.as_bytes()).unwrap_or_else(|| fail(2, "cdj-scan: refresh: an empty part"));
    let root = PathBuf::from(root);
    let ign = ignores_abs();
    let rules = rules_env(&ign, &root);
    walk_store(&root, &q, word.as_bytes(), &rules, now_s(), &walk::Opts { threads: 0, quiet: true, verbose: false });
    std::process::exit(0);
}

/// `cdj -a`: every match, newest first, as ` n  YYYY-MM-DD HH:MM  path` (n for `cdj -N`). `found` is sorted.
fn list_found(found: Vec<(SystemTime, Vec<u8>)>) -> ! {
    out_lines(found.into_iter().enumerate().map(|(n, (t, p))| {
        let mut o =
            format!("{:2}  {}", n + 1, local_hm(t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))).into_bytes();
        o.extend_from_slice(b"  ");
        o.extend(show(&p));
        o
    }));
    std::process::exit(0);
}

/// A path for the terminal: control characters (ESC sequences in a hostile name) shown as bash's `$'…'` quoting.
pub fn show(p: &[u8]) -> Vec<u8> {
    if !p.iter().any(|&c| c < 0x20 || c == 0x7f) {
        return p.to_vec();
    }
    let mut o = b"$'".to_vec();
    for &c in p {
        match c {
            0x07 => o.extend_from_slice(b"\\a"),
            0x08 => o.extend_from_slice(b"\\b"),
            0x1b => o.extend_from_slice(b"\\E"),
            0x0c => o.extend_from_slice(b"\\f"),
            b'\n' => o.extend_from_slice(b"\\n"),
            b'\r' => o.extend_from_slice(b"\\r"),
            b'\t' => o.extend_from_slice(b"\\t"),
            0x0b => o.extend_from_slice(b"\\v"),
            b'\\' => o.extend_from_slice(b"\\\\"),
            b'\'' => o.extend_from_slice(b"\\'"),
            c if c < 0x20 || c == 0x7f => o.extend_from_slice(format!("\\{c:03o}").as_bytes()),
            c => o.push(c),
        }
    }
    o.push(b'\'');
    o
}

fn out_lines(ls: impl IntoIterator<Item = Vec<u8>>) {
    let mut o = std::io::BufWriter::new(std::io::stdout().lock());
    for l in ls {
        let _ = o.write_all(&l).and_then(|_| o.write_all(b"\n"));
    }
}

/// `cdj -l [substr]`
pub fn list(sub: Option<OsString>) -> ! {
    let c = lines(&cache_file());
    if c.is_empty() {
        fail(1, "cdj: cache empty");
    }
    let sub = sub.map(|s| s.into_vec()).unwrap_or_default();
    out_lines(c.iter().filter(|p| sub.is_empty() || p.windows(sub.len()).any(|w| w == sub.as_slice())).map(|p| {
        let mut s = show(p);
        if !os(p).is_dir() {
            s.extend_from_slice(b"  [missing]");
        }
        s
    }));
    std::process::exit(0);
}

const HIST_DEFAULT: usize = 20;

/// The n of `cdj -H [n]`: a positive whole number, else the default with a warning that says what to type instead.
fn hist_count(arg: Option<&OsStr>) -> usize {
    let Some(a) = arg else { return HIST_DEFAULT };
    match a.to_str().and_then(|s| s.parse::<usize>().ok()) {
        Some(n) if n > 0 => n,
        _ => {
            let shown = String::from_utf8_lossy(&show(a.as_bytes())).into_owned(); // escaped, like every path (S5)
            eprintln!(
                "cdj: -H takes a count: '{shown}' is not a positive number; showing the last {HIST_DEFAULT} \
                 (e.g. cdj -H 50)"
            );
            HIST_DEFAULT
        }
    }
}

/// `cdj -H [n]` raw: `<mark>\t<epoch s>\t<path shown>`; the glue formats the local time.
pub fn hist(n: Option<OsString>) -> ! {
    let h = lines(&hist_file());
    if h.is_empty() {
        fail(1, "cdj: no history");
    }
    let n = hist_count(n.as_deref());
    if n < h.len() {
        // stderr: `cdj -H | grep` stays clean; the glue prints the list after this, so it reads as a header
        eprintln!("cdj: the last {n} of {} history entries (cdj -H <n>: the last n)", h.len());
    }
    let cur = env("CDJ_TS").map(|c| c.into_vec());
    out_lines(h[h.len() - n.min(h.len())..].iter().map(|l| {
        let (ts, p) = split_tab(l);
        let mark = if cur.as_deref() == Some(ts) { b'>' } else { b' ' };
        // a number, formatted: the field goes to the terminal, and a line of the file may not be ours (S5)
        let mut o = format!("{} {}  ", mark as char, local_hm((ts_num(ts) / 1_000_000) as u64)).into_bytes();
        o.extend(show(p));
        o
    }));
    std::process::exit(0);
}

/// fzf candidates: history newest first, then the cache; existing directories only, each once.
pub fn pick() -> ! {
    let mut seen = HashSet::new();
    let h = lines(&hist_file());
    let hist = h.iter().rev().map(|l| split_tab(l).1.to_vec());
    let all: Vec<Vec<u8>> =
        hist.chain(lines(&cache_file())).filter(|p| seen.insert(p.clone()) && os(p).is_dir()).collect();
    out_lines(all);
    std::process::exit(0);
}

/// `complete <words after cdj, the last being the word under the cursor>`: names, one per line; exit 3 asks the
/// glue to complete directory paths instead (the first positional word looks like a path: it may be <from>).
pub fn complete(words: Vec<OsString>) -> ! {
    let (cur, before) = match words.split_last() {
        Some((c, b)) => (c.as_bytes().to_vec(), b),
        None => (Vec::new(), &[][..]),
    };
    if let Some(pre) = cur.strip_prefix(b"^") {
        // `^si<TAB>`: the names above here that start so, nearest first
        let m = Matcher::prefix(pre.to_vec());
        let mut seen = HashSet::new();
        let up = pwd();
        out_lines(
            up.ancestors()
                .skip(1)
                .filter_map(|a| a.file_name())
                .map(|n| n.as_bytes())
                .filter(|n| m.is_match(n))
                .filter(|n| seen.insert(n.to_vec()))
                .map(|n| [b"^", n].concat()),
        );
        std::process::exit(0);
    }
    if cur.first() == Some(&b'-') {
        out_lines(OPTIONS.iter().filter(|o| o.as_bytes().starts_with(&cur)).map(|o| o.as_bytes().to_vec()));
        std::process::exit(0);
    }
    let mut root = default_root();
    let mut pos = 0;
    let mut from = None;
    for w in before {
        match w.as_bytes() {
            b"-g" => root = git_root().unwrap_or_else(pwd),
            b if b.first() == Some(&b'-') => {}
            _ => {
                pos += 1;
                from = Some(w.clone());
            }
        }
    }
    if pos == 0 && matches!(cur.first(), Some(b'/' | b'.' | b'~')) {
        std::process::exit(3);
    }
    if let Some(f) = from {
        let b = f.as_bytes();
        let f = if b == b"~" || b.starts_with(b"~/") {
            let mut h = home().into_os_string().into_vec();
            h.extend_from_slice(&b[1..]);
            OsString::from_vec(h)
        } else {
            f
        };
        root = PathBuf::from(f);
    }
    let Some(root) = dir_arg(root.as_os_str()) else { std::process::exit(0) };
    let mut seen = HashSet::new();
    let names: Vec<Vec<u8>> = if cur.is_empty() {
        let c = lines(&cache_file());
        let mut pre = root.as_os_str().as_bytes().to_vec();
        if pre.last() != Some(&b'/') {
            pre.push(b'/');
        }
        c.iter()
            .filter(|l| l.starts_with(&pre))
            .map(|l| basename(l).to_vec())
            .filter(|n| seen.insert(n.clone()))
            .collect()
    } else {
        let ign = ignores_abs();
        let r = rules_env(&ign, &root);
        // `a/b/wo<TAB>`: the last part is completed, below the others, and the word keeps them (`a/b/word`)
        let cut = cur.iter().rposition(|&c| c == b'/').map_or(0, |i| i + 1);
        let (head, tail) = cur.split_at(cut);
        let up = if head.is_empty() {
            Some(Query { m: Matcher::prefix(Vec::new()), up: Vec::new() })
        } else {
            Query::new(&[head, b"x"].concat()) // the parts above; `x` stands in for the name
        };
        let Some(Query { up, .. }) = up else { std::process::exit(0) };
        // a pattern is completed as one that may go on (`*dmz` -> `*dmz*`); else names starting with the word
        let m =
            if walk::is_pattern(tail) { Matcher::glob([tail, b"*"].concat()) } else { Matcher::prefix(tail.to_vec()) };
        let q = Query { m, up };
        let hits = walk::walk(&root, &q.m, &r, &walk::Opts { threads: 0, quiet: true, verbose: false });
        hits.iter()
            .map(|(_, p)| p.as_os_str().as_bytes())
            .filter(|p| q.up_ok(&root, p))
            .map(|p| [head, basename(p)].concat())
            .filter(|n| seen.insert(n.clone()))
            .take(200)
            .collect()
    };
    out_lines(names);
    std::process::exit(0);
}

pub fn print_ignores() -> ! {
    out_lines(ignores());
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("cdj-core-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        t
    }

    #[test]
    fn cache_cap_and_order() {
        let t = tmp("cache");
        let c = t.join("dirs");
        let old: Vec<Vec<u8>> = (1..=5100).map(|i| format!("/old/{i}").into_bytes()).collect();
        std::fs::write(&c, join_lines(old.iter().map(|l| l.as_slice()))).unwrap();
        cache_add(&c, &[b"/new".to_vec(), b"/old/7".to_vec()]);
        let l = lines(&c);
        assert_eq!((l.len(), &l[0][..], &l[1][..]), (CACHE_MAX, &b"/new"[..], &b"/old/7"[..]));
        assert_eq!(l.iter().filter(|x| x.as_slice() == b"/old/7").count(), 1);
        assert_eq!(std::fs::metadata(&c).unwrap().mode() & 0o777, 0o600);
        cache_del(&c, &[b"/new".to_vec()]);
        assert_eq!(lines(&c)[0], b"/old/7");
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn hist_dedup_trim_private() {
        let t = tmp("hist");
        let h = t.join("sub/hist");
        hist_add(&h, b"/a");
        hist_add(&h, b"/a"); // consecutive duplicate
        assert_eq!(lines(&h).len(), 1);
        assert_eq!(std::fs::metadata(&h).unwrap().mode() & 0o777, 0o600);
        let fill: Vec<Vec<u8>> = (1..HIST_MAX).map(|i| format!("{i}\t/h/{i}").into_bytes()).collect();
        std::fs::write(&h, join_lines(fill.iter().map(|l| l.as_slice()))).unwrap();
        hist_add(&h, b"/a");
        assert_eq!(lines(&h).len(), HIST_MAX); // at the cap: kept
        hist_add(&h, b"/b");
        let l = lines(&h);
        assert_eq!((l.len(), split_tab(l.last().unwrap()).1), (HIST_KEEP, &b"/b"[..]));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn git_top_through_symlink() {
        let t = tmp("gitlink");
        std::fs::create_dir_all(t.join("real/repo/sub")).unwrap();
        std::os::unix::fs::symlink(t.join("real"), t.join("link")).unwrap();
        let top = std::fs::canonicalize(t.join("real/repo")).unwrap(); // what git prints
        assert_eq!(logical_ancestor(&t.join("link/repo/sub"), &top), t.join("link/repo"));
        // cwd reached through a link into the repo: no ancestor is the top level, the physical path stays
        std::os::unix::fs::symlink(t.join("real/repo/sub"), t.join("sublink")).unwrap();
        assert_eq!(logical_ancestor(&t.join("sublink"), &top), top);
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn logical_paths() {
        let b = Path::new("/home/u/x");
        assert_eq!(normalize(b, Path::new("..")), Path::new("/home/u"));
        assert_eq!(normalize(b, Path::new("a/./b/")), Path::new("/home/u/x/a/b"));
        assert_eq!(normalize(b, Path::new("/../..")), Path::new("/"));
    }

    #[test]
    fn cached_below_root() {
        let c = vec![b"/r/a/folder.1".to_vec(), b"/r/folderly".to_vec(), b"/rx/folder".to_vec(), b"/folder".to_vec()];
        let m = Query::new(b"folder").unwrap();
        assert_eq!(cached_below(&c, Path::new("/r"), &m), vec![b"/r/a/folder.1".to_vec()]);
        assert_eq!(cached_below(&c, Path::new("/"), &m).len(), 3); // root "/" is a prefix of everything
    }

    #[test]
    fn query_parts() {
        let q = |w: &str, root: &str, p: &str| Query::new(w.as_bytes()).unwrap().matches(Path::new(root), p.as_bytes());
        assert!(q("code27/*dmz*", "/h", "/h/code27/lab-dmz-config") && q("code27/*dmz*", "/h", "/h/code27/x/y/dmz.1"));
        assert!(!q("code27/*dmz*", "/h", "/h/code26/lab-dmz-config") && !q("code27/x", "/h/code27", "/h/code27/x"));
        assert!(q("a/b/src", "/", "/a/x/b/src") && !q("b/a/src", "/", "/a/x/b/src")); // in order
        assert!(q("app/src", "/h", "/h/App.2/src") && q("c?de*/src", "/h", "/h/code27/src")); // smart case, patterns
        assert!(!q("src/src", "/h", "/h/src") && q("src/src", "/h", "/h/src/src")); // a part is an ancestor
        for bad in ["a//b", "/a", "a/", ""] {
            assert!(Query::new(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn walk_records() {
        let t = tmp("walks");
        let f = t.join("walks");
        for i in 0..WALKS_MAX + 5 {
            walk_record(&f, Path::new(&format!("/r{i}")), b"x", i as u64);
        }
        walk_record(&f, Path::new("/r\tt"), b"x", 10_000); // tab in the root: fine, the root is last
        walk_record(&f, Path::new("/r\tt"), b"x", 20_000); // same (name, root): replaces, newest first
        walk_record(&f, Path::new("/r"), b"a\tb", 1); // tab in the name: not recorded
        let l = lines(&f);
        assert_eq!((l.len(), &l[0][..]), (WALKS_MAX, &b"20000\tx\t/r\tt"[..]));
        assert_eq!(std::fs::metadata(&f).unwrap().mode() & 0o777, 0o600);
        let (now, day) = (100_000, Some(86_400));
        let recs = vec![b"90000\tsrc\t/h".to_vec(), b"99000\tsrc\t/h/a/b".to_vec(), b"1\tlib\t/".to_vec()];
        let c = |root: &str, name: &[u8], ttl| covered_since(&recs, Path::new(root), name, now, ttl);
        assert_eq!(c("/h", b"src", day), Some(90_000));
        assert_eq!(c("/h/a/b/c", b"src", day), Some(99_000)); // newest covering record
        assert_eq!(c("/hx", b"src", day), None); // a sibling root, not below /h
        assert_eq!(c("/h", b"lib", day), None); // expired
        assert_eq!(c("/h", b"lib", None), Some(1)); // CDJ_TTL=0: never expires
        assert_eq!(c("/h", b"doc", None), None);
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn dates_and_choices() {
        assert_eq!(ymd_hm(0), "1970-01-01 00:00");
        assert_eq!(ymd_hm(1_766_102_400 + 3_660), "2025-12-19 01:01");
        assert_eq!(ymd_hm(951_782_400), "2000-02-29 00:00"); // a leap day
        let f = |p: &str| (SystemTime::UNIX_EPOCH, p.as_bytes().to_vec());
        let found = vec![f("/a/x.2"), f("/b/x.1")];
        let at = |p: &str| Here::new(Path::new(p));
        assert_eq!(pick_newest(&found, &at("/a/x.2")), b"/b/x.1"); // here is the newest: the next one
        assert_eq!(pick_newest(&found, &at("/a/x.2/sub")), b"/a/x.2"); // below it: up to it
        assert_eq!(pick_newest(&found[..1], &at("/a/x.2")), b"/a/x.2"); // the only match: stay

        // here through a symlink (proj -> code): the walk names it code/x.2, still here
        let t = tmp("here");
        std::fs::create_dir_all(t.join("code/x.2")).unwrap();
        std::fs::create_dir_all(t.join("code/x.1")).unwrap();
        std::os::unix::fs::symlink(t.join("code"), t.join("proj")).unwrap();
        let g = |p: &str| (SystemTime::UNIX_EPOCH, t.join(p).as_os_str().as_bytes().to_vec());
        let found = vec![g("code/x.2"), g("code/x.1")];
        assert_eq!(pick_newest(&found, &Here::new(&t.join("proj/x.2"))), found[1].1);
        assert!(!Here::new(&t.join("proj/x.2")).is(&found[1].1));
        std::fs::remove_dir_all(&t).unwrap();
        let h = Path::new("/h/code27/site/src/app");
        assert_eq!(ancestor(h, b"site"), Some(PathBuf::from("/h/code27/site")));
        assert_eq!(ancestor(h, b"code*"), Some(PathBuf::from("/h/code27")));
        assert_eq!(
            (ancestor(h, b""), ancestor(h, b"app"), ancestor(Path::new("/"), b"")),
            (Some(PathBuf::from("/h/code27/site/src")), None, None)
        );
    }

    #[test]
    fn command_name() {
        let g = "function cdj { _cdj go; }\nalias cdj='set -f; cdj'\ncomplete -F _cdj_complete cdj\n. \"$_CDJ_DIR/cdj.bash\"\n\"$_CDJ_DIR/cdj-scan\" # cdj: x\n";
        assert_eq!(
            rename_cmd(g, "j"),
            "function j { _cdj go; }\nalias j='set -f; j'\ncomplete -F _cdj_complete j\n. \"$_CDJ_DIR/cdj.bash\"\n\"$_CDJ_DIR/cdj-scan\" # j: x\n"
        );
        assert!(
            valid_cmd("j")
                && valid_cmd("go_2")
                && !valid_cmd("2j")
                && !valid_cmd("a-b")
                && !valid_cmd("")
                && !valid_cmd("a;b")
        );
        for g in [GLUE_BASH, GLUE_ZSH, GLUE_FISH] {
            assert!(!rename_cmd(g, "jj").contains("cdj ") || rename_cmd(g, "jj").contains("cdj-scan"));
            // smoke
        }
    }

    #[test]
    fn ttl_units() {
        assert_eq!(parse_ttl(None), Some(3600));
        assert_eq!(parse_ttl(Some("24")), Some(86_400)); // a bare number: hours, as before
        assert_eq!(
            (parse_ttl(Some("30m")), parse_ttl(Some(" 2h ")), parse_ttl(Some("7d"))),
            (Some(1800), Some(7200), Some(604_800))
        );
        assert_eq!((parse_ttl(Some("0")), parse_ttl(Some("0m"))), (None, None));
        for bad in ["", "x", "1.5h", "-1", "5s"] {
            assert_eq!(parse_ttl(Some(bad)), Some(3600), "{bad}");
        }
    }

    #[test]
    fn hist_count_takes_positive_numbers_only() {
        assert_eq!(hist_count(None), HIST_DEFAULT);
        assert_eq!(hist_count(Some(OsStr::new("5"))), 5);
        for bad in ["Drop Box", "0", "-3", "1.5", ""] {
            assert_eq!(hist_count(Some(OsStr::new(bad))), HIST_DEFAULT, "{bad}");
        }
    }

    #[test]
    fn shown_quoted() {
        assert_eq!(show(b"/a b"), b"/a b");
        assert_eq!(show(b"/e.\x1b]0;x\x07"), b"$'/e.\\E]0;x\\a'");
        assert_eq!(show(b"/q'\x01"), b"$'/q\\'\\001'");
    }

    #[test]
    fn primary_group_not_trusted() {
        assert_eq!(trusted_groups(&[100, 27, 1001, 100], &[100, 100]), vec![27, 1001]); // getgroups may list it
        assert_eq!(trusted_groups(&[1000], &[1000, 50]), Vec::<u32>::new());
        let me = [unsafe { getgid() }, unsafe { getegid() }];
        assert!(!my_groups().iter().any(|g| me.contains(g)));
    }

    #[test]
    fn switches() {
        // env() already maps "" to None
        assert!(!on(None));
        assert!(!on(Some("0".into())));
        assert!(on(Some("1".into())) && on(Some("yes".into())) && on(Some("00".into())));
    }
}
