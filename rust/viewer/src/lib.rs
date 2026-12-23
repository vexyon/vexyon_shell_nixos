//! A GTK module for virt-viewer: dragging files into the window of a VM and
//! out of it.
//!
//! GTK 3 loads it because vexyon-vm-link says so (GTK_MODULES); virt-viewer
//! itself is the distribution's, untouched. On its own SPICE only takes
//! single files in, never folders, and nothing out. While the guest tools
//! are connected, what is dropped on the display goes to them instead; when a
//! drag that started inside the VM leaves the window, they are asked what it
//! carries and it goes on here as a drag of this desktop.
//!
//! It talks to vexyon-vm-link in lines, over a socket (VEXYON_LINK_FD):
//!     in    up | down | drag<TAB>URI<TAB>URI…
//!     out   drop<TAB>URI… | leave
//!
//! Everything here runs in GTK's own thread. The functions are GTK's,
//! GLib's and spice-gtk's, already in the process: nothing to link.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr, CString};
use std::ptr::{null, null_mut};

type P = *mut c_void;

#[repr(C)]
struct TargetEntry {
    target: *mut c_char,
    flags: c_uint,
    info: c_uint,
}
#[repr(C)]
struct List {
    data: P,
    next: *mut List,
    prev: *mut List,
}

extern "C" {
    fn g_type_class_ref(t: usize) -> P;
    fn g_type_name_from_instance(o: P) -> *const c_char;
    fn g_signal_lookup(name: *const c_char, t: usize) -> c_uint;
    fn g_signal_add_emission_hook(id: c_uint, detail: u32, f: extern "C" fn(P, c_uint, P, P) -> c_int, data: P, free: P) -> c_ulong;
    fn g_signal_connect_data(o: P, name: *const c_char, f: P, data: P, free: P, flags: c_uint) -> c_ulong;
    fn g_signal_handlers_block_matched(o: P, mask: c_uint, id: c_uint, detail: u32, closure: P, f: P, data: P) -> c_uint;
    fn g_signal_handlers_unblock_matched(o: P, mask: c_uint, id: c_uint, detail: u32, closure: P, f: P, data: P) -> c_uint;
    fn g_signal_handler_block(o: P, h: c_ulong);
    fn g_signal_handler_unblock(o: P, h: c_ulong);
    fn g_value_get_object(v: P) -> P;
    fn g_object_get(o: P, name: *const c_char, ...);
    fn g_object_unref(o: P);
    fn g_strfreev(v: *mut *mut c_char);
    fn g_list_free(l: *mut List);
    fn g_unix_fd_add(fd: c_int, cond: c_uint, f: extern "C" fn(c_int, c_uint, P) -> c_int, data: P) -> c_uint;
    fn gtk_widget_get_type() -> usize;
    fn gtk_selection_data_get_uris(d: P) -> *mut *mut c_char;
    fn gtk_selection_data_set_uris(d: P, uris: *mut *mut c_char) -> c_int;
    fn gtk_drag_finish(ctx: P, ok: c_int, del: c_int, time: u32);
    fn gtk_drag_get_source_widget(ctx: P) -> P;
    fn gtk_drag_begin_with_coordinates(w: P, targets: P, actions: c_uint, button: c_int, e: P, x: c_int, y: c_int) -> P;
    fn gtk_target_list_new(t: *const TargetEntry, n: c_uint) -> P;
    fn gtk_target_list_unref(t: P);
    fn gdk_event_get_device(e: P) -> P;
    fn gdk_window_get_device_position(w: P, d: P, x: *mut c_int, y: *mut c_int, mask: *mut c_uint) -> P;
    fn gtk_widget_get_window(w: P) -> P;
    fn gdk_event_get_button(e: P, b: *mut c_uint) -> c_int;
    fn gdk_event_copy(e: P) -> P;
    fn gdk_event_free(e: P);
}

const MATCH_ID: c_uint = 1;
const MATCH_DATA: c_uint = 16;
const COPY: c_uint = 2; // GDK_ACTION_COPY
const BUTTON1: c_uint = 1 << 8; // GDK_BUTTON1_MASK

struct Display {
    w: P,
    drop: c_ulong,
    ours: bool,
}
#[derive(Default)]
struct St {
    fd: c_int,
    up: bool,
    displays: Vec<Display>,
    /// the display where the left button went down and is still down
    held: Option<P>,
    last: Option<P>, // GdkEvent, ours
    drag: Vec<CString>,
    buf: Vec<u8>,
}
// Only ever touched from GTK's thread.
thread_local!(static ST: RefCell<St> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut St) -> T) -> Option<T> {
    // GTK can call back while a call of ours is on the way
    ST.with(|s| s.try_borrow_mut().ok().map(|mut s| f(&mut s)))
}

