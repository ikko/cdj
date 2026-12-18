//! The parallel tree walk and the rules it shares with cache validation (ignore globs, ownership, --xdev).
//!
//! Threads: one worker starts at once. If the walk is still running after 50 ms, /proc/stat is sampled over
//! that window: the idle cores (plus the one our worker occupies) become the worker count. A busy machine
//! gets few threads, an idle one all of them; without /proc/stat (macOS) all cores, on Apple Silicon the P-cores. Progress is shown on a TTY
//! as a transient line that is erased (`\r\x1b[K`), so the cursor ends where it began; `verbose` leaves a
//! one-line summary instead.

use std::collections::HashMap;
use std::io::{IsTerminal, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// The query, decomposed (see `nfd`) and, without capitals in it, case-folded (smart case, like fd and ripgrep:
/// `dmz` matches `DMZ`, `Dmz` only `Dmz`). Build with `name` (a lookup), `stem`, `prefix` or `glob`.
pub struct Matcher {
    kind: Kind,
    q: Vec<u8>,
    fold: bool,
}

enum Kind {
    Stem,   // `q` or `q.*`
    Prefix, // starts with `q`, at a letter boundary
    Glob,   // `*` / `?` pattern, whole name or the part before a dot (see `glob_stem`)
}

/// A lookup word with `*` or `?` is a pattern.
pub fn is_pattern(q: &[u8]) -> bool {
    q.iter().any(|&c| c == b'*' || c == b'?')
}

impl Matcher {
    fn new(kind: Kind, q: &[u8]) -> Self {
        let d = nfd(q);
        let fold = !has_upper(&d);
        let q = if fold { fold_case(&d).into_owned() } else { d.into_owned() };
        Matcher { kind, q, fold }
    }

    /// What `cdc <word>` looks for: a pattern if the word holds `*` or `?`, else a stem.
    pub fn name(q: Vec<u8>) -> Self {
        Self::new(if is_pattern(&q) { Kind::Glob } else { Kind::Stem }, &q)
    }

    pub fn stem(q: Vec<u8>) -> Self {
        Self::new(Kind::Stem, &q)
    }

    pub fn prefix(q: Vec<u8>) -> Self {
        Self::new(Kind::Prefix, &q)
    }

    pub fn glob(q: Vec<u8>) -> Self {
        Self::new(Kind::Glob, &q)
    }

    pub fn is_match(&self, n: &[u8]) -> bool {
        let d = nfd(n);
        let f = if self.fold { fold_case(&d) } else { std::borrow::Cow::Borrowed(&d[..]) };
        let (n, s) = (&f[..], &self.q[..]);
        match self.kind {
            Kind::Stem => n == s || (n.len() > s.len() && n.starts_with(s) && n[s.len()] == b'.'),
            // a prefix ends between letters, not between a letter and its accent (`a` is not a prefix of `á`)
            Kind::Prefix => n.starts_with(s) && !accent_at(&n[s.len()..]),
            Kind::Glob => glob_stem(s, n),
        }
    }
}

/// `s` starts with a combining accent (U+0300-U+036F): the rest of the letter before it.
fn accent_at(s: &[u8]) -> bool {
    matches!(s, [0xcc, 0x80..=0xbf, ..] | [0xcd, 0x80..=0xaf, ..])
}

fn has_upper(q: &[u8]) -> bool {
    match std::str::from_utf8(q) {
        Ok(t) => t.chars().any(char::is_uppercase),
        Err(_) => q.iter().any(u8::is_ascii_uppercase),
    }
}

/// Lower case for smart-case matching; borrowed when there is nothing to fold (the common, fast path).
fn fold_case(n: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    use std::borrow::Cow;
    if n.is_ascii() {
        return if n.iter().any(u8::is_ascii_uppercase) {
            Cow::Owned(n.to_ascii_lowercase())
        } else {
            Cow::Borrowed(n)
        };
    }
    match std::str::from_utf8(n) {
        Ok(t) => match t.to_lowercase() {
            l if l.as_bytes() == n => Cow::Borrowed(n),
            l => Cow::Owned(l.into_bytes()),
        },
        Err(_) => Cow::Owned(n.to_ascii_lowercase()), // not UTF-8: ASCII letters only
    }
}

/// A pattern names a directory like a stem does: the whole name matches, or the part before one of its dots
/// (`lab-*` finds `lab-dmz.2`, `l?b` finds `lab.1`), so a pattern and a plain word agree on `<name>.*`.
pub fn glob_stem(p: &[u8], n: &[u8]) -> bool {
    glob(p, n) || n.iter().enumerate().any(|(i, &c)| c == b'.' && glob(p, &n[..i]))
}

/// Names compared decomposed: a letter like á is stored precomposed (NFC: what a terminal sends, Linux, APFS for
/// most new names) or as a + combining accent (NFD: HFS+ and copies of it, some apps and archives); both forms
/// must match either query. Covers the precomposed Latin letters U+00C0-U+017F; everything else stays bytewise.
pub fn nfd(s: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    use std::borrow::Cow;
    if !s.iter().any(|b| (0xc3..=0xc5).contains(b)) {
        return Cow::Borrowed(s); // UTF-8 lead bytes of U+00C0-U+017F: none, nothing to decompose (the fast path)
    }
    let Ok(t) = std::str::from_utf8(s) else { return Cow::Borrowed(s) }; // not UTF-8: bytewise
    let mut o = String::with_capacity(s.len() + 8);
    for c in t.chars() {
        match crate::nfd::TABLE.binary_search_by_key(&c, |e| e.0) {
            Ok(i) => o.extend([crate::nfd::TABLE[i].1, crate::nfd::TABLE[i].2]),
            Err(_) => o.push(c),
        }
    }
    Cow::Owned(o.into_bytes())
}

/// Bytes of the letter at `s[i..]`: one UTF-8 character with the combining accents after it (so `?` is one
/// letter also in a decomposed name, and `a` never matches the `a` of `á`); a byte that is not UTF-8 is one letter.
fn letter(s: &[u8], i: usize) -> usize {
    let w = match s[i] {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    };
    let mut n = if i + w <= s.len() && s[i + 1..i + w].iter().all(|&c| c & 0xc0 == 0x80) { w } else { 1 };
    while accent_at(&s[i + n..]) {
        n += 2;
    }
    n
}

/// Glob match with `*` and `?` (like find -name for those two metacharacters), letter by letter: `?` is one
/// letter, not one byte. Linear in practice: one backtrack point (the last `*`).
pub fn glob(p: &[u8], s: &[u8]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let (mut star, mut mark) = (usize::MAX, 0);
    while si < s.len() {
        let sl = letter(s, si);
        if pi < p.len() && p[pi] == b'*' {
            star = pi;
            mark = si;
            pi += 1;
            continue;
        }
        if pi < p.len() {
            let pl = if p[pi] == b'?' { 1 } else { letter(p, pi) };
            if p[pi] == b'?' || p[pi..pi + pl] == s[si..si + sl] {
                pi += pl;
                si += sl;
                continue;
            }
        }
        if star == usize::MAX {
            return false;
        }
        pi = star + 1;
        mark += letter(s, mark);
        si = mark;
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// What the walk filters on; shared with cache validation so both always agree.
pub struct Rules<'a> {
    pub ign: &'a [Vec<u8>], // name globs, and path globs (absolute, `~/` already expanded: see `path_glob`)
    pub uid: Option<u32>,   // report only dirs owned by this uid or root
    pub gids: &'a [u32],    // with uid: a directory above a match may also belong to a member of one of these groups
    pub dev: Option<u64>,   // xdev: device of the root; children on another device are not descended into
}

/// --xdev: descend only into children on the root's device; unknown device (stat failed) is not entered.
pub fn descend(root_dev: Option<u64>, child_dev: Option<u64>) -> bool {
    root_dev.map_or(true, |d| child_dev == Some(d))
}

/// Ownership filter: foreign-owned dirs in shared trees must not win "newest" (SECURITY.md S1).
pub fn owner_ok(uid: Option<u32>, owner: u32) -> bool {
    uid.map_or(true, |u| owner == u || owner == 0)
}

/// Nobody else can rename or replace a component of `p` below `root`, so the path checked now is the directory the
/// shell enters a moment later (SECURITY.md S18). Who can: the owner of a directory, for what is in it; anyone, in
/// a directory writable by others without the sticky bit (with it, like /tmp: only an entry's owner). So every
/// directory between `root` and `p` (both excluded) is owned by `uid` or root, or its group is one of the user's
/// (`r.gids`: a shared project directory; the people one shares a group with are trusted), and none of them, nor
/// the root, is other-writable without sticky. The root's owner is the user's choice. `memo`: verdict per ancestor.
pub fn chain_ok(root: &Path, p: &Path, r: &Rules, memo: &mut HashMap<PathBuf, bool>) -> bool {
    let Some(u) = r.uid else { return true };
    let Some(a) = p.parent().filter(|a| a.starts_with(root)) else { return true };
    if let Some(&ok) = memo.get(a) {
        return ok;
    }
    let top = a == root;
    // the root may be a symlink the user came through (its own mode says nothing): judge what it points to
    let md = if top { std::fs::metadata(a) } else { std::fs::symlink_metadata(a) };
    let safe = md.is_ok_and(|m| {
        (top || owner_ok(Some(u), m.uid()) || r.gids.contains(&m.gid()))
            && (m.mode() & 0o002 == 0 || m.mode() & 0o1000 != 0)
    });
    let ok = safe && (top || chain_ok(root, a, r, memo));
    memo.insert(a.to_path_buf(), ok);
    ok
}

/// An ignore line holding a `/` is a path glob: an absolute directory (`~/` expanded beforehand) and a glob for
/// the names in it, `~/.*` -> (`/home/u`, `.*`). Only directories below the search root are ignored by one, so
/// `cdc ~/.config nvim` still searches the hidden directory it names. None: a name glob.
pub fn path_glob(g: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut g = g;
    while g.len() > 1 && g.ends_with(b"/") {
        g = &g[..g.len() - 1]; // `~/big/` is `~/big`
    }
    let i = g.iter().rposition(|&c| c == b'/')?;
    Some((if i == 0 { &b"/"[..] } else { &g[..i] }, &g[i + 1..]))
}

/// `~/x` -> `$HOME/x`, for the path globs of the ignore list (the shown list keeps the `~`).
pub fn expand_home(ign: &[Vec<u8>], home: &[u8]) -> Vec<Vec<u8>> {
    ign.iter().map(|g| g.strip_prefix(b"~/").map_or_else(|| g.clone(), |r| [home, b"/", r].concat())).collect()
}

/// A path below `root` is ignored when any of its components matches an ignore glob (as the walk never enters it),
/// or a path glob matches a directory on its way below `root`.
pub fn ignored(root: &Path, p: &Path, ign: &[Vec<u8>]) -> bool {
    let rel = p.strip_prefix(root).unwrap_or(p);
    rel.components().any(|c| ign.iter().any(|g| glob(g, c.as_os_str().as_bytes())))
        || ign.iter().filter_map(|g| path_glob(g)).any(|(d, n)| {
            let d = Path::new(std::ffi::OsStr::from_bytes(d));
            d.starts_with(root)
                && p.strip_prefix(d)
                    .ok()
                    .and_then(|r| r.components().next())
                    .is_some_and(|c| glob(n, c.as_os_str().as_bytes()))
        })
}

/// Second mount points of trees reachable elsewhere. macOS: the data volume is firmlinked into / (/Users,
/// /Applications, /Library, /private, ...), so a walk from / found every such dir twice, and on equal mtimes the
/// /System/Volumes/Data copy won (bytewise order). Not entered from above; still a valid root.
pub const ALIASES: &[&str] = if cfg!(target_os = "macos") { &["/System/Volumes/Data"] } else { &[] };

/// `p` is an alias (or below one) that `root` is not inside of.
pub fn aliased(root: &Path, p: &Path, aliases: &[&str]) -> bool {
    aliases.iter().any(|a| p.starts_with(a) && !root.starts_with(a))
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Valid(SystemTime), // the entry's own mtime
    Purge,             // dead, ignored or foreign-owned
    Skip,              // xdev: parent on another filesystem (the walk would not reach it; kept in the cache)
}

/// A cached path judged by the walk's rules. `is_dir` follows a symlink; owner and mtime are the entry's own (lstat).
pub fn verdict(root: &Path, p: &Path, r: &Rules) -> Verdict {
    if let Some(d) = r.dev {
        if p.parent().and_then(|q| std::fs::metadata(q).ok()).map(|m| m.dev()) != Some(d) {
            return Verdict::Skip;
        }
    }
    let dir = std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false);
    if !dir || ignored(root, p, r.ign) || aliased(root, p, ALIASES) {
        return Verdict::Purge;
    }
    match std::fs::symlink_metadata(p) {
        Ok(m) if owner_ok(r.uid, m.uid()) && chain_ok(root, p, r, &mut HashMap::new()) => {
            m.modified().map_or(Verdict::Purge, Verdict::Valid)
        }
        _ => Verdict::Purge,
    }
}

struct Queue {
    stack: Vec<PathBuf>,
    pending: usize, // directories queued or being read
}

struct Shared<'a> {
    q: Mutex<Queue>,
    cv: Condvar,
    hits: Mutex<Vec<(SystemTime, PathBuf)>>,
    visited: AtomicUsize,
    r: &'a Rules<'a>,
}

