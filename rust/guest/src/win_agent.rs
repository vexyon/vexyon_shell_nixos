//! The agent of the Windows session: files copied here go to the host, and
//! the host's can be pasted here.
//!
//! What the host copied is put on the clipboard as VIRTUAL files: Explorer
//! asks for their contents when somebody pastes, shows its own progress and
//! can be cancelled. Nothing crosses before.

use crate::win::log;
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::mem::ManuallyDrop;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use vexyon_link::{local_name, Entry, Event, How, Kind, Offer, Peer, CHUNK};
use windows::core::{implement, w, Error, Interface, Ref, BOOL, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::{mouse_event, MOUSEEVENTF_MOVE};
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW};
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

type R<T> = windows::core::Result<T>;
const CLASS: PCWSTR = w!("VexyonGuestAgent");
/// Something of the link is waiting in the queue.
const WM_LINK: u32 = WM_APP + 1;

// ---- the port ----------------------------------------------------------------

/// Overlapped: on an ordinary handle Windows would not let one thread write
/// while another waits to read.
struct Handle(HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
struct Event1(HANDLE);
unsafe impl Send for Event1 {}
struct Port(Arc<Handle>, Event1);

impl Port {
    fn new(h: Arc<Handle>) -> R<Port> {
        Ok(Port(h, Event1(unsafe { CreateEventW(None, true, false, None)? })))
    }
    fn open() -> R<Port> {
        Port::new(Arc::new(Handle(crate::win_service::ask()?)))
    }
    fn finish(&self, started: R<()>, o: &OVERLAPPED) -> io::Result<usize> {
        if let Err(e) = started {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(io::Error::other(e));
            }
        }
        let mut n = 0;
        unsafe { GetOverlappedResult(self.0 .0, o, &mut n, true) }.map_err(io::Error::other)?;
        Ok(n as usize)
    }
}
impl Read for Port {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut o = OVERLAPPED { hEvent: self.1 .0, ..Default::default() };
        let r = unsafe { ReadFile(self.0 .0, Some(b), None, Some(&mut o)) };
        self.finish(r, &o)
    }
}
impl Write for Port {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let mut o = OVERLAPPED { hEvent: self.1 .0, ..Default::default() };
        let b = &b[..b.len().min(256 << 10)];
        let r = unsafe { WriteFile(self.0 .0, Some(b), None, Some(&mut o)) };
        self.finish(r, &o)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

enum Msg {
    Up(Peer),
    Offer(Offer),
    /// The pointer left the VM's window with the button down.
    Drag,
    Down,
}

/// Greets the host, again and again: it comes and goes with the VM's window.
fn link(window: isize, tx: std::sync::mpsc::Sender<Msg>) {
    let tell = |m: Msg| {
        let _ = tx.send(m);
        let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_LINK, WPARAM(0), LPARAM(0)) };
    };
    let mut said = String::new();
    // Closed a moment ago, the port may not open yet; without one at all,
    // there is no hurry.
    let mut tries = 0;
    loop {
        let port = Port::open().and_then(|p| Ok((Port::new(p.0.clone())?, p)));
        let (mut r, mut w) = match port {
            Ok(p) => p,
            Err(e) => {
                let e = format!("port: {e}");
                if e != said {
                    log(&e);
                    said = e;
                }
                tries += 1;
                std::thread::sleep(Duration::from_secs(if tries < 10 { 1 } else { 5 }));
                continue;
            }
        };
        tries = 0;
        if let Err(e) = vexyon_link::answer(&mut r, &mut w) {
            let e = format!("host: {e}");
            if e != said {
                log(&e);
                said = e;
            }
            drop((r, w));
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let (peer, events) = vexyon_link::start(r, w);
        tell(Msg::Up(peer.clone()));
        for e in events {
            match e {
                Event::Offer(o) if o.how == How::Dropped => {
                    let p = peer.clone();
                    std::thread::spawn(move || {
                        let r = desktop().map_err(io::Error::other).and_then(|d| p.save(&o, &d));
                        log(&format!("dropped: {r:?}"));
                    });
                }
                Event::Offer(o) => tell(Msg::Offer(o)),
                Event::Note(n) if n == "drag?" => tell(Msg::Drag),
                Event::Note(_) => {}
                Event::Closed => break,
            }
        }
        tell(Msg::Down);
    }
}

