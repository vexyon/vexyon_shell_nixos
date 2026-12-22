//! vexyon-fm-xfer — copy and move files SAYING HOW FAR IT IS.
//!
//!     copy [--keep-both] [--copy-word WORD] DEST SOURCE…
//!     move [--keep-both] [--copy-word WORD] DEST SOURCE…
//!
//!     --keep-both   when the name exists in DEST, copy/move under a new name
//!                   ("photo (copy).jpg") instead of skipping it
//!     --copy-word   the word in that name, already translated
//!
//! Why not cp/mv: they report nothing, and external disks, SFTP (mounted with
//! sshfs) and copies between file systems are all the same slow path here.
//! Why not `gio copy --progress`: measured, it OVERWRITES the target without
//! asking, and its progress is translated text with no total.
//!
//! PROTOCOL (lines on stdout, read as they come)
//!     @@TOTAL <bytes> <files>
//!     @@FILE  <n> <of> <name>
//!     @@PROG  <done> <total>        bytes of the WHOLE operation
//!     @@SKIP  <name>                it already existed: NOT touched
//!     @@CONFLICT <source path>      a top-level item skipped because of that
//!                                   (the file manager offers "Keep both")
//!     @@ERR   <name> <reason>       that item failed; the rest goes on
//!     @@DONE  <copied> <skipped> <failed>

use crate::util::*;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

const CHUNK: usize = 1 << 20;
const TICK: u64 = 4 << 20;

/// The window is gone (its end of the pipe closed): stop, leaving no
/// half-written file behind.
struct Gone;

enum Fail {
    Io(io::Error),
    Gone,
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Fail {
        Fail::Io(e)
    }
}

impl From<Gone> for Fail {
    fn from(_: Gone) -> Fail {
        Fail::Gone
    }
}

