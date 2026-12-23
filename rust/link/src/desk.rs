//! A Linux desktop at one end of the link: this computer, or a Linux guest.

use crate::clip::{Clip, Seen};
use crate::mount::Mount;
use crate::{Event, How, Peer};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

/// Where dropped files are saved.
pub fn downloads() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into()));
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let t = std::fs::read_to_string(conf.join("user-dirs.dirs")).unwrap_or_default();
    let named = t.lines().find_map(|l| Some(PathBuf::from(l.strip_prefix("XDG_DOWNLOAD_DIR=")?.trim_matches('"').replace("$HOME", home.to_str()?))));
    [named.unwrap_or_else(|| home.join("Downloads")), home.join("Downloads")].into_iter().find(|d| d.is_dir()).unwrap_or(home)
}

/// The clipboard of the session, for as long as this program runs. It
/// outlives connections (a guest restarts): `link` says where copies go now.
pub struct Desk {
    link: Arc<Mutex<Option<Peer>>>,
    /// The last files copied here, for a guest that connects later.
    last: Arc<Mutex<Vec<PathBuf>>>,
    clip: Option<Clip>,
}

impl Desk {
    /// `skip`: the folder where the other side's files show up. Copying one
    /// of those is not a copy of this side.
    pub fn new(skip: PathBuf) -> Desk {
        let link: Arc<Mutex<Option<Peer>>> = Arc::default();
        let last: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let (l, k) = (link.clone(), last.clone());
        let clip = Clip::start(move |s| {
            let files: Vec<PathBuf> = match s {
                Seen::Files(f) => f.into_iter().filter(|p| !p.starts_with(&skip)).collect(),
                Seen::Other => vec![],
            };
            let had = !std::mem::replace(&mut *k.lock().unwrap(), files.clone()).is_empty();
            if let Some(p) = l.lock().unwrap().as_ref().filter(|_| had || !files.is_empty()) {
                let _ = p.offer(How::Copied, &files);
            }
        });
        Desk { link, last, clip }
    }

    pub fn has_clipboard(&self) -> bool {
        self.clip.is_some()
    }

    /// Whoever is connected now.
    pub fn link(&self) -> Arc<Mutex<Option<Peer>>> {
        self.link.clone()
    }

    /// One connection, until it ends. `saved` hears of dropped files;
    /// `dragged`, of those on their way out of a VM's window; `note`, of the
    /// small messages.
    pub fn serve(&self, peer: Peer, events: Receiver<Event>, at: &Path, saved: impl Fn(std::io::Result<Vec<PathBuf>>) + Clone + Send + 'static, mut dragged: impl FnMut(Vec<PathBuf>), mut note: impl FnMut(&Peer, String)) {
        let mount = Mount::new(peer.clone(), at).inspect_err(|e| eprintln!("vexyon: {}: {e}", at.display())).ok();
        *self.link.lock().unwrap() = Some(peer.clone());
        let files = self.last.lock().unwrap().clone();
        if !files.is_empty() {
            let _ = peer.offer(How::Copied, &files);
        }
        for e in events {
            match e {
                Event::Offer(o) if o.how == How::Dropped => {
                    let (p, s) = (peer.clone(), saved.clone());
                    std::thread::spawn(move || s(p.save(&o, &downloads())));
                }
                Event::Offer(o) if o.how == How::Dragged => {
                    if let Some(m) = mount.as_ref().filter(|_| !o.entries.is_empty()) {
                        dragged(m.add(&o));
                    }
                }
                Event::Offer(o) => {
                    let Some(c) = &self.clip else { continue };
                    match &mount {
                        Some(m) if !o.entries.is_empty() => c.set(m.add(&o)),
                        _ => c.clear(),
                    }
                }
                Event::Note(t) => note(&peer, t),
                Event::Closed => break,
            }
        }
        self.link.lock().unwrap().take();
        if let Some(c) = &self.clip {
            c.clear(); // those files cannot be read any more
        }
    }
}
