//! Files between this computer and a virtual machine.
//!
//! Both ends run the same code over one stream (a virtio-serial port). Either
//! one can OFFER what its user copied or dragged; the other may then list and
//! read those files, and nothing else, until the next offers push that one
//! out. Nothing is sent before somebody pastes, and nothing can be written.
//!
//! Frame: length (u32) kind (u8) id (u32) body; everything little endian.

// `match` guards with side effects read worse than the `if` they replace.
#![allow(clippy::collapsible_match)]

#[cfg(unix)]
pub mod clip;
#[cfg(unix)]
mod clip_wl;
#[cfg(unix)]
mod clip_x11;
#[cfg(unix)]
pub mod desk;
#[cfg(unix)]
pub mod mount;

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the host says first, and the guest answers, with 8 bytes of the
/// host's choice after it: whatever was left in the port is thrown away.
const HELLO: &[u8; 16] = b"\0VEXYON-LINK-01\n";
const MAX_FRAME: usize = 2 << 20;
/// The most a single read brings.
pub const CHUNK: u32 = 1 << 20;
/// Offers that can still be read: a long paste goes on while its user copies
/// something else.
const KEPT: usize = 4;

const REQ_LIST: u8 = 1;
const REQ_READ: u8 = 2;
const REPLY: u8 = 3;
const FAIL: u8 = 4;
const OFFER: u8 = 5;
const NOTE: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The clipboard holds these files (none: it no longer holds any).
    Copied,
    /// Dropped on the other side: they are to be saved there right away.
    Dropped,
    /// Being dragged out of the VM's window: the answer to the note "drag?".
    Dragged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// Named, never followed: a link could point outside what was offered.
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    /// Unix time, seconds
    pub mtime: i64,
    pub exec: bool,
    pub target: String,
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub id: u64,
    pub how: How,
    pub entries: Vec<Entry>,
}

pub enum Event {
    Offer(Offer),
    /// Small messages of whoever uses this (the display module, a drag).
    Note(String),
    Closed,
}

// ---- bytes -----------------------------------------------------------------

#[derive(Default)]
struct Out(Vec<u8>);
impl Out {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn text(self, s: &str) -> Self {
        let mut o = self.u32(s.len() as u32);
        o.0.extend(s.as_bytes());
        o
    }
    fn entries(self, v: &[Entry]) -> Self {
        v.iter().fold(self.u32(v.len() as u32), |o, e| {
            let k = match e.kind { Kind::File => 0, Kind::Dir => 1, Kind::Link => 2 };
            o.text(&e.name).u8(k).u64(e.size).u64(e.mtime as u64).u8(e.exec as u8).text(&e.target)
        })
    }
}

struct In<'a>(&'a [u8]);
impl In<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if n > self.0.len() {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        self.take(n).map(|b| String::from_utf8_lossy(b).into_owned())
    }
    fn entries(&mut self) -> Option<Vec<Entry>> {
        let n = self.u32()?;
        let mut v = vec![];
        for _ in 0..n {
            let name = self.text()?;
            let kind = match self.u8()? { 0 => Kind::File, 1 => Kind::Dir, _ => Kind::Link };
            let (size, mtime, exec, target) = (self.u64()?, self.u64()? as i64, self.u8()? != 0, self.text()?);
            // The other end chooses these names, and they become paths here.
            if good_name(&name) {
                v.push(Entry { name, kind, size, mtime, exec, target });
            }
        }
        Some(v)
    }
}

fn good_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\0']) && !(cfg!(windows) && n.contains(['\\', ':']))
}

// ---- what this end offers ----------------------------------------------------

struct Shelf {
    id: u64,
    /// name shown on the other side -> where it is here
    roots: Vec<(String, PathBuf)>,
}

/// Name -> text that survives the trip: Unix names may not be UTF-8.
fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "disk".into())
}

fn entry(name: String, p: &Path) -> io::Result<Entry> {
    let m = std::fs::symlink_metadata(p)?;
    let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let kind = if m.is_symlink() { Kind::Link } else if m.is_dir() { Kind::Dir } else if m.is_file() { Kind::File } else {
        return Err(io::Error::other("not a file")); // a socket, a device…
    };
    let target = if kind == Kind::Link { std::fs::read_link(p)?.to_string_lossy().into_owned() } else { String::new() };
    #[cfg(unix)]
    let exec = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let exec = false;
    Ok(Entry { name, kind, size: if kind == Kind::File { m.len() } else { 0 }, mtime, exec, target })
}

