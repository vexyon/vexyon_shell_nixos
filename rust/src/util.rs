//! What every helper needs: paths, atomic writes, running programs.
//!
//! File names do not have to be valid UTF-8. Inside these programs text is
//! always a `String`; a byte that is not UTF-8 travels as a private-use
//! character (U+10FF00 + byte) and becomes that same byte again on the way
//! out (`dec` / `enc`), so a file with such a name can still be copied,
//! listed and bookmarked.

use serde_json::Value;
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const RAW: u32 = 0x10FF00;

/// Bytes -> text, keeping what is not UTF-8.
pub fn dec(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    let mut rest = b;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap());
                let n = e.error_len().unwrap_or(bad.len());
                for &x in &bad[..n] {
                    out.push(char::from_u32(RAW + x as u32).unwrap());
                }
                rest = &bad[n..];
            }
        }
    }
}

/// The inverse of `dec`.
pub fn enc(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut buf = [0u8; 4];
    for c in s.chars() {
        let u = c as u32;
        if (RAW + 0x80..=RAW + 0xFF).contains(&u) {
            out.push((u - RAW) as u8);
        } else {
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

/// Text -> something std::fs accepts.
pub fn p(s: &str) -> PathBuf {
    PathBuf::from(OsString::from_vec(enc(s)))
}

pub fn os(s: &str) -> OsString {
    OsString::from_vec(enc(s))
}

pub fn from_os(s: &OsStr) -> String {
    dec(s.as_bytes())
}

pub fn args() -> Vec<String> {
    std::env::args_os().map(|a| from_os(&a)).collect()
}

/// An environment variable, None when unset or empty.
pub fn env(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| from_os(&v)).filter(|v| !v.is_empty())
}

pub fn home() -> String {
    env("HOME").unwrap_or_else(|| passwd_field(true).unwrap_or_else(|| "/".into()))
}

/// home directory (true) or login name (false) of this user in passwd
pub fn passwd_field(dir: bool) -> Option<String> {
    // SAFETY: getpwuid returns a pointer to static storage or null; it is
    // copied before anything else can run (single-threaded use).
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return None;
        }
        let f = if dir { (*pw).pw_dir } else { (*pw).pw_name };
        if f.is_null() {
            return None;
        }
        Some(dec(std::ffi::CStr::from_ptr(f).to_bytes()))
    }
}

/// $VAR when it is an absolute path (the XDG rule), else the default.
pub fn xdg(var: &str, default: String) -> String {
    env(var).filter(|v| v.starts_with('/')).unwrap_or(default)
}

pub fn config_home() -> String {
    xdg("XDG_CONFIG_HOME", format!("{}/.config", home()))
}

pub fn data_home() -> String {
    xdg("XDG_DATA_HOME", format!("{}/.local/share", home()))
}

pub fn uid() -> u32 {
    // SAFETY: no arguments, cannot fail.
    unsafe { libc::getuid() }
}

/// "nixos" or "arch". Set when the crate is built (nix/package.nix);
/// $VEXYON_PLATFORM overrides it for tests.
pub fn nixos() -> bool {
    env("VEXYON_PLATFORM").as_deref().or(option_env!("VEXYON_PLATFORM")) == Some("nixos")
}

/// shell.json, in the place the shell keeps it on both platforms.
pub fn shell_json() -> String {
    format!("{}/.config/vexyon/shell.json", home())
}

pub fn read_json(path: &str) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p(path)).ok()?).ok()
}

/// `root.a.b` of a JSON value.
pub fn dig<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k)).filter(|v| !v.is_null())
}

pub fn dig_str(v: &Value, path: &[&str]) -> Option<String> {
    dig(v, path).and_then(Value::as_str).map(str::to_string)
}

// ---- paths -----------------------------------------------------------------

pub fn basename(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

pub fn dirname(s: &str) -> &str {
    match s.rfind('/') {
        None => "",
        Some(0) => "/",
        Some(i) => {
            let d = s[..i].trim_end_matches('/');
            if d.is_empty() { "/" } else { d }
        }
    }
}

pub fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_string()
    } else if a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// Lexical clean-up of a path: no "//", ".", or "..". Never touches the disk.
pub fn normpath(s: &str) -> String {
    let abs = s.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for part in s.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if !abs {
                    out.push("..");
                }
            }
            x => out.push(x),
        }
    }
    let j = out.join("/");
    match (abs, j.is_empty()) {
        (true, _) => format!("/{j}"),
        (false, true) => ".".into(),
        _ => j,
    }
}

