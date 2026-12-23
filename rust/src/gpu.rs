//! vexyon-gpu-detect and vexyon-gpu-hotplug: which GPU the shell runs on.
//!
//!     vexyon-gpu-detect env            VEXYON_GPU_* variables (install.sh)
//!     vexyon-gpu-detect lua            the content of vexyon-gpu.lua
//!     vexyon-gpu-detect is-igpu cardN  exit 0 ONLY if cardN is the chosen iGPU
//!     vexyon-gpu-detect offload        the GPU a VM can draw its 3D on
//!
//! Reads sysfs and decides for the connectors as they are NOW. No state, no
//! daemon. Modes:
//!   pin             hybrid, every connected screen hangs from the iGPU:
//!                   AQ_DRM_DEVICES = its link, the dGPU is not even opened
//!   nopin-external  hybrid with a screen CONNECTED to another card (HDMI/DP
//!                   wired to the dGPU): Hyprland opens every GPU. Goes back
//!                   to `pin` when it is unplugged (the hotplug handler).
//!   static-single   0-1 GPUs             -> no pin, no hotplug machinery
//!   static-nvidia   boot_vga is NVIDIA   -> no pin (a pin = black screen)
//!   static-none     no iGPU candidate    -> no pin
//!
//! `is-igpu` lets a static udev rule ask instead of carrying a PCI slot:
//! NixOS cannot generate the rule per machine as install.sh does.

use crate::util::*;

const NVIDIA: &str = "0x10de";

fn sys() -> String {
    env("VEXYON_GPU_SYS").unwrap_or_else(|| "/sys/class/drm".into()) // override: tests only
}

fn link() -> String {
    env("VEXYON_GPU_LINK").unwrap_or_else(|| "/dev/dri/vexyon-igpu".into())
}

struct Card {
    name: String,
    /// …/cardN/device
    dev: String,
    slot: String,
    vendor: String,
    boot: bool,
    vram: u64,
}

struct Gpus {
    cards: Vec<Card>,
    /// index of the chosen iGPU
    igpu: Option<usize>,
    mode: &'static str,
    why: String,
}