/// One protocol line. Tabs and newlines in a file name would shift the columns.
fn emit(key: &str, fields: &[&str]) -> Result<(), Gone> {
    let mut l = String::from(key);
    for f in fields {
        l.push('\t');
        l.push_str(&clean(f));
    }
    l.push('\n');
    put(&l).map_err(|_| Gone)
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn real_dir(s: &str) -> bool {
    is_dir(s) && !is_link(s)
}

/// ("photo", ".jpg"). Folders and dot files without another dot have no
/// extension; .tar.gz counts as one.
fn split_name(name: &str, dir: bool) -> (&str, &str) {
    if dir {
        return (name, "");
    }
    let low = name.to_ascii_lowercase();
    for ext in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if low.ends_with(ext) && name.len() > ext.len() {
            return name.split_at(name.len() - ext.len());
        }
    }
    let lead = name.len() - name.trim_start_matches('.').len();
    match name.rfind('.') {
        Some(i) if i >= lead && i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// First free name: "photo (copy).jpg", "photo (copy 2).jpg"… A name that was
/// already a copy keeps counting instead of nesting suffixes.
fn free_name(dest: &str, name: &str, dir: bool, word: &str) -> String {
    let (mut stem, ext) = split_name(name, dir);
    if let Some((base, tag)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        let n = tag.strip_prefix(word);
        let counted = |r: &str| r.strip_prefix(' ').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        if n.is_some_and(|r| r.is_empty() || counted(r)) {
            stem = base;
        }
    }
    (1u32..)
        .map(|n| if n == 1 { format!("{stem} ({word}){ext}") } else { format!("{stem} ({word} {n}){ext}") })
        .find(|c| !lexists(&join(dest, c)))
        .unwrap_or_default()
}

struct Job {
    src: String,
    dst: String,
    dir: bool,
}

/// Everything to copy, folders before what is in them, and the bytes.
/// Symbolic links are NOT followed: they are made again as links. Following
/// them could bring half the disk (or a loop) into the copy.
fn scan(items: &[(String, String)], dest: &str) -> (Vec<Job>, u64) {
    fn walk(src: &str, dst: &str, jobs: &mut Vec<Job>, total: &mut u64) {
        let mut names = listdir(src);
        names.sort();
        let (dirs, files): (Vec<_>, Vec<_>) = names.into_iter().partition(|n| real_dir(&join(src, n)));
        for n in &files {
            add_file(&join(src, n), &join(dst, n), jobs, total);
        }
        for n in &dirs {
            let (s, d) = (join(src, n), join(dst, n));
            jobs.push(Job { src: s.clone(), dst: d.clone(), dir: true });
            walk(&s, &d, jobs, total);
        }
    }
    fn add_file(src: &str, dst: &str, jobs: &mut Vec<Job>, total: &mut u64) {
        *total += size(src);
        jobs.push(Job { src: src.into(), dst: dst.into(), dir: false });
    }
    let (mut jobs, mut total) = (Vec::new(), 0);
    for (src, name) in items {
        let dst = join(dest, name);
        if real_dir(src) {
            jobs.push(Job { src: src.clone(), dst: dst.clone(), dir: true });
            walk(src, &dst, &mut jobs, &mut total);
        } else {
            add_file(src, &dst, &mut jobs, &mut total);
        }
    }
    (jobs, total)
}

fn size(s: &str) -> u64 {
    fs::symlink_metadata(p(s)).map_or(0, |m| m.len())
}

struct Progress {
    total: u64,
    done: u64,
    last: u64,
}

impl Progress {
    fn add(&mut self, n: u64) -> Result<(), Gone> {
        self.done += n;
        if self.done - self.last >= TICK { self.show() } else { Ok(()) }
    }
    fn show(&mut self) -> Result<(), Gone> {
        self.last = self.done;
        emit("@@PROG", &[&self.done.to_string(), &self.total.to_string()])
    }
}

/// Copy counting, and NEVER leave half a file under the good name: it is
/// written as `<dst>.vexyon-part-PID` and renamed at the end. The PID is
/// there because two transfers may be copying the same name to the same
/// folder, and one temporary file for both would mix them.
fn copy_file(src: &str, dst: &str, prog: &mut Progress) -> Result<(), Fail> {
    let (from, to) = (p(src), p(dst));
    if is_link(src) {
        std::os::unix::fs::symlink(fs::read_link(&from)?, &to)?;
        return Ok(prog.add(size(dst))?); // it counts in the total too
    }
    let tmp = p(&format!("{dst}.vexyon-part-{}", std::process::id()));
    let r = copy_into(&from, &tmp, &to, prog);
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

fn copy_into(from: &Path, tmp: &Path, to: &Path, prog: &mut Progress) -> Result<(), Fail> {
    // Before opening it: a named pipe would block here for ever, and a device
    // never ends.
    let meta = fs::metadata(from)?;
    if !meta.is_file() {
        return Err(io::Error::from_raw_os_error(libc::EINVAL).into());
    }
    let mut i = File::open(from)?;
    let mut o = File::create(tmp)?;
    let mut buf = vec![0u8; CHUNK];
    loop {
        match i.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                o.write_all(&buf[..n])?;
                prog.add(n as u64)?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    // Before calling it done: on a USB stick the bar would reach 100 % with
    // the data still in the kernel's cache, and the person unplugs it.
    o.sync_all()?;
    copy_xattrs(from, tmp);
    o.set_permissions(fs::Permissions::from_mode(meta.mode() & 0o7777)).or_else(ignore_perm)?;
    let times = fs::FileTimes::new().set_accessed(meta.accessed()?).set_modified(meta.modified()?);
    let _ = o.set_times(times);
    // Looked at again here: something may have appeared since the scan, and
    // rename overwrites.
    rename_new(tmp, to)?;
    Ok(())
}

/// FAT and some network mounts have no permissions to set.
fn ignore_perm(e: io::Error) -> io::Result<()> {
    match e.raw_os_error() {
        Some(libc::EPERM | libc::ENOTSUP | libc::ENOSYS) => Ok(()),
        _ => Err(e),
    }
}

/// Tags, comments, "downloaded from": best effort, like cp -p.
fn copy_xattrs(from: &Path, to: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = |x: &Path| std::ffi::CString::new(x.as_os_str().as_bytes());
    let (Ok(from), Ok(to)) = (c(from), c(to)) else { return };
    // SAFETY: every buffer is passed with its real length, and the names in
    // the list are NUL-terminated inside it.
    unsafe {
        let mut names = vec![0u8; 65536];
        let n = libc::listxattr(from.as_ptr(), names.as_mut_ptr().cast(), names.len());
        if n <= 0 {
            return;
        }
        for name in names[..n as usize].split(|b| *b == 0).filter(|x| x.starts_with(b"user.")) {
            let Ok(name) = std::ffi::CString::new(name) else { continue };
            let mut v = vec![0u8; 65536];
            let n = libc::getxattr(from.as_ptr(), name.as_ptr(), v.as_mut_ptr().cast(), v.len());
            if n >= 0 {
                libc::setxattr(to.as_ptr(), name.as_ptr(), v.as_ptr().cast(), n as usize, 0);
            }
        }
    }
}

/// Rename that never replaces: atomic where the kernel and the file system
/// allow it (RENAME_NOREPLACE), a check and a rename where they do not.
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |x: &Path| std::ffi::CString::new(x.as_os_str().as_bytes()).map_err(io::Error::other);
    let (a, b) = (c(from)?, c(to)?);
    // SAFETY: both are valid NUL-terminated paths.
    let r = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::Error::from_raw_os_error(libc::EEXIST));
            }
            fs::rename(from, to)
        }
        _ => Err(e),
    }
}