fn known(id: &windows::core::GUID) -> R<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let s = std::ffi::OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Ok(s.into())
    }
}
fn desktop() -> R<PathBuf> {
    known(&FOLDERID_Desktop)
}

// ---- the host's files, for whoever pastes ------------------------------------------

struct Item {
    /// in the offer
    remote: String,
    /// under the folder it is pasted in
    local: String,
    entry: Entry,
}

#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Files {
    peer: Peer,
    offer: Offer,
    items: OnceLock<Vec<Item>>,
    busy: AtomicBool,
}

fn formats() -> [u16; 3] {
    unsafe {
        [RegisterClipboardFormatW(w!("FileGroupDescriptorW")), RegisterClipboardFormatW(w!("FileContents")), RegisterClipboardFormatW(w!("Preferred DropEffect"))]
            .map(|f| f as u16)
    }
}

fn global(b: &[u8]) -> R<STGMEDIUM> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, b.len().max(1))?;
        std::ptr::copy_nonoverlapping(b.as_ptr(), GlobalLock(h) as *mut u8, b.len());
        let _ = GlobalUnlock(h);
        Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: ManuallyDrop::new(None) })
    }
}

fn filetime(unix: i64) -> FILETIME {
    let t = ((unix.max(0) + 11_644_473_600) as u64) * 10_000_000;
    FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }
}

impl Files {
    /// The whole tree: Explorer wants it at once, when somebody pastes.
    fn items(&self) -> &Vec<Item> {
        self.items.get_or_init(|| {
            let mut all = vec![];
            let mut todo: Vec<Item> = self.offer.entries.iter().rev().map(|e| Item { remote: e.name.clone(), local: local_name(&e.name), entry: e.clone() }).collect();
            while let Some(i) = todo.pop() {
                if i.entry.kind == Kind::Dir {
                    match self.peer.list(self.offer.id, &i.remote) {
                        Ok(l) => todo.extend(l.into_iter().rev().map(|e| Item {
                            remote: format!("{}/{}", i.remote, e.name), local: format!("{}\\{}", i.local, local_name(&e.name)), entry: e,
                        })),
                        Err(e) => log(&format!("{}: {e}", i.remote)),
                    }
                }
                // a link means nothing here; 259 is all the descriptor holds
                if i.entry.kind == Kind::Link || i.local.encode_utf16().count() > 259 {
                    log(&format!("left out: {}", i.remote));
                } else {
                    all.push(i);
                }
            }
            all
        })
    }

    fn descriptor(&self) -> R<STGMEDIUM> {
        let items = self.items();
        let mut b = (items.len() as u32).to_le_bytes().to_vec();
        for i in items {
            let mut d = FILEDESCRIPTORW { dwFlags: (FD_ATTRIBUTES.0 | FD_WRITESTIME.0 | FD_PROGRESSUI.0 | FD_UNICODE.0) as u32, ..Default::default() };
            d.ftLastWriteTime = filetime(i.entry.mtime);
            d.dwFileAttributes = if i.entry.kind == Kind::Dir { FILE_ATTRIBUTE_DIRECTORY.0 } else { FILE_ATTRIBUTE_NORMAL.0 };
            if i.entry.kind == Kind::File {
                d.dwFlags |= FD_FILESIZE.0 as u32;
                d.nFileSizeHigh = (i.entry.size >> 32) as u32;
                d.nFileSizeLow = i.entry.size as u32;
            }
            let mut name = [0u16; 260];
            for (to, c) in name.iter_mut().zip(i.local.encode_utf16()) {
                *to = c;
            }
            d.cFileName = name;
            b.extend(unsafe { std::slice::from_raw_parts(&d as *const _ as *const u8, size_of::<FILEDESCRIPTORW>()) });
        }
        global(&b)
    }
}

