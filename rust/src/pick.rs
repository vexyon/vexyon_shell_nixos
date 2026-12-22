//! vexyon-pick — ask the Vexyon file manager for files, a folder or where to
//! save.
//!
//!     vexyon-pick folder|file|files|save START_DIR [TITLE] [NAME]
//!         folder, file, save: the chosen path on one line
//!         files:              each chosen path followed by a NUL
//!     vexyon-pick --json OPTIONS     the shell's answer as JSON, for
//!                                    vexyon-portal: {"ok":true,"paths":[…]}
//!                                    OPTIONS: {"mode","dir","title","name",
//!                                    "filters":[{"name","patterns":[…]}],"filter"}
//! Exit: 0 chosen, 1 cancelled, 2 no Vexyon shell to ask.
//!
//! The answer comes through a FIFO of this process: services/FilePicker.qml
//! writes it when the window closes. Nothing stays running.

use crate::util::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

fn die(msg: &str) -> i32 {
    eprintln!("vexyon-pick: {msg}");
    2
}

fn ipc(args: &[&str]) -> bool {
    let qml = env("VEXYON_QML_ROOT").unwrap_or_else(|| format!("{}/.config/vexyon", home()));
    let shell = format!("{qml}/shell.qml");
    let mut a = vec!["-p", &shell, "ipc", "call", "vexyon"];
    a.extend(args);
    quiet_ok("qs", &a)
}

/// Deletes the FIFO however this ends.
struct Fifo(String);

impl Drop for Fifo {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(p(&self.0));
    }
}

/// Everything written to the FIFO until the writer closes it. None when a
/// signal arrives or after six hours (a shell that died with the window open).
/// The signals stay blocked except inside ppoll, so one that arrives between
/// a check and the wait is not lost.
fn wait_answer(fd: i32, open: &libc::sigset_t) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(6 * 3600);
    loop {
        let left = end.checked_duration_since(std::time::Instant::now())?;
        let t = libc::timespec { tv_sec: left.as_secs() as _, tv_nsec: 0 };
        let mut pf = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: every pointer is to a live local.
        let n = unsafe { libc::ppoll(&mut pf, 1, &t, open) };
        if STOP.load(Ordering::Relaxed) {
            return None;
        }
        if n <= 0 {
            continue;
        }
        let mut buf = [0u8; 65536];
        // SAFETY: reads at most buf.len() bytes into buf.
        match unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) } {
            0 => return Some(out),
            n if n > 0 => out.extend_from_slice(&buf[..n as usize]),
            _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock => {}
            _ => return None,
        }
    }
}

pub fn main(args: Vec<String>) -> i32 {
    let get = |i: usize| args.get(i).cloned().unwrap_or_default();
    let raw = get(0) == "--json";
    let opts: Value = if raw {
        match serde_json::from_str(if args.len() > 1 { &args[1] } else { "{}" }) {
            Ok(v) => v,
            Err(_) => return die("bad options"),
        }
    } else {
        if !["folder", "file", "files", "save"].contains(&get(0).as_str()) {
            return die("usage: vexyon-pick folder|file|files|save START_DIR [TITLE] [NAME]");
        }
        let dir = if get(1).is_empty() { home() } else { get(1) };
        json!({"mode": get(0), "dir": dir, "title": get(2), "name": get(3)})
    };

    let rt = env("XDG_RUNTIME_DIR").unwrap_or_else(|| format!("/run/user/{}", uid()));
    let dir = format!("{rt}/vexyon-pick");
    {
        use std::os::unix::fs::DirBuilderExt;
        if !is_dir(&dir) && std::fs::DirBuilder::new().mode(0o700).create(p(&dir)).is_err() && !is_dir(&dir) {
            return die(&format!("cannot create {dir}"));
        }
    }
    let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let id = format!("p{}-{ns}", std::process::id());
    let fifo = Fifo(format!("{dir}/{id}"));
    let Ok(path) = std::ffi::CString::new(enc(&fifo.0)) else { return die("bad path") };
    let mut open: libc::sigset_t;
    // Opened for reading at once and without blocking: the shell can then
    // write whenever it wants, and a poll only reports the end once a writer
    // has been there.
    // SAFETY: valid NUL-terminated path; the signal sets are initialised by
    // sigemptyset / sigprocmask before use; the handler only sets a flag.
    let fd = unsafe {
        open = std::mem::zeroed();
        let mut block: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut block);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut block, s);
            libc::signal(s, on_signal as extern "C" fn(i32) as libc::sighandler_t);
        }
        if libc::mkfifo(path.as_ptr(), 0o600) != 0 {
            return die(&format!("cannot create {}", fifo.0));
        }
        let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC);
        // after this, `qs` must not inherit them blocked: see below
        libc::sigprocmask(libc::SIG_BLOCK, &block, &mut open);
        fd
    };
    if fd < 0 {
        return die(&format!("cannot open {}", fifo.0));
    }
    // (std::process::Command resets the child's signal mask, so `qs` starts
    // with the signals unblocked.)
    if !ipc(&["pick", &id, &opts.to_string()]) {
        return die("the Vexyon shell is not running");
    }
    let Some(ans) = wait_answer(fd, &open) else {
        // Stopped while waiting (the portal's Close: the app withdrew its
        // request): the window closes without answering.
        ipc(&["unpick", &id]);
        return 1;
    };
    drop(fifo);
    let text = dec(&ans);
    let v: Value = serde_json::from_str(text.trim()).unwrap_or(Value::Null);
    let ok = v.get("ok") == Some(&Value::Bool(true));
    if raw {
        let _ = put(&format!("{}\n", text.trim_end_matches('\n')));
        return !ok as i32;
    }
    if !ok {
        return 1;
    }
    let paths: Vec<&str> =
        v.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let _ = if get(0) == "files" {
        put(&paths.iter().map(|x| format!("{x}\0")).collect::<String>())
    } else {
        put(&format!("{}\n", paths.first().unwrap_or(&"")))
    };
    0
}