impl Shelf {
    /// The file `path` of the offer. Every folder on the way has to be a real
    /// one: following a link would leave what the user offered.
    fn find(&self, path: &str) -> io::Result<PathBuf> {
        let mut parts = path.split('/').filter(|p| !p.is_empty());
        let first = parts.next().unwrap_or("");
        let mut p = self.roots.iter().find(|(n, _)| n == first).map(|(_, p)| p.clone()).ok_or(io::ErrorKind::NotFound)?;
        for c in parts {
            let plain = Path::new(c).components().all(|x| matches!(x, Component::Normal(_)));
            if !good_name(c) || !plain || !std::fs::symlink_metadata(&p)?.is_dir() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            p.push(c);
        }
        Ok(p)
    }

    fn list(&self, path: &str) -> io::Result<Vec<Entry>> {
        if path.is_empty() {
            return Ok(self.roots.iter().filter_map(|(n, p)| entry(n.clone(), p).ok()).collect());
        }
        let p = self.find(path)?;
        if !std::fs::symlink_metadata(&p)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(std::fs::read_dir(p)?.flatten().filter_map(|e| entry(e.file_name().to_string_lossy().into_owned(), &e.path()).ok()).collect())
    }

    fn open(&self, path: &str) -> io::Result<File> {
        let p = self.find(path)?;
        if !std::fs::symlink_metadata(&p)?.is_file() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut o = File::options();
        o.read(true);
        // and not swapped for a link, or for a pipe that blocks, meanwhile
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut o, libc::O_NOFOLLOW | libc::O_NONBLOCK);
        o.open(p)
    }
}

fn read_at(f: &File, mut buf: &mut [u8], mut off: u64) -> io::Result<usize> {
    let mut n = 0;
    while !buf.is_empty() {
        #[cfg(unix)]
        let r = std::os::unix::fs::FileExt::read_at(f, buf, off);
        #[cfg(windows)]
        let r = std::os::windows::fs::FileExt::seek_read(f, buf, off);
        let k = match r {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // Windows says "end of file" as an error
            Err(e) if e.raw_os_error() == Some(38) && cfg!(windows) => break,
            Err(e) => return Err(e),
        };
        n += k;
        off += k as u64;
        buf = &mut buf[k..];
    }
    Ok(n)
}

// ---- a connection --------------------------------------------------------------

type Waiting = Mutex<Option<HashMap<u32, SyncSender<io::Result<Vec<u8>>>>>>;

struct Shared {
    tx: Mutex<Box<dyn Write + Send>>,
    waiting: Waiting, // None once the connection is over
    next: AtomicU32,
    shelves: Mutex<VecDeque<Arc<Shelf>>>,
    offers: AtomicU64,
}

#[derive(Clone)]
pub struct Peer(Arc<Shared>);

fn frame(kind: u8, id: u32, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(9 + body.len());
    f.extend((body.len() as u32).to_le_bytes());
    f.push(kind);
    f.extend(id.to_le_bytes());
    f.extend(body);
    f
}

fn hello(fresh: [u8; 8]) -> Vec<u8> {
    [&HELLO[..], &fresh].concat()
}

/// The host's side of the greeting. `fresh` must not repeat between
/// connections: it tells this answer from an old one still in the port.
///
/// Said again now and then until it is answered: a guest that closes the
/// port at that moment loses what was in it.
pub fn greet(r: &mut impl Read, w: &mut (impl Write + Send), fresh: [u8; 8]) -> io::Result<()> {
    let h = hello(fresh);
    let (done, wait) = channel::<()>();
    std::thread::scope(|s| {
        let again = h.clone();
        s.spawn(move || {
            let mut pause = 1;
            while w.write_all(&again).and_then(|_| w.flush()).is_ok() {
                match wait.recv_timeout(Duration::from_secs(pause)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => pause = (pause * 2).min(60),
                    _ => return,
                }
            }
        });
        let r = find(r, &h);
        drop(done); // the last hello is out before anything else is said
        r
    })
}

