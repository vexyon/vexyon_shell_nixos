//! vexyon-portal: the Vexyon file manager as the system's file chooser.
//!
//! An xdg-desktop-portal backend (org.freedesktop.impl.portal.FileChooser,
//! bus name org.freedesktop.impl.portal.desktop.vexyon). When an app asks the
//! desktop portal for a file (a browser's "Upload", "Save as", a GTK or Qt
//! app using portals), xdg-desktop-portal starts this through D-Bus and calls
//! OpenFile / SaveFile / SaveFiles; each call runs `vexyon-pick --json`, which
//! opens a Vexyon file manager window in pick mode and returns what was
//! chosen. No request for 30 s: it exits, and D-Bus starts it again next time.
//! With no Vexyon shell to ask, the request goes to xdg-desktop-portal-gtk.

use dbus::arg::{PropMap, RefArg, Variant};
use dbus::blocking::stdintf::org_freedesktop_dbus::RequestNameReply;
use dbus::channel::Channel;
use dbus::message::MessageType;
use dbus::{Message, Path};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vexyon_tools::util::*;

const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.vexyon";
const IFACE: &str = "org.freedesktop.impl.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const FALLBACK: &str = "org.freedesktop.impl.portal.desktop.gtk";
const OBJ_PATH: &str = "/org/freedesktop/portal/desktop";
const IDLE: Duration = Duration::from_secs(30);

// Portal responses
const OK: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

/// vexyon-pick: beside this file (both installs), else on PATH.
fn find_pick() -> Option<String> {
    let here = std::env::current_exe().ok().map(|e| from_os(e.as_os_str())).unwrap_or_default();
    let dirs = [dirname(&here).to_string(), env("VEXYON_BIN_DIR").unwrap_or_default()];
    dirs.iter()
        .filter(|d| !d.is_empty())
        .map(|d| join(d, "vexyon-pick"))
        .find(|c| is_file(c))
        .or_else(|| which("vexyon-pick"))
        .or_else(|| Some(format!("{}/.config/vexyon/bin/vexyon-pick", home())).filter(|c| is_file(c)))
}

/// An `ay` option (NUL-terminated path).
fn path_opt(o: &PropMap, k: &str) -> Option<String> {
    let b = ay(&o.get(k)?.0)?;
    let b = b.split(|c| *c == 0).next()?;
    (!b.is_empty()).then(|| dec(b))
}

fn ay(v: &dyn RefArg) -> Option<Vec<u8>> {
    Some(v.as_iter()?.filter_map(|x| x.as_u64().map(|n| n as u8)).collect())
}

fn text(o: &PropMap, k: &str) -> String {
    o.get(k).and_then(|v| v.0.as_str()).unwrap_or("").to_string()
}

fn flag(o: &PropMap, k: &str) -> bool {
    o.get(k).and_then(|v| v.0.as_i64()).unwrap_or(0) != 0
}

/// a(sa(us)) -> [{name, patterns}] with the glob patterns (type 0). A filter
/// made only of mime types (type 1) has none and shows everything.
fn filters(o: &PropMap) -> Vec<Value> {
    let rules = |r: &dyn RefArg| -> Vec<String> {
        r.as_iter()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let mut i = e.as_iter()?;
                let kind = i.next()?.as_u64()?;
                let pat = i.next()?.as_str()?.to_string();
                (kind == 0).then_some(pat)
            })
            .collect()
    };
    let one = |f: &dyn RefArg| {
        let mut i = f.as_iter()?;
        let name = i.next()?.as_str()?.to_string();
        Some(json!({"name": name, "patterns": rules(i.next()?)}))
    };
    o.get("filters").and_then(|v| v.0.as_iter()).into_iter().flatten().filter_map(one).collect()
}