fn worker(sh: &Shared, m: &Matcher) {
    loop {
        let dir = {
            let mut q = sh.q.lock().unwrap();
            loop {
                if let Some(d) = q.stack.pop() {
                    break d;
                }
                if q.pending == 0 {
                    return;
                }
                q = sh.cv.wait(q).unwrap();
            }
        };
        let mut children = Vec::new();
        let mut local = Vec::new();
        // path globs whose directory is this one (`~/.*` while reading $HOME): a few byte compares per directory
        let here: Vec<&[u8]> =
            sh.r.ign
                .iter()
                .filter_map(|g| path_glob(g))
                .filter(|(d, _)| *d == dir.as_os_str().as_bytes())
                .map(|(_, n)| n)
                .collect();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                match e.file_type() {
                    Ok(ft) if ft.is_dir() => {} // symlinks are not followed, like find -type d
                    _ => continue,
                }
                let name = e.file_name();
                let nb = name.as_bytes();
                if nb.contains(&b'\n') || sh.r.ign.iter().any(|g| glob(g, nb)) || here.iter().any(|g| glob(g, nb)) {
                    continue; // a newline would split the path in the line-based cache (SECURITY.md S13)
                }
                let path = e.path();
                if ALIASES.iter().any(|a| path == Path::new(a)) {
                    continue; // only a child of the alias's parent can be the alias: the root is never below it
                }
                let hit = m.is_match(nb);
                let md = if hit || sh.r.dev.is_some() { e.metadata().ok() } else { None }; // stat only when needed
                if let (true, Some(md)) = (hit, &md) {
                    if let (true, Ok(t)) = (owner_ok(sh.r.uid, md.uid()), md.modified()) {
                        local.push((t, path.clone()));
                    }
                }
                if descend(sh.r.dev, md.map(|md| md.dev())) {
                    children.push(path);
                }
            }
        }
        sh.visited.fetch_add(1, Ordering::Relaxed);
        if !local.is_empty() {
            sh.hits.lock().unwrap().extend(local);
        }
        let mut q = sh.q.lock().unwrap();
        q.pending = q.pending + children.len() - 1;
        let wake = !children.is_empty() || q.pending == 0;
        q.stack.extend(children);
        if wake {
            sh.cv.notify_all();
        }
    }
}