fn say(line: &[u8]) {
    let fd = with(|s| s.fd).unwrap_or(-1);
    let mut l = line.to_vec();
    l.push(b'\n');
    let mut at = 0;
    while at < l.len() {
        let n = unsafe { libc::send(fd, l[at..].as_ptr().cast(), l.len() - at, libc::MSG_NOSIGNAL) };
        if n <= 0 {
            return;
        }
        at += n as usize;
    }
}

/// SPICE's own way of taking files, on or off; ours the other way round.
/// SPICE's handler is the one connected with no data (GLib will not look for
/// one by its signal alone); ours has some.
fn choose(d: &mut Display, ours: bool) {
    if std::mem::replace(&mut d.ours, ours) == ours {
        return;
    }
    unsafe {
        let id = g_signal_lookup(c"drag-data-received".as_ptr(), gtk_widget_get_type());
        if ours {
            // not there: a spice-gtk that does it another way, left alone
            d.ours = g_signal_handlers_block_matched(d.w, MATCH_ID | MATCH_DATA, id, 0, null_mut(), null_mut(), null_mut()) > 0;
            if d.ours {
                g_signal_handler_unblock(d.w, d.drop);
            }
        } else {
            g_signal_handlers_unblock_matched(d.w, MATCH_ID | MATCH_DATA, id, 0, null_mut(), null_mut(), null_mut());
            g_signal_handler_block(d.w, d.drop);
        }
    }
}

extern "C" fn dropped(w: P, ctx: P, _x: c_int, _y: c_int, data: P, _info: c_uint, time: u32, _: P) {
    unsafe {
        // Let go over the window it came from: it goes nowhere.
        let back = gtk_drag_get_source_widget(ctx) == w;
        let uris = if back { null_mut() } else { gtk_selection_data_get_uris(data) };
        let mut line = b"drop".to_vec();
        if !uris.is_null() {
            for i in 0.. {
                let u = *uris.add(i);
                if u.is_null() {
                    break;
                }
                line.push(b'\t');
                line.extend(CStr::from_ptr(u).to_bytes());
            }
            g_strfreev(uris);
        }
        let ok = line.len() > 4;
        if ok {
            say(&line);
        }
        gtk_drag_finish(ctx, ok as c_int, 0, time);
    }
}

extern "C" fn pressed(w: P, e: P, _: P) -> c_int {
    let mut b = 0;
    if unsafe { gdk_event_get_button(e, &mut b) } != 0 && b == 1 {
        with(|s| s.held = Some(w));
    }
    0
}

extern "C" fn released(_: P, e: P, _: P) -> c_int {
    let mut b = 0;
    if unsafe { gdk_event_get_button(e, &mut b) } != 0 && b == 1 {
        with(|s| s.held = None);
    }
    0
}

/// The pointer goes out of the display. If the button is down, something may
/// be on its way out: the guest knows. (From here on spice-gtk lets go of the
/// pointer, and this window hears nothing more of it, not even the button.)
extern "C" fn left(w: P, e: P, _: P) -> c_int {
    let ask = with(|s| {
        if !(s.up && s.held == Some(w)) {
            return false;
        }
        unsafe {
            if let Some(old) = s.last.replace(gdk_event_copy(e)) {
                gdk_event_free(old);
                return false; // asked already, and not back inside since
            }
        }
        true
    });
    if ask == Some(true) {
        say(b"leave");
    }
    0
}

/// Back inside before the guest answered: never mind.
extern "C" fn entered(_: P, _: P, _: P) -> c_int {
    with(|s| {
        if let Some(e) = s.last.take() {
            unsafe { gdk_event_free(e) };
        }
    });
    0
}

/// Is the left button down now? GDK knows, whatever this window heard.
unsafe fn pressing(w: P, e: P) -> bool {
    let (win, dev) = (gtk_widget_get_window(w), gdk_event_get_device(e));
    let mut mask = 0;
    if !win.is_null() && !dev.is_null() {
        gdk_window_get_device_position(win, dev, null_mut(), null_mut(), &mut mask);
    }
    mask & BUTTON1 != 0
}

/// The guest never sees the button go up: the drag is this desktop's now.
unsafe fn let_go(display: P) {
    let mut session: P = null_mut();
    g_object_get(display, c"session".as_ptr(), &mut session as *mut P, null::<c_char>());
    if session.is_null() {
        return;
    }
    let f = |n: &CStr| libc::dlsym(libc::RTLD_DEFAULT, n.as_ptr());
    let list = f(c"spice_session_get_channels");
    let up = [f(c"spice_inputs_channel_button_release"), f(c"spice_inputs_button_release")].into_iter().find(|p| !p.is_null());
    if let (false, Some(up)) = (list.is_null(), up) {
        let list: extern "C" fn(P) -> *mut List = std::mem::transmute(list);
        let up: extern "C" fn(P, c_int, c_int) = std::mem::transmute(up);
        let l = list(session);
        let mut i = l;
        while !i.is_null() {
            if CStr::from_ptr(g_type_name_from_instance((*i).data)).to_bytes() == b"SpiceInputsChannel" {
                up((*i).data, 1, 0);
            }
            i = (*i).next;
        }
        g_list_free(l);
    }
    g_object_unref(session);
}

