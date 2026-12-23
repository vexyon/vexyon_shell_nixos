//! A drag that leaves the window of the VM, under X11.
//!
//! What it carries is asked of whoever drags, as a target would. For a moment
//! there is also a target under the pointer that accepts nothing: when the
//! button goes up there, the drag ends without having done anything here.
//! (Under Wayland no program may do either thing.)

use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

type Res<T> = Result<T, Box<dyn Error>>;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware,
        XdndSelection,
        XdndPosition,
        XdndStatus,
        XdndDrop,
        XdndFinished,
        VEXYON_DRAG,
        URIS: b"text/uri-list",
    }
}

pub fn catch(found: impl FnOnce(Vec<PathBuf>)) -> Res<()> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Ok(());
    }
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let a = Atoms::new(&c)?.reply()?;
    if c.get_selection_owner(a.XdndSelection)?.reply()?.owner == NONE {
        return Ok(()); // the button is down for something else
    }
    let p = c.query_pointer(root)?.reply()?;
    let w = c.generate_id()?;
    let aux = CreateWindowAux::new().override_redirect(1).event_mask(EventMask::PROPERTY_CHANGE);
    c.create_window(COPY_DEPTH_FROM_PARENT, w, root, p.root_x - 60, p.root_y - 60, 120, 120, 0, WindowClass::INPUT_ONLY, 0, &aux)?;
    c.change_property32(PropMode::REPLACE, w, a.XdndAware, AtomEnum::ATOM, &[5])?;
    c.map_window(w)?;
    c.configure_window(w, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
    c.convert_selection(w, a.XdndSelection, a.URIS, a.VEXYON_DRAG, CURRENT_TIME)?;
    // whoever drags only looks at what is under the pointer when it moves
    for d in [1, -1] {
        c.warp_pointer(NONE, NONE, 0, 0, 0, 0, d, 0)?;
    }
    c.flush()?;
    let mut found = Some(found);
    let end = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < end {
        let Some(e) = c.poll_for_event()? else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        match e {
            Event::SelectionNotify(e) if e.property != NONE => {
                let v = c.get_property(true, w, e.property, AtomEnum::ANY, 0, 2 << 20)?.reply()?.value;
                let files = vexyon_link::clip::parse_uris(&String::from_utf8_lossy(&v));
                if let Some(f) = found.take().filter(|_| !files.is_empty()) {
                    f(files);
                }
            }
            Event::ClientMessage(m) if m.type_ == a.XdndPosition || m.type_ == a.XdndDrop => {
                let from = m.data.as_data32()[0];
                let t = if m.type_ == a.XdndDrop { a.XdndFinished } else { a.XdndStatus };
                c.send_event(false, from, EventMask::NO_EVENT, ClientMessageEvent::new(32, from, t, [w, 0, 0, 0, 0]))?;
                c.flush()?;
            }
            _ => {}
        }
    }
    c.destroy_window(w)?;
    c.flush()?;
    Ok(())
}