#[allow(non_snake_case)]
impl IDataObject_Impl for Files_Impl {
    fn GetData(&self, f: *const FORMATETC) -> R<STGMEDIUM> {
        let f = unsafe { &*f };
        let [desc, contents, effect] = formats();
        if f.cfFormat == desc {
            return self.descriptor();
        }
        if f.cfFormat == effect {
            return global(&DROPEFFECT_COPY.0.to_le_bytes());
        }
        if f.cfFormat == contents && f.tymed & TYMED_ISTREAM.0 as u32 != 0 {
            let i = self.items().get(f.lindex.max(0) as usize).ok_or(DV_E_FORMATETC)?;
            let s: IStream = Remote { peer: self.peer.clone(), offer: self.offer.id, path: i.remote.clone(), size: i.entry.size, pos: AtomicU64::new(0), piece: Mutex::new((u64::MAX, vec![])) }.into();
            return Ok(STGMEDIUM { tymed: TYMED_ISTREAM.0 as u32, u: STGMEDIUM_0 { pstm: ManuallyDrop::new(Some(s)) }, pUnkForRelease: ManuallyDrop::new(None) });
        }
        Err(DV_E_FORMATETC.into())
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> R<()> {
        Err(E_NOTIMPL.into())
    }
    fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
        if formats().contains(&unsafe { &*f }.cfFormat) { S_OK } else { DV_E_FORMATETC }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        unsafe { (*out).ptd = std::ptr::null_mut() };
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, m: *const STGMEDIUM, release: BOOL) -> R<()> {
        // "Performed DropEffect" and the like: thanks, but nothing to do
        if release.as_bool() {
            unsafe { ReleaseStgMedium(m as *mut _) };
        }
        Ok(())
    }
    fn EnumFormatEtc(&self, dir: u32) -> R<IEnumFORMATETC> {
        if dir != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let [desc, contents, effect] = formats();
        let f = |cf: u16, tymed: TYMED| FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: tymed.0 as u32 };
        unsafe { SHCreateStdEnumFmtEtc(&[f(desc, TYMED_HGLOBAL), f(contents, TYMED_ISTREAM), f(effect, TYMED_HGLOBAL)]) }
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> R<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> R<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> R<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Lets Explorer copy in the background: its window does not freeze.
#[allow(non_snake_case)]
impl IDataObjectAsyncCapability_Impl for Files_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> R<()> {
        Ok(())
    }
    fn GetAsyncMode(&self) -> R<BOOL> {
        Ok(true.into())
    }
    fn StartOperation(&self, _: Ref<IBindCtx>) -> R<()> {
        self.busy.store(true, Relaxed);
        Ok(())
    }
    fn InOperation(&self) -> R<BOOL> {
        Ok(self.busy.load(Relaxed).into())
    }
    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> R<()> {
        self.busy.store(false, Relaxed);
        Ok(())
    }
}

/// One file of the host, read as it is asked for.
#[implement(IStream)]
struct Remote {
    peer: Peer,
    offer: u64,
    path: String,
    size: u64,
    pos: AtomicU64,
    /// the last piece: (its number, its bytes)
    piece: Mutex<(u64, Vec<u8>)>,
}

impl Remote {
    fn get(&self, out: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        while n < out.len() {
            let pos = self.pos.load(Relaxed);
            let (i, at) = (pos / CHUNK as u64, (pos % CHUNK as u64) as usize);
            let mut p = self.piece.lock().unwrap();
            if p.0 != i {
                *p = (i, self.peer.read(self.offer, &self.path, i * CHUNK as u64, CHUNK)?);
            }
            if at >= p.1.len() {
                break;
            }
            let k = (out.len() - n).min(p.1.len() - at);
            out[n..n + k].copy_from_slice(&p.1[at..at + k]);
            n += k;
            self.pos.store(pos + k as u64, Relaxed);
        }
        Ok(n)
    }
}

