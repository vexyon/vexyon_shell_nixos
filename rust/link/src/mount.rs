//! The other side's offers as a folder: MOUNT/<offer>/<what was copied>.
//!
//! Pasting is then an ordinary copy, with the progress bar and the Cancel of
//! whatever file manager does it, and a file only crosses when it is read.
//! Read-only.

use crate::{Entry, Kind, Offer, Peer, CHUNK};
use fuser::{
    Config, Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags, Generation, INodeNo, KernelConfig, LockOwner, MountOption, OpenFlags,
    ReplyAttr, ReplyData, ReplyDirectory, ReplyEntry, ReplyOpen, Request,
};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long the kernel may trust a name without asking again.
const TTL: Duration = Duration::from_secs(5);
/// Pieces of CHUNK bytes kept: the one being read, the next ones on their
/// way, and the same for a couple of files at once.
const PIECES: usize = 12;
const AHEAD: u64 = 2;

struct Node {
    offer: u64,
    path: String,
    entry: Entry,
    parent: u64,
    kids: Option<Vec<u64>>,
}

type Piece = Arc<OnceLock<Result<Vec<u8>, io::ErrorKind>>>;

struct Inner {
    peer: Peer,
    nodes: Mutex<Vec<Arc<Mutex<Node>>>>, // inode - 1
    pieces: Mutex<VecDeque<((u64, u64), Piece)>>,
}

#[derive(Clone)]
struct Fs(Arc<Inner>);

fn dir_entry(name: String) -> Entry {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    Entry { name, kind: Kind::Dir, size: 0, mtime: now, exec: false, target: String::new() }
}

fn attr(ino: u64, e: &Entry) -> FileAttr {
    let t = UNIX_EPOCH + Duration::from_secs(e.mtime.max(0) as u64);
    let (kind, perm) = match e.kind {
        Kind::Dir => (FileType::Directory, 0o500),
        Kind::Link => (FileType::Symlink, 0o777),
        Kind::File => (FileType::RegularFile, if e.exec { 0o500 } else { 0o400 }),
    };
    let size = if e.kind == Kind::Link { e.target.len() as u64 } else { e.size };
    let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
    // 0600, not 0400: a copy keeps the mode, and its owner wants to edit it.
    let perm = if e.kind == Kind::Link { perm } else { perm | 0o200 };
    FileAttr {
        ino: INodeNo(ino), size, blocks: size.div_ceil(512), atime: t, mtime: t, ctime: t, crtime: t, kind, perm,
        nlink: 1, uid, gid, rdev: 0, blksize: CHUNK, flags: 0,
    }
}

impl Inner {
    fn node(&self, ino: u64) -> Result<Arc<Mutex<Node>>, Errno> {
        self.nodes.lock().unwrap().get((ino - 1) as usize).cloned().ok_or(Errno::ENOENT)
    }

    fn new_nodes(&self, parent: u64, offer: u64, base: &str, entries: Vec<Entry>) -> Vec<u64> {
        let mut all = self.nodes.lock().unwrap();
        entries
            .into_iter()
            .map(|entry| {
                let path = if base.is_empty() { entry.name.clone() } else { format!("{base}/{}", entry.name) };
                all.push(Arc::new(Mutex::new(Node { offer, path, entry, parent, kids: None })));
                all.len() as u64
            })
            .collect()
    }

    /// What a folder holds; asked once, the first time somebody looks.
    fn kids(&self, ino: u64) -> Result<Vec<u64>, Errno> {
        let node = self.node(ino)?;
        let (offer, path) = {
            let n = node.lock().unwrap();
            if let Some(k) = &n.kids {
                return Ok(k.clone());
            }
            if n.entry.kind != Kind::Dir {
                return Err(Errno::ENOTDIR);
            }
            (n.offer, n.path.clone())
        };
        let entries = self.peer.list(offer, &path).map_err(|e| Errno::from(e.kind()))?;
        let kids = self.new_nodes(ino, offer, &path, entries);
        let kept = node.lock().unwrap().kids.get_or_insert(kids).clone();
        Ok(kept)
    }

    fn piece(&self, ino: u64, i: u64) -> Piece {
        let mut p = self.pieces.lock().unwrap();
        if let Some(at) = p.iter().position(|(k, _)| *k == (ino, i)) {
            let x = p.remove(at).unwrap();
            let r = x.1.clone();
            p.push_back(x);
            return r;
        }
        let new = Piece::default();
        p.push_back(((ino, i), new.clone()));
        if p.len() > PIECES {
            p.pop_front();
        }
        new
    }