/// (idle jiffies, total jiffies, host cpu count) from /proc/stat.
fn cpu_sample() -> Option<(u64, u64, usize)> {
    let s = std::fs::read_to_string("/proc/stat").ok()?;
    let mut lines = s.lines();
    let v: Vec<u64> = lines.next()?.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 5 {
        return None;
    }
    let n = s.lines().filter(|l| l.starts_with("cpu") && l[3..].starts_with(|c: char| c.is_ascii_digit())).count();
    Some((v[3] + v[4], v.iter().sum(), n.max(1)))
}

/// musl's allocator serialises threads (measured: 10 threads 1.97 s vs 2 threads 1.33 s, glibc 10 threads 0.21 s),
/// so musl builds (Alpine) cap the automatic choice; --threads still overrides. The best cap depends on the CPU
/// (measured: x86 and a Raspberry Pi gain from 2, a DGX Spark loses): 2 is the compromise.
const MAX_AUTO: usize = if cfg!(target_env = "musl") { 2 } else { usize::MAX };

/// Apple Silicon has performance and efficiency cores; with all of them the walk is slower than with the P-cores
/// alone (M2 4P+4E, `/` walk: 4 threads 4.8 s, 8 threads 5.3 s), so the automatic choice there stops at the
/// P-cores. One core kind (Intel Macs, Linux): no cap. --threads still overrides.
pub fn perf_cap(nperflevels: Option<i32>, pcores: Option<i32>) -> usize {
    match (nperflevels, pcores) {
        (Some(l), Some(p)) if l > 1 && p > 0 => p as usize,
        _ => usize::MAX,
    }
}