#[allow(non_snake_case)]
impl ISequentialStream_Impl for Remote_Impl {
    fn Read(&self, to: *mut core::ffi::c_void, cb: u32, got: *mut u32) -> HRESULT {
        let r = self.get(unsafe { std::slice::from_raw_parts_mut(to as *mut u8, cb as usize) });
        if !got.is_null() {
            unsafe { *got = *r.as_ref().unwrap_or(&0) as u32 };
        }
        match r {
            Ok(n) if n < cb as usize => S_FALSE,
            Ok(_) => S_OK,
            Err(e) => {
                log(&format!("{}: {e}", self.path));
                STG_E_READFAULT
            }
        }
    }
    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

#[allow(non_snake_case)]
impl IStream_Impl for Remote_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, new: *mut u64) -> R<()> {
        let base = match from {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.pos.load(Relaxed) as i64,
            _ => self.size as i64,
        };
        let to = base.checked_add(by).filter(|p| *p >= 0).ok_or(STG_E_INVALIDFUNCTION)?;
        self.pos.store(to as u64, Relaxed);
        if !new.is_null() {
            unsafe { *new = to as u64 };
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> R<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, to: Ref<IStream>, cb: u64, read: *mut u64, written: *mut u64) -> R<()> {
        let to = to.ok()?;
        let mut buf = vec![0; CHUNK as usize];
        let mut done = 0;
        while done < cb {
            let want = buf.len().min((cb - done).min(usize::MAX as u64) as usize);
            let n = self.get(&mut buf[..want]).map_err(|_| Error::from(STG_E_READFAULT))?;
            if n == 0 {
                break;
            }
            let mut at = 0;
            while at < n {
                let mut k = 0;
                unsafe { to.Write(buf[at..].as_ptr() as _, (n - at) as u32, Some(&mut k)) }.ok()?;
                at += k as usize;
            }
            done += n as u64;
        }
        for p in [read, written] {
            if !p.is_null() {
                unsafe { *p = done };
            }
        }
        Ok(())
    }
    fn Commit(&self, _: &STGC) -> R<()> {
        Ok(())
    }
    fn Revert(&self) -> R<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> R<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> R<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }
    fn Stat(&self, s: *mut STATSTG, _: &STATFLAG) -> R<()> {
        unsafe { *s = STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.size, ..Default::default() } };
        Ok(())
    }
    fn Clone(&self) -> R<IStream> {
        Ok(Remote { peer: self.peer.clone(), offer: self.offer, path: self.path.clone(), size: self.size, pos: AtomicU64::new(self.pos.load(Relaxed)), piece: Mutex::new((u64::MAX, vec![])) }.into())
    }
}

// ---- the clipboard of the session ---------------------------------------------------

struct Agent {
    rx: Receiver<Msg>,
    peer: Option<Peer>,
    /// the host's files, while they are what the host's clipboard holds
    mine: Option<(IDataObject, Vec<String>)>,
    /// copied here: said to the host, and to one that connects later
    last: Vec<PathBuf>,
}

thread_local!(static AGENT: RefCell<Option<Agent>> = const { RefCell::new(None) });
/// What `vexyon-guest send` hands over while nobody is connected: nothing.
static PEER: Mutex<Option<Peer>> = Mutex::new(None);

/// Opens it, insisting: only one program can have it open at a time.
fn with_clipboard<T>(w: HWND, f: impl FnOnce() -> T) -> Option<T> {
    for _ in 0..20 {
        if unsafe { OpenClipboard(Some(w)) }.is_ok() {
            let r = f();
            let _ = unsafe { CloseClipboard() };
            return Some(r);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    None
}

fn drop_list(h: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, None))
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                PathBuf::from(std::ffi::OsString::from_wide(&b[..n]))
            })
            .collect()
    }
}

fn copied(w: HWND) -> Vec<PathBuf> {
    with_clipboard(w, || unsafe { GetClipboardData(CF_HDROP.0 as u32) }.map(|h| drop_list(HDROP(h.0))).unwrap_or_default()).unwrap_or_default()
}

fn text(w: HWND) -> String {
    with_clipboard(w, || unsafe {
        let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) else { return String::new() };
        let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
        if p.is_null() {
            return String::new();
        }
        let n = (0..4096).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        let _ = GlobalUnlock(HGLOBAL(h.0));
        s
    })
    .unwrap_or_default()
}

impl Agent {
    fn changed(&mut self, w: HWND) {
        if self.mine.as_ref().is_some_and(|(d, _)| unsafe { OleIsCurrentClipboard(d) }.is_ok()) {
            return;
        }
        let files = if unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok() { copied(w) } else { vec![] };
        if files.is_empty() {
            // SPICE's agent sees the same copy of the host and puts the names
            // of its files here, as text: ours is what they are.
            if let Some((d, names)) = &self.mine {
                if vexyon_link::mentions(&text(w), names) {
                    let _ = unsafe { OleSetClipboard(d) };
                    return;
                }
            }
        }
        self.mine = None;
        if files != self.last {
            self.last = files;
            if let Some(p) = &self.peer {
                let _ = p.offer(How::Copied, &self.last);
            }
        }
    }

