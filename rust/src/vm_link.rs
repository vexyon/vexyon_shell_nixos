//! vexyon-vm-link — the window of a virtual machine, and its files.
//!
//!     vexyon-vm-link VM VIEWER [ARGS…]
//!
//! Runs the viewer and, while its window is open, carries files between this
//! computer and the guest tools inside: Ctrl+C / Ctrl+V both ways, and what
//! is dropped. It ends with the viewer; nothing stays running.
//!
//! The way in is a virtio-serial port of the VM (org.vexyon.guest.0). Its
//! socket belongs to root, and libvirt opens it for whoever may manage the
//! VM. libvirt is loaded when it is needed, not linked: a computer without
//! it still builds and runs everything else.

use crate::util::*;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vexyon_link::desk::Desk;
use vexyon_link::{How, Peer};

const PORT: &str = "org.vexyon.guest.0";
type P = *mut c_void;

/// The handful of libvirt functions this uses.
struct Lib {
    open: unsafe extern "C" fn(*const c_char) -> P,
    close: unsafe extern "C" fn(P) -> c_int,
    lookup: unsafe extern "C" fn(P, *const c_char) -> P,
    dom_free: unsafe extern "C" fn(P) -> c_int,
    active: unsafe extern "C" fn(P) -> c_int,
    stream: unsafe extern "C" fn(P, c_uint) -> P,
    channel: unsafe extern "C" fn(P, *const c_char, P, c_uint) -> c_int,
    send: unsafe extern "C" fn(P, *const c_char, usize) -> c_int,
    recv: unsafe extern "C" fn(P, *mut c_char, usize) -> c_int,
    abort: unsafe extern "C" fn(P) -> c_int,
    stream_free: unsafe extern "C" fn(P) -> c_int,
    error: unsafe extern "C" fn() -> *const c_char,
}
// Plain functions of a library that is never unloaded.
unsafe impl Send for Lib {}
unsafe impl Sync for Lib {}

impl Lib {
    #[allow(clippy::missing_transmute_annotations)] // the fields say the types
    fn load() -> Result<Lib, String> {
        // NixOS has no /usr/lib: the build says where it is.
        let names = [option_env!("VEXYON_LIBVIRT").unwrap_or("libvirt.so.0"), "libvirt.so.0"];
        let h = names.iter().find_map(|n| {
            let n = CString::new(*n).ok()?;
            let h = unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_NOW) };
            (!h.is_null()).then_some(h)
        });
        let h = h.ok_or("libvirt.so.0 not found")?;
        macro_rules! f {
            ($n:literal) => {{
                let p = unsafe { libc::dlsym(h, concat!($n, "\0").as_ptr().cast()) };
                if p.is_null() {
                    return Err(concat!($n, ": not in libvirt").into());
                }
                unsafe { std::mem::transmute(p) }
            }};
        }
        unsafe extern "C" fn quiet(_: P, _: P) {}
        let hush: unsafe extern "C" fn(P, unsafe extern "C" fn(P, P)) = f!("virSetErrorFunc");
        unsafe { hush(std::ptr::null_mut(), quiet) }; // it prints every error by itself
        Ok(Lib {
            open: f!("virConnectOpen"), close: f!("virConnectClose"), lookup: f!("virDomainLookupByName"), dom_free: f!("virDomainFree"),
            active: f!("virDomainIsActive"), stream: f!("virStreamNew"), channel: f!("virDomainOpenChannel"), send: f!("virStreamSend"),
            recv: f!("virStreamRecv"), abort: f!("virStreamAbort"), stream_free: f!("virStreamFree"), error: f!("virGetLastErrorMessage"),
        })
    }
    fn why(&self) -> String {
        unsafe { CStr::from_ptr((self.error)()) }.to_string_lossy().into_owned()
    }
}

/// An open channel. Reading and writing at once from two threads is what
/// libvirt's connections are made for.
struct Channel {
    lib: Arc<Lib>,
    conn: P,
    st: P,
}
unsafe impl Send for Channel {}
unsafe impl Sync for Channel {}

impl Drop for Channel {
    fn drop(&mut self) {
        unsafe {
            (self.lib.abort)(self.st);
            (self.lib.stream_free)(self.st);
            (self.lib.close)(self.conn);
        }
    }
}