#[cfg(target_os = "macos")]
fn sysctl_i32(name: &std::ffi::CStr) -> Option<i32> {
    extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            old: *mut std::ffi::c_void,
            oldlen: *mut usize,
            new: *mut std::ffi::c_void,
            newlen: usize,
        ) -> i32; // libSystem, always linked
    }
    let (mut v, mut len) = (0i32, std::mem::size_of::<i32>());
    // SAFETY: a NUL-terminated name; the kernel writes at most `len` (4) bytes into `v` and sets `len`
    let rc = unsafe { sysctlbyname(name.as_ptr(), (&mut v as *mut i32).cast(), &mut len, std::ptr::null_mut(), 0) };
    (rc == 0 && len == std::mem::size_of::<i32>()).then_some(v)
}

/// (hw.nperflevels, hw.perflevel0.physicalcpu): Darwin only; elsewhere nothing, so no cap.
#[cfg(target_os = "macos")]
fn perf_levels() -> (Option<i32>, Option<i32>) {
    (sysctl_i32(c"hw.nperflevels"), sysctl_i32(c"hw.perflevel0.physicalcpu"))
}
#[cfg(not(target_os = "macos"))]
fn perf_levels() -> (Option<i32>, Option<i32>) {
    (None, None)
}

/// The cap on the automatic worker count: P-cores (Apple Silicon), musl's cap, else none.
#[allow(clippy::unnecessary_min_or_max)] // MAX_AUTO: a no-op off musl; clippy judges one target at a time
fn auto_cap() -> usize {
    let (levels, pcores) = perf_levels();
    perf_cap(levels, pcores).min(MAX_AUTO)
}