/// Resolve links; parts that do not exist are kept as they are.
pub fn realpath(s: &str) -> String {
    let abs = if s.starts_with('/') {
        s.to_string()
    } else {
        join(&std::env::current_dir().map(|d| from_os(d.as_os_str())).unwrap_or_default(), s)
    };
    let mut tail: Vec<String> = Vec::new();
    let mut cur = abs;
    loop {
        if let Ok(r) = std::fs::canonicalize(p(&cur)) {
            let mut r = from_os(r.as_os_str());
            for t in tail.iter().rev() {
                r = join(&r, t);
            }
            return normpath(&r);
        }
        let trimmed = cur.trim_end_matches('/').to_string();
        if trimmed.is_empty() {
            return "/".into();
        }
        tail.push(basename(&trimmed).to_string());
        cur = dirname(&trimmed).to_string();
    }
}

pub fn is_dir(s: &str) -> bool {
    p(s).is_dir()
}

pub fn is_file(s: &str) -> bool {
    p(s).is_file()
}

pub fn exists(s: &str) -> bool {
    p(s).exists()
}

/// Something is there, a broken link included.
pub fn lexists(s: &str) -> bool {
    std::fs::symlink_metadata(p(s)).is_ok()
}

pub fn is_link(s: &str) -> bool {
    std::fs::symlink_metadata(p(s)).is_ok_and(|m| m.file_type().is_symlink())
}

pub fn writable(s: &str) -> bool {
    access(s, libc::W_OK)
}

fn access(s: &str, mode: i32) -> bool {
    let Ok(c) = std::ffi::CString::new(enc(s)) else { return false };
    // SAFETY: `c` is a valid NUL-terminated string for the whole call.
    unsafe { libc::access(c.as_ptr(), mode) == 0 }
}

pub fn read_text(s: &str) -> Option<String> {
    std::fs::read(p(s)).ok().map(|b| dec(&b))
}

/// First line-ish content of a small file (sysfs), without the newline.
pub fn read_trim(s: &str) -> Option<String> {
    read_text(s).map(|t| t.trim_end_matches('\n').to_string())
}

/// The names in a directory, unsorted; empty when it cannot be read.
pub fn listdir(s: &str) -> Vec<String> {
    std::fs::read_dir(p(s))
        .map(|d| d.flatten().map(|e| from_os(&e.file_name())).collect())
        .unwrap_or_default()
}

/// What the system says about an error, without Rust's "(os error N)".
pub fn strerror(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        // SAFETY: strerror returns a valid static string for any number.
        Some(n) => unsafe { dec(std::ffi::CStr::from_ptr(libc::strerror(n)).to_bytes()) },
        None => e.to_string(),
    }
}

/// Write a file whole or not at all: temporary file next to it, fsync, rename.
/// The mode of an existing file is kept.
pub fn write_atomic(path: &str, data: &[u8], mode: u32) -> std::io::Result<()> {
    let target = p(path);
    if let Some(d) = target.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mode = std::fs::metadata(&target).map(|m| m.mode() & 0o777).unwrap_or(mode);
    let tmp = p(&format!("{path}.vexyon-tmp-{}", std::process::id()));
    let res = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
        std::fs::rename(&tmp, &target)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// `write_atomic`, but only when the content differs. True if it was written.
pub fn write_if_changed(path: &str, content: &str) -> std::io::Result<bool> {
    if std::fs::read(p(path)).is_ok_and(|b| b == content.as_bytes()) {
        return Ok(false);
    }
    write_atomic(path, content.as_bytes(), 0o644)?;
    Ok(true)
}

/// A file that has to be rewritten in place (its directory is not ours to
/// create a temporary file in), fsynced.
pub fn write_in_place(path: &str, content: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(p(path))?;
    f.write_all(content)?;
    f.sync_all()
}

// ---- programs ----------------------------------------------------------------

/// The full path of a program on PATH.
pub fn which(name: &str) -> Option<String> {
    if name.contains('/') {
        return (is_file(name) && access(name, libc::X_OK)).then(|| name.to_string());
    }
    env("PATH")?
        .split(':')
        .filter(|d| !d.is_empty())
        .map(|d| join(d, name))
        .find(|c| is_file(c) && access(c, libc::X_OK))
}

pub fn cmd(prog: &str, args: &[&str]) -> Command {
    let mut c = Command::new(os(prog));
    c.args(args.iter().map(|a| os(a)));
    c
}

/// Run with no input and its output thrown away; None if it could not start.
pub fn quiet(prog: &str, args: &[&str]) -> Option<ExitStatus> {
    cmd(prog, args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
}

pub fn quiet_ok(prog: &str, args: &[&str]) -> bool {
    quiet(prog, args).is_some_and(|s| s.success())
}

/// Wait for a child at most `secs` seconds, then kill it. None = killed.
pub fn wait_timeout(child: &mut std::process::Child, secs: u64) -> Option<ExitStatus> {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut nap = 1;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Some(st),
            Ok(None) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(nap));
                nap = (nap * 2).min(20);
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Run and keep stdout (and stderr); None when it cannot start or takes more
/// than `secs` seconds.
pub fn capture(prog: &str, args: &[&str], secs: u64) -> Option<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let mut child = cmd(prog, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut so = child.stdout.take()?;
    let mut se = child.stderr.take()?;
    let a = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = so.read_to_end(&mut v);
        v
    });
    let b = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = se.read_to_end(&mut v);
        v
    });
    let st = wait_timeout(&mut child, secs)?;
    Some((st, a.join().unwrap_or_default(), b.join().unwrap_or_default()))
}