    fn heard(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Up(p) => {
                    if !self.last.is_empty() {
                        let _ = p.offer(How::Copied, &self.last);
                    }
                    *PEER.lock().unwrap() = Some(p.clone());
                    self.peer = Some(p);
                }
                Msg::Offer(o) if !o.entries.is_empty() => {
                    let Some(peer) = self.peer.clone() else { continue };
                    let names = o.entries.iter().map(|e| e.name.clone()).collect();
                    let d: IDataObject = Files { peer, offer: o, items: OnceLock::new(), busy: AtomicBool::new(false) }.into();
                    self.last.clear();
                    if let Err(e) = (0..20).find_map(|_| match unsafe { OleSetClipboard(&d) } {
                        Ok(()) => Some(Ok(())),
                        Err(_) => { std::thread::sleep(Duration::from_millis(15)); None }
                    }).unwrap_or(Err(Error::from(CLIPBRD_E_CANT_OPEN))) {
                        log(&format!("clipboard: {e}"));
                    }
                    self.mine = Some((d, names));
                }
                Msg::Offer(_) => self.gone(),
                Msg::Drag => {
                    if let Err(e) = catch_drag(self.peer.clone()) {
                        log(&format!("drag: {e}"));
                    }
                }
                Msg::Down => {
                    self.gone();
                    self.peer = None;
                    *PEER.lock().unwrap() = None;
                }
            }
        }
    }

    /// The host's files are not to be pasted any more.
    fn gone(&mut self) {
        if let Some((d, _)) = self.mine.take() {
            if unsafe { OleIsCurrentClipboard(&d) }.is_ok() {
                let _ = unsafe { OleSetClipboard(None::<&IDataObject>) };
            }
        }
    }
}

// ---- a drag that leaves the window of the VM ------------------------------------------

/// Nobody but its target may see what a drag carries. So for a moment there is
/// a target under the pointer, almost invisible: it takes note of the files,
/// and accepts nothing.
#[implement(IDropTarget)]
struct Catcher {
    peer: Option<Peer>,
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Catcher_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> R<()> {
        unsafe { *effect = DROPEFFECT_NONE };
        let f = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if let (Some(p), Ok(mut m)) = (&self.peer, unsafe { d.ok()?.GetData(&f) }) {
            let files = drop_list(HDROP(unsafe { m.u.hGlobal.0 }));
            unsafe { ReleaseStgMedium(&mut m) };
            if !files.is_empty() {
                let _ = p.offer(How::Dragged, &files);
            }
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> R<()> {
        unsafe { *effect = DROPEFFECT_NONE };
        Ok(())
    }
    fn DragLeave(&self) -> R<()> {
        Ok(())
    }
    fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> R<()> {
        unsafe { *effect = DROPEFFECT_NONE };
        Ok(())
    }
}

fn catch_drag(peer: Option<Peer>) -> R<()> {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p)?;
        let w = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("Static"), w!(""), WS_POPUP, p.x - 60, p.y - 60, 120, 120, None, None, None, None)?;
        SetLayeredWindowAttributes(w, COLORREF(0), 1, LWA_ALPHA)?;
        RegisterDragDrop(w, &IDropTarget::from(Catcher { peer }))?;
        let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
        // whoever drags only looks at what is under the pointer when it moves
        for d in [1, -1] {
            mouse_event(MOUSEEVENTF_MOVE, d, 0, 0, 0);
        }
        SetTimer(Some(w), 1, 1500, Some(catch_end));
    }
    Ok(())
}

unsafe extern "system" fn catch_end(w: HWND, _: u32, _: usize, _: u32) {
    unsafe {
        let _ = RevokeDragDrop(w);
        let _ = DestroyWindow(w);
    }
}

