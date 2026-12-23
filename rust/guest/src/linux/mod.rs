//! Linux, any distribution: a static program, and the distribution's own
//! packages for the rest.

mod display;
mod drag;

use std::fs;
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vexyon_link::desk::Desk;
use vexyon_link::{How, Peer};

const BIN: &str = "/usr/local/bin/vexyon-guest";

fn read(p: &str) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

fn have(prog: &str) -> bool {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/usr/local/bin"].iter().any(|d| Path::new(d).join(prog).exists())
}

fn run(prog: &str, args: &[&str]) -> bool {
    println!("+ {prog} {}", args.join(" "));
    Command::new(prog).args(args).env("DEBIAN_FRONTEND", "noninteractive").stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn quiet(prog: &str, args: &[&str]) -> bool {
    Command::new(prog).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn write(path: &str, text: &str, exec: bool) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let p = Path::new(path);
    let ok = p.parent().is_some_and(|d| fs::create_dir_all(d).is_ok())
        && fs::write(p, text).is_ok()
        && fs::set_permissions(p, fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 })).is_ok();
    if !ok {
        eprintln!("cannot write {path}");
    }
    ok
}

/// (command that installs, packages): the agents, WebDAV (folders shared from
/// the VM's window), FUSE (files copied from the other side) and Mesa.
fn packages() -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    Some(if have("apt-get") {
        (vec!["apt-get", "install", "-y", "--no-install-recommends"],
         vec!["spice-vdagent", "qemu-guest-agent", "spice-webdavd", "fuse3", "libgl1-mesa-dri", "mesa-vulkan-drivers"])
    } else if have("dnf") {
        (vec!["dnf", "install", "-y"],
         vec!["spice-vdagent", "qemu-guest-agent", "spice-webdavd", "fuse3", "mesa-dri-drivers", "mesa-vulkan-drivers"])
    } else if have("pacman") {
        (vec!["pacman", "-S", "--needed", "--noconfirm"],
         vec!["spice-vdagent", "qemu-guest-agent", "phodav", "fuse3", "mesa", "vulkan-virtio"])
    } else if have("zypper") {
        (vec!["zypper", "--non-interactive", "install", "--no-recommends"],
         vec!["spice-vdagent", "qemu-guest-agent", "phodav", "fuse3", "Mesa-dri", "libvulkan_virtio"])
    } else if have("apk") {
        (vec!["apk", "add"], vec!["spice-vdagent", "qemu-guest-agent", "fuse3", "mesa-dri-gallium", "mesa-vulkan-virtio"])
    } else {
        return None;
    })
}

const NIXOS: &str = "NixOS installs its programs from its configuration. Add this to it and rebuild:

  services.spice-vdagentd.enable = true;
  services.qemuGuest.enable = true;
  services.spice-webdavd.enable = true;
  hardware.graphics.enable = true;
";