/// Is `dest` that folder, or inside it? With real paths: a link does not fool it.
fn inside(dest: &str, src: &str) -> bool {
    let (d, s) = (realpath(dest), realpath(src));
    d == s || d.starts_with(&format!("{}/", s.trim_end_matches('/')))
}

fn run(mv: bool, dest: &str, srcs: &[String], keep_both: bool, word: &str) -> Result<i32, Gone> {
    let (mut skipped, mut failed) = (0u32, 0u32);
    let here = realpath(dest);

    // ---- what goes where, at the top level ----
    let mut items: Vec<(String, String)> = Vec::new();
    for src in srcs {
        let src = src.trim_end_matches('/').to_string();
        let mut name = basename(&src).to_string();
        if name.is_empty() {
            continue;
        }
        let dir = real_dir(&src);
        // "@self": the file manager translates it (the rest are strerror)
        if dir && inside(dest, &src) {
            failed += 1;
            emit("@@ERR", &[&name, "@self"])?;
            continue;
        }
        let parent = if dirname(&src).is_empty() { "." } else { dirname(&src) };
        let same = realpath(parent) == here;
        if mv && same {
            continue; // it is already there
        }
        let mut dst = join(dest, &name);
        if lexists(&dst) {
            // Pasting into the SAME folder is duplicating: always a new name.
            if same || keep_both {
                name = free_name(dest, &name, dir, word);
                dst = join(dest, &name);
            } else if mv || !(is_dir(&dst) && dir) {
                // (copying a folder over a folder merges, overwriting nothing)
                skipped += 1;
                emit("@@SKIP", &[&name])?;
                emit("@@CONFLICT", &[&src])?;
                continue;
            }
        }
        let _ = dst;
        items.push((src, name));
    }

    // ---- moving INSIDE a file system is a rename: instant, nothing to
    //      measure. Only when the kernel says EXDEV is it copy and delete. ----
    let mut moved = 0u32;
    if mv {
        let mut rest = Vec::new();
        for (src, name) in items {
            match rename_new(&p(&src), &p(&join(dest, &name))) {
                Ok(()) => moved += 1,
                Err(e) if e.raw_os_error() == Some(libc::EXDEV) => rest.push((src, name)),
                Err(e) => {
                    failed += 1;
                    emit("@@ERR", &[&name, &strerror(&e)])?;
                }
            }
        }
        items = rest;
        if items.is_empty() {
            emit("@@TOTAL", &["0", &moved.to_string()])?;
            emit("@@DONE", &[&moved.to_string(), &skipped.to_string(), &failed.to_string()])?;
            return Ok((failed > 0) as i32);
        }
    }

    // ---- the copy ----
    let (jobs, total) = scan(&items, dest);
    let files = jobs.iter().filter(|j| !j.dir).count().to_string();
    emit("@@TOTAL", &[&total.to_string(), &files])?;
    let mut prog = Progress { total, done: 0, last: 0 };
    let (mut copied, mut cskip, mut cfail, mut n) = (0u32, 0u32, 0u32, 0u32);
    let mut made: Vec<&Job> = Vec::new();
    for j in &jobs {
        let name = basename(&j.dst);
        if j.dir {
            let new = !lexists(&j.dst);
            match fs::create_dir_all(p(&j.dst)) {
                Ok(()) if new => made.push(j),
                Ok(()) => {}
                Err(e) => {
                    cfail += 1;
                    emit("@@ERR", &[name, &strerror(&e)])?;
                }
            }
            continue;
        }
        n += 1;
        emit("@@FILE", &[&n.to_string(), &files, name])?;
        if lexists(&j.dst) {
            cskip += 1; // never overwritten
            emit("@@SKIP", &[name])?;
            prog.add(size(&j.src))?;
            continue;
        }
        match copy_file(&j.src, &j.dst, &mut prog) {
            Ok(()) => copied += 1,
            Err(Fail::Gone) => return Err(Gone),
            Err(Fail::Io(e)) => {
                cfail += 1;
                emit("@@ERR", &[name, &strerror(&e)])?;
            }
        }
        prog.show()?;
    }
    // A new folder gets the date and permissions of the original, once full.
    for j in made.iter().rev() {
        if let (Ok(m), Ok(d)) = (fs::metadata(p(&j.src)), File::open(p(&j.dst))) {
            let _ = d.set_permissions(fs::Permissions::from_mode(m.mode() & 0o7777));
            if let (Ok(a), Ok(t)) = (m.accessed(), m.modified()) {
                let _ = d.set_times(fs::FileTimes::new().set_accessed(a).set_modified(t));
            }
        }
    }
    // The origin is deleted only when ALL of it was copied: a duplicate is
    // better than a deletion that was not due.
    if mv && cfail == 0 && cskip == 0 {
        for (src, _) in &items {
            let r = if real_dir(src) { fs::remove_dir_all(p(src)) } else { fs::remove_file(p(src)) };
            if let Err(e) = r {
                emit("@@ERR", &[basename(src), &strerror(&e)])?;
            }
        }
    }
    emit("@@DONE", &[
        &(copied + moved).to_string(),
        &(skipped + cskip).to_string(),
        &(failed + cfail).to_string(),
    ])?;
    Ok((failed + cfail > 0) as i32)
}