/// The guest's side: waits for a host. One that was talking to an agent that
/// is gone does not greet: after a silence, a knock (it is not a frame) makes
/// it start over. Not before: reading fails at once when nobody is there,
/// and what Windows' driver is given to write then blocks its port.
pub fn answer(r: &mut impl Read, w: &mut (impl Write + Send)) -> io::Result<()> {
    let mut fresh = [0; 8];
    let (done, wait) = channel::<()>();
    std::thread::scope(|s| {
        let w = &mut *w;
        s.spawn(move || {
            if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(Duration::from_millis(1500)) {
                let _ = w.write_all(&[0xff; 16]).and_then(|_| w.flush());
            }
        });
        let r = find(r, HELLO).and_then(|_| r.read_exact(&mut fresh));
        drop(done);
        r
    })?;
    w.write_all(&hello(fresh))?;
    w.flush()
}

fn find(r: &mut impl Read, what: &[u8]) -> io::Result<()> {
    let mut last: VecDeque<u8> = VecDeque::new();
    let mut b = [0u8];
    loop {
        r.read_exact(&mut b)?;
        last.push_back(b[0]);
        if last.len() > what.len() {
            last.pop_front();
        }
        if last.iter().eq(what) {
            return Ok(());
        }
    }
}

/// Starts talking over a stream that has been greeted.
pub fn start(r: impl Read + Send + 'static, w: impl Write + Send + 'static) -> (Peer, Receiver<Event>) {
    let peer = Peer(Arc::new(Shared {
        tx: Mutex::new(Box::new(w)),
        waiting: Mutex::new(Some(HashMap::new())),
        next: AtomicU32::new(1),
        shelves: Mutex::default(),
        offers: AtomicU64::new(1),
    }));
    let (events, rx) = channel();
    // Whoever reads the stream must never write to it: with both ends
    // writing and none reading, both would wait for ever. Requests are
    // served apart.
    let (jobs, todo) = channel::<(u8, u32, Vec<u8>)>();
    let p = peer.clone();
    std::thread::spawn(move || p.serve(todo));
    let p = peer.clone();
    std::thread::spawn(move || {
        let _ = p.pump(r, &events, &jobs);
        p.0.waiting.lock().unwrap().take(); // wakes whoever was waiting
        let _ = events.send(Event::Closed);
    });
    (peer, rx)
}

impl Peer {
    fn send(&self, kind: u8, id: u32, body: &[u8]) -> io::Result<()> {
        let f = frame(kind, id, body);
        let mut w = self.0.tx.lock().unwrap();
        w.write_all(&f)?;
        w.flush()
    }

    fn pump(&self, r: impl Read, events: &Sender<Event>, jobs: &Sender<(u8, u32, Vec<u8>)>) -> Option<()> {
        let mut r = io::BufReader::with_capacity(256 << 10, r);
        loop {
            let mut h = [0; 9];
            r.read_exact(&mut h).ok()?;
            let len = u32::from_le_bytes(h[..4].try_into().unwrap()) as usize;
            let id = u32::from_le_bytes(h[5..].try_into().unwrap());
            if h[..4] == HELLO[..4] {
                // a repeated greeting, said before the answer got there
                r.read_exact(&mut [0; HELLO.len() + 8 - 9]).ok()?;
                continue;
            }
            if len > MAX_FRAME {
                return None; // not this protocol
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).ok()?;
            match h[4] {
                k @ (REQ_LIST | REQ_READ) => jobs.send((k, id, body)).ok()?,
                k @ (REPLY | FAIL) => {
                    let who = self.0.waiting.lock().unwrap().as_mut().and_then(|w| w.remove(&id));
                    if let Some(tx) = who {
                        let r = if k == REPLY { Ok(body) } else { Err(io::Error::from(kind_of(body.first().copied()))) };
                        let _ = tx.send(r);
                    }
                }
                OFFER => {
                    let mut b = In(&body);
                    let o = (|| Some(Offer { id: b.u64()?, how: match b.u8()? { 1 => How::Dropped, 2 => How::Dragged, _ => How::Copied }, entries: b.entries()? }))();
                    events.send(Event::Offer(o?)).ok()?;
                }
                NOTE => events.send(Event::Note(String::from_utf8_lossy(&body).into_owned())).ok()?,
                _ => {} // from a newer version
            }
        }
    }

