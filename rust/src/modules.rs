//! vexyon-modules — Vexyon's optional modules (Settings → Modules).
//!
//! ONE program with three jobs. A binary of its own: it runs as root, so it
//! holds nothing but this.
//!
//!   status                 Any user, read-only. One line per module, read by
//!                          services/Modules.qml.
//!   set <module> on|off    Root only. Records the choice for the NEXT boot
//!                          and touches nothing that is running. As a normal
//!                          user it hands over to the root-owned copy through
//!                          pkexec (polkit action org.vexyon.modules.set,
//!                          admin password), so the shell never gets more than
//!                          this one narrow, validated operation.
//!   boot-apply             Root only, once per boot, from
//!                          vexyon-modules.service (before sysinit.target).
//!                          Freezes this boot's state in /run and decides
//!                          which services are gated.
//!
//! State
//!   /var/lib/vexyon/modules/<id>.disabled  desired: off from the next boot on
//!   /run/vexyon/modules/<id>.disabled      applied: was off when this boot began
//!   /run/vexyon/modules/<id>.gated         its services may not start this boot
//!   /run/vexyon/modules/<id>.shared        off, but other software uses its
//!                                          services, so they were not gated
//!   /run/vexyon/modules/boot_id            the boot the snapshot belongs to
//!
//! Every service of a module carries a systemd drop-in with
//!     ConditionPathExists=!/run/vexyon/modules/<id>.gated
//! so a gated service, socket or D-Bus activation simply does not start.
//! Packages stay installed and user data is never touched.
//!
//! Failure is always "on": no snapshot (unit missing, helper broken, first
//! boot after installing) means nothing is gated.
//!
//! Shared services are never gated. If other software that needs a module's
//! service is installed (virt-manager and cockpit-machines use the same system
//! libvirt; GNOME, Plasma or Blueman the same BlueZ), turning the module off
//! only hides Vexyon's part. The check only tests whether files exist; as root
//! it never runs anything it finds.
//!
//! Screen recording is a module too, but a session one: it runs no service,
//! so the shell switches it in shell.json and it never comes through here.

use crate::util::*;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};

const STATE_DIR: &str = "/var/lib/vexyon/modules";
const RUN_DIR: &str = "/run/vexyon/modules";
const ROOT_HELPER: &str = "/usr/local/lib/vexyon/vexyon-modules";

struct Module {
    id: &'static str,
    /// the unit that must exist for the module to be installed at all
    unit: &'static str,
}

/// vm         libvirt/QEMU: libvirtd(.socket, -ro, -admin), virtlogd,
///            virtlockd, libvirt-guests, libvirtd-config (NixOS),
///            virt-secret-init-encryption
/// bluetooth  BlueZ: bluetooth.service (also its D-Bus activation)
const MODULES: &[Module] =
    &[Module { id: "vm", unit: "libvirtd.service" }, Module { id: "bluetooth", unit: "bluetooth.service" }];

type Res = Result<(), (i32, String)>;

fn fail<T>(code: i32, msg: impl Into<String>) -> Result<T, (i32, String)> {
    Err((code, msg.into()))
}

const USAGE: &str = "usage: vexyon-modules status
       vexyon-modules set <vm|bluetooth> <on|off>
       vexyon-modules boot-apply [--force]";

/// Hardware the module needs. Reported, never enforced: without it the
/// services' own conditions keep them idle anyway.
fn hardware(id: &str) -> bool {
    match id {
        "vm" => exists("/dev/kvm"),
        _ => listdir("/sys/class/bluetooth").iter().any(|n| n.starts_with("hci")),
    }
}

/// `/a/*/b` -> the directories that match, one level.
fn under(base: &str, tail: &str) -> Vec<String> {
    listdir(base).into_iter().map(|d| format!("{base}/{d}/{tail}")).collect()
}

/// Existence test only: it never executes what it finds.
fn have_bin(name: &str) -> bool {
    let mut dirs: Vec<String> = ["/usr/bin", "/usr/local/bin", "/run/current-system/sw/bin"].map(String::from).into();
    dirs.extend(under("/etc/profiles/per-user", "bin"));
    dirs.extend(under("/home", ".nix-profile/bin"));
    dirs.iter().any(|d| exists(&join(d, name)))
}