    fn fill(&self, ino: u64, i: u64) -> Result<Piece, io::ErrorKind> {
        let slot = self.piece(ino, i);
        let r = slot.get_or_init(|| {
            let node = self.node(ino).map_err(|_| io::ErrorKind::NotFound)?;
            let (offer, path) = { let n = node.lock().unwrap(); (n.offer, n.path.clone()) };
            self.peer.read(offer, &path, i * CHUNK as u64, CHUNK).map_err(|e| e.kind())
        });
        if let Err(e) = r {
            let e = *e;
            self.pieces.lock().unwrap().retain(|(k, _)| *k != (ino, i)); // the next try asks again
            return Err(e);
        }
        Ok(slot)
    }

    fn read(&self, ino: u64, mut off: u64, size: u32) -> Result<Vec<u8>, io::ErrorKind> {
        let mut out = Vec::with_capacity(size as usize);
        while out.len() < size as usize {
            let (i, at) = (off / CHUNK as u64, (off % CHUNK as u64) as usize);
            let p = self.fill(ino, i)?;
            let Some(Ok(b)) = p.get() else { break };
            if at >= b.len() {
                break;
            }
            let k = (size as usize - out.len()).min(b.len() - at);
            out.extend(&b[at..at + k]);
            off += k as u64;
        }
        Ok(out)
    }
}

impl Filesystem for Fs {
    fn init(&mut self, _: &Request, c: &mut KernelConfig) -> io::Result<()> {
        let _ = c.set_max_readahead(CHUNK);
        Ok(())
    }
    fn lookup(&self, _: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let me = self.clone();
        let name = name.to_string_lossy().into_owned();
        let found = me.0.kids(parent.0).and_then(|k| {
            k.iter().rev().find_map(|&i| {
                let n = me.0.node(i).ok()?;
                let n = n.lock().unwrap();
                (n.entry.name == name).then(|| attr(i, &n.entry))
            }).ok_or(Errno::ENOENT)
        });
        match found {
            Ok(a) => reply.entry(&TTL, &a, Generation(0)),
            Err(e) => reply.error(e),
        }
    }
    fn getattr(&self, _: &Request, ino: INodeNo, _: Option<FileHandle>, reply: ReplyAttr) {
        match self.0.node(ino.0) {
            Ok(n) => reply.attr(&TTL, &attr(ino.0, &n.lock().unwrap().entry)),
            Err(e) => reply.error(e),
        }
    }
    fn readlink(&self, _: &Request, ino: INodeNo, reply: ReplyData) {
        match self.0.node(ino.0) {
            Ok(n) => reply.data(n.lock().unwrap().entry.target.as_bytes()),
            Err(e) => reply.error(e),
        }
    }
    fn open(&self, _: &Request, _: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        if flags.0 & libc::O_ACCMODE != libc::O_RDONLY {
            return reply.error(Errno::EROFS);
        }
        reply.opened(FileHandle(0), FopenFlags::empty());
    }
    fn read(&self, _: &Request, ino: INodeNo, _: FileHandle, off: u64, size: u32, _: OpenFlags, _: Option<LockOwner>, reply: ReplyData) {
        // Ask for the next pieces while this one is being used.
        let i = off / CHUNK as u64;
        let total = self.0.node(ino.0).map_or(0, |n| n.lock().unwrap().entry.size);
        for next in (i + 1)..=(i + AHEAD) {
            let known = self.0.pieces.lock().unwrap().iter().any(|(k, _)| *k == (ino.0, next));
            // only if it is being read in order
            let ordered = i == 0 || self.0.pieces.lock().unwrap().iter().any(|(k, _)| *k == (ino.0, i - 1));
            if known || !ordered || next * CHUNK as u64 >= total {
                continue;
            }
            self.0.piece(ino.0, next); // named before the thread starts: one asks, not two
            let me = self.clone();
            std::thread::spawn(move || { let _ = me.0.fill(ino.0, next); });
        }
        match self.0.read(ino.0, off, size) {
            Ok(b) => reply.data(&b),
            Err(e) => reply.error(if e == io::ErrorKind::NotFound { Errno::ENOENT } else { Errno::EIO }),
        }
    }
    fn readdir(&self, _: &Request, ino: INodeNo, _: FileHandle, off: u64, mut reply: ReplyDirectory) {
        let kids = match self.0.kids(ino.0) {
            Ok(k) => k,
            Err(e) => return reply.error(e),
        };
        let parent = self.0.node(ino.0).map_or(1, |n| n.lock().unwrap().parent);
        let mut all = vec![(ino.0, FileType::Directory, ".".to_string()), (parent, FileType::Directory, "..".to_string())];
        for i in kids {
            if let Ok(n) = self.0.node(i) {
                let n = n.lock().unwrap();
                let t = match n.entry.kind { Kind::Dir => FileType::Directory, Kind::Link => FileType::Symlink, Kind::File => FileType::RegularFile };
                all.push((i, t, n.entry.name.clone()));
            }
        }
        for (k, (i, t, name)) in all.into_iter().enumerate().skip(off as usize) {
            if reply.add(INodeNo(i), k as u64 + 1, t, name) {
                break;
            }
        }
        reply.ok();
    }
}