fn usage(msg: &str) -> i32 {
    eprintln!("vexyon-fm-xfer: {msg}");
    2
}

pub fn main(args: Vec<String>) -> i32 {
    const USE: &str = "uso: vexyon-fm-xfer <copy|move> [--keep-both] [--copy-word P] <destino> <origen>…";
    let mv = match args.first().map(String::as_str) {
        Some("copy") => false,
        Some("move") => true,
        _ => return usage(USE),
    };
    let (mut keep, mut word, mut i) = (false, "copy".to_string(), 1);
    while let Some(a) = args.get(i).filter(|a| a.starts_with("--")) {
        match a.as_str() {
            "--keep-both" => keep = true,
            "--copy-word" if args.len() > i + 1 => {
                i += 1;
                let w = clean(&args[i]).trim().replace('/', "");
                if !w.is_empty() {
                    word = w;
                }
            }
            _ => return usage(&format!("opción desconocida: {a}")),
        }
        i += 1;
    }
    if args.len() < i + 2 {
        return usage(USE);
    }
    let dest = match args[i].trim_end_matches('/') {
        "" => "/",
        d => d,
    };
    if !is_dir(dest) {
        return usage(&format!("el destino no es una carpeta: {dest}"));
    }
    run(mv, dest, &args[i + 1..], keep, &word).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(split_name("a.tar.gz", false), ("a", ".tar.gz"));
        assert_eq!(split_name(".bashrc", false), (".bashrc", ""));
        assert_eq!(split_name("..x", false), ("..x", ""));
        assert_eq!(split_name("a.b.jpg", false), ("a.b", ".jpg"));
        assert_eq!(split_name("v1.2", true), ("v1.2", ""));
        let d = "/nonexistent";
        assert_eq!(free_name(d, "foto.jpg", false, "copia"), "foto (copia).jpg");
        assert_eq!(free_name(d, "foto (copia 3).jpg", false, "copia"), "foto (copia).jpg");
        assert_eq!(free_name(d, "foto (copiar).jpg", false, "copia"), "foto (copiar) (copia).jpg");
    }
}