pub fn install(unattended: bool) -> i32 {
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("Run it as root:  sudo sh install.sh");
        return 1;
    }
    let os = read("/etc/os-release");
    if os.lines().any(|l| l == "ID=nixos") {
        println!("{NIXOS}");
        return 0;
    }
    let mut failed = vec![];
    match packages() {
        Some((cmd, pkgs)) => {
            match cmd[0] {
                "apt-get" => { run("apt-get", &["update"]); }
                // -Sy with nothing upgraded is what Arch warns about; the
                // database is only refreshed if there is none yet.
                "pacman" if !Path::new("/var/lib/pacman/sync/extra.db").exists() => { run("pacman", &["-Syu", "--noconfirm"]); }
                _ => {}
            }
            let all: Vec<&str> = cmd[1..].iter().chain(&pkgs).copied().collect();
            if !run(cmd[0], &all) {
                // one name this version does not have must not leave out the rest
                for p in pkgs {
                    let one: Vec<&str> = cmd[1..].iter().copied().chain([p]).collect();
                    if !run(cmd[0], &one) {
                        failed.push(p);
                    }
                }
            }
        }
        None => eprintln!("Package manager not known: install spice-vdagent and qemu-guest-agent by hand."),
    }

    let me = std::env::current_exe().unwrap_or_default();
    if me != Path::new(BIN) {
        let _ = fs::create_dir_all("/usr/local/bin");
        let _ = fs::remove_file(BIN); // running: it can be replaced, not written
        if fs::copy(&me, BIN).is_err() {
            eprintln!("cannot write {BIN}");
            return 1;
        }
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(BIN, fs::Permissions::from_mode(0o755));
    }
    // The agent runs as the user of the session, never as root: the port with
    // this computer's host is opened to whoever sits at the screen.
    write("/etc/udev/rules.d/70-vexyon-guest.rules",
          "SUBSYSTEM==\"virtio-ports\", ATTR{name}==\"org.vexyon.guest.0\", TAG+=\"uaccess\"\n", false);
    write("/etc/xdg/autostart/vexyon-guest.desktop",
          &format!("[Desktop Entry]\nType=Application\nName=Vexyon Guest Tools\nExec={BIN} agent\nNoDisplay=true\nX-GNOME-Autostart-Phase=Applications\n"), false);
    // For the desktops that do not read autostart files (Hyprland, sway…).
    write("/etc/systemd/user/vexyon-guest.service",
          &format!("[Unit]\nDescription=Vexyon Guest Tools\nPartOf=graphical-session.target\nAfter=graphical-session.target\n\n[Service]\nExecStart={BIN} agent\nRestart=on-failure\n\n[Install]\nWantedBy=graphical-session.target\n"), false);

    if have("systemctl") {
        run("systemctl", &["--global", "enable", "vexyon-guest.service"]);
        for u in ["qemu-guest-agent.service", "spice-vdagentd.socket", "spice-vdagentd.service", "spice-webdavd.service"] {
            // "static" ones start by themselves and cannot be enabled
            quiet("systemctl", &["enable", u]);
        }
        if !unattended {
            quiet("udevadm", &["control", "--reload"]);
            quiet("udevadm", &["trigger", "--subsystem-match=virtio-ports"]);
            for u in ["qemu-guest-agent.service", "spice-vdagentd.service"] {
                quiet("systemctl", &["start", u]);
            }
        }
    } else if have("rc-update") {
        for u in ["qemu-guest-agent", "spice-vdagentd"] {
            quiet("rc-update", &["add", u]);
        }
    }
    if failed.is_empty() {
        println!("\nVexyon Guest Tools installed. Log out and in again (or restart) to use them.");
    } else {
        println!("\nVexyon Guest Tools installed, except what this distribution does not have: {}", failed.join(", "));
    }
    0
}

/// One per session: autostart and the user service may both launch it.
fn alone() -> bool {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let shown = std::env::var("WAYLAND_DISPLAY").or_else(|_| std::env::var("DISPLAY")).unwrap_or_default();
    let name: String = shown.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let Ok(f) = fs::File::create(format!("{dir}/vexyon-guest-{name}.lock")) else { return true };
    use std::os::fd::IntoRawFd;
    let fd = f.into_raw_fd(); // open until the program ends
    unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

const PORT: &str = "/dev/virtio-ports/org.vexyon.guest.0";

fn runtime() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })))
}

fn notify(text: &str) {
    quiet("notify-send", &["-a", "Vexyon", "-i", "computer", "Vexyon Guest Tools", text]);
}

/// The port gives an end of file while the host is not connected, and waits
/// only when it is.
struct Port(fs::File);
impl Read for Port {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(b)
    }
}