/// Mounted while this lives.
pub struct Mount {
    dir: PathBuf,
    fs: Fs,
    _session: fuser::BackgroundSession,
}

impl Mount {
    pub fn new(peer: Peer, dir: &Path) -> io::Result<Mount> {
        // left behind by one that was killed
        let _ = std::process::Command::new("fusermount3").args(["-u", "-z", "-q"]).arg(dir).stderr(std::process::Stdio::null()).status();
        std::fs::create_dir_all(dir)?;
        let root = Node { offer: 0, path: String::new(), entry: dir_entry(String::new()), parent: 1, kids: Some(vec![]) };
        let fs = Fs(Arc::new(Inner { peer, nodes: Mutex::new(vec![Arc::new(Mutex::new(root))]), pieces: Mutex::default() }));
        let mut c = Config::default();
        c.mount_options = vec![MountOption::RO, MountOption::NoSuid, MountOption::NoDev, MountOption::FSName("vexyon".into()), MountOption::Subtype("vexyon".into())];
        c.n_threads = Some(4);
        let session = fuser::spawn_mount(fs.clone(), dir, &c)?;
        Ok(Mount { dir: dir.to_path_buf(), fs, _session: session })
    }

    /// Shows an offer; the paths of what is in it.
    pub fn add(&self, o: &Offer) -> Vec<PathBuf> {
        let i = &self.fs.0;
        let name = o.id.to_string();
        let ino = i.new_nodes(1, o.id, "", vec![dir_entry(name.clone())])[0];
        let kids = i.new_nodes(ino, o.id, "", o.entries.clone());
        if let Ok(n) = i.node(ino) {
            let mut n = n.lock().unwrap();
            n.path = String::new();
            n.kids = Some(kids);
        }
        if let Ok(n) = i.node(1) {
            n.lock().unwrap().kids.get_or_insert_default().push(ino);
        }
        o.entries.iter().map(|e| self.dir.join(&name).join(&e.name)).collect()
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        // -z: somebody may still have a file open; it gets an error, but the
        // folder does not stay behind.
        let _ = std::process::Command::new("fusermount3").args(["-u", "-z", "-q"]).arg(&self.dir).stderr(std::process::Stdio::null()).status();
        let _ = std::fs::remove_dir(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use crate::{tests::pair, Event, How};
    use std::path::PathBuf;

    /// Needs /dev/fuse and fusermount3: skipped without them (Nix's sandbox).
    #[test]
    fn a_copy_from_the_mounted_folder_is_identical() {
        let base = std::env::temp_dir().join(format!("vexyon-mount-{}", std::process::id()));
        let tree = base.join("Fotos d'estiu");
        std::fs::create_dir_all(tree.join("juliol")).unwrap();
        let big: Vec<u8> = (0..7_000_001u32).map(|i| (i ^ i >> 9) as u8).collect();
        std::fs::write(tree.join("juliol/platja.raw"), &big).unwrap();
        std::fs::write(tree.join("buit"), b"").unwrap();
        let ((pa, _ra), (pb, rb)) = pair();
        let at = base.join("mnt");
        let Ok(m) = super::Mount::new(pb, &at) else {
            eprintln!("no FUSE here: skipped");
            let _ = std::fs::remove_dir_all(base);
            return;
        };
        pa.offer(How::Copied, std::slice::from_ref(&tree)).unwrap();
        let Event::Offer(o) = rb.recv().unwrap() else { panic!() };
        let paths: Vec<PathBuf> = m.add(&o);
        let ok = std::process::Command::new("cp").arg("-r").arg(&paths[0]).arg(base.join("copia")).status().unwrap();
        assert!(ok.success());
        assert_eq!(std::fs::read(base.join("copia/juliol/platja.raw")).unwrap(), big);
        assert_eq!(std::fs::read(base.join("copia/buit")).unwrap(), b"");
        assert!(std::fs::write(paths[0].join("nou"), b"x").is_err(), "read-only");
        drop(m);
        assert!(!at.exists());
        std::fs::remove_dir_all(base).unwrap();
    }
}
