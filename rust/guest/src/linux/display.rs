//! The display follows the window of the VM.
//!
//! When that window changes, the virtual GPU offers a new preferred mode. GNOME
//! and Plasma switch to it by themselves; Xfce, the plain window managers and
//! the wlroots compositors only list it. This switches, and only when the
//! preferred mode has CHANGED: a resolution chosen by hand stays.

use std::collections::HashMap;
use std::time::Duration;

pub fn follow() {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && wayland::follow().is_some() {
        return;
    }
    // Under Wayland, X11 is Xwayland: its modes are not real.
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        if let Err(e) = x11::follow() {
            eprintln!("vexyon-guest: display: {e}");
        }
    }
}

/// Time for the desktop to do it by itself: then there is nothing left to do.
const PATIENCE: Duration = Duration::from_millis(700);

mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::{self, ConnectionExt as _, NotifyMask, SetConfig};
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::protocol::Event;
    use x11rb::{CURRENT_TIME, NONE};

    type Res<T> = Result<T, Box<dyn std::error::Error>>;
    struct Out {
        id: u32,
        crtc: u32,
        /// (mode id, width, height)
        preferred: Option<(u32, u16, u16)>,
        now: u32,
    }

    fn outputs(c: &impl Connection, root: u32) -> Res<Vec<Out>> {
        let r = c.randr_get_screen_resources_current(root)?.reply()?;
        let mut v = vec![];
        for &id in &r.outputs {
            let o = c.randr_get_output_info(id, r.config_timestamp)?.reply()?;
            if o.connection != randr::Connection::CONNECTED {
                continue;
            }
            let preferred = o.modes.first().filter(|_| o.num_preferred > 0).and_then(|m| r.modes.iter().find(|x| x.id == *m)).map(|m| (m.id, m.width, m.height));
            let crtc = if o.crtc != NONE { o.crtc } else { o.crtcs.first().copied().unwrap_or(NONE) };
            let now = if o.crtc != NONE { c.randr_get_crtc_info(o.crtc, r.config_timestamp)?.reply()?.mode } else { NONE };
            v.push(Out { id, crtc, preferred, now });
        }
        Ok(v)
    }

    /// Every screen at its preferred mode, side by side.
    fn apply(c: &impl Connection, root: u32) -> Res<()> {
        let outs: Vec<Out> = outputs(c, root)?.into_iter().filter(|o| o.preferred.is_some() && o.crtc != NONE).collect();
        if outs.iter().all(|o| o.preferred.is_some_and(|p| p.0 == o.now)) {
            return Ok(());
        }
        let w: u32 = outs.iter().map(|o| o.preferred.unwrap().1 as u32).sum();
        let h: u32 = outs.iter().map(|o| o.preferred.unwrap().2 as u32).max().unwrap_or(0);
        if w == 0 || h == 0 || w > 32767 || h > 32767 {
            return Ok(());
        }
        c.grab_server()?;
        let done = (|| -> Res<()> {
            for o in &outs {
                c.randr_set_crtc_config(o.crtc, CURRENT_TIME, CURRENT_TIME, 0, 0, NONE, randr::Rotation::ROTATE0, &[])?.reply()?;
            }
            // 96 dpi, as every desktop expects unless told otherwise
            let mm = |px: u32| (px * 254 + 480) / 960;
            c.randr_set_screen_size(root, w as u16, h as u16, mm(w), mm(h))?.check()?;
            let mut x = 0;
            for o in &outs {
                let p = o.preferred.unwrap();
                let r = c.randr_set_crtc_config(o.crtc, CURRENT_TIME, CURRENT_TIME, x, 0, p.0, randr::Rotation::ROTATE0, &[o.id])?.reply()?;
                if r.status != SetConfig::SUCCESS {
                    eprintln!("vexyon-guest: display: {:?}", r.status);
                }
                x += p.1 as i16;
            }
            Ok(())
        })();
        c.ungrab_server()?;
        c.flush()?;
        done
    }

    pub fn follow() -> Res<()> {
        let (c, n) = x11rb::connect(None)?;
        let root = c.setup().roots[n].root;
        c.randr_query_version(1, 3)?.reply()?;
        c.randr_select_input(root, NotifyMask::SCREEN_CHANGE | NotifyMask::OUTPUT_CHANGE | NotifyMask::CRTC_CHANGE)?;
        c.flush()?;
        let sizes = |v: &[Out]| v.iter().map(|o| (o.id, o.preferred.map(|p| (p.1, p.2)))).collect::<HashMap<_, _>>();
        let mut last = sizes(&outputs(&c, root)?);
        apply(&c, root)?; // the window may have had its size since before the login
        loop {
            match c.wait_for_event()? {
                Event::RandrNotify(_) | Event::RandrScreenChangeNotify(_) => {}
                _ => continue,
            }
            std::thread::sleep(PATIENCE);
            while c.poll_for_event()?.is_some() {}
            let now = sizes(&outputs(&c, root)?);
            if now != last {
                last = now;
                if let Err(e) = apply(&c, root) {
                    eprintln!("vexyon-guest: display: {e}");
                }
            }
        }
    }
}