/// Worker count from the idle fraction of `nhost` cores; our own worker occupies one core, so it counts as free.
pub fn decide(idle_frac: f64, nhost: usize, ncpu: usize) -> usize {
    ((idle_frac * nhost as f64 + 1.0).round() as usize).clamp(1, ncpu.max(1))
}

pub struct Opts {
    pub threads: usize, // 0 = automatic
    pub quiet: bool,    // no progress line
    pub verbose: bool,  // one-line summary on stderr
}

/// All matching directories below `root`, newest mtime first, equal mtimes by bytewise path.
pub fn walk(root: &Path, m: &Matcher, r: &Rules, o: &Opts) -> Vec<(SystemTime, PathBuf)> {
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let sh = Shared {
        q: Mutex::new(Queue { stack: vec![root.to_path_buf()], pending: 1 }),
        cv: Condvar::new(),
        hits: Mutex::new(Vec::new()),
        visited: AtomicUsize::new(0),
        r,
    };
    let t0 = Instant::now();
    let s1 = cpu_sample();
    let show = !o.quiet && std::io::stderr().is_terminal();
    let (mut threads, mut idle_cores, mut shown) = (1usize, f64::NAN, false);

    std::thread::scope(|s| {
        s.spawn(|| worker(&sh, m));
        if o.threads > 0 {
            threads = o.threads;
            for _ in 1..o.threads {
                s.spawn(|| worker(&sh, m));
            }
            return;
        }
        let g = sh.q.lock().unwrap();
        let (g, _) = sh.cv.wait_timeout_while(g, Duration::from_millis(50), |q| q.pending > 0).unwrap();
        let running = g.pending > 0;
        drop(g);
        if !running {
            return;
        }
        if let (Some((i1, t1, _)), Some((i2, t2, nhost))) = (s1, cpu_sample()) {
            if t2 > t1 {
                let frac = i2.saturating_sub(i1) as f64 / (t2 - t1) as f64; // iowait (in idle) may step back
                idle_cores = frac * nhost as f64;
                threads = decide(frac, nhost, ncpu).min(auto_cap());
            }
        } else {
            threads = ncpu.min(auto_cap());
        }
        for _ in 1..threads {
            s.spawn(|| worker(&sh, m));
        }
        if show {
            eprint!("\rcdc: scanning with {threads}/{ncpu} threads (idle cores {idle_cores:.1})");
            let _ = std::io::stderr().flush();
            shown = true;
        }
    });
    if shown {
        eprint!("\r\x1b[K");
    }
    if o.verbose {
        let idle = if idle_cores.is_nan() { "n/a".to_string() } else { format!("{idle_cores:.1}") };
        eprintln!(
            "cdc-scan: {threads}/{ncpu} threads (idle cores {idle}), {} dirs, {:.2}s",
            sh.visited.load(Ordering::Relaxed),
            t0.elapsed().as_secs_f64()
        );
    }
    let mut hits = sh.hits.into_inner().unwrap();
    let mut memo = HashMap::new();
    hits.retain(|(_, p)| chain_ok(root, p, r, &mut memo));
    hits.sort_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.cmp(&y.1)));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob(b"*.egg-info", b"x.egg-info"));
        assert!(glob(b"backup_of_*", b"backup_of_code"));
        assert!(glob(b".git", b".git") && !glob(b".git", b".github"));
        assert!(glob(b"a?c", b"abc") && !glob(b"a?c", b"ac"));
        assert!(glob(b"a**", b"a") && glob(b"*", b"") && !glob(b"a", b""));
        assert!(glob(b"*", b".hidden") && glob(b"a*b*c", b"aXbYc") && !glob(b"a*b", b"abc"));
    }

    #[test]
    fn glob_is_letter_wise() {
        let (nfc, nfd_) = ("\u{e1}rv\u{ed}z".as_bytes(), "a\u{301}rvi\u{301}z".as_bytes()); // árvíz
        for n in [nfc, nfd_] {
            assert!(glob(b"?rv?z", n) && glob(b"*z", n) && !glob(b"??rv?z", n), "{n:?}");
        }
        assert!(!glob(b"a*", nfd_) && glob(b"a\xcc\x81*", nfd_)); // `a` is not the `a` of `á`
        assert!(glob(b"?", b"\xff") && glob(b"?.1", b"\xff.1")); // not UTF-8: a byte is a letter
        assert!(glob(b"*?", "\u{e1}".as_bytes()) && !glob(b"*??", "\u{e1}".as_bytes()));
    }

    #[test]
    fn patterns() {
        let m = |q: &str, n: &str| Matcher::name(q.as_bytes().to_vec()).is_match(n.as_bytes());
        assert!(m("*dmz*", "lab-dmz-config") && m("*dmz", "lab-dmz") && !m("*dmz", "lab-dmz-config"));
        assert!(m("lab-*", "lab-dmz.2") && m("l?b", "lab.1") && !m("l?b", "lab-1")); // a pattern is a stem too
        assert!(m("*", ".hidden") && m("árv?z", "a\u{301}rvi\u{301}z.1")); // query and name in either form
        assert!(!m("fo*", "bar") && is_pattern(b"a?") && !is_pattern(b"a.b"));
    }

    #[test]
    fn smart_case() {
        let m = |q: &str, n: &str| Matcher::name(q.as_bytes().to_vec()).is_match(n.as_bytes());
        assert!(m("dmz", "DMZ") && m("dmz", "Dmz.2") && m("*dmz*", "LAB-DMZ-x") && m("árvíz", "ÁRVÍZ"));
        assert!(m("Dmz", "Dmz") && !m("Dmz", "dmz") && !m("DMZ", "dmz")); // a capital: exact case
        assert!(m("\u{e1}rv\u{ed}z", "A\u{301}RVI\u{301}Z")); // decomposed capitals fold too
        assert!(
            Matcher::prefix(b"fo".to_vec()).is_match(b"Folder") && !Matcher::prefix(b"Fo".to_vec()).is_match(b"folder")
        );
        assert!(matches!(fold_case(b"plain.1"), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn stem_is_dot_bounded() {
        let m = Matcher::stem(b"folder".to_vec());
        assert!(m.is_match(b"folder") && m.is_match(b"folder.1") && !m.is_match(b"folderly") && !m.is_match(b"folde"));
    }

    #[test]
    fn nfc_nfd_alike() {
        let (nfc, nfd_) = ("\u{e1}rv\u{ed}z\u{151}".as_bytes(), "a\u{301}rvi\u{301}zo\u{30b}".as_bytes()); // árvíző
        assert_eq!(nfd(nfc), nfd_);
        for (q, n) in [(nfc, nfd_), (nfd_, nfc), (nfc, nfc), (nfd_, nfd_)] {
            let dotted = [n, b".1"].concat();
            assert!(Matcher::stem(q.to_vec()).is_match(n) && Matcher::stem(q.to_vec()).is_match(&dotted));
            assert!(Matcher::prefix(q[..3].to_vec()).is_match(n)); // `ár` / `a\u{301}`: whole letters
                                                                   // `á` / `a\u{301}`
        }
        assert!(Matcher::prefix("\u{e1}".as_bytes().to_vec()).is_match(nfd_)); // á, typed: the NFD name
        assert!(!Matcher::prefix(b"a".to_vec()).is_match(nfd_) && !Matcher::prefix(b"a".to_vec()).is_match(nfc));
        assert!(!Matcher::stem(b"arvizo".to_vec()).is_match(nfc)); // accents still count
        assert!(Matcher::stem(b"\xff\xc3".to_vec()).is_match(b"\xff\xc3.1")); // not UTF-8: bytewise
        assert!(matches!(nfd(b"plain.1"), std::borrow::Cow::Borrowed(_)));
        assert!(crate::nfd::TABLE.windows(2).all(|w| w[0].0 < w[1].0) && crate::nfd::TABLE.len() == 161);
        // sorted
    }

    #[test]
    fn owner_filter() {
        assert!(owner_ok(None, 1234)); // no filter
        assert!(owner_ok(Some(1000), 1000) && owner_ok(Some(1000), 0)); // self and root
        assert!(!owner_ok(Some(1000), 1001));
    }

    #[test]
    fn owner_chain() {
        let t = std::env::temp_dir().join(format!("cdc-chain-{}", std::process::id()));
        std::fs::create_dir_all(t.join("a/b/c")).unwrap();
        let me = std::fs::metadata(&t).unwrap().uid();
        fn rules(uid: Option<u32>, gids: &[u32]) -> Rules<'_> {
            Rules { ign: &[], uid, gids, dev: None }
        }
        let ok = |p: &str, uid| chain_ok(&t, &t.join(p), &rules(uid, &[]), &mut HashMap::new());
        assert!(ok("a/b/c", Some(me)) && ok("a/b/c", None));
        // seen by a uid that owns nothing here, a and b are foreign: only a child of the root has a clean chain
        let other = if me == 0 { None } else { Some(me + 1) };
        assert!(ok("a", other) && (other.is_none() || (!ok("a/b", other) && !ok("a/b/c", other))));
        // ... unless their group is one of ours (a shared project directory)
        let gid = std::fs::metadata(t.join("a")).unwrap().gid();
        let shared = |g: u32| chain_ok(&t, &t.join("a/b/c"), &rules(other, &[g]), &mut HashMap::new());
        assert!(shared(gid) && (other.is_none() || !shared(gid + 1)));
        // anyone can rename what is in a directory writable by others, unless it is sticky; the root counts too
        use std::os::unix::fs::PermissionsExt;
        let chmod = |p: &str, m| std::fs::set_permissions(t.join(p), std::fs::Permissions::from_mode(m)).unwrap();
        chmod("a/b", 0o777);
        assert!(!ok("a/b/c", Some(me)) && ok("a/b", Some(me)));
        chmod("a/b", 0o1777);
        assert!(ok("a/b/c", Some(me)));
        chmod("", 0o777);
        assert!(!ok("a", Some(me)) && ok("a", None));
        chmod("", 0o700);
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn xdev_descend() {
        assert!(descend(None, None) && descend(None, Some(7))); // no --xdev: always
        assert!(descend(Some(7), Some(7)) && !descend(Some(7), Some(8)) && !descend(Some(7), None));
    }

    #[test]
    fn ignored_components() {
        let ign = vec![b".git".to_vec(), b"*.egg-info".to_vec()];
        let r = Path::new("/r");
        assert!(ignored(r, Path::new("/r/a/.git/b"), &ign) && ignored(r, Path::new("/r/x.egg-info"), &ign));
        assert!(!ignored(r, Path::new("/r/a/.github"), &ign) && !ignored(r, Path::new("/r/a/b"), &[]));
    }

    #[test]
    fn path_globs() {
        assert_eq!(path_glob(b"/h/u/.*"), Some((&b"/h/u"[..], &b".*"[..])));
        assert_eq!(path_glob(b"/big/"), Some((&b"/"[..], &b"big"[..])));
        assert_eq!(path_glob(b".git"), None);
        let ign = expand_home(&[b"~/.*".to_vec(), b".git".to_vec(), b"/data/big".to_vec()], b"/h/u");
        assert_eq!(ign[0], b"/h/u/.*");
        let (p, i) = (Path::new, |root: &str, path: &str| ignored(Path::new(root), Path::new(path), &ign));
        assert!(i("/h/u", "/h/u/.config/nvim") && i("/", "/h/u/.local") && i("/h", "/h/u/.x/y")); // below the root
        assert!(!i("/h/u/.config", "/h/u/.config/nvim") && !i("/h/u", "/h/u/a/.config")); // named root; elsewhere
        assert!(i("/", "/data/big/x") && !i("/", "/data/bigger") && !ignored(p("/"), p("/h/u/.x"), &[]));
    }

    #[test]
    fn aliases() {
        let (a, p) = (&["/V/Data"][..], Path::new);
        assert!(aliased(p("/"), p("/V/Data"), a) && aliased(p("/V"), p("/V/Data/Users/x"), a)); // from above
        assert!(
            !aliased(p("/V/Data"), p("/V/Data/Users/x"), a) && !aliased(p("/V/Data/Users"), p("/V/Data/Users/x"), a)
        );
        assert!(!aliased(p("/"), p("/V/DataX"), a) && !aliased(p("/"), p("/Users/x"), a)); // components, not bytes
        assert!(!aliased(p("/"), p("/V/Data"), &[])); // other platforms: none
    }

    #[test]
    fn verdicts() {
        let t = std::env::temp_dir().join(format!("cdc-verdict-{}", std::process::id()));
        let (ok, ign, gone) = (t.join("ok"), t.join(".git/x"), t.join("gone"));
        std::fs::create_dir_all(&ok).unwrap();
        std::fs::create_dir_all(&ign).unwrap();
        let git = [b".git".to_vec()];
        let r = Rules { ign: &git, uid: None, gids: &[], dev: None };
        let mt = std::fs::symlink_metadata(&ok).unwrap().modified().unwrap();
        assert_eq!(verdict(&t, &ok, &r), Verdict::Valid(mt));
        assert_eq!(verdict(&t, &ign, &r), Verdict::Purge);
        assert_eq!(verdict(&t, &gone, &r), Verdict::Purge);
        let foreign = Rules { ign: &[], uid: Some(u32::MAX - 1), gids: &[], dev: None }; // owns nothing, not root
        assert_eq!(verdict(&t, &ok, &foreign), Verdict::Purge);
        let other_fs = Rules { ign: &[], uid: None, gids: &[], dev: Some(u64::MAX) };
        assert_eq!(verdict(&t, &ok, &other_fs), Verdict::Skip);
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn thread_decision() {
        assert_eq!(decide(1.0, 10, 10), 10); // idle machine: all cores
        assert_eq!(decide(0.0, 10, 10), 1); // saturated: ours only
        assert_eq!(decide(0.5, 10, 10), 6);
        assert_eq!(decide(1.0, 64, 10), 10); // never above what we may use
    }

    #[test]
    fn perf_cap_only_with_two_core_kinds() {
        assert_eq!(perf_cap(Some(2), Some(4)), 4); // Apple Silicon (M2 4P+4E): the P-cores
        assert_eq!(perf_cap(Some(1), Some(6)), usize::MAX); // Intel Mac: one kind, no cap
        assert_eq!(perf_cap(None, None), usize::MAX); // older macOS, Linux
        assert_eq!(perf_cap(Some(2), Some(0)), usize::MAX);
    }
}