#[derive(Clone)]
struct End(Arc<Channel>);
impl Read for End {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = unsafe { (self.0.lib.recv)(self.0.st, b.as_mut_ptr().cast(), b.len()) };
        if n < 0 { Err(io::Error::other(self.0.lib.why())) } else { Ok(n as usize) }
    }
}
impl Write for End {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = unsafe { (self.0.lib.send)(self.0.st, b.as_ptr().cast(), b.len().min(256 << 10)) };
        if n < 0 { Err(io::Error::other(self.0.lib.why())) } else { Ok(n as usize) }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Fail {
    /// This VM will not have it until it starts again: no port, or it is off.
    Never(String),
    Later(String),
}

fn open(lib: &Arc<Lib>, uri: &str, vm: &str) -> Result<End, Fail> {
    let c = |s: &str| CString::new(s).map_err(|_| Fail::Never("bad name".into()));
    unsafe {
        let conn = (lib.open)(c(uri)?.as_ptr());
        if conn.is_null() {
            return Err(Fail::Later(lib.why()));
        }
        let dom = (lib.lookup)(conn, c(vm)?.as_ptr());
        if dom.is_null() || (lib.active)(dom) != 1 {
            let e = if dom.is_null() { lib.why() } else { (lib.dom_free)(dom); "the VM is off".into() };
            (lib.close)(conn);
            return Err(Fail::Never(e));
        }
        let st = (lib.stream)(conn, 0);
        // 1 = VIR_DOMAIN_CHANNEL_FORCE: takes it from an earlier window of
        // this VM that did not let go of it
        let r = (lib.channel)(dom, c(PORT)?.as_ptr(), st, 1);
        let e = lib.why();
        (lib.dom_free)(dom);
        if r != 0 {
            (lib.stream_free)(st);
            (lib.close)(conn);
            return Err(if e.contains("find") { Fail::Never(e) } else { Fail::Later(e) });
        }
        Ok(End(Arc::new(Channel { lib: lib.clone(), conn, st })))
    }
}

fn runtime(vm: &str) -> PathBuf {
    let base = env("XDG_RUNTIME_DIR").unwrap_or_else(|| format!("/run/user/{}", uid()));
    p(&base).join("vexyon-vm").join(vm)
}

fn notify(title: &str, body: &str) {
    quiet("notify-send", &["-a", "Vexyon", "-i", "computer", title, body]);
}

/// VEXYON_DEBUG=1: what goes on, to stderr.
fn trace(t: &str) {
    if env("VEXYON_DEBUG").is_some() {
        eprintln!("vexyon-vm-link: {t}");
    }
}

/// What the module inside the viewer's window says (rust/viewer).
fn from_window(sock: UnixStream, link: Arc<Mutex<Option<Peer>>>) {
    for l in BufReader::new(sock).split(b'\n').map_while(Result::ok) {
        let l = String::from_utf8_lossy(&l).into_owned();
        trace(&format!("window: {l}"));
        let Some(peer) = link.lock().unwrap().clone() else { continue };
        if let Some(uris) = l.strip_prefix("drop\t") {
            let files = vexyon_link::clip::parse_uris(&uris.replace('\t', "\n"));
            if !files.is_empty() {
                let _ = peer.offer(How::Dropped, &files);
            }
        } else if l == "leave" {
            let _ = peer.note("drag?");
        }
    }
}

fn to_window(sock: &UnixStream, line: &str) {
    trace(&format!("to the window: {line}"));
    let _ = (&*sock).write_all(format!("{line}\n").as_bytes());
}

fn carry(uri: String, vm: String, window: UnixStream, done: Arc<AtomicBool>) {
    let lib = match Lib::load() {
        Ok(l) => Arc::new(l),
        Err(e) => return eprintln!("vexyon-vm-link: {e}"),
    };
    let at = runtime(&vm);
    let mut desk: Option<Desk> = None;
    while !done.load(Ordering::Relaxed) {
        let mut port = match open(&lib, &uri, &vm) {
            Ok(p) => p,
            Err(Fail::Never(e)) => return eprintln!("vexyon-vm-link: files: {e}"),
            Err(Fail::Later(e)) => {
                eprintln!("vexyon-vm-link: files: {e}");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
        };
        let mut fresh = [0u8; 8];
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut fresh));
        let mut w = port.clone();
        // Waits here, asleep, until the guest tools answer.
        if vexyon_link::greet(&mut port, &mut w, fresh).is_ok() {
            let desk = desk.get_or_insert_with(|| {
                let d = Desk::new(at.clone());
                if let Ok(s) = window.try_clone() {
                    let l = d.link();
                    std::thread::spawn(move || from_window(s, l));
                }
                d
            });
            let (peer, events) = vexyon_link::start(port, w);
            let name = vm.clone();
            let saved = move |r: io::Result<Vec<PathBuf>>| match r {
                Ok(v) => {
                    let names: Vec<String> = v.iter().map(|x| basename(&from_os(x.as_os_str())).to_string()).collect();
                    let dir = v.first().and_then(|x| x.parent()).map(|d| from_os(d.as_os_str())).unwrap_or_default();
                    notify(&name, &format!("{} → {dir}", names.join(", ")));
                }
                Err(e) => notify(&name, &strerror(&e)),
            };
            let dragged = |v: Vec<PathBuf>| {
                let u: Vec<String> = v.iter().map(|f| vexyon_link::clip::uri(f)).collect();
                to_window(&window, &format!("drag\t{}", u.join("\t")));
            };
            to_window(&window, "up");
            desk.serve(peer, events, &at, saved, dragged, |_, _| {});
            to_window(&window, "down");
        } else {
            std::thread::sleep(Duration::from_secs(1)); // the VM is going away, or restarting
        }
    }
}