/// Files to and from the host. For ever: the host comes and goes with the
/// window of the VM.
fn link(up: Arc<Mutex<Option<Peer>>>) {
    let at = runtime().join("vexyon-host");
    let mut desk = None;
    loop {
        let port = fs::File::options().read(true).write(true).open(PORT).and_then(|f| Ok((Port(f.try_clone()?), f)));
        let Ok((mut r, mut w)) = port else {
            // no such port, or this is not the session at the screen (yet)
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        if vexyon_link::answer(&mut r, &mut w).is_err() {
            drop((r, w));
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let desk = desk.get_or_insert_with(|| Desk::new(at.clone()));
        let (peer, events) = vexyon_link::start(r, w);
        *up.lock().unwrap() = Some(peer.clone());
        desk.serve(peer, events, &at, |r| match r {
            Ok(v) => notify(&v.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")),
            Err(e) => notify(&e.to_string()),
        }, |_| {}, |peer, note| {
            if note == "drag?" {
                let p = peer.clone();
                std::thread::spawn(move || drag::catch(|files| { let _ = p.offer(How::Dragged, &files); }).map_err(|e| eprintln!("vexyon-guest: drag: {e}")));
            }
        });
        up.lock().unwrap().take();
    }
}

fn socket() -> PathBuf {
    runtime().join("vexyon-guest.sock")
}

/// `vexyon-guest send`, from another process of the same user.
fn listen(up: Arc<Mutex<Option<Peer>>>) {
    let _ = fs::remove_file(socket());
    let Ok(l) = UnixListener::bind(socket()) else { return };
    for mut c in l.incoming().flatten() {
        let mut b = vec![];
        if c.read_to_end(&mut b).is_err() {
            continue;
        }
        let files: Vec<PathBuf> = b.split(|&c| c == 0).filter(|p| !p.is_empty()).map(|p| PathBuf::from(std::ffi::OsString::from_vec(p.to_vec()))).collect();
        let ok = up.lock().unwrap().as_ref().is_some_and(|p| p.offer(How::Dropped, &files).is_ok());
        let _ = c.write_all(&[ok as u8]);
    }
}

pub fn send(files: Vec<std::ffi::OsString>) -> i32 {
    let ok = (|| -> std::io::Result<bool> {
        let mut c = UnixStream::connect(socket())?;
        for f in &files {
            // what a desktop hands over may be an address
            let p = f.to_str().filter(|s| s.starts_with("file://")).and_then(|s| vexyon_link::clip::parse_uris(s).pop()).unwrap_or_else(|| f.into());
            c.write_all(std::path::absolute(p)?.as_os_str().as_bytes())?;
            c.write_all(&[0])?;
        }
        c.shutdown(std::net::Shutdown::Write)?;
        let mut b = [0];
        c.read_exact(&mut b)?;
        Ok(b[0] == 1)
    })()
    .unwrap_or(false);
    if !ok {
        let t = "The host computer is not listening: open the window of this virtual machine from Vexyon.";
        eprintln!("{t}");
        notify(t);
    }
    if ok { 0 } else { 1 }
}

/// An icon on the desktop, made once: files dropped on it go to the host.
fn icon() {
    use std::os::unix::fs::PermissionsExt;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mark = home.join(".local/share/vexyon-guest/icon");
    let conf = fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
    let dir = conf.lines().find_map(|l| Some(PathBuf::from(l.strip_prefix("XDG_DESKTOP_DIR=")?.trim_matches('"').replace("$HOME", home.to_str()?)))).unwrap_or_else(|| home.join("Desktop"));
    if mark.exists() || !dir.is_dir() || dir == home {
        return;
    }
    let f = dir.join("host-computer.desktop");
    if fs::write(&f, format!("[Desktop Entry]\nType=Application\nName=Host computer\nComment=Files dropped here go to the host computer\nIcon=computer\nExec={BIN} send %F\n")).is_ok() {
        let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o755));
        // GNOME and Xfce ask before running one that is not marked as trusted
        quiet("gio", &["set", &f.display().to_string(), "metadata::trusted", "true"]);
        quiet("sh", &["-c", "gio set \"$1\" metadata::xfce-exe-checksum \"$(sha256sum \"$1\" | cut -d' ' -f1)\"", "sh", &f.display().to_string()]);
    }
    let _ = fs::create_dir_all(mark.parent().unwrap());
    let _ = fs::write(mark, b"");
}

pub fn agent() -> i32 {
    if !alone() {
        return 0;
    }
    icon();
    let up: Arc<Mutex<Option<Peer>>> = Arc::default();
    let u = up.clone();
    std::thread::spawn(move || listen(u));
    std::thread::spawn(display::follow);
    link(up);
    0
}
