//! X11's clipboard (and, through Xwayland, GNOME's).

use crate::clip::{self, Cmd, Seen, OURS, TYPES, URIS};
use std::error::Error;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

type Res<T> = Result<T, Box<dyn Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        TIMESTAMP,
        INCR,
        UTF8_STRING,
        VEXYON_LINK,
    }
}

pub(crate) struct X11 {
    c: RustConnection,
    win: Window,
    a: Atoms,
    types: Vec<(Atom, &'static str)>,
    mine: Option<Vec<PathBuf>>,
}

pub(crate) fn connect() -> Res<X11> {
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let a = Atoms::new(&c)?.reply()?;
    let win = c.generate_id()?;
    c.create_window(COPY_DEPTH_FROM_PARENT, win, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
    c.xfixes_query_version(5, 0)?.reply()?;
    c.xfixes_select_selection_input(win, a.CLIPBOARD, xfixes::SelectionEventMask::SET_SELECTION_OWNER | xfixes::SelectionEventMask::SELECTION_CLIENT_CLOSE | xfixes::SelectionEventMask::SELECTION_WINDOW_DESTROY)?;
    let mut types = vec![];
    for t in TYPES {
        types.push((c.intern_atom(false, t.as_bytes())?.reply()?.atom, t));
    }
    c.flush()?;
    Ok(X11 { c, win, a, types, mine: None })
}

impl X11 {
    fn own(&self) -> Res<()> {
        self.c.set_selection_owner(self.win, self.a.CLIPBOARD, CURRENT_TIME)?;
        self.c.flush()?;
        Ok(())
    }

    fn ask(&self, target: Atom) -> Res<()> {
        self.c.convert_selection(self.win, self.a.CLIPBOARD, target, self.a.VEXYON_LINK, CURRENT_TIME)?;
        self.c.flush()?;
        Ok(())
    }

    /// Another program pastes what `mine` holds.
    fn give(&self, e: &SelectionRequestEvent) -> Res<()> {
        let prop = if e.property == NONE { e.target } else { e.property };
        let mut ok = true;
        if e.target == self.a.TARGETS {
            let all: Vec<Atom> = [self.a.TARGETS, self.a.TIMESTAMP].into_iter().chain(self.types.iter().map(|t| t.0)).collect();
            self.c.change_property32(PropMode::REPLACE, e.requestor, prop, AtomEnum::ATOM, &all)?;
        } else if let (Some((_, name)), Some(files)) = (self.types.iter().find(|t| t.0 == e.target), &self.mine) {
            let b = clip::content(files, name);
            // longer than one request carries: hundreds of thousands of files
            ok = b.len() < self.c.maximum_request_bytes() - 64;
            if ok {
                self.c.change_property8(PropMode::REPLACE, e.requestor, prop, e.target, &b)?;
            }
        } else {
            ok = false;
        }
        let n = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: e.time, requestor: e.requestor, selection: e.selection, target: e.target,
            property: if ok { prop } else { NONE },
        };
        self.c.send_event(false, e.requestor, EventMask::NO_EVENT, n)?;
        self.c.flush()?;
        Ok(())
    }

    pub fn run(mut self, rx: Receiver<Cmd>, wake: OwnedFd, seen: impl Fn(Seen)) -> Res<()> {
        let uris = self.types.iter().find(|t| t.1 == URIS).unwrap().0;
        let ours = self.types.iter().find(|t| t.1 == OURS).unwrap().0;
        let mut had = false;
        let mut incr: Option<Vec<u8>> = None;
        let other = |had: &mut bool, seen: &dyn Fn(Seen)| {
            if std::mem::take(had) {
                seen(Seen::Other);
            }
        };
        self.ask(self.a.TARGETS)?; // what was copied before this started
        loop {
            match clip::next(&rx) {
                Some(Cmd::Set(f)) => {
                    self.mine = Some(f);
                    self.own()?;
                }
                Some(Cmd::Clear) => {
                    if self.mine.take().is_some() && self.c.get_selection_owner(self.a.CLIPBOARD)?.reply()?.owner == self.win {
                        self.c.set_selection_owner(NONE, self.a.CLIPBOARD, CURRENT_TIME)?;
                    }
                }
                None => {}
            }
            while let Some(e) = self.c.poll_for_event()? {
                match e {
                    Event::XfixesSelectionNotify(e) if e.owner == self.win => had = false,
                    Event::XfixesSelectionNotify(e) if e.owner == NONE => other(&mut had, &seen),
                    Event::XfixesSelectionNotify(_) => self.ask(self.a.TARGETS)?,
                    Event::SelectionRequest(e) => self.give(&e)?,
                    Event::SelectionNotify(e) if e.requestor == self.win => {
                        if e.property == NONE {
                            other(&mut had, &seen);
                            continue;
                        }
                        let p = self.c.get_property(true, self.win, e.property, AtomEnum::ANY, 0, 2 << 20)?.reply()?;
                        if e.target == self.a.TARGETS {
                            let t: Vec<Atom> = p.value32().map(|v| v.collect()).unwrap_or_default();
                            if t.contains(&ours) {
                                had = false;
                            } else if t.contains(&uris) {
                                self.mine = None;
                                self.ask(uris)?;
                            } else if self.mine.is_some() && t.contains(&self.a.UTF8_STRING) {
                                self.ask(self.a.UTF8_STRING)?;
                            } else {
                                self.mine = None;
                                other(&mut had, &seen);
                            }
                        } else if e.target == self.a.UTF8_STRING {
                            if self.mine.as_ref().is_some_and(|m| p.type_ != self.a.INCR && clip::names_mine(&p.value, m)) {
                                self.own()?;
                            } else {
                                self.mine = None;
                                other(&mut had, &seen);
                            }
                        } else if p.type_ == self.a.INCR {
                            incr = Some(vec![]);
                        } else {
                            files(&p.value, &mut had, &seen);
                        }
                    }
                    Event::PropertyNotify(e) if incr.is_some() && e.atom == self.a.VEXYON_LINK && e.state == Property::NEW_VALUE => {
                        let p = self.c.get_property(true, self.win, e.atom, AtomEnum::ANY, 0, 2 << 20)?.reply()?;
                        if p.value.is_empty() {
                            files(&incr.take().unwrap(), &mut had, &seen);
                        } else if let Some(b) = &mut incr {
                            b.extend(&p.value);
                        }
                        self.c.flush()?;
                    }
                    _ => {}
                }
            }
            self.c.flush()?;
            clip::wait(self.c.stream().as_raw_fd(), &wake)?;
        }
    }
}

fn files(b: &[u8], had: &mut bool, seen: &dyn Fn(Seen)) {
    let f = clip::parse_uris(&String::from_utf8_lossy(b));
    if !f.is_empty() {
        *had = true;
        seen(Seen::Files(f));
    } else if std::mem::take(had) {
        seen(Seen::Other);
    }
}