fn module() -> Option<String> {
    let me = from_os(std::env::current_exe().ok()?.as_os_str());
    let bin = env("VEXYON_BIN_DIR").unwrap_or_default();
    // NixOS: ../lib of the program. Arch: with the helpers.
    [join(dirname(dirname(&me)), "lib/libvexyon_viewer.so"), join(&bin, "libvexyon_viewer.so"), join(dirname(&me), "libvexyon_viewer.so")].into_iter().find(|p| is_file(p))
}

pub fn main(a: Vec<String>) -> i32 {
    let [vm, viewer, args @ ..] = a.as_slice() else {
        eprintln!("usage: vexyon-vm-link VM VIEWER [ARGS…]");
        return 2;
    };
    if vm.contains('/') || vm.starts_with('.') || vm.is_empty() {
        eprintln!("vexyon-vm-link: bad name");
        return 2;
    }
    let Ok((window, theirs)) = UnixStream::pair() else { return 1 };
    let mut cmd = Command::new(viewer);
    cmd.args(args).stdin(Stdio::null());
    // Drag and drop in the window: a GTK module, next to the helpers.
    if let Some(m) = module() {
        let old = env("GTK_MODULES").map(|o| format!("{o}:")).unwrap_or_default();
        cmd.env("GTK_MODULES", format!("{old}{m}")).env("VEXYON_LINK_FD", "3");
        let fd = theirs.as_raw_fd();
        // dup2 leaves the copy open in the viewer, and only there
        unsafe { cmd.pre_exec(move || if (if fd == 3 { libc::fcntl(3, libc::F_SETFD, 0) + 3 } else { libc::dup2(fd, 3) }) == 3 { Ok(()) } else { Err(io::Error::last_os_error()) }) };
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{viewer}: {}", strerror(&e));
            return 127;
        }
    };
    drop(theirs);
    let done = Arc::new(AtomicBool::new(false));
    let (uri, name, d) = (env("LIBVIRT_DEFAULT_URI").unwrap_or_else(|| "qemu:///system".into()), vm.clone(), done.clone());
    std::thread::spawn(move || carry(uri, name, window, d));
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
    done.store(true, Ordering::Relaxed);
    // The thread may be asleep in libvirt; what it leaves is only the mount.
    let at = runtime(vm);
    if at.exists() {
        quiet("fusermount3", &["-u", "-z", "-q", &from_os(at.as_os_str())]);
        let _ = std::fs::remove_dir(&at);
    }
    code
}