fn is_card(n: &str) -> bool {
    n.strip_prefix("card").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

fn scan() -> Gpus {
    let sys = sys();
    let mut names = listdir(&sys);
    names.sort();
    let mut cards = Vec::new();
    for n in names.iter().filter(|n| is_card(n)) {
        let dev = format!("{sys}/{n}/device");
        let Some(vendor) = read_trim(&format!("{dev}/vendor")) else { continue }; // not a PCI device
        let num = |f: &str| read_trim(&format!("{dev}/{f}")).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let real = realpath(&dev);
        cards.push(Card {
            name: n.clone(),
            slot: basename(&real).to_string(),
            vendor,
            boot: num("boot_vga") == 1,
            vram: num("mem_info_vram_total"),
            dev,
        });
    }
    // "Integrated": boot_vga (the one the firmware turns on) > Intel > AMD >
    // others; on a tie the one with LESS memory of its own (an APU shows a
    // small carve-out, a dGPU gigabytes). NVIDIA never is.
    let igpu = cards
        .iter()
        .enumerate()
        .filter(|(_, c)| c.vendor != NVIDIA)
        .min_by_key(|(i, c)| {
            let rank = match c.vendor.as_str() {
                _ if c.boot => 0,
                "0x8086" => 1,
                "0x1002" => 2,
                _ => 3,
            };
            (rank, c.vram, *i)
        })
        .map(|(i, _)| i);
    let boot = cards.iter().rfind(|c| c.boot).map(|c| c.vendor.as_str());
    let (mode, why) = if cards.len() <= 1 {
        ("static-single", "single GPU — default device selection is already correct".to_string())
    } else if boot == Some(NVIDIA) {
        ("static-nvidia", "displays are owned by the Nvidia dGPU (boot_vga) — pinning the iGPU would kill the output".into())
    } else if let Some(i) = igpu {
        // A screen CONNECTED to a card that is not the candidate? The
        // connectors are cardN-<connector>/status.
        let ext = names.iter().find(|n| {
            n.split_once('-').is_some_and(|(c, _)| is_card(c) && c != cards[i].name)
                && read_trim(&format!("{sys}/{n}/status")).as_deref() == Some("connected")
        });
        match ext {
            Some(e) => ("nopin-external", format!("display connected on the discrete GPU ({e}) — pin lifted so that output works")),
            None => ("pin", "all connected displays are on the integrated GPU".into()),
        }
    } else {
        ("static-none", format!("no integrated-GPU candidate found among {} GPUs", cards.len()))
    };
    Gpus { cards, igpu, mode, why }
}

fn igpu_name(v: &str) -> String {
    match v {
        "0x8086" => "Intel".into(),
        "0x1002" => "AMD".into(),
        "0x1af4" => "virtio".into(),
        "" => String::new(),
        v => format!("vendor {v}"),
    }
}

fn vendor_name(v: &str) -> String {
    match v {
        NVIDIA => "NVIDIA".into(),
        "0x1af4" => format!("vendor {v}"),
        v => igpu_name(v),
    }
}

/// vexyon-gpu.lua. CANONICAL per mode: the hotplug handler compares it byte
/// by byte and restarts the compositor only when it changes, so it never
/// names the connector.
fn lua(g: &Gpus) -> String {
    let mut o = String::from(
        "-- Vexyon — GPU pin (GENERATED; do not edit — managed by install.sh and
-- vexyon-gpu-hotplug, which rewrites it on iGPU/dGPU display hotplug)
",
    );
    match (g.mode, g.igpu) {
        ("pin", Some(i)) => {
            let (c, l) = (&g.cards[i], link());
            o += &format!(
                "-- Integrated GPU: {} @ PCI {} ({l} via udev rule).
-- Only this device is listed, so Hyprland never opens the discrete GPU.
hl.env(\"AQ_DRM_DEVICES\", \"{l}\")
hl.env(\"WLR_DRM_DEVICES\", \"{l}\")
",
                igpu_name(&c.vendor),
                c.slot
            );
            if g.cards.iter().any(|c| c.vendor == NVIDIA) {
                o += "-- Keep the shell's own GL/Vulkan off the Nvidia dGPU. prime-run overrides
-- all three per app, so manual dGPU offload still works.
hl.env(\"__GLX_VENDOR_LIBRARY_NAME\", \"mesa\")
hl.env(\"__NV_PRIME_RENDER_OFFLOAD\", \"0\")
hl.env(\"__VK_LAYER_NV_optimus\", \"non_NVIDIA_only\")
";
            }
        }
        ("nopin-external", _) => {
            o += "-- An external display is connected to the discrete GPU — the iGPU pin is
-- lifted so Hyprland opens every GPU and can drive that output. It reverts
-- to the iGPU pin automatically when the display is unplugged.
";
        }
        _ => o += &format!("-- No GPU pin: {}\n", g.why),
    }
    o
}

/// For the VM manager: on which GPU a VM can draw its 3D (virtio-gpu +
/// virgl), and whether it can be used now. Asked once, when the manager opens.
///   state   on    hybrid: the dGPU has a DRM card
///           main  the dGPU IS the main GPU: MUX in dGPU mode, a single NVIDIA
///                 (a tower), or several GPUs and none integrated
///           off   there is a dGPU but it cannot be used now (see why)
///           none  only an integrated GPU
///   render  its render node, where QEMU draws
///   why     no-driver (a PCI video device without a DRM card: bound to
///           vfio-pci, or its driver is blocked), envycontrol-integrated,
///           supergfxctl-integrated, supergfxctl-vfio
///   env     what puts ONE app on the dGPU: NVIDIA's three variables (the ones
///           prime-run sets) or, with Mesa, DRI_PRIME with its PCI slot
/// …and `session=`, the render node of the GPU that draws this computer's own
/// session, which is where VMs with 3D by default draw theirs (on a laptop the
/// other one stays asleep).
fn offload(g: &Gpus) -> String {
    let driver = |dev: &str| {
        let l = format!("{dev}/driver");
        if exists(&l) { basename(&realpath(&l)).to_string() } else { String::new() }
    };
    // the NVIDIA one; otherwise the one with most memory
    let best = |skip: Option<usize>| {
        let c = g.cards.iter().enumerate().filter(|(i, _)| Some(*i) != skip);
        c.max_by_key(|(i, c)| (c.vendor == NVIDIA, c.vram, std::cmp::Reverse(*i))).map(|(_, c)| c)
    };
    let (mut st, mut name, mut why, mut drv, mut envs, mut render) =
        ("none", String::new(), "", String::new(), String::new(), String::new());
    let hybrid = matches!(g.mode, "pin" | "nopin-external");
    let pick = match g.mode {
        _ if hybrid => best(g.igpu),
        "static-single" if g.igpu.is_some() => None,
        _ => best(None),
    };
    if let Some(c) = pick {
        st = if hybrid { "on" } else { "main" };
        name = vendor_name(&c.vendor);
        drv = driver(&c.dev);
        let mut nodes = listdir(&format!("{}/drm", c.dev));
        nodes.sort();
        render = nodes.iter().find(|n| n.starts_with("renderD")).map(|n| format!("/dev/dri/{n}")).unwrap_or_default();
        if hybrid {
            envs = if drv == "nvidia" {
                "__NV_PRIME_RENDER_OFFLOAD=1 __VK_LAYER_NV_optimus=NVIDIA_only __GLX_VENDOR_LIBRARY_NAME=nvidia".into()
            } else {
                format!("DRI_PRIME=pci-{}", c.slot.replace([':', '.'], "_"))
            };
        }
    } else if g.igpu.is_some() {
        // One integrated GPU: is it really alone, or did somebody turn a dGPU
        // off? (1) a PCI video device (class 0x03) without a DRM card; (2) the
        // switchers, which in integrated mode take the dGPU OFF the PCI bus:
        // only they know it exists.
        let pci = env("VEXYON_PCI_SYS").unwrap_or_else(|| "/sys/bus/pci/devices".into());
        let mut devs = listdir(&pci);
        devs.sort();
        let lost = devs.iter().map(|d| (d, format!("{pci}/{d}"))).find(|(d, path)| {
            read_trim(&format!("{path}/class")).is_some_and(|c| c.starts_with("0x03")) && !g.cards.iter().any(|c| c.slot == **d)
        });
        let last = |prog: &str, arg: &str| {
            which(prog)?;
            Some(dec(&capture(prog, &[arg], 3)?.1).trim_end().lines().last()?.to_string())
        };
        if let Some((_, path)) = lost {
            (st, why) = ("off", "no-driver");
            name = vendor_name(&read_trim(&format!("{path}/vendor")).unwrap_or_default());
            drv = driver(&path);
        } else if last("envycontrol", "--query").is_some_and(|l| l.eq_ignore_ascii_case("integrated")) {
            (st, why, name) = ("off", "envycontrol-integrated", "NVIDIA".into());
        } else {
            match last("supergfxctl", "-g").as_deref() {
                Some("Integrated") => (st, why) = ("off", "supergfxctl-integrated"),
                Some("Vfio") => (st, why) = ("off", "supergfxctl-vfio"),
                _ => {}
            }
        }
    }
    let node = |c: &Card| {
        let mut nodes = listdir(&format!("{}/drm", c.dev));
        nodes.sort();
        nodes.iter().find(|n| n.starts_with("renderD")).map(|n| format!("/dev/dri/{n}")).unwrap_or_default()
    };
    let own = if hybrid || g.cards.len() == 1 { g.igpu.and_then(|i| g.cards.get(i)).or(g.cards.first()) } else { best(None) };
    let session = own.map(node).unwrap_or_default();
    format!("state={st}\nname={name}\nwhy={why}\ndriver={drv}\nenv={envs}\nrender={render}\nsession={session}\n")
}

pub fn detect_main(a: Vec<String>) -> i32 {
    let g = scan();
    let pick = g.igpu.map(|i| &g.cards[i]);
    match a.first().map(String::as_str).unwrap_or("env") {
        "env" => {
            // install.sh evals this: always inside single quotes
            let q = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
            let nv = g.cards.iter().any(|c| c.vendor == NVIDIA) as u8;
            print!(
                "VEXYON_GPU_MODE={}\nVEXYON_GPU_WHY={}\nVEXYON_GPU_N={}\nVEXYON_GPU_NVIDIA={nv}\nVEXYON_GPU_SLOT={}\nVEXYON_GPU_CARD={}\nVEXYON_GPU_NAME={}\n",
                q(g.mode),
                q(&g.why),
                g.cards.len(),
                q(pick.map_or("", |c| &c.slot)),
                q(pick.map_or("", |c| &c.name)),
                q(&igpu_name(pick.map_or("", |c| &c.vendor))),
            );
            0
        }
        "lua" => {
            print!("{}", lua(&g));
            0
        }
        // Only the dynamic modes have a chosen iGPU: in static-* there must be
        // no link, not even on machines with one GPU.
        "is-igpu" => {
            let yes = matches!(g.mode, "pin" | "nopin-external") && pick.is_some_and(|c| a.get(1) == Some(&c.name));
            !yes as i32
        }
        "offload" => {
            print!("{}", offload(&g));
            0
        }
        _ => {
            eprintln!("usage: vexyon-gpu-detect [env|lua|is-igpu cardN|offload]");
            2
        }
    }
}

/// vexyon-gpu-hotplug /home/USER — root, run by udev on hybrid machines
/// (ACTION=change on cardN). Not a daemon: it works the decision out again
/// and, when the file would not change (DPMS, a re-probe, a second screen on
/// the same GPU), ends at once.
///
/// When it DOES change (a screen crossed between iGPU and dGPU):
///   1. rewrites the user's ~/.config/hypr/vexyon-gpu.lua (keeping its owner)
///      and the greeter's copy;
///   2. leaves the vexyon-gpu-restart flag in the runtime dir of each running
///      Hyprland's owner and sends it SIGTERM: vexyon-start sees the flag and
///      starts Hyprland again INSIDE the same login; greetd restarts the
///      greeter's by itself.
pub fn hotplug_main(a: Vec<String>) -> i32 {
    use std::os::unix::fs::MetadataExt;
    let Some(h) = a.first() else {
        eprintln!("usage: vexyon-gpu-hotplug /home/USER");
        return 2;
    };
    let conf = format!("{h}/.config/hypr/vexyon-gpu.lua");
    let or = |k: &str, d: &str| env(k).unwrap_or_else(|| d.into()); // overrides: tests (and NixOS' greeter dir)
    let greet = env("VEXYON_GREETER_STATE_DIR").unwrap_or_else(|| or("VEXYON_GREETER_DIR", "/etc/greetd/vexyon-greeter"));
    let run = or("VEXYON_RUN_BASE", "/run/user");
    // Plugging something gives a burst of events (one per connector probed):
    // one at a time; the next ones find the file already written.
    let _l = match Lock::take(&or("VEXYON_GPU_LOCK", "/run/vexyon-gpu-hotplug.lock"), 0o600) {
        Ok(l) => l,
        Err(_) => return 1,
    };
    let want = lua(&scan());
    if read_text(&conf).as_deref() == Some(&want) {
        return 0;
    }
    if !is_dir(dirname(&conf)) {
        return 0;
    }
    if write_atomic(&conf, want.as_bytes(), 0o644).is_err() {
        return 1;
    }
    if let Ok(m) = std::fs::metadata(p(h)) {
        chown(&p(&conf), m.uid(), m.gid());
    }
    if is_dir(&greet) {
        let _ = write_in_place(&format!("{greet}/vexyon-gpu.lua"), want.as_bytes());
    }
    // The flag goes BEFORE the SIGTERM.
    for pid in listdir("/proc").iter().filter_map(|n| n.parse::<i32>().ok()).filter(|n| is_hyprland(*n)) {
        let Ok(uid) = std::fs::metadata(format!("/proc/{pid}")).map(|m| m.uid()) else { continue };
        let rd = format!("{run}/{uid}");
        if is_dir(&rd) {
            let flag = format!("{rd}/vexyon-gpu-restart");
            let _ = write_in_place(&flag, b"");
            chown(&p(&flag), uid, u32::MAX);
        }
        // SAFETY: a plain signal.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    0
}

/// By the program it runs, not only by its short name: NixOS wraps the binary
/// and the kernel's name for it is ".Hyprland-wrapp".
fn is_hyprland(pid: i32) -> bool {
    if read_trim(&format!("/proc/{pid}/comm")).as_deref() == Some("Hyprland") {
        return true;
    }
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).map(|e| from_os(e.as_os_str())).unwrap_or_default();
    let n = basename(exe.trim_end_matches(" (deleted)")).trim_start_matches('.').replace("-wrapped", "");
    n == "Hyprland"
}
