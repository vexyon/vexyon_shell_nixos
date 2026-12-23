//! The clipboard of this session, as far as FILES go: what it holds, and
//! putting some there. Text and images are SPICE's.
//!
//! Wayland through the data-control protocols (Hyprland, sway, Plasma,
//! COSMIC…); X11 otherwise. GNOME has no data-control, but it keeps Xwayland's
//! clipboard and its own the same.

use crate::{clip_wl, clip_x11};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum Seen {
    /// Somebody copied files.
    Files(Vec<PathBuf>),
    /// The clipboard holds something else, or nothing.
    Other,
}

pub(crate) enum Cmd {
    Set(Vec<PathBuf>),
    Clear,
}

/// Marks what this program put there, so it is not sent back.
pub(crate) const OURS: &str = "application/x-vexyon-link";
pub(crate) const URIS: &str = "text/uri-list";
/// GNOME Files, Nemo, Caja, Thunar.
pub(crate) const GNOME: &str = "x-special/gnome-copied-files";
pub(crate) const TYPES: [&str; 3] = [URIS, GNOME, OURS];

/// Where text is looked for. After files are put on the clipboard, SPICE's
/// agent may put their NAMES there as text: it sees the same copy. Files that
/// the text names are put back (`names_mine`).
pub(crate) const TEXTS: [&str; 4] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING"];

pub(crate) fn names_mine(text: &[u8], mine: &[PathBuf]) -> bool {
    let names: Vec<String> = mine.iter().filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned())).collect();
    crate::mentions(&String::from_utf8_lossy(&text[..text.len().min(8192)]), &names)
}

pub struct Clip {
    tx: Sender<Cmd>,
    wake: OwnedFd,
}

impl Clip {
    /// None: no clipboard this program knows how to use.
    pub fn start(seen: impl Fn(Seen) + Send + 'static) -> Option<Clip> {
        let (tx, rx) = channel();
        let mut p = [0; 2];
        if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return None;
        }
        let (r, wake) = unsafe { (OwnedFd::from_raw_fd(p[0]), OwnedFd::from_raw_fd(p[1])) };
        let me = Clip { tx, wake };
        if let Some(c) = clip_wl::connect() {
            std::thread::spawn(move || c.run(rx, r, seen));
            return Some(me);
        }
        let c = clip_x11::connect().ok()?;
        std::thread::spawn(move || {
            if let Err(e) = c.run(rx, r, seen) {
                eprintln!("vexyon: X11 clipboard: {e}");
            }
        });
        Some(me)
    }
    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
        unsafe { libc::write(self.wake.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
    }
    pub fn set(&self, files: Vec<PathBuf>) {
        self.send(Cmd::Set(files));
    }
    /// Takes away what `set` put there, if it is still there.
    pub fn clear(&self) {
        self.send(Cmd::Clear);
    }
}

/// Waits for either descriptor; empties the wake-up one.
pub(crate) fn wait(main: i32, wake: &OwnedFd) -> io::Result<()> {
    let mut f = [main, wake.as_raw_fd()].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
    if unsafe { libc::poll(f.as_mut_ptr(), 2, -1) } < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok(()) } else { Err(e) };
    }
    let mut b = [0u8; 64];
    while unsafe { libc::read(wake.as_raw_fd(), b.as_mut_ptr().cast(), 64) } > 0 {}
    if f[0].revents & (libc::POLLERR | libc::POLLHUP) != 0 {
        return Err(io::ErrorKind::NotConnected.into());
    }
    Ok(())
}

pub(crate) fn next(rx: &Receiver<Cmd>) -> Option<Cmd> {
    // only the last one matters
    rx.try_iter().last()
}

/// Everything a pipe brings; gives up on a program that never writes.
pub(crate) fn slurp(fd: OwnedFd) -> Vec<u8> {
    let end = Instant::now() + Duration::from_secs(3);
    let mut out = vec![];
    let mut b = [0u8; 16384];
    while out.len() < 8 << 20 {
        let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
        let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if left == 0 || unsafe { libc::poll(&mut p, 1, left) } <= 0 {
            break;
        }
        let n = unsafe { libc::read(fd.as_raw_fd(), b.as_mut_ptr().cast(), b.len()) };
        if n <= 0 {
            break;
        }
        out.extend(&b[..n as usize]);
    }
    out
}

pub(crate) fn pour(fd: OwnedFd, data: Vec<u8>) {
    // apart: the reader may be slow, or may be us
    std::thread::spawn(move || {
        let _ = std::fs::File::from(fd).write_all(&data);
    });
}

/// file:// addresses -> paths. Comments, other computers' and other schemes
/// are left out.
pub fn parse_uris(t: &str) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    t.split(['\n', '\r', '\0'])
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("file://")?;
            let path = &rest[rest.find('/')?..];
            let host = &rest[..rest.len() - path.len()];
            if !(host.is_empty() || host == "localhost") {
                return None;
            }
            let b = path.as_bytes();
            let (mut out, mut i) = (vec![], 0);
            while i < b.len() {
                let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())).flatten();
                out.push(hex.unwrap_or(b[i]));
                i += if hex.is_some() { 3 } else { 1 };
            }
            Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
        })
        .collect()
}

pub fn uri(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().iter().fold("file://".to_string(), |mut s, &c| {
        if c.is_ascii_alphanumeric() || b"/-_.~".contains(&c) { s.push(c as char) } else { s += &format!("%{c:02X}") }
        s
    })
}

pub(crate) fn content(files: &[PathBuf], kind: &str) -> Vec<u8> {
    let u: Vec<String> = files.iter().map(|f| uri(f)).collect();
    match kind {
        URIS => u.iter().map(|x| format!("{x}\r\n")).collect::<String>().into_bytes(),
        GNOME => format!("copy\n{}", u.join("\n")).into_bytes(),
        _ => b"1".to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_go_and_come_back() {
        let p = vec![PathBuf::from("/home/a/Foto d'estiu 100%.jpg"), PathBuf::from("/x/ñandú")];
        assert_eq!(uri(&p[1]), "file:///x/%C3%B1and%C3%BA");
        for k in [URIS, GNOME] {
            assert_eq!(parse_uris(&String::from_utf8(content(&p, k)).unwrap()), p);
        }
        assert!(parse_uris("# c\nhttp://a/b\nfile://other/x\n").is_empty());
    }
}