unsafe extern "system" fn window(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    let with = |f: &dyn Fn(&mut Agent)| {
        AGENT.with(|x| {
            // OLE runs messages while it waits: what is missed comes again
            if let Ok(mut x) = x.try_borrow_mut() {
                if let Some(x) = x.as_mut() {
                    f(x);
                }
            } else {
                let _ = unsafe { PostMessageW(Some(w), m, a, b) };
            }
        })
    };
    match m {
        WM_CLIPBOARDUPDATE => with(&|x| x.changed(w)),
        WM_LINK => with(&|x| x.heard()),
        WM_COPYDATA => {
            // from `vexyon-guest send`: paths, one per line
            let d = unsafe { &*(b.0 as *const COPYDATASTRUCT) };
            let t = unsafe { std::slice::from_raw_parts(d.lpData as *const u16, d.cbData as usize / 2) };
            let files: Vec<PathBuf> = t.split(|&c| c == 10).filter(|p| !p.is_empty()).map(|p| PathBuf::from(std::ffi::OsString::from_wide(p))).collect();
            let ok = PEER.lock().unwrap().as_ref().is_some_and(|p| p.offer(How::Dropped, &files).is_ok());
            return LRESULT(ok as isize);
        }
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(w, m, a, b) },
    }
    LRESULT(0)
}

/// "Send to > Host computer", and the same on the desktop: files dropped on
/// it go to the host's Downloads.
fn shortcuts() -> R<()> {
    let me = HSTRING::from(std::env::current_exe().unwrap_or_default().as_os_str());
    for dir in [known(&FOLDERID_SendTo)?, desktop()?] {
        let at = dir.join("Host computer.lnk");
        let mark = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Vexyon")).unwrap_or_default().join(if dir.ends_with("SendTo") { "sendto" } else { "desktop" });
        // made once: somebody who deletes it does not want it back
        if at.exists() || mark.exists() {
            continue;
        }
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&me)?;
            l.SetArguments(w!("send"))?;
            l.SetDescription(w!("Files dropped here go to the host computer"))?;
            l.SetIconLocation(w!("%SystemRoot%\\System32\\imageres.dll"), 104)?;
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)?;
        }
        let _ = std::fs::create_dir_all(mark.parent().unwrap());
        let _ = std::fs::write(mark, b"");
    }
    Ok(())
}

pub fn run() -> i32 {
    unsafe {
        let Ok(_one) = CreateMutexW(None, true, w!("Local\\VexyonGuestAgent")) else { return 0 };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return 0;
        }
        if OleInitialize(None).is_err() {
            return 1;
        }
        if let Err(e) = shortcuts() {
            log(&format!("shortcuts: {e}"));
        }
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let c = WNDCLASSW { lpfnWndProc: Some(window), hInstance: inst, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&c);
        let Ok(w) = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!("Vexyon"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst), None) else {
            return 1;
        };
        let (tx, rx) = channel();
        AGENT.with(|a| *a.borrow_mut() = Some(Agent { rx, peer: None, mine: None, last: copied(w) }));
        let _ = AddClipboardFormatListener(w);
        let id = w.0 as isize;
        std::thread::spawn(move || link(id, tx));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    0
}

/// Hands files to the agent, which has the connection.
pub fn send(files: Vec<std::ffi::OsString>) -> i32 {
    let say = |t: &str| unsafe { MessageBoxW(None, &HSTRING::from(t), w!("Vexyon Guest Tools"), MB_ICONINFORMATION) };
    if files.is_empty() {
        say("Drop files on this icon to copy them to the host computer.");
        return 0;
    }
    let mut t: Vec<u16> = vec![];
    for f in &files {
        let full = std::path::absolute(f).unwrap_or_else(|_| f.into());
        t.extend(full.as_os_str().encode_wide().chain([10]));
    }
    let d = COPYDATASTRUCT { dwData: 1, cbData: t.len() as u32 * 2, lpData: t.as_mut_ptr() as _ };
    let ok = unsafe {
        FindWindowW(CLASS, None).is_ok_and(|w| SendMessageW(w, WM_COPYDATA, None, Some(LPARAM(&d as *const _ as isize))).0 == 1)
    };
    if !ok {
        say("The host computer is not listening: open the window of this virtual machine from Vexyon.");
    }
    if ok { 0 } else { 1 }
}