/// Other installed software that uses the module's SYSTEM service. Not GNOME
/// Boxes nor a plain virt-install: they use the per-user libvirt.
fn consumers(id: &str) -> Vec<&'static str> {
    let bins: &[(&str, &str)] = match id {
        "vm" => &[("virt-manager", "virt-manager"), ("docker-machine-driver-kvm2", "minikube")],
        _ => &[
            ("blueman-manager", "blueman-manager"),
            ("blueberry", "blueberry"),
            ("overskride", "overskride"),
            ("gnome-shell", "gnome-shell"),
            ("plasmashell", "plasmashell"),
            ("cosmic-comp", "cosmic-comp"),
            ("cinnamon", "cinnamon"),
            ("budgie-desktop", "budgie-desktop"),
        ],
    };
    let mut v: Vec<&str> = bins.iter().filter(|b| have_bin(b.0)).map(|b| b.1).collect();
    let cockpit = ["/usr/share", "/run/current-system/sw/share"];
    if id == "vm" && cockpit.iter().any(|d| exists(&format!("{d}/cockpit/machines/manifest.json"))) {
        v.push("cockpit-machines");
    }
    v
}

fn boot_id() -> String {
    read_trim("/proc/sys/kernel/random/boot_id").unwrap_or_default()
}

/// The snapshot in /run belongs to this boot. Without it nothing is gated.
fn snapshot_current() -> bool {
    let cur = boot_id();
    !cur.is_empty() && read_trim(&format!("{RUN_DIR}/boot_id")) == Some(cur)
}

fn status_line(m: &Module, booted: bool) -> String {
    let desired = if exists(&format!("{STATE_DIR}/{}.disabled", m.id)) { "off" } else { "on" };
    let run = |k: &str| booted && exists(&format!("{RUN_DIR}/{}.{k}", m.id));
    let units = ["/etc/systemd/system", "/run/systemd/system", "/usr/lib/systemd/system", "/lib/systemd/system"];
    format!(
        "id={} desired={desired} applied={} gated={} shared={} available={} hardware={} consumers={}\n",
        m.id,
        if run("disabled") { "off" } else { "on" },
        run("gated") as u8,
        run("shared") as u8,
        units.iter().any(|d| exists(&format!("{d}/{}", m.unit))) as u8,
        hardware(m.id) as u8,
        consumers(m.id).join(",")
    )
}

fn status() -> Res {
    let booted = snapshot_current();
    let rel = read_text("/etc/os-release").unwrap_or_default();
    let os = rel.lines().find_map(|l| l.strip_prefix("ID=")).map(|v| v.replace('"', "")).filter(|v| !v.is_empty());
    let mut o = format!("vexyon-modules version=1 boot={} os={}\n", booted as u8, os.unwrap_or_else(|| "unknown".into()));
    for m in MODULES {
        o += &status_line(m, booted);
    }
    let _ = put(&o);
    Ok(())
}

/// Root-owned plain directories, or refuse. Never follows a symbolic link.
fn ensure_dirs(dirs: &[&str]) -> Res {
    for d in dirs {
        if !lexists(d) && std::fs::DirBuilder::new().mode(0o755).create(d).is_err() {
            return fail(4, format!("cannot create {d}"));
        }
        match std::fs::symlink_metadata(d) {
            Ok(m) if !m.is_dir() => return fail(4, format!("{d} is not a plain directory — refusing to write there")),
            Ok(m) if m.uid() != 0 => return fail(4, format!("{d} is not owned by root — refusing to write there")),
            Ok(_) => {}
            Err(_) => return fail(4, format!("cannot read {d}")),
        }
    }
    Ok(())
}

fn is_root() -> bool {
    // SAFETY: no arguments, cannot fail.
    unsafe { libc::geteuid() == 0 }
}