fn begin(uris: Vec<CString>) {
    let Some(Some((w, e))) = with(|s| {
        let w = s.held?;
        let e = s.last.take()?;
        s.held = None;
        s.drag = uris;
        Some((w, e))
    }) else { return };
    unsafe {
        if !pressing(w, e) {
            gdk_event_free(e);
            return let_go(w); // let go meanwhile, outside
        }
        let t = [TargetEntry { target: c"text/uri-list".as_ptr() as *mut c_char, flags: 0, info: 0 }];
        let list = gtk_target_list_new(t.as_ptr(), 1);
        gtk_drag_begin_with_coordinates(w, list, COPY, 1, e, -1, -1);
        gtk_target_list_unref(list);
        gdk_event_free(e);
        let_go(w);
    }
}

extern "C" fn give(_: P, _ctx: P, data: P, _info: c_uint, _time: c_uint, _: P) {
    let uris = with(|s| s.drag.clone()).unwrap_or_default();
    let mut v: Vec<*mut c_char> = uris.iter().map(|u| u.as_ptr() as *mut c_char).collect();
    v.push(null_mut());
    unsafe { gtk_selection_data_set_uris(data, v.as_mut_ptr()) };
}

extern "C" fn heard(fd: c_int, _: c_uint, _: P) -> c_int {
    let mut b = [0u8; 8192];
    let n = unsafe { libc::recv(fd, b.as_mut_ptr().cast(), b.len(), libc::MSG_DONTWAIT) };
    if n == 0 || (n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock) {
        state(false);
        return 0; // no more of this
    }
    let lines: Vec<Vec<u8>> = with(|s| {
        s.buf.extend(&b[..n.max(0) as usize]);
        let mut out = vec![];
        while let Some(i) = s.buf.iter().position(|&c| c == b'\n') {
            out.push(s.buf.drain(..=i).take(i).collect());
        }
        out
    }).unwrap_or_default();
    for l in lines {
        let mut p = l.split(|&c| c == b'\t');
        match p.next() {
            Some(b"up") => state(true),
            Some(b"down") => state(false),
            Some(b"drag") => begin(p.filter_map(|u| CString::new(u).ok()).collect()),
            _ => {}
        }
    }
    1
}

fn state(up: bool) {
    with(|s| {
        s.up = up;
        s.displays.iter_mut().for_each(|d| choose(d, up));
    });
}

extern "C" fn gone(w: P, _: P) {
    with(|s| {
        s.displays.retain(|d| d.w != w);
        if s.held == Some(w) {
            s.held = None;
        }
    });
}

/// Every widget that appears goes by here; the displays of a VM stay.
extern "C" fn appeared(_: P, _: c_uint, values: P, _: P) -> c_int {
    unsafe {
        let w = g_value_get_object(values);
        if w.is_null() || CStr::from_ptr(g_type_name_from_instance(w)).to_bytes() != b"SpiceDisplay" {
            return 1;
        }
        with(|s| {
            if s.displays.iter().any(|d| d.w == w) {
                return;
            }
            let on = |n: &CStr, f: P| g_signal_connect_data(w, n.as_ptr(), f, 1 as P, null_mut(), 0);
            on(c"button-press-event", pressed as P);
            on(c"button-release-event", released as P);
            on(c"leave-notify-event", left as P);
            on(c"enter-notify-event", entered as P);
            on(c"drag-data-get", give as P);
            on(c"destroy", gone as P);
            let mut d = Display { w, drop: on(c"drag-data-received", dropped as P), ours: false };
            g_signal_handler_block(w, d.drop);
            choose(&mut d, s.up);
            s.displays.push(d);
        });
    }
    1
}

/// # Safety
/// Called by GTK, once, in its thread.
#[no_mangle]
pub unsafe extern "C" fn gtk_module_init(_: *mut c_int, _: *mut *mut *mut c_char) {
    let Some(fd) = std::env::var("VEXYON_LINK_FD").ok().and_then(|v| v.parse::<c_int>().ok()) else { return };
    with(|s| s.fd = fd);
    let t = gtk_widget_get_type();
    g_type_class_ref(t);
    g_signal_add_emission_hook(g_signal_lookup(c"map".as_ptr(), t), 0, appeared, null_mut(), null_mut());
    g_unix_fd_add(fd, 1 | 16, heard, null_mut()); // G_IO_IN | G_IO_HUP
}