    fn serve(&self, todo: Receiver<(u8, u32, Vec<u8>)>) {
        // the file being read, open from one piece to the next
        let mut open: Option<(u64, String, File)> = None;
        for (kind, id, body) in todo {
            let mut b = In(&body);
            let r = (|| -> io::Result<Vec<u8>> {
                let bad = || io::Error::from(io::ErrorKind::InvalidInput);
                let (offer, path) = (b.u64().ok_or_else(bad)?, b.text().ok_or_else(bad)?);
                let shelf = self.0.shelves.lock().unwrap().iter().find(|s| s.id == offer).cloned().ok_or(io::ErrorKind::NotFound)?;
                if kind == REQ_LIST {
                    let out = Out::default().entries(&shelf.list(&path)?).0;
                    return if out.len() > MAX_FRAME { Err(io::ErrorKind::OutOfMemory.into()) } else { Ok(out) };
                }
                let (off, len) = (b.u64().ok_or_else(bad)?, b.u32().ok_or_else(bad)?.min(CHUNK));
                if !open.as_ref().is_some_and(|(o, p, _)| *o == offer && *p == path) {
                    open = Some((offer, path.clone(), shelf.open(&path)?));
                }
                let mut buf = vec![0; len as usize];
                let n = read_at(&open.as_ref().unwrap().2, &mut buf, off)?;
                buf.truncate(n);
                Ok(buf)
            })();
            let sent = match r {
                Ok(d) => self.send(REPLY, id, &d),
                Err(e) => self.send(FAIL, id, &[code_of(e.kind())]),
            };
            if sent.is_err() {
                return;
            }
        }
    }