/// stdout of a program that succeeded, as text without the last newline.
pub fn output(prog: &str, args: &[&str], secs: u64) -> Option<String> {
    let (st, out, _) = capture(prog, args, secs)?;
    st.success().then(|| dec(&out).trim_end_matches('\n').to_string())
}

/// Run with `input` on stdin, output thrown away (`… | sudo tee FILE`).
pub fn feed(prog: &str, args: &[&str], input: &[u8]) -> bool {
    let Ok(mut c) = cmd(prog, args).stdin(Stdio::piped()).stdout(Stdio::null()).spawn() else {
        return false;
    };
    if let Some(mut i) = c.stdin.take() {
        if i.write_all(input).is_err() {
            let _ = c.wait();
            return false;
        }
    }
    c.wait().is_ok_and(|s| s.success())
}

/// Become another program. Only returns if that failed.
pub fn exec(prog: &str, args: &[&str]) -> i32 {
    use std::os::unix::process::CommandExt;
    let e = cmd(prog, args).exec();
    eprintln!("{prog}: {}", strerror(&e));
    127
}

/// Writing to a closed pipe ends the program quietly, as in the shell.
pub fn default_sigpipe() {
    // SAFETY: SIG_DFL is always a valid handler.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

/// Raw text to stdout, flushed at once: whoever reads a progress line has to
/// see it now, not when the program ends.
pub fn put(s: &str) -> std::io::Result<()> {
    let mut o = std::io::stdout().lock();
    o.write_all(&enc(s))?;
    o.flush()
}

/// strftime in local time.
pub fn now(fmt: &str) -> String {
    let c = std::ffi::CString::new(fmt).unwrap_or_default();
    let mut buf = [0u8; 128];
    // SAFETY: `tm` is written by localtime_r before strftime reads it, and
    // strftime never writes more than the size it is given.
    let n = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        libc::strftime(buf.as_mut_ptr().cast(), buf.len(), c.as_ptr(), &tm)
    };
    dec(&buf[..n])
}

/// An exclusive lock on a file, held until dropped.
pub struct Lock(std::fs::File);

impl Lock {
    pub fn take(path: &str, mode: u32) -> std::io::Result<Lock> {
        use std::os::fd::AsRawFd;
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(mode)
            .open(p(path))?;
        loop {
            // SAFETY: the descriptor belongs to `f`, which is alive.
            if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Lock(f));
            }
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }

    pub fn file(&self) -> &std::fs::File {
        &self.0
    }
}

pub fn chown(path: &Path, uid: u32, gid: u32) -> bool {
    std::os::unix::fs::chown(path, Some(uid), Some(gid)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_not_utf8_survive() {
        for raw in [&b"caf\xe9.txt"[..], b"\xff\xfe", "Imágenes".as_bytes(), b"a\xc3", b""] {
            assert_eq!(enc(&dec(raw)), raw);
        }
    }

    #[test]
    fn paths() {
        assert_eq!(normpath("/a//b/./c/../d/"), "/a/b/d");
        assert_eq!(normpath("/../x"), "/x");
        assert_eq!(normpath("a/../.."), "..");
        assert_eq!(normpath("//"), "/");
        assert_eq!(dirname("/a"), "/");
        assert_eq!(dirname("/a/b"), "/a");
        assert_eq!(dirname("a"), "");
        assert_eq!(basename("/a/b"), "b");
        assert_eq!(join("/", "x"), "/x");
    }
}