fn set(id: &str, val: &str) -> Res {
    let Some(m) = MODULES.iter().find(|m| m.id == id) else {
        return fail(2, format!("unknown module: {id} (known: vm bluetooth)"));
    };
    if !["on", "off"].contains(&val) {
        return fail(2, format!("expected on or off, got: {val}"));
    }
    if !is_root() {
        // Hand over to the root-owned copy, never to this file: on Arch it
        // lives in the user's home. pkexec only matches the polkit action when
        // it runs exactly the path the action names.
        let helper = env("VEXYON_MODULES_HELPER").unwrap_or_else(|| ROOT_HELPER.into());
        if which(&helper).is_none() {
            return fail(3, format!("the system part of Vexyon modules is not installed ({helper} is missing) — re-run the Vexyon installer"));
        }
        let wrapped = "/run/wrappers/bin/pkexec";
        return match which(wrapped).or_else(|| which("pkexec")) {
            Some(pk) => fail(exec(&pk, &[&helper, "set", id, val]), "pkexec could not be started"),
            None => fail(3, "pkexec (polkit) is not installed"),
        };
    }
    ensure_dirs(&["/var/lib/vexyon", STATE_DIR])?;
    let f = format!("{STATE_DIR}/{id}.disabled");
    let saved = match val {
        "off" if exists(&f) => Ok(()),
        "off" => {
            let t = format!(
                "# Vexyon: the \"{id}\" module was turned off in Settings → Modules on {}.\n\
                 # Its services stay off from the next boot on. Turn it back on in Settings,\n\
                 # or delete this file; nothing has to be reinstalled.\n",
                now("%Y-%m-%d %H:%M")
            );
            write_atomic(&f, t.as_bytes(), 0o644)
        }
        _ => match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    };
    if saved.is_err() {
        return fail(4, format!("could not save the change in {STATE_DIR}"));
    }
    // the directory too: a power cut must not undo a choice already confirmed
    let _ = std::fs::File::open(STATE_DIR).and_then(|d| d.sync_all());
    let _ = put(&status_line(m, snapshot_current()));
    Ok(())
}

fn boot_apply(force: bool) -> Res {
    if !is_root() {
        return fail(1, "boot-apply must run as root");
    }
    // Only while the system is booting. Started later (nixos-rebuild switch, a
    // re-run installer) it would gate services that are already running, the
    // mid-session change modules promise not to make.
    if !force {
        let st = capture("systemctl", &["is-system-running"], 10).map(|r| dec(&r.1)).unwrap_or_default();
        let st = st.trim();
        if st != "initializing" {
            let st = if st.is_empty() { "unknown" } else { st };
            println!("vexyon-modules: the system is {st}, not booting — nothing applied now; module choices take effect at the next boot");
            return Ok(());
        }
    }
    let cur = boot_id();
    if cur.is_empty() {
        return fail(4, "no boot id — nothing applied");
    }
    if !force && snapshot_current() {
        return Ok(());
    }
    ensure_dirs(&["/run/vexyon", RUN_DIR])?;
    let rm = |f: String| {
        let _ = std::fs::remove_file(f);
    };
    let mark = |f: String, t: &str| write_in_place(&f, t.as_bytes()).map_err(|e| (4, format!("{f}: {}", strerror(&e))));
    rm(format!("{RUN_DIR}/boot_id"));
    for m in MODULES {
        for k in ["disabled", "gated", "shared"] {
            rm(format!("{RUN_DIR}/{}.{k}", m.id));
        }
        if !exists(&format!("{STATE_DIR}/{}.disabled", m.id)) {
            continue;
        }
        mark(format!("{RUN_DIR}/{}.disabled", m.id), "")?;
        let cons = consumers(m.id).join(",");
        if cons.is_empty() {
            mark(format!("{RUN_DIR}/{}.gated", m.id), "")?;
            println!("vexyon-modules: {} is off — its services will not start this boot", m.id);
        } else {
            mark(format!("{RUN_DIR}/{}.shared", m.id), &format!("{cons}\n"))?;
            println!("vexyon-modules: {} is off, but its services stay available for: {cons}", m.id);
        }
    }
    mark(format!("{RUN_DIR}/boot_id"), &format!("{cur}\n"))
}

pub fn main(a: Vec<String>) -> i32 {
    // SAFETY: umask only changes this process' mask.
    unsafe { libc::umask(0o022) };
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let r = match a.as_slice() {
        ["status"] => status(),
        ["set", id, val] => set(id, val),
        ["boot-apply"] => boot_apply(false),
        ["boot-apply", "--force"] => boot_apply(true),
        ["-h" | "--help" | "help"] => {
            println!("{USAGE}");
            return 0;
        }
        _ => {
            println!("{USAGE}");
            return 2;
        }
    };
    match r {
        Ok(()) => 0,
        Err((code, msg)) => {
            eprintln!("vexyon-modules: {msg}");
            code
        }
    }
}