    fn ask(&self, kind: u8, body: Vec<u8>) -> io::Result<Vec<u8>> {
        let (tx, rx) = sync_channel(1);
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        self.0.waiting.lock().unwrap().as_mut().ok_or(io::ErrorKind::NotConnected)?.insert(id, tx);
        self.send(kind, id, &body)?;
        // Long: a disk that has to wake up, or a very busy computer.
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(r) => r,
            Err(_) => {
                if let Some(w) = self.0.waiting.lock().unwrap().as_mut() {
                    w.remove(&id);
                }
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }

    /// Offers these files to the other side. Two with the same name get a
    /// number, as in any file manager.
    pub fn offer(&self, how: How, paths: &[PathBuf]) -> io::Result<u64> {
        let mut roots: Vec<(String, PathBuf)> = vec![];
        for p in paths {
            let name = name_of(p);
            let (stem, ext) = match name.rfind('.').filter(|&i| i > 0) { Some(i) => name.split_at(i), None => (name.as_str(), "") };
            let free = (1..).map(|i| if i == 1 { name.clone() } else { format!("{stem} ({i}){ext}") }).find(|n| roots.iter().all(|(m, _)| m != n)).unwrap();
            roots.push((free, p.clone()));
        }
        let id = self.0.offers.fetch_add(1, Ordering::Relaxed);
        let shelf = Arc::new(Shelf { id, roots });
        let entries = shelf.list("")?;
        if !entries.is_empty() {
            let mut s = self.0.shelves.lock().unwrap();
            s.push_back(shelf);
            if s.len() > KEPT {
                s.pop_front();
            }
        }
        let how = match how { How::Copied => 0, How::Dropped => 1, How::Dragged => 2 };
        self.send(OFFER, 0, &Out::default().u64(id).u8(how).entries(&entries).0)?;
        Ok(id)
    }

    /// The clipboard of this side no longer holds files.
    pub fn withdraw(&self) -> io::Result<()> {
        self.offer(How::Copied, &[]).map(|_| ())
    }

    pub fn note(&self, text: &str) -> io::Result<()> {
        self.send(NOTE, 0, text.as_bytes())
    }

    /// A folder of the other side's offer ("" = the offer itself).
    pub fn list(&self, offer: u64, path: &str) -> io::Result<Vec<Entry>> {
        let b = self.ask(REQ_LIST, Out::default().u64(offer).text(path).0)?;
        In(&b).entries().ok_or(io::ErrorKind::InvalidData.into())
    }

    /// At most CHUNK bytes; fewer only at the end of the file.
    pub fn read(&self, offer: u64, path: &str, off: u64, len: u32) -> io::Result<Vec<u8>> {
        self.ask(REQ_READ, Out::default().u64(offer).text(path).u64(off).u32(len).0)
    }

    /// Saves an offer into a folder, with free names. The names of what was
    /// saved, or the first error (what was half written is deleted).
    pub fn save(&self, offer: &Offer, dir: &Path) -> io::Result<Vec<PathBuf>> {
        let mut done = vec![];
        for e in &offer.entries {
            let name = local_name(&e.name);
            let (stem, ext) = match name.rfind('.').filter(|&i| i > 0 && e.kind == Kind::File) { Some(i) => name.split_at(i), None => (name.as_str(), "") };
            let to = (1..).map(|i| dir.join(if i == 1 { name.clone() } else { format!("{stem} ({i}){ext}") })).find(|p| p.symlink_metadata().is_err()).unwrap();
            self.save_one(offer.id, &e.name, e, &to)?;
            done.push(to);
        }
        Ok(done)
    }

    fn save_one(&self, id: u64, path: &str, e: &Entry, to: &Path) -> io::Result<()> {
        match e.kind {
            Kind::Dir => {
                std::fs::create_dir(to)?;
                for c in self.list(id, path)? {
                    self.save_one(id, &format!("{path}/{}", c.name), &c, &to.join(local_name(&c.name)))?;
                }
            }
            Kind::Link => {
                #[cfg(unix)]
                std::os::unix::fs::symlink(&e.target, to)?;
            }
            Kind::File => {
                let mut f = File::create_new(to)?;
                let r = (|| {
                    let mut off = 0;
                    loop {
                        let b = self.read(id, path, off, CHUNK)?;
                        f.write_all(&b)?;
                        off += b.len() as u64;
                        if (b.len() as u32) < CHUNK {
                            return Ok(());
                        }
                    }
                })();
                if r.is_err() {
                    let _ = std::fs::remove_file(to);
                    return r;
                }
                let t = std::time::UNIX_EPOCH + Duration::from_secs(e.mtime.max(0) as u64);
                let _ = f.set_modified(t);
                #[cfg(unix)]
                if e.exec {
                    use std::os::unix::fs::PermissionsExt;
                    let m = f.metadata()?.permissions().mode();
                    let _ = f.set_permissions(std::fs::Permissions::from_mode(m | (m & 0o444) >> 2));
                }
            }
        }
        Ok(())
    }
}

/// Is this text the names of those files? File managers copy both, and SPICE
/// carries the text to the other side at the same time as this the files.
pub fn mentions(text: &str, names: &[String]) -> bool {
    let coded = |n: &str| n.bytes().map(|c| if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") }).collect::<String>();
    names.first().is_some_and(|n| text.contains(n.as_str()) || text.contains(&coded(n)))
}

/// A name this system can write. Linux allows what Windows does not.
pub fn local_name(n: &str) -> String {
    if !cfg!(windows) {
        return n.to_string();
    }
    let s: String = n.chars().map(|c| if c < ' ' || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let t = s.trim_end_matches(['.', ' ']);
    let stem = t.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if t.is_empty() || device { format!("_{t}") } else { t.to_string() }
}

const KINDS: &[io::ErrorKind] = &[
    io::ErrorKind::Other, io::ErrorKind::NotFound, io::ErrorKind::PermissionDenied, io::ErrorKind::NotADirectory,
    io::ErrorKind::InvalidInput, io::ErrorKind::OutOfMemory,
];
fn code_of(k: io::ErrorKind) -> u8 {
    KINDS.iter().position(|x| *x == k).unwrap_or(0) as u8
}
fn kind_of(c: Option<u8>) -> io::ErrorKind {
    KINDS.get(c.unwrap_or(0) as usize).copied().unwrap_or(io::ErrorKind::Other)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    pub fn pair() -> ((Peer, Receiver<Event>), (Peer, Receiver<Event>)) {
        let (a, b) = UnixStream::pair().unwrap();
        // what an earlier connection left behind
        (&a).write_all(b"rubbish\0VEXYON-LINK").unwrap();
        let (b2, b3) = (b.try_clone().unwrap(), b.try_clone().unwrap());
        let t = std::thread::spawn(move || answer(&mut &b2, &mut &b2).unwrap());
        greet(&mut &a, &mut &a, *b"12345678").unwrap();
        t.join().unwrap();
        (start(a.try_clone().unwrap(), a), start(b3, b))
    }

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vexyon-link-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn both_ways_at_once_and_identical() {
        let d = tmp("a");
        let tree = d.join("Carpeta amb çédilles i ñ");
        std::fs::create_dir_all(tree.join("dins/buida")).unwrap();
        let big: Vec<u8> = (0..5_000_003u32).map(|i| ((i * 7) >> 3) as u8).collect();
        std::fs::write(tree.join("dins/gran.bin"), &big).unwrap();
        std::fs::write(tree.join("res"), b"").unwrap();
        std::os::unix::fs::symlink("/etc", tree.join("dins/etc")).unwrap();
        let ((pa, ra), (pb, rb)) = pair();
        pa.offer(How::Dropped, std::slice::from_ref(&tree)).unwrap();
        pb.offer(How::Copied, &[tree.clone(), tree.clone()]).unwrap();
        let get = |r: &Receiver<Event>| match r.recv().unwrap() { Event::Offer(o) => o, _ => panic!() };
        let (oa, ob) = (get(&ra), get(&rb));
        assert_eq!((oa.how, ob.how), (How::Copied, How::Dropped));
        assert_eq!(oa.entries[1].name, "Carpeta amb çédilles i ñ (2)");
        let (x, y) = (tmp("x"), tmp("y"));
        std::thread::scope(|s| {
            s.spawn(|| pb.save(&ob, &x).unwrap());
            s.spawn(|| pa.save(&oa, &y).unwrap());
        });
        for p in [x.join(name_of(&tree)), y.join(name_of(&tree)), y.join(&oa.entries[1].name)] {
            assert_eq!(std::fs::read(p.join("dins/gran.bin")).unwrap(), big);
            assert_eq!(std::fs::read_link(p.join("dins/etc")).unwrap(), Path::new("/etc"));
            assert!(p.join("dins/buida").is_dir() && p.join("res").metadata().unwrap().len() == 0);
        }
        // Outside the offer, and through a link: never.
        for bad in ["../x", "etc", "Carpeta amb çédilles i ñ/../..", "Carpeta amb çédilles i ñ/dins/etc/passwd", "Carpeta amb çédilles i ñ/dins/etc"] {
            assert!(pb.read(ob.id, bad, 0, 10).is_err(), "{bad}");
        }
        assert!(pb.list(ob.id, "Carpeta amb çédilles i ñ/dins/etc").is_err());
        assert!(pb.list(ob.id + 99, "").is_err());
        for p in [d, x, y] {
            std::fs::remove_dir_all(p).unwrap();
        }
    }

    #[test]
    fn a_new_agent_makes_the_host_start_over() {
        let (a, b) = UnixStream::pair().unwrap();
        // the host talks to one that is gone
        let (_p, r) = start(a.try_clone().unwrap(), a);
        let t = std::thread::spawn(move || answer(&mut &b, &mut &b));
        assert!(matches!(r.recv().unwrap(), Event::Closed));
        drop((_p, r));
        let _ = t; // still waiting: the host opens another connection
    }

    #[test]
    fn a_lost_greeting_is_said_again() {
        let (a, b) = UnixStream::pair().unwrap();
        let t = std::thread::spawn(move || {
            // the first one is lost, with the port it was in
            let mut lost = [0; HELLO.len() + 8];
            (&b).read_exact(&mut lost).unwrap();
            answer(&mut &b, &mut &b).unwrap();
            // and one more was on its way
            let (p, r) = start(b.try_clone().unwrap(), b);
            p.note("hi").unwrap();
            assert!(matches!(r.recv().unwrap(), Event::Note(n) if n == "there"));
        });
        greet(&mut &a, &mut &a, *b"abcdefgh").unwrap();
        (&a).write_all(&hello(*b"abcdefgh")).unwrap();
        let (p, r) = start(a.try_clone().unwrap(), a);
        p.note("there").unwrap();
        assert!(matches!(r.recv().unwrap(), Event::Note(n) if n == "hi"));
        t.join().unwrap();
    }

    #[test]
    fn old_offers_go_and_a_lost_connection_is_an_error() {
        let d = tmp("o");
        std::fs::write(d.join("f"), b"1").unwrap();
        let ((pa, _ra), (pb, rb)) = pair();
        let first = pa.offer(How::Copied, &[d.join("f")]).unwrap();
        assert_eq!(pb.read(first, "f", 0, 9).unwrap(), b"1");
        for _ in 0..KEPT {
            pa.offer(How::Copied, &[d.join("f")]).unwrap();
        }
        pa.withdraw().unwrap();
        assert!(pb.read(first, "f", 0, 9).is_err());
        assert!(pb.read(first + 1, "f", 0, 9).is_ok());
        let last = rb.try_iter().filter_map(|e| if let Event::Offer(o) = e { Some(o) } else { None }).last().unwrap();
        assert!(last.entries.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
