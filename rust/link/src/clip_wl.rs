//! Wayland's clipboard without a window: ext-data-control, or wlroots' older
//! version of the same thing.

use crate::clip::{self, Cmd, Seen, OURS, TEXTS, TYPES, URIS};
use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use wayland_client::backend::ObjectId;
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle};

pub(crate) enum Any {
    Ext(ext::Wl),
    Wlr(wlr::Wl),
}

pub(crate) fn connect() -> Option<Any> {
    ext::connect().map(Any::Ext).or_else(|| wlr::connect().map(Any::Wlr))
}

impl Any {
    pub fn run(self, rx: Receiver<Cmd>, wake: OwnedFd, seen: impl Fn(Seen)) {
        match self {
            Any::Ext(w) => w.run(rx, wake, seen),
            Any::Wlr(w) => w.run(rx, wake, seen),
        }
    }
}

macro_rules! data_control {
    ($m:ident, $manager:path, $device:path, $devmod:path, $offer:path, $offmod:path, $source:path, $srcmod:path) => {
        pub(crate) mod $m {
            use super::*;
            use $devmod as device;
            use $device as Device;
            use $manager as Manager;
            use $offmod as offer;
            use $offer as Offer;
            use $source as Source;
            use $srcmod as source;

            #[derive(Default)]
            struct St {
                manager: Option<Manager>,
                seat: Option<WlSeat>,
                types: HashMap<ObjectId, Vec<String>>,
                /// a new selection has arrived
                now: Option<Option<Offer>>,
                mine: Option<(Source, Vec<PathBuf>)>,
                over: bool,
            }
            pub(crate) struct Wl {
                c: Connection,
                q: EventQueue<St>,
                st: St,
                device: Device,
            }

            pub(crate) fn connect() -> Option<Wl> {
                let c = Connection::connect_to_env().ok()?;
                let mut q = c.new_event_queue();
                c.display().get_registry(&q.handle(), ());
                let mut st = St::default();
                q.roundtrip(&mut st).ok()?;
                let device = st.manager.as_ref()?.get_data_device(st.seat.as_ref()?, &q.handle(), ());
                Some(Wl { c, q, st, device })
            }

            impl Wl {
                fn take(&mut self, files: Vec<PathBuf>) {
                    let Some(m) = &self.st.manager else { return };
                    let s = m.create_data_source(&self.q.handle(), ());
                    TYPES.iter().for_each(|t| s.offer(t.to_string()));
                    self.device.set_selection(Some(&s));
                    self.st.mine = Some((s, files));
                }

                pub fn run(mut self, rx: Receiver<Cmd>, wake: OwnedFd, seen: impl Fn(Seen)) {
                    let mut last = Seen::Other;
                    while !self.st.over {
                        if self.q.dispatch_pending(&mut self.st).is_err() {
                            return;
                        }
                        match clip::next(&rx) {
                            Some(Cmd::Set(f)) => self.take(f),
                            Some(Cmd::Clear) => {
                                if self.st.mine.take().is_some() {
                                    self.device.set_selection(None);
                                }
                            }
                            None => {}
                        }
                        if let Some(o) = self.st.now.take() {
                            let types = o.as_ref().and_then(|o| self.st.types.get(&o.id())).cloned().unwrap_or_default();
                            let has = |t: &str| types.iter().any(|x| x == t);
                            if has(OURS) {
                                last = Seen::Other; // what the other side offers is not ours to offer
                            } else if has(URIS) {
                                self.st.mine = None;
                                let files = o.as_ref().map(|o| clip::parse_uris(&String::from_utf8_lossy(&self.read(o, URIS)))).unwrap_or_default();
                                let s = if files.is_empty() { Seen::Other } else { Seen::Files(files) };
                                if s != last || s != Seen::Other {
                                    seen(match &s { Seen::Files(f) => Seen::Files(f.clone()), _ => Seen::Other });
                                }
                                last = s;
                            } else if self.st.mine.as_ref().is_some_and(|m| {
                                let text = TEXTS.iter().find(|t| has(t)).zip(o.as_ref()).map(|(t, o)| self.read(o, t));
                                text.is_some_and(|t| clip::names_mine(&t, &m.1))
                            }) {
                                let f = self.st.mine.take().unwrap().1;
                                self.take(f);
                            } else {
                                self.st.mine = None;
                                if last != Seen::Other {
                                    seen(Seen::Other);
                                }
                                last = Seen::Other;
                            }
                            let keep = o.as_ref().map(|o| o.id());
                            self.st.types.retain(|k, _| Some(k) == keep.as_ref());
                            if let Some(o) = o { o.destroy(); }
                        }
                        let _ = self.q.flush();
                        let Some(g) = self.q.prepare_read() else { continue };
                        if clip::wait(g.connection_fd().as_raw_fd(), &wake).is_err() {
                            return;
                        }
                        let _ = g.read(); // nothing to read is fine: it was the wake-up
                    }
                }

                fn read(&self, o: &Offer, kind: &str) -> Vec<u8> {
                    let mut p = [0; 2];
                    if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                        return vec![];
                    }
                    let (r, w) = unsafe { (OwnedFd::from_raw_fd(p[0]), OwnedFd::from_raw_fd(p[1])) };
                    o.receive(kind.into(), w.as_fd());
                    let _ = self.c.flush();
                    drop(w);
                    clip::slurp(r)
                }
            }

            impl Dispatch<wl_registry::WlRegistry, ()> for St {
                fn event(st: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
                    if let wl_registry::Event::Global { name, interface, .. } = e {
                        if interface == Manager::interface().name {
                            st.manager = Some(r.bind(name, 1, qh, ()));
                        } else if interface == WlSeat::interface().name && st.seat.is_none() {
                            st.seat = Some(r.bind(name, 1, qh, ()));
                        }
                    }
                }
            }
            impl Dispatch<WlSeat, ()> for St {
                fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
            }
            impl Dispatch<Manager, ()> for St {
                fn event(_: &mut Self, _: &Manager, _: <Manager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
            }
            impl Dispatch<Device, ()> for St {
                fn event(st: &mut Self, _: &Device, e: device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    match e {
                        device::Event::DataOffer { id } => { st.types.insert(id.id(), vec![]); }
                        device::Event::Selection { id } => {
                            if let Some(Some(old)) = st.now.replace(id) { old.destroy(); }
                        }
                        // the middle-click one is not a copy
                        device::Event::PrimarySelection { id: Some(o) } => { st.types.remove(&o.id()); o.destroy(); }
                        device::Event::Finished => st.over = true,
                        _ => {}
                    }
                }
                event_created_child!(St, Device, [device::EVT_DATA_OFFER_OPCODE => (Offer, ())]);
            }
            impl Dispatch<Offer, ()> for St {
                fn event(st: &mut Self, me: &Offer, e: offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    if let offer::Event::Offer { mime_type } = e {
                        st.types.entry(me.id()).or_default().push(mime_type);
                    }
                }
            }
            impl Dispatch<Source, ()> for St {
                fn event(st: &mut Self, me: &Source, e: source::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                    match e {
                        source::Event::Send { mime_type, fd } => {
                            if let Some((_, f)) = st.mine.as_ref().filter(|m| m.0 == *me) {
                                clip::pour(fd, clip::content(f, &mime_type));
                            }
                        }
                        source::Event::Cancelled => me.destroy(),
                        _ => {}
                    }
                }
            }
        }
    };
}

data_control!(
    ext,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1::ExtDataControlDeviceV1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1::ExtDataControlOfferV1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1::ExtDataControlSourceV1,
    wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1
);
data_control!(
    wlr,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_device_v1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_offer_v1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1
);