/// What the file manager is asked for.
fn request(method: &str, title: &str, o: &PropMap) -> Value {
    let mut r = json!({"title": title});
    let mut folder = path_opt(o, "current_folder");
    r["mode"] = json!(match method {
        "OpenFile" if flag(o, "directory") => "folder",
        "OpenFile" if flag(o, "multiple") => "files",
        "OpenFile" => "file",
        "SaveFile" => "save",
        _ => "folder", // SaveFiles: a folder; the app's file names go into it
    });
    if method == "SaveFile" {
        let mut name = text(o, "current_name");
        if let Some(c) = path_opt(o, "current_file") {
            folder = Some(dirname(&c).to_string());
            name = basename(&c).to_string();
        }
        r["name"] = json!(name);
    }
    r["dir"] = json!(folder.filter(|f| is_dir(f)).unwrap_or_else(home));
    let f = filters(o);
    if !f.is_empty() && r["mode"] != "folder" {
        let cur = o.get("current_filter").and_then(|v| v.0.as_iter()?.next()?.as_str().map(str::to_string));
        r["filter"] = json!(f.iter().position(|x| x["name"].as_str() == cur.as_deref()).unwrap_or(0));
        r["filters"] = json!(f);
    }
    r
}

fn uri(path: &str) -> String {
    vexyon_tools::fm_helper::path_to_uri(path)
}

struct Request {
    /// the call that is waiting for an answer
    call: Message,
    method: String,
    pid: Option<u32>,
    /// serial of the same call sent on to the GTK portal
    fwd: Option<u32>,
}

/// vexyon-pick ended: (request, exit code, what it printed)
type Done = (String, i32, Vec<u8>);

struct Portal {
    bus: Channel,
    pick: Option<String>,
    active: HashMap<String, Request>,
    done: mpsc::Sender<Done>,
    wake: i32,
}

impl Portal {
    fn answer(&self, call: &Message, code: u32, results: PropMap) {
        let _ = self.bus.send(call.method_return().append2(code, results));
    }