mod wayland {
    use super::*;
    use wayland_client::protocol::{wl_output::Transform, wl_registry};
    use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle};
    use wayland_protocols_wlr::output_management::v1::client::{
        zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1 as ConfHead,
        zwlr_output_configuration_v1::ZwlrOutputConfigurationV1 as Conf,
        zwlr_output_head_v1::{self as head, ZwlrOutputHeadV1 as Head},
        zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1 as Manager},
        zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1 as Mode},
    };

    #[derive(Default)]
    struct ModeInfo {
        size: (i32, i32),
        preferred: bool,
    }
    struct HeadInfo {
        head: Head,
        name: String,
        enabled: bool,
        modes: Vec<Mode>,
        current: Option<Mode>,
    }
    #[derive(Default)]
    struct St {
        manager: Option<Manager>,
        heads: Vec<HeadInfo>,
        modes: HashMap<u32, ModeInfo>,
        last: HashMap<String, (i32, i32)>,
        first: bool,
        gone: bool,
    }

    impl St {
        fn preferred(&self, h: &HeadInfo) -> Option<(Mode, (i32, i32))> {
            h.modes.iter().find_map(|m| self.modes.get(&m.id().protocol_id()).filter(|i| i.preferred).map(|i| (m.clone(), i.size)))
        }
        /// All the changes of a moment have arrived.
        fn settled(&mut self, serial: u32, qh: &QueueHandle<St>) {
            let mut changed = !self.first;
            self.first = true;
            for h in &self.heads {
                if let Some((_, s)) = self.preferred(h) {
                    changed |= self.last.insert(h.name.clone(), s) != Some(s);
                }
            }
            let right = self.heads.iter().filter(|h| h.enabled).all(|h| self.preferred(h).is_none_or(|(m, _)| h.current.as_ref() == Some(&m)));
            let Some(man) = self.manager.as_ref().filter(|_| changed && !right) else { return };
            let conf = man.create_configuration(serial, qh, ());
            for h in &self.heads {
                if h.enabled {
                    let c = conf.enable_head(&h.head, qh, ());
                    if let Some((m, _)) = self.preferred(h) {
                        c.set_mode(&m);
                    }
                    c.set_transform(Transform::Normal);
                } else {
                    conf.disable_head(&h.head);
                }
            }
            conf.apply();
        }
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for St {
        fn event(st: &mut Self, reg: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            if let wl_registry::Event::Global { name, interface, version } = e {
                if interface == Manager::interface().name {
                    st.manager = Some(reg.bind(name, version.min(4), qh, ()));
                }
            }
        }
    }
    impl Dispatch<Manager, ()> for St {
        fn event(st: &mut Self, _: &Manager, e: manager::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
            match e {
                manager::Event::Head { head } => st.heads.push(HeadInfo { head, name: String::new(), enabled: false, modes: vec![], current: None }),
                manager::Event::Done { serial } => st.settled(serial, qh),
                manager::Event::Finished => st.gone = true,
                _ => {}
            }
        }
        event_created_child!(St, Manager, [manager::EVT_HEAD_OPCODE => (Head, ())]);
    }
    impl Dispatch<Head, ()> for St {
        fn event(st: &mut Self, me: &Head, e: head::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            let Some(h) = st.heads.iter_mut().find(|h| h.head == *me) else { return };
            match e {
                head::Event::Name { name } => h.name = name,
                head::Event::Enabled { enabled } => h.enabled = enabled != 0,
                head::Event::Mode { mode } => {
                    st.modes.insert(mode.id().protocol_id(), ModeInfo::default());
                    h.modes.push(mode);
                }
                head::Event::CurrentMode { mode } => h.current = Some(mode),
                head::Event::Finished => st.heads.retain(|h| h.head != *me),
                _ => {}
            }
        }
        event_created_child!(St, Head, [head::EVT_MODE_OPCODE => (Mode, ())]);
    }
    impl Dispatch<Mode, ()> for St {
        fn event(st: &mut Self, me: &Mode, e: mode::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            let id = me.id().protocol_id();
            match e {
                mode::Event::Size { width, height } => st.modes.entry(id).or_default().size = (width, height),
                mode::Event::Preferred => st.modes.entry(id).or_default().preferred = true,
                mode::Event::Finished => {
                    st.modes.remove(&id);
                    st.heads.iter_mut().for_each(|h| h.modes.retain(|m| m != me));
                }
                _ => {}
            }
        }
    }
    impl Dispatch<Conf, ()> for St {
        fn event(_: &mut Self, me: &Conf, _: <Conf as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
            me.destroy(); // done, failed or out of date: a newer Done follows
        }
    }
    impl Dispatch<ConfHead, ()> for St {
        fn event(_: &mut Self, _: &ConfHead, _: <ConfHead as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    /// None: this compositor has no such protocol (GNOME and Plasma, which
    /// follow the window by themselves).
    pub fn follow() -> Option<()> {
        let c = Connection::connect_to_env().ok()?;
        let mut q = c.new_event_queue();
        c.display().get_registry(&q.handle(), ());
        let mut st = St::default();
        q.roundtrip(&mut st).ok()?;
        st.manager.as_ref()?;
        while !st.gone && q.blocking_dispatch(&mut st).is_ok() {}
        Some(())
    }
}