    fn start(&mut self, call: Message) {
        let method = call.member().map(|m| m.to_string()).unwrap_or_default();
        let (handle, title, opts) = {
            let mut i = call.iter_init();
            let r = (|| {
                let h: Path = i.read().ok()?;
                let _app: String = i.read().ok()?;
                let _parent: String = i.read().ok()?;
                let title: String = i.read().ok()?;
                let opts: PropMap = i.read().ok()?;
                Some((h.to_string(), title, opts))
            })();
            match r {
                Some(r) => r,
                None => {
                    let e = call.error(&"org.freedesktop.DBus.Error.InvalidArgs".into(), c"bad arguments");
                    let _ = self.bus.send(e);
                    return;
                }
            }
        };
        let req = request(&method, &title, &opts);
        let child = self.pick.as_ref().and_then(|x| {
            cmd(x, &["--json", &req.to_string()]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().ok()
        });
        let mut r = Request { call, method, pid: None, fwd: None };
        match child {
            Some(mut c) => {
                r.pid = Some(c.id());
                let (tx, wake, h) = (self.done.clone(), self.wake, handle.clone());
                std::thread::spawn(move || {
                    let mut out = Vec::new();
                    if let Some(mut o) = c.stdout.take() {
                        let _ = o.read_to_end(&mut out);
                    }
                    let code = c.wait().ok().and_then(|s| s.code()).unwrap_or(1);
                    let _ = tx.send((h, code, out));
                    // SAFETY: an eventfd that lives as long as the program.
                    unsafe { libc::eventfd_write(wake, 1) };
                });
            }
            None => r.fwd = self.forward(&r.call),
        }
        self.active.insert(handle, r);
    }

    /// No Vexyon shell to ask (not running, restarting) or no vexyon-pick:
    /// hand the same request to xdg-desktop-portal-gtk, so a dialog still
    /// opens instead of the app getting nothing.
    fn forward(&self, call: &Message) -> Option<u32> {
        let mut m = Message::new_method_call(FALLBACK, OBJ_PATH, IFACE, call.member()?.to_string()).ok()?;
        // MessageItem keeps every type exactly, however nested
        for item in call.get_items() {
            m.append_items(&[item]);
        }
        self.bus.send(m).ok()
    }

    fn finished(&mut self, (handle, code, out): Done) {
        let Some(r) = self.active.get_mut(&handle) else { return }; // answered by Close
        r.pid = None;
        if code == 2 {
            let call = r.call.duplicate();
            if let Ok(call) = call {
                let fwd = self.forward(&call);
                if fwd.is_some() {
                    self.active.get_mut(&handle).unwrap().fwd = fwd;
                    return;
                }
            }
        }
        let Some(r) = self.active.remove(&handle) else { return };
        // through dec, as vexyon-pick printed it: a path may not be UTF-8
        let ans: Value = serde_json::from_str(dec(&out).trim()).unwrap_or(Value::Null);
        if ans.get("ok") != Some(&json!(true)) {
            return self.answer(&r.call, CANCELLED, PropMap::new());
        }
        let mut paths: Vec<String> =
            ans["paths"].as_array().into_iter().flatten().filter_map(|x| Some(x.as_str()?.to_string())).collect();
        if r.method == "SaveFiles" && !paths.is_empty() {
            let mut i = r.call.iter_init();
            for _ in 0..4 {
                i.next();
            }
            let files: Vec<Vec<u8>> = i
                .read::<PropMap>()
                .ok()
                .and_then(|o| Some(o.get("files")?.0.as_iter()?.filter_map(ay).collect()))
                .unwrap_or_default();
            let dir = paths[0].clone();
            paths = files
                .iter()
                .map(|f| basename(&dec(f.split(|c| *c == 0).next().unwrap_or(&[]))).to_string())
                .filter(|n| !n.is_empty() && n != "." && n != "..")
                .map(|n| join(&dir, &n))
                .collect();
        }
        let uris: Vec<String> = paths.iter().map(|x| uri(x)).collect();
        let mut res = PropMap::new();
        res.insert("uris".into(), Variant(Box::new(uris)));
        self.answer(&r.call, OK, res);
    }

    /// The app withdrew the request: stop vexyon-pick (its window closes) and
    /// answer the pending call at once, as xdg-desktop-portal-gtk does.
    fn close(&mut self, m: &Message, handle: &str) {
        let _ = self.bus.send(m.method_return());
        let Some(r) = self.active.remove(handle) else { return };
        if r.fwd.is_some() {
            if let Ok(mut c) = Message::new_method_call(FALLBACK, handle, REQUEST, "Close") {
                c.set_no_reply(true);
                let _ = self.bus.send(c);
            }
        } else if let Some(pid) = r.pid {
            // SAFETY: a plain signal to our own child, not yet waited for:
            // `pid` is cleared as soon as its end is known.
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
        self.answer(&r.call, FAILED, PropMap::new());
    }

    /// The GTK portal's answer to a request sent on to it.
    fn fallback_answered(&mut self, m: &Message) {
        let serial = m.get_reply_serial();
        let Some(h) = self.active.iter().find(|(_, r)| r.fwd.is_some() && r.fwd == serial).map(|(h, _)| h.clone()) else {
            return;
        };
        let r = self.active.remove(&h).unwrap();
        if m.msg_type() == MessageType::Error {
            return self.answer(&r.call, FAILED, PropMap::new());
        }
        let mut a = r.call.method_return();
        a.append_items(&m.get_items());
        let _ = self.bus.send(a);
    }

    fn message(&mut self, m: Message) -> bool {
        match m.msg_type() {
            MessageType::MethodReturn | MessageType::Error => self.fallback_answered(&m),
            // another program took the name: there is nothing left to serve
            MessageType::Signal if m.member().as_deref() == Some("NameLost") => {
                return m.read1::<&str>().ok() != Some(BUS_NAME);
            }
            MessageType::MethodCall => {
                let s = |x: Option<String>| x.unwrap_or_default();
                let (path, iface, member) =
                    (s(m.path().map(|x| x.to_string())), s(m.interface().map(|x| x.to_string())), s(m.member().map(|x| x.to_string())));
                let ours = iface.is_empty() || iface == IFACE;
                match member.as_str() {
                    "OpenFile" | "SaveFile" | "SaveFiles" if path == OBJ_PATH && ours => self.start(m),
                    "Close" if self.active.contains_key(&path) && (iface.is_empty() || iface == REQUEST) => {
                        self.close(&m, &path)
                    }
                    "Introspect" if iface == "org.freedesktop.DBus.Introspectable" => {
                        let _ = self.bus.send(m.method_return().append1(introspect(&path, self.active.contains_key(&path))));
                    }
                    _ => {
                        if let Some(r) = dbus::channel::default_reply(&m) {
                            let _ = self.bus.send(r);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }
}

fn introspect(path: &str, is_request: bool) -> String {
    let arg = |t: &str, n: &str, d: &str| format!("<arg type=\"{t}\" name=\"{n}\" direction=\"{d}\"/>");
    let body = if path == OBJ_PATH {
        let args: String = [("o", "handle"), ("s", "app_id"), ("s", "parent_window"), ("s", "title"), ("a{sv}", "options")]
            .iter()
            .map(|(t, n)| arg(t, n, "in"))
            .chain([arg("u", "response", "out"), arg("a{sv}", "results", "out")])
            .collect();
        let methods: String =
            ["OpenFile", "SaveFile", "SaveFiles"].iter().map(|m| format!("<method name=\"{m}\">{args}</method>")).collect();
        format!("<interface name=\"{IFACE}\">{methods}</interface>")
    } else if is_request {
        format!("<interface name=\"{REQUEST}\"><method name=\"Close\"/></interface>")
    } else if let Some(next) = format!("{OBJ_PATH}/").strip_prefix(&format!("{}/", path.trim_end_matches('/'))) {
        format!("<node name=\"{}\"/>", next.split('/').next().unwrap_or(""))
    } else {
        String::new()
    };
    format!("<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>{body}</node>\n")
}

fn run() -> Result<(), dbus::Error> {
    let mut bus = Channel::get_private(dbus::channel::BusType::Session)?;
    // DO_NOT_QUEUE: one of these at a time
    let m = Message::new_method_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName")
        .map_err(|e| dbus::Error::new_failed(&e))?
        .append2(BUS_NAME, 4u32);
    let r = bus.send_with_reply_and_block(m, Duration::from_secs(25))?;
    if r.read1::<u32>().ok() != Some(RequestNameReply::PrimaryOwner as u32) {
        return Ok(());
    }
    bus.set_watch_enabled(true);
    let (tx, rx) = mpsc::channel();
    // SAFETY: a plain eventfd, checked below.
    let wake = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if wake < 0 {
        return Err(dbus::Error::new_failed("eventfd"));
    }
    let fd = bus.watch().fd.as_raw_fd();
    let mut portal = Portal { bus, pick: find_pick(), active: HashMap::new(), done: tx, wake };
    let mut idle = Instant::now();
    loop {
        while let Some(m) = portal.bus.pop_message() {
            idle = Instant::now();
            if !portal.message(m) {
                return Ok(());
            }
        }
        while let Ok(d) = rx.try_recv() {
            idle = Instant::now();
            portal.finished(d);
        }
        portal.bus.flush();
        // Asleep until D-Bus or a child has something; only without requests
        // is there a limit, and then it ends.
        let ms = if portal.active.is_empty() {
            match IDLE.checked_sub(idle.elapsed()) {
                Some(left) => left.as_millis() as i32 + 1,
                None => return Ok(()),
            }
        } else {
            -1
        };
        let mut f = [
            libc::pollfd { fd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: wake, events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: two valid pollfds; the 8 bytes an eventfd gives.
        unsafe {
            libc::poll(f.as_mut_ptr(), 2, ms);
            let mut n = 0u64;
            libc::eventfd_read(wake, &mut n);
        }
        if portal.bus.read_write(Some(Duration::ZERO)).is_err() {
            return Ok(()); // the session's bus is gone
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("vexyon-portal: {e}");
        std::process::exit(1);
    }
}
