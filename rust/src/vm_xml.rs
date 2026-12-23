//! vexyon-vm-xml — edits libvirt domain XML for the VM manager.
//!
//! A PURE FILTER: domain XML in on stdin, changed XML out on stdout:
//!     virsh dumpxml NAME | vexyon-vm-xml ORDER … | virsh define /dev/stdin
//! It never talks to libvirt nor touches files, so it cannot break anything
//! by itself and can be tried on a loose file. `info`, `iface-get`,
//! `iface-retarget` and `pci-list` print their own answer instead.

use crate::dom::{qn, El};
use crate::util::*;
use std::io::Read;

const VX_NS: &str = "https://github.com/vexyon/vm";
const QEMU_NS: &str = "http://libvirt.org/schemas/domain/qemu/1.0";
// Only cosmetic: libvirt goes by the URI, but the expert mode shows the XML.
const PREFIXES: &[(&str, &str)] = &[
    (VX_NS, "vexyon"),
    (QEMU_NS, "qemu"),
    ("http://libosinfo.org/xmlns/libvirt/domain/1.0", "libosinfo"),
];

type Res = Result<(), String>;
type Args<'a> = &'a [String];

fn devices(root: &mut El) -> &mut El {
    root.ensure("devices")
}

fn os_node(root: &mut El) -> Result<&mut El, String> {
    root.find_mut("os").ok_or_else(|| "el dominio no tiene <os>".into())
}

/// Argument `i`, or an error instead of a crash.
fn arg(a: &[String], i: usize) -> Result<&str, String> {
    a.get(i).map(String::as_str).ok_or_else(|| "faltan argumentos".into())
}

// ---- info ------------------------------------------------------------------

/// One TSV row. Tabs and newlines inside a value would shift the columns the
/// QML reads.
fn rec(o: &mut String, section: &str, fields: &[&str]) {
    o.push_str(section);
    for f in fields {
        o.push('\t');
        o.push_str(&f.replace(['\t', '\n'], " "));
    }
    o.push('\n');
}

fn first<'a>(e: Option<&'a El>, keys: &[&str]) -> &'a str {
    e.and_then(|e| keys.iter().map(|k| e.at(k)).find(|v| !v.is_empty())).unwrap_or("")
}

fn at<'a>(e: Option<&'a El>, k: &str) -> &'a str {
    e.map_or("", |e| e.at(k))
}

fn info(root: &El) -> String {
    let mut o = String::new();
    let none = El::new("devices");
    let dev = root.find("devices").unwrap_or(&none);

    for d in dev.find_all("disk") {
        let t = d.find("target");
        rec(&mut o, "@@DISK", &[
            at(t, "dev"),
            at(t, "bus"),
            d.get("device").unwrap_or("disk"),
            // file / block / dir, by the disk's type
            first(d.find("source"), &["file", "dev", "dir"]),
            at(d.find("driver"), "type"),
            if d.has("readonly") { "ro" } else { "rw" },
        ]);
    }
    for n in dev.find_all("interface") {
        rec(&mut o, "@@NIC", &[
            at(n.find("mac"), "address"),
            n.at("type"),
            first(n.find("source"), &["network", "bridge", "dev", "portgroup"]),
            at(n.find("model"), "type"),
            n.find("link").and_then(|l| l.get("state")).unwrap_or("up"),
            at(n.find("backend"), "type"),
            &pf_specs(n).join(";"),
        ]);
    }
    // The guest system: what Vexyon noted when it made the VM, or libosinfo's
    // (virt-manager, virt-install).
    let mut kind = "";
    if let Some(md) = root.find("metadata") {
        for e in md.all() {
            if e.name.local == "vm" && !e.at("os").is_empty() {
                kind = e.at("os");
                break;
            }
            if e.name.local == "os" && kind.is_empty() {
                kind = e.at("id");
            }
        }
    }
    rec(&mut o, "@@OS", &[kind]);
    let own = root.find("metadata").and_then(|m| m.kids.iter().find(|k| k.name == qn(VX_NS, "vm")));
    rec(&mut o, "@@INSTALL", &[at(own, "install")]);
    rec(&mut o, "@@TOOLS", &[at(own, "tools")]);
    rec(&mut o, "@@ACCEL", &[at(own, "accel"), if frames_shared(root) { "shared" } else { "copied" }]);
    // Tuned for its system? What Optimize would change shows up here.
    let hv = root.find("features").and_then(|f| f.find("hyperv")).is_some_and(|h| h.has("stimer"));
    rec(&mut o, "@@TUNED", &[if hv { "1" } else { "0" }]);
    for c in dev.find_all("controller") {
        rec(&mut o, "@@CTRL", &[c.at("type"), c.at("index"), c.at("model")]);
    }
    for m in dev.find_all("video").filter_map(|v| v.find("model")) {
        rec(&mut o, "@@VIDEO", &[m.at("type"), m.at("vram"), m.get("heads").unwrap_or("1"), m.at("vgamem")]);
    }
    let cpu = root.find("cpu");
    let topo = cpu.and_then(|c| c.find("topology"));
    rec(&mut o, "@@CPU", &[at(topo, "sockets"), at(topo, "cores"), at(topo, "threads"), at(cpu, "mode")]);
    if let Some(osn) = root.find("os") {
        for b in osn.find_all("boot") {
            rec(&mut o, "@@BOOT", &[b.at("dev")]);
        }
        // firmware='efi' (automatic) or an explicit <loader> = UEFI
        let fw = match osn.at("firmware") {
            "" if osn.has("loader") => "efi",
            "" => "bios",
            f => f,
        };
        rec(&mut o, "@@FIRMWARE", &[fw]);
    }
    for c in dev.find_all("channel") {
        // state: only in the XML of a running VM
        rec(&mut o, "@@CHAN", &[at(c.find("target"), "name"), c.at("type"), at(c.find("target"), "state")]);
    }
    for f in dev.find_all("filesystem") {
        rec(&mut o, "@@FS", &[
            at(f.find("target"), "dir"),
            first(f.find("source"), &["dir", "socket"]),
            at(f.find("driver"), "type"),
            f.at("accessmode"),
        ]);
    }
    for s in dev.find_all("hostdev").filter(|h| h.at("type") == "usb").filter_map(|h| h.find("source")) {
        rec(&mut o, "@@USBDEV", &[at(s.find("vendor"), "id"), at(s.find("product"), "id")]);
    }
    for a in pci_hostdevs(root) {
        rec(&mut o, "@@PCIDEV", &[&a]);
    }
    let (mode, hostmem, blob) = gl_settings(root);
    rec(&mut o, "@@GL3D", &[&mode, &hostmem, &blob]);
    for g in dev.find_all("graphics") {
        rec(&mut o, "@@GRAPHICS", &[
            g.at("type"),
            at(g.find("clipboard"), "copypaste"),
            g.find("filetransfer").map_or("yes", |f| f.get("enable").unwrap_or("yes")),
        ]);
    }
    // Windows 11 stops at "This PC must support TPM 2.0" without one, and the
    // domain's XML is the only place to see it without starting the guest.
    for t in dev.find_all("tpm") {
        let b = t.find("backend");
        rec(&mut o, "@@TPM", &[t.at("model"), at(b, "type"), at(b, "version")]);
    }
    for s in dev.find_all("sound") {
        rec(&mut o, "@@SOUND", &[s.at("model")]);
    }
    rec(&mut o, "@@REDIR", &[&dev.find_all("redirdev").count().to_string()]);
    rec(&mut o, "@@DESC", &[&root.child_text("description")]);
    rec(&mut o, "@@TITLE", &[&root.child_text("title")]);
    o
}

// ---- boot, video, 3D, CPU ----------------------------------------------------------

/// boot hd,cdrom,network — the boot order in <os>. <boot> there and
/// <boot order=…> on a device exclude each other in libvirt.
fn boot(root: &mut El, a: Args) -> Res {
    os_node(root)?.remove_all("boot");
    drop_device_boot(root);
    let osn = os_node(root)?;
    for d in arg(a, 0)?.split(',').filter(|d| !d.is_empty()) {
        osn.push(El::new("boot").with(&[("dev", d)]));
    }
    Ok(())
}

fn drop_device_boot(e: &mut El) {
    for k in &mut e.kids {
        if k.name.ns.is_empty() && matches!(k.name.local.as_str(), "disk" | "interface" | "hostdev" | "redirdev") {
            k.remove_all("boot");
        }
        drop_device_boot(k);
    }
}

/// video MODEL [vramKiB] [heads]
fn video(root: &mut El, a: Args) -> Res {
    let model = arg(a, 0)?;
    let vram = a.get(1).map_or("", String::as_str);
    let heads = a.get(2).map_or("1", String::as_str);
    let dev = devices(root);
    dev.ensure("video");
    for v in dev.find_all_mut("video") {
        let m = v.ensure("model");
        m.set("type", model);
        m.set("heads", heads);
        // ram/vgamem/vram64 are qxl's only: left on another model libvirt
        // rejects the definition (measured on 12.2.0).
        for k in ["ram", "vgamem", "vram64", "vram"] {
            m.unset(k);
        }
        // virtio-gpu sizes its own memory
        if !vram.is_empty() && model != "virtio" {
            m.set("vram", vram);
        }
    }
    Ok(())
}

/// gpu3d RENDER_NODE [SESSION_NODE [MODE,…]] — the SAME domain with 3D acceleration on that GPU, for
/// `virsh create`: a one-off start with the same name and UUID, so the saved
/// definition does not change.
///   * video: virtio-gpu with accel3d (virgl): QEMU makes virtio-vga-gl;
///   * <graphics type='egl-headless'> on the chosen render node: QEMU draws
///     the guest's 3D there;
///   * the usual SPICE stays, WITHOUT GL: QEMU copies every finished frame
///     into it, so virt-viewer needs no GPU and no buffer import from
///     another card (what breaks SPICE GL across GPUs).
///
/// Or, with frames='shared' and only when both nodes are the same GPU, SPICE
/// WITH GL: the viewer gets the frame itself. Measured on an RTX 5080: at 4K,
/// 13 % of a core instead of 48 %, both at 60 Hz. But QEMU stops the guest's
/// GPU until the viewer has shown each frame, and free-running 3D falls from
/// thousands of frames to twice the screen's rate: that is why it is an option.
fn gpu3d(root: &mut El, a: Args) -> Res {
    let node = arg(a, 0)?;
    if !node.starts_with("/dev/dri/") {
        return Err(format!("render node inválido: {node}"));
    }
    let (mut mode, mut hostmem, mut blob) = gl_settings(root);
    // The third argument names the modes this computer cannot do. Venus:
    // libvirt does not let QEMU create the process it draws in, unless told so
    // for all VMs. Native, on NVIDIA: there is no such thing. With either the
    // guest would come up without a desktop.
    if a.get(2).is_some_and(|s| s.split(',').any(|m| m == mode)) {
        (mode, hostmem, blob) = ("virgl".into(), "0".into(), "off".into());
    }
    let shared = frames_shared(root) && a.get(1).is_some_and(|s| s == node);
    let mut m = El::new("model").with(&[("type", "virtio"), ("heads", "1"), ("primary", "yes")]);
    if blob == "on" {
        // The guest and QEMU share the buffers instead of copying them; libvirt
        // wants shared memory for it.
        m.set("blob", "on");
        shared_memory(root);
    }
    m.push(El::new("acceleration").with(&[("accel3d", "yes")]));
    let mut v = El::new("video");
    v.push(m);
    let dev = devices(root);
    dev.remove_all("video");
    dev.push(v);
    // hostmem (the window of host memory the guest maps) and Venus (Vulkan)
    // have no attribute in libvirt 12.2: they go as QEMU device properties
    // with <qemu:override> on the alias of the first video, `video0`.
    let mut props: Vec<(&str, &str, String)> = Vec::new();
    if hostmem != "0" {
        props.push(("hostmem", "unsigned", (hostmem.parse::<u64>().unwrap_or(0) << 20).to_string()));
    }
    match mode.as_str() {
        "venus" => props.push(("venus", "bool", "true".into())),
        "native" => props.push(("drm_native_context", "bool", "true".into())),
        _ => {}
    }
    if !props.is_empty() {
        let q = |t: &str| qn(QEMU_NS, t);
        let ov = root.ensure_name(q("override"));
        let i = match ov.kids.iter().rposition(|d| d.name == q("device") && d.at("alias") == "video0") {
            Some(i) => i,
            None => {
                ov.push(El::new(q("device")).with(&[("alias", "video0")]));
                ov.kids.len() - 1
            }
        };
        let fe = ov.kids[i].ensure_name(q("frontend"));
        for (name, typ, val) in props {
            fe.remove_if(|p| p.name == q("property") && p.at("name") == name);
            fe.push(El::new(q("property")).with(&[("name", name), ("type", typ), ("value", &val)]));
        }
    }
    let dev = devices(root);
    dev.remove_if(|g| g.is("graphics") && g.at("type") == "egl-headless");
    for g in dev.find_all_mut("graphics").filter(|g| g.at("type") == "spice") {
        g.remove_all("gl");
        if shared {
            // a local socket, handed over by libvirt: buffers do not travel
            // over a network one
            for k in ["port", "tlsPort", "autoport", "listen", "socket"] {
                g.unset(k);
            }
            g.remove_all("listen");
            g.push(El::new("listen").with(&[("type", "none")]));
            g.push(El::new("gl").with(&[("enable", "yes"), ("rendernode", node)]));
        }
    }
    if shared {
        return Ok(());
    }
    let mut g = El::new("graphics").with(&[("type", "egl-headless")]);
    g.push(El::new("gl").with(&[("rendernode", node)]));
    dev.push(g);
    Ok(())
}

/// cpu SOCKETS CORES THREADS — any 0 removes the topology.
fn cpu(root: &mut El, a: Args) -> Res {
    let (s, c, t) = (arg(a, 0)?, arg(a, 1)?, arg(a, 2)?);
    if !root.has("cpu") {
        root.push(El::new("cpu").with(&[("mode", "host-passthrough")]));
    }
    let cpu = root.ensure("cpu");
    if [s, c, t].contains(&"0") {
        if let Some(i) = cpu.kids.iter().position(|e| e.is("topology")) {
            cpu.kids.remove(i);
        }
        return Ok(());
    }
    let topo = cpu.ensure("topology");
    for (k, v) in [("sockets", s), ("cores", c), ("threads", t)] {
        topo.set(k, v);
    }
    Ok(())
}

const HOSTMEM_MIB: &[&str] = &["0", "1024", "2048", "4096", "8192"];

/// (mode, hostmem MiB, blob) for "Start with 3D acceleration". Kept in the
/// metadata, not in <video>, because the 3D start is a one-off. Venus and the
/// native context force blob and a hostmem window: they do not start without
/// them.
fn gl_settings(root: &El) -> (String, String, String) {
    let e = root.find("metadata").and_then(|m| m.kids.iter().find(|k| k.name == qn(VX_NS, "vm")));
    let mode = match at(e, "gl") { m @ ("venus" | "native") => m, _ => "virgl" };
    let needs = mode != "virgl";
    let mut hostmem = match at(e, "hostmem") {
        h if HOSTMEM_MIB.contains(&h) => h,
        _ => "0",
    };
    if needs && hostmem == "0" {
        hostmem = "4096";
    }
    let blob = if needs || at(e, "blob") == "on" { "on" } else { "off" };
    (mode.into(), hostmem.into(), blob.into())
}

fn frames_shared(root: &El) -> bool {
    root.find("metadata").and_then(|m| m.kids.iter().find(|k| k.name == qn(VX_NS, "vm"))).is_some_and(|e| e.at("frames") == "shared")
}

/// accel on|off — whether a plain Start uses the 3D of gpu3d.
fn accel(root: &mut El, a: Args) -> Res {
    match arg(a, 0)? {
        "on" => vx(root).set("accel", "on"),
        _ => vx(root).unset("accel"),
    }
    Ok(())
}

/// frames shared|copied — see gpu3d.
fn frames(root: &mut El, a: Args) -> Res {
    match arg(a, 0)? {
        "shared" => vx(root).set("frames", "shared"),
        _ => vx(root).unset("frames"),
    }
    Ok(())
}

/// gl3d virgl|venus|native HOSTMEM_MIB on|off
fn gl3d(root: &mut El, a: Args) -> Res {
    let (mode, hostmem, blob) = (arg(a, 0)?, arg(a, 1)?, arg(a, 2)?);
    if !["virgl", "venus", "native"].contains(&mode) {
        return Err(format!("modo 3D inválido: {mode}"));
    }
    if !HOSTMEM_MIB.contains(&hostmem) {
        return Err(format!("hostmem inválido: {hostmem}"));
    }
    if !["on", "off"].contains(&blob) {
        return Err(format!("blob inválido: {blob}"));
    }
    let e = root.ensure("metadata").ensure_name(qn(VX_NS, "vm"));
    e.set("gl", mode);
    e.set("hostmem", hostmem);
    e.set("blob", blob);
    Ok(())
}

/// vram MIB — video memory of qxl, vga, vmvga and bochs.
/// qxl: `vgamem` (the framebuffer) decides the resolution: 16 MiB reach
/// 2560x1600, 32 a 4K, 64 two 4K; `ram` has to be at least twice that.
/// virtio-gpu has no fixed video memory: it draws in the guest's RAM.
fn vram(root: &mut El, a: Args) -> Res {
    let mib = arg(a, 0)?;
    if !["16", "32", "64", "128", "256"].contains(&mib) {
        return Err(format!("memoria de vídeo inválida: {mib} MiB"));
    }
    let kib = mib.parse::<u32>().unwrap_or(16) * 1024;
    for m in devices(root).find_all_mut("video").filter_map(|v| v.find_mut("model")) {
        match m.at("type") {
            "qxl" if kib > 65536 => return Err("qxl: como mucho 64 MiB de framebuffer".into()),
            "qxl" => {
                m.set("vgamem", &kib.to_string());
                m.set("ram", &(2 * kib).max(65536).to_string());
                m.set("vram", &kib.max(65536).to_string());
            }
            "vga" | "vmvga" | "bochs" => m.set("vram", &kib.to_string()),
            t => return Err(format!("el modelo {t} no tiene memoria de vídeo fija")),
        }
    }
    Ok(())
}

// ---- PCI and USB devices ------------------------------------------------------------

type Pci = (u32, u32, u32, u32);

fn hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(s, 16).ok()
}

/// "0000:01:00.0" -> (domain, bus, slot, function)
fn pci_parse(s: &str) -> Result<Pci, String> {
    (|| {
        let mut it = s.split(':');
        let (d, b, rest) = (hex(it.next()?)?, hex(it.next()?)?, it.next()?);
        let (sl, f) = rest.split_once('.')?;
        it.next().is_none().then_some((d, b, hex(sl)?, hex(f)?))
    })()
    .ok_or_else(|| format!("dirección PCI inválida: {s}"))
}

fn pci_of(h: &El) -> Option<Pci> {
    if h.at("type") != "pci" || !h.is("hostdev") {
        return None;
    }
    let a = h.find("source")?.find("address")?;
    let f = |k: &str| hex(a.get(k).unwrap_or("0"));
    Some((f("domain")?, f("bus")?, f("slot")?, f("function")?))
}

fn pci_text(p: Pci) -> String {
    format!("{:04x}:{:02x}:{:02x}.{:x}", p.0, p.1, p.2, p.3)
}

fn pci_hostdevs(root: &El) -> Vec<String> {
    root.find("devices").map(|d| d.kids.iter().filter_map(pci_of).map(pci_text).collect()).unwrap_or_default()
}

/// pci-add ADDR… — VFIO passthrough (managed: libvirt takes it from the host
/// at start and gives it back at shutdown).
fn pci_add(root: &mut El, a: Args) -> Res {
    let have = pci_hostdevs(root);
    for s in a {
        let x = pci_parse(s)?;
        if have.contains(&pci_text(x)) {
            continue;
        }
        let mut src = El::new("source");
        src.push(El::new("address").with(&[
            ("domain", &format!("0x{:04x}", x.0)),
            ("bus", &format!("0x{:02x}", x.1)),
            ("slot", &format!("0x{:02x}", x.2)),
            ("function", &format!("0x{:x}", x.3)),
        ]));
        let mut hd = El::new("hostdev").with(&[("mode", "subsystem"), ("type", "pci"), ("managed", "yes")]);
        hd.push(src);
        devices(root).push(hd);
    }
    Ok(())
}

fn pci_del(root: &mut El, a: Args) -> Res {
    let want = a.iter().map(|s| pci_parse(s)).collect::<Result<Vec<_>, _>>()?;
    devices(root).remove_if(|h| pci_of(h).is_some_and(|p| want.contains(&p)));
    Ok(())
}

/// usb-add VENDOR PRODUCT — on any port. `optional`: when it is not plugged
/// in the VM starts without it instead of failing.
fn usb_add(root: &mut El, a: Args) -> Res {
    let mut s = El::new("source").with(&[("startupPolicy", "optional")]);
    s.push(El::new("vendor").with(&[("id", arg(a, 0)?)]));
    s.push(El::new("product").with(&[("id", arg(a, 1)?)]));
    let mut hd = El::new("hostdev").with(&[("mode", "subsystem"), ("type", "usb"), ("managed", "yes")]);
    hd.push(s);
    devices(root).push(hd);
    Ok(())
}

fn usb_del(root: &mut El, a: Args) -> Res {
    let (ven, pro) = (arg(a, 0)?, arg(a, 1)?);
    let dev = devices(root);
    let hit = dev.kids.iter().position(|h| {
        h.is("hostdev")
            && h.at("type") == "usb"
            && h.find("source").is_some_and(|s| at(s.find("vendor"), "id") == ven && at(s.find("product"), "id") == pro)
    });
    if let Some(i) = hit {
        dev.kids.remove(i);
    }
    Ok(())
}

// ---- channels, SPICE, shared folders ----------------------------------------------------

const SPICE_AGENT: &str = "com.redhat.spice.0";
const GUEST_AGENT: &str = "org.qemu.guest_agent.0";
const WEBDAV: &str = "org.spice-space.webdav.0";

/// A virtio channel by name, there or not.
fn channel(root: &mut El, on: bool, name: &str, typ: &str, source: bool) -> Res {
    let dev = devices(root);
    let have = dev.kids.iter().position(|c| c.is("channel") && at(c.find("target"), "name") == name);
    match (on, have) {
        (true, None) => {
            let mut c = El::new("channel").with(&[("type", typ)]);
            if source {
                c.push(El::new("source").with(&[("channel", name)]));
            }
            c.push(El::new("target").with(&[("type", "virtio"), ("name", name)]));
            dev.push(c);
        }
        (false, Some(i)) => {
            dev.kids.remove(i);
        }
        _ => {}
    }
    Ok(())
}

/// spice-agent on|off — what spice-vdagent INSIDE the guest talks through:
/// without it there is no shared clipboard and no automatic resize.
fn spice_agent(root: &mut El, a: Args) -> Res {
    channel(root, arg(a, 0)? == "on", SPICE_AGENT, "spicevmc", false)
}

/// guest-agent on|off — with it libvirt knows the VM's addresses even when
/// bridged or on private NAT, and "Shut down" asks the system to do it.
fn guest_agent(root: &mut El, a: Args) -> Res {
    channel(root, arg(a, 0)? == "on", GUEST_AGENT, "unix", false)
}

/// webdav on|off — share a folder FROM THE WINDOW of the VM (spice-webdavd
/// inside the guest).
/// The port of Vexyon's guest tools: files copied and dropped, both ways.
const FILES_PORT: &str = "org.vexyon.guest.0";
fn files(root: &mut El, a: Args) -> Res {
    channel(root, arg(a, 0)? == "on", FILES_PORT, "unix", false)
}

fn webdav(root: &mut El, a: Args) -> Res {
    channel(root, arg(a, 0)? == "on", WEBDAV, "spiceport", true)
}

fn spice_flag(root: &mut El, tag: &str, attr: &str, on: bool) -> Res {
    for g in devices(root).find_all_mut("graphics").filter(|g| g.at("type") == "spice") {
        g.ensure(tag).set(attr, if on { "yes" } else { "no" });
    }
    Ok(())
}

/// usbredir N — N USB redirection channels over SPICE.
fn usbredir(root: &mut El, a: Args) -> Res {
    let n: i64 = arg(a, 0)?.trim().parse().map_err(|_| "número no válido".to_string())?;
    let dev = devices(root);
    dev.remove_all("redirdev");
    for _ in 0..n.clamp(0, 16) {
        dev.push(El::new("redirdev").with(&[("bus", "usb"), ("type", "spicevmc")]));
    }
    Ok(())
}

/// ~ and $HOME -> the real path: libvirt is not a shell.
fn expand(s: &str) -> String {
    let h = home();
    let mut s = s.replace("${HOME}", &h).replace("$HOME", &h);
    if s == "~" || s.starts_with("~/") {
        s = format!("{h}{}", &s[1..]);
    }
    if !s.starts_with('/') {
        s = join(&std::env::current_dir().map(|d| from_os(d.as_os_str())).unwrap_or_default(), &s);
    }
    normpath(&s)
}

/// Guest memory that can be shared (memfd): virtiofs and virtio-gpu's blob
/// resources need it, or the domain does not start.
fn shared_memory(root: &mut El) {
    let mb = root.ensure("memoryBacking");
    if !mb.has("source") {
        mb.push(El::new("source").with(&[("type", "memfd")]));
    }
    if !mb.has("access") {
        mb.push(El::new("access").with(&[("mode", "shared")]));
    }
}

/// fs-add HOST_PATH TAG — a shared folder over virtiofs.
fn fs_add(root: &mut El, a: Args) -> Res {
    let (src, tag) = (expand(arg(a, 0)?), arg(a, 1)?);
    let dev = devices(root);
    if dev.find_all("filesystem").any(|f| at(f.find("target"), "dir") == tag) {
        return Err(format!("ya existe una carpeta compartida con la etiqueta '{tag}'"));
    }
    let mut fs = El::new("filesystem").with(&[("type", "mount"), ("accessmode", "passthrough")]);
    fs.push(El::new("driver").with(&[("type", "virtiofs")]));
    fs.push(El::new("source").with(&[("dir", &src)]));
    fs.push(El::new("target").with(&[("dir", tag)]));
    dev.push(fs);
    shared_memory(root);
    Ok(())
}

fn fs_del(root: &mut El, a: Args) -> Res {
    let tag = arg(a, 0)?;
    devices(root).remove_if(|f| f.is("filesystem") && f.find("target").is_some_and(|t| t.get("dir") == Some(tag)));
    Ok(())
}

// ---- controllers, TPM, sound --------------------------------------------------------------

/// controller-add TYPE [MODEL] — at the first free index of that type.
fn controller_add(root: &mut El, a: Args) -> Res {
    let typ = arg(a, 0)?;
    let model = a.get(1).map_or("", String::as_str);
    let dev = devices(root);
    let used: Vec<u32> = dev
        .find_all("controller")
        .filter(|c| c.at("type") == typ)
        .filter_map(|c| c.get("index").unwrap_or("0").parse().ok())
        .collect();
    let idx = (0..).find(|i| !used.contains(i)).unwrap_or(0);
    let mut c = El::new("controller").with(&[("type", typ), ("index", &idx.to_string())]);
    if !model.is_empty() {
        c.set("model", model);
    }
    dev.push(c);
    Ok(())
}

/// tpm on|off [MODEL] — a TPM 2.0 emulated by swtpm. WITHOUT IT Windows 11
/// does not get past its first screen. libvirtd starts swtpm, which does not
/// have to be on the user's PATH. tpm-crb is what Windows expects on a modern
/// q35/UEFI machine; tpm-tis is for old guests and i440fx.
fn tpm(root: &mut El, a: Args) -> Res {
    let on = !["off", "0", "false", "no"].contains(&arg(a, 0)?);
    let dev = devices(root);
    dev.remove_all("tpm");
    if on {
        let mut t = El::new("tpm").with(&[("model", a.get(1).map_or("tpm-crb", String::as_str))]);
        t.push(El::new("backend").with(&[("type", "emulator"), ("version", "2.0")]));
        dev.push(t);
    }
    Ok(())
}

/// scsi-virtio — every SCSI controller libvirt chose by itself becomes
/// virtio-scsi. `attach-disk --targetbus scsi` declares no model and libvirt
/// picks lsilogic, which Windows Server 2022 and 11 have no driver for, while
/// virtio-win's vioscsi only binds to virtio-scsi: "driver loaded, no disk".
/// One that somebody chose by hand (lsisas1068, megasas…) is left alone.
fn scsi_virtio(root: &mut El, _: Args) -> Res {
    let dev = devices(root);
    let mut found = false;
    for c in dev.find_all_mut("controller").filter(|c| c.at("type") == "scsi") {
        found = true;
        if ["", "auto", "lsilogic"].contains(&c.at("model")) {
            c.set("model", "virtio-scsi");
            c.remove_all("address"); // the old model's may not fit
        }
    }
    if !found {
        dev.push(El::new("controller").with(&[("type", "scsi"), ("index", "0"), ("model", "virtio-scsi")]));
    }
    Ok(())
}

/// sound MODEL|none
fn sound(root: &mut El, a: Args) -> Res {
    let model = arg(a, 0)?;
    let dev = devices(root);
    dev.remove_all("sound");
    if model != "none" {
        dev.push(El::new("sound").with(&[("model", model)]));
    }
    Ok(())
}

// ---- network cards ---------------------------------------------------------------------------

fn has_mac(n: &El, mac: &str) -> bool {
    n.is("interface") && n.find("mac").is_some_and(|m| m.at("address").eq_ignore_ascii_case(mac))
}

fn no_nic(mac: &str) -> String {
    format!("no hay ninguna interfaz con la MAC {mac} en este dominio")
}

fn nic<'a>(root: &'a mut El, mac: &str) -> Result<&'a mut El, String> {
    devices(root).kids.iter_mut().find(|n| has_mac(n, mac)).ok_or_else(|| no_nic(mac))
}

/// <portForward> of a passt adapter -> "tcp:8080:80:127.0.0.1"
/// (protocol:host port:guest port:listening address).
fn pf_specs(n: &El) -> Vec<String> {
    let mut out = Vec::new();
    for pf in n.find_all("portForward") {
        for r in pf.find_all("range").filter(|r| !r.at("start").is_empty()) {
            let s = r.at("start");
            out.push(format!("{}:{s}:{}:{}", pf.get("proto").unwrap_or("tcp"), r.get("to").unwrap_or(s), pf.at("address")));
        }
    }
    out
}

/// nic-user MAC — private NAT with passt: user networking through this
/// computer's normal sockets, with no bridge and no kernel forwarding, so
/// neither Docker's FORWARD DROP nor any firewall here touches it. Like the
/// other two, the same card: same MAC, model and slot, another attachment.
fn nic_user(root: &mut El, a: Args) -> Res {
    let n = nic(root, arg(a, 0)?)?;
    n.set("type", "user");
    for t in ["source", "target", "virtualport", "bandwidth"] {
        n.remove_all(t);
    }
    let b = n.ensure("backend");
    b.attrs.clear();
    b.set("type", "passt");
    Ok(())
}

/// pf-set MAC [proto:host:guest[:address]]… — replaces ALL the port forwards
/// of that passt adapter. passt only reads them when the VM starts.
fn pf_set(root: &mut El, a: Args) -> Res {
    let mac = arg(a, 0)?;
    let n = nic(root, mac)?;
    if n.at("type") != "user" || at(n.find("backend"), "type") != "passt" {
        return Err(format!("el adaptador {mac} no es de NAT privada (passt)"));
    }
    let port = |p: &str| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|x| x > 0);
    let mut seen: Vec<(String, String, String)> = Vec::new();
    let mut new = Vec::new();
    for spec in &a[1..] {
        let f: Vec<&str> = spec.splitn(4, ':').collect();
        if f.len() < 3 {
            return Err(format!("reenvío mal escrito: {spec}"));
        }
        let addr = f.get(3).copied().unwrap_or("");
        if !["tcp", "udp"].contains(&f[0]) || !port(f[1]) || !port(f[2]) {
            return Err(format!("reenvío no válido: {spec}"));
        }
        if !["", "127.0.0.1", "0.0.0.0", "::1", "::"].contains(&addr) {
            return Err(format!("dirección de escucha no válida: {addr}"));
        }
        let key = (f[0].to_string(), f[1].to_string(), addr.to_string());
        if seen.contains(&key) {
            return Err(format!("el puerto {}/{} del anfitrión está repetido", f[1], f[0]));
        }
        seen.push(key);
        let mut pf = El::new("portForward").with(&[("proto", f[0])]);
        if !addr.is_empty() {
            pf.set("address", addr);
        }
        pf.push(El::new("range").with(&[("start", f[1]), ("to", f[2])]));
        new.push(pf);
    }
    n.remove_all("portForward");
    n.kids.extend(new);
    Ok(())
}

/// nic-mac MAC NEW_MAC — unicast addresses only.
fn nic_mac(root: &mut El, a: Args) -> Res {
    let (old, new) = (arg(a, 0)?, arg(a, 1)?.to_lowercase());
    let parts: Vec<&str> = new.split(':').collect();
    let ok = parts.len() == 6 && parts.iter().all(|x| x.len() == 2 && x.bytes().all(|b| b.is_ascii_hexdigit()));
    if !ok {
        return Err(format!("MAC no válida: {new}"));
    }
    if u8::from_str_radix(parts[0], 16).unwrap_or(1) & 1 == 1 {
        return Err(format!("una MAC de multidifusión no vale para un adaptador: {new}"));
    }
    if new != old.to_lowercase() && devices(root).kids.iter().any(|n| has_mac(n, &new)) {
        return Err(format!("otra interfaz de esta VM ya usa {new}"));
    }
    nic(root, old)?.ensure("mac").set("address", &new);
    Ok(())
}

/// nic-model MAC MODEL — Windows has no built-in driver for virtio-net: it is
/// left WITHOUT NETWORK; e1000e it knows by itself.
fn nic_model(root: &mut El, a: Args) -> Res {
    let (mac, model) = (arg(a, 0)?, arg(a, 1)?);
    let n = nic(root, mac)?;
    n.ensure("model").set("type", model);
    // libvirt gives a new PCI address: the old model's may not be valid for
    // the new one, and a wrong fixed address aborts the define.
    n.remove_all("address");
    Ok(())
}

/// Attach a card somewhere else and change NOTHING else of it: inside the
/// guest no new card appears (removing and adding would make one).
fn retarget(root: &mut El, mac: &str, typ: &str, name: &str) -> Res {
    let n = nic(root, mac)?;
    n.set("type", typ);
    let s = n.ensure("source");
    // `portid`, and the bridge/network of the live XML, belong to the OLD one
    for k in ["network", "bridge", "dev", "portgroup", "portid", "mode"] {
        if k != typ {
            s.unset(k);
        }
    }
    s.set(typ, name);
    n.remove_all("backend"); // passt's
    n.remove_all("portForward");
    if typ == "bridge" {
        n.remove_all("virtualport"); // a managed network's does not fit a bridge
    }
    Ok(())
}

/// iface-get MAC — ONLY that <interface>, for `virsh detach-device`:
/// `detach-interface` needs the exact type and otherwise says the card is
/// not there.
fn iface_get(root: &mut El, mac: &str) -> Result<String, String> {
    Ok(nic(root, mac)?.write(PREFIXES))
}

// ---- the domain as a whole ----------------------------------------------------------------------

fn desc(root: &mut El, a: Args) -> Res {
    match a.first().map_or("", String::as_str) {
        "" => root.remove_all("description"),
        t => root.ensure("description").text = t.to_string(),
    }
    Ok(())
}

/// firmware bios|uefi — chosen by libvirt from QEMU's descriptors, no paths.
fn firmware(root: &mut El, a: Args) -> Res {
    let want = arg(a, 0)?;
    let osn = os_node(root)?;
    for t in ["loader", "nvram", "firmware"] {
        osn.remove_all(t);
    }
    if want == "uefi" {
        osn.set("firmware", "efi");
    } else {
        osn.unset("firmware");
    }
    Ok(())
}

fn set_name(root: &mut El, new: &str) -> Res {
    root.find_mut("name").ok_or("el dominio no tiene <name>")?.text = new.to_string();
    root.remove_all("uuid"); // libvirt makes a new one
    Ok(())
}

/// disk-repath TARGET NEW_PATH qcow2|raw
fn disk_repath(root: &mut El, a: Args) -> Res {
    let (target, path, fmt) = (arg(a, 0)?, arg(a, 1)?, arg(a, 2)?);
    if !["qcow2", "raw"].contains(&fmt) {
        return Err(format!("formato no válido para el disco de una VM: {fmt}"));
    }
    let d = devices(root)
        .find_all_mut("disk")
        .find(|d| d.find("target").is_some_and(|t| t.get("dev") == Some(target)))
        .ok_or_else(|| format!("no hay ningún disco {target}"))?;
    let s = d.ensure("source");
    for k in ["dev", "dir", "volume", "pool"] {
        s.unset(k);
    }
    s.set("file", path);
    d.set("type", "file");
    if !d.has("driver") {
        d.push(El::new("driver").with(&[("name", "qemu")]));
    }
    d.ensure("driver").set("type", fmt);
    d.remove_all("backingStore"); // libvirt reads it again from the new file
    Ok(())
}

/// clone NEW_NAME [old=new …] — ready for `define`: no UUID, no MACs (two VMs
/// with the same one fight over DHCP), disk paths replaced, and no NVRAM (it
/// would point at the original's).
fn clone(root: &mut El, a: Args) -> Res {
    set_name(root, arg(a, 0)?)?;
    let map: Vec<(&str, &str)> = a[1..].iter().filter_map(|p| p.split_once('=')).collect();
    let dev = devices(root);
    for n in dev.find_all_mut("interface") {
        n.remove_all("mac");
    }
    for s in dev.find_all_mut("disk").filter_map(|d| d.find_mut("source")) {
        for k in ["file", "dev", "dir"] {
            let new = s.get(k).and_then(|v| map.iter().rev().find(|m| m.0 == v)).map(|m| m.1);
            if let Some(n) = new {
                s.set(k, n);
            }
        }
    }
    if let Some(o) = root.find_mut("os") {
        o.remove_all("nvram");
    }
    Ok(())
}

// ---- tuning for the guest system, unattended installation -------------------------

fn vx(root: &mut El) -> &mut El {
    root.ensure("metadata").ensure_name(qn(VX_NS, "vm"))
}

/// vcpus N — and the topology with them: libvirt refuses a processor count
/// that the topology does not add up to. Cores change, the rest stays.
fn vcpus(root: &mut El, a: Args) -> Res {
    let n: u32 = arg(a, 0)?.parse().ok().filter(|n| (1..=512).contains(n)).ok_or("número no válido")?;
    let v = root.ensure("vcpu");
    v.text = n.to_string();
    v.unset("current");
    root.remove_all("vcpus");
    if let Some(t) = root.find_mut("cpu").and_then(|c| c.find_mut("topology")) {
        let threads = t.at("threads").parse::<u32>().unwrap_or(1).max(1);
        let (cores, threads) = if n.is_multiple_of(threads) { (n / threads, threads) } else { (n, 1) };
        for (k, v) in [("sockets", 1), ("dies", 1), ("clusters", 1), ("cores", cores), ("threads", threads)] {
            if k == "sockets" || k == "cores" || k == "threads" || t.get(k).is_some() {
                t.set(k, &v.to_string());
            }
        }
    }
    Ok(())
}

/// What the guest deletes is given back to this computer's disk.
fn discard(root: &mut El) {
    for d in devices(root).find_all_mut("disk") {
        if d.get("device").unwrap_or("disk") == "disk" {
            let r = d.ensure("driver");
            r.set("discard", "unmap");
            r.set("detect_zeroes", "unmap");
        }
    }
}

/// tune windows|linux — the definition a VM of that system should have. New
/// VMs go through here as well as the Optimize button, so both get the same.
/// Never touches what a guest already installed depends on to start: the bus
/// of its disk, the model of its network card, its firmware.
fn tune(root: &mut El, a: Args) -> Res {
    let win = match arg(a, 0)? {
        "windows" => true,
        "linux" => false,
        o => return Err(format!("sistema desconocido: {o}")),
    };
    discard(root);
    // No sleep offered: a guest that suspends by itself looks switched off
    // from outside, and Windows did not wake up again (measured, QEMU 11.1).
    let pm = root.ensure("pm");
    for k in ["suspend-to-mem", "suspend-to-disk"] {
        pm.ensure(k).set("enabled", "no");
    }
    channel(root, true, FILES_PORT, "unix", false)?;
    for v in devices(root).find_all_mut("video") {
        let m = v.ensure("model");
        if ["qxl", "vga", "cirrus", "vmvga", "bochs"].contains(&m.at("type")) {
            m.set("type", "virtio");
            for k in ["ram", "vgamem", "vram64", "vram"] {
                m.unset(k);
            }
            v.remove_all("address");
        }
    }
    if !win {
        return Ok(());
    }
    // Hyper-V enlightenments: Windows knows it is a guest and stops waiting
    // for timers, interrupts and locks as if it owned the processor.
    let h = root.ensure("features").ensure("hyperv");
    h.set("mode", "custom");
    for k in ["relaxed", "vapic", "spinlocks", "vpindex", "runtime", "synic", "stimer", "reset", "frequencies", "tlbflush", "ipi"] {
        h.ensure(k).set("state", "on");
    }
    h.ensure("spinlocks").set("retries", "8191");
    // One socket: client Windows uses two at most, whatever the vCPUs.
    let n: String = root.child_text("vcpu").trim().to_string();
    if !root.has("cpu") {
        root.push(El::new("cpu").with(&[("mode", "host-passthrough")]));
    }
    let c = root.ensure("cpu");
    if !c.has("topology") && n.parse::<u32>().is_ok() {
        c.push(El::new("topology").with(&[("sockets", "1"), ("cores", &n), ("threads", "1")]));
    }
    // Windows keeps the hardware clock in local time.
    let c = root.ensure("clock");
    for k in ["adjustment", "basis", "timezone", "start"] {
        c.unset(k);
    }
    c.set("offset", "localtime");
    for (name, k, v) in [("rtc", "tickpolicy", "catchup"), ("pit", "tickpolicy", "delay"), ("hpet", "present", "no"), ("hypervclock", "present", "yes")] {
        c.remove_if(|t| t.is("timer") && t.at("name") == name);
        c.push(El::new("timer").with(&[("name", name), (k, v)]));
    }
    Ok(())
}

/// install STATE|none — where an unattended installation is (see Vm.qml).
fn install(root: &mut El, a: Args) -> Res {
    match arg(a, 0)? {
        "none" => vx(root).unset("install"),
        s => vx(root).set("install", s),
    }
    Ok(())
}

/// tools on|off — whether to tell that the guest tools are missing.
fn tools(root: &mut El, a: Args) -> Res {
    match arg(a, 0)? {
        "off" => vx(root).set("tools", "off"),
        _ => vx(root).unset("tools"),
    }
    Ok(())
}

/// install-boot KERNEL INITRD CMDLINE_FILE — for `virsh create`: the start
/// that installs a Linux. Its reboot ends it, or the installer would start
/// again.
fn install_boot(root: &mut El, a: Args) -> Res {
    let line = read_trim(arg(a, 2)?).ok_or("falta la línea de órdenes del instalador")?;
    let osn = os_node(root)?;
    osn.remove_all("boot");
    for (k, v) in [("kernel", arg(a, 0)?), ("initrd", arg(a, 1)?), ("cmdline", line.as_str())] {
        osn.ensure(k).text = v.to_string();
    }
    root.ensure("on_reboot").text = "destroy".into();
    Ok(())
}

/// cd-del PATH… — takes away the drives holding those discs.
fn cd_del(root: &mut El, a: Args) -> Res {
    arg(a, 0)?;
    devices(root).remove_if(|d| d.is("disk") && d.at("device") == "cdrom" && a.iter().any(|p| at(d.find("source"), "file") == p));
    Ok(())
}

/// cd-add PATH… — a drive for each disc, at the first free SATA places.
fn cd_add(root: &mut El, a: Args) -> Res {
    for p in a {
        let dev = devices(root);
        let used: Vec<String> = dev.find_all("disk").map(|d| at(d.find("target"), "dev").to_string()).collect();
        let t = ('a'..='z').map(|c| format!("sd{c}")).find(|t| !used.contains(t)).ok_or("no quedan nombres de destino libres")?;
        let mut d = El::new("disk").with(&[("type", "file"), ("device", "cdrom")]);
        d.push(El::new("driver").with(&[("name", "qemu"), ("type", "raw")]));
        d.push(El::new("source").with(&[("file", p)]));
        d.push(El::new("target").with(&[("dev", &t), ("bus", "sata")]));
        d.push(El::new("readonly"));
        dev.push(d);
    }
    Ok(())
}

/// alias-path ALIAS — from the live XML: the file in that drive.
fn alias_path(root: &El, alias: &str) -> String {
    let none = El::new("devices");
    let dev = root.find("devices").unwrap_or(&none);
    let hit = dev.find_all("disk").find(|d| at(d.find("alias"), "name") == alias);
    hit.map(|d| format!("{}\n", at(d.find("source"), "file"))).unwrap_or_default()
}

const ORDERS: &str = "accel|alias-path|boot|cd-add|cd-del|clipboard|clone|controller-add|cpu|desc|disk-repath|files|filetransfer|firmware|frames|fs-add|\
fs-del|gl3d|gpu3d|guest-agent|iface-get|iface-retarget|info|install|install-boot|nic-bridge|nic-mac|nic-model|nic-network|nic-user|\
pci-add|pci-del|pci-list|pf-set|rename|scsi-virtio|sound|spice-agent|tools|tpm|tune|usb-add|usb-del|usbredir|vcpus|video|vram|webdav";

/// One order on one domain: what goes to stdout.
pub fn run(order: &str, a: Args, xml: &str) -> Result<String, String> {
    if !ORDERS.split('|').any(|o| o == order) {
        return Err(format!("uso: vexyon-vm-xml <{ORDERS}> [args…]  (XML por stdin)"));
    }
    let mut root = El::parse(xml, false).map_err(|e| format!("XML de dominio ilegible: {e}"))?;
    let r = &mut root;
    match order {
        "info" => return Ok(info(r)),
        "pci-list" => return Ok(pci_hostdevs(r).iter().map(|a| format!("{a}\n")).collect()),
        "iface-get" => return iface_get(r, arg(a, 0)?),
        "alias-path" => return Ok(alias_path(r, arg(a, 0)?)),
        // From the LIVE XML: same card, slot, vnetN and alias, only another
        // attachment, for `virsh update-device --live`: libvirt moves the tap
        // without unplugging the guest's card.
        "iface-retarget" => {
            let (mac, kind) = (arg(a, 0)?, arg(a, 1)?);
            if !["network", "bridge"].contains(&kind) {
                return Err(format!("iface-retarget: el tipo tiene que ser network o bridge, no {kind}"));
            }
            retarget(r, mac, kind, arg(a, 2)?)?;
            return iface_get(r, mac);
        }
        "boot" => boot(r, a),
        "tune" => tune(r, a),
        "accel" => accel(r, a),
        "frames" => frames(r, a),
        "vcpus" => vcpus(r, a),
        "install" => install(r, a),
        "tools" => tools(r, a),
        "install-boot" => install_boot(r, a),
        "cd-add" => cd_add(r, a),
        "cd-del" => cd_del(r, a),
        "video" => video(r, a),
        "gpu3d" => gpu3d(r, a),
        "cpu" => cpu(r, a),
        "gl3d" => gl3d(r, a),
        "vram" => vram(r, a),
        "pci-add" => pci_add(r, a),
        "pci-del" => pci_del(r, a),
        "usb-add" => usb_add(r, a),
        "usb-del" => usb_del(r, a),
        "spice-agent" => spice_agent(r, a),
        "guest-agent" => guest_agent(r, a),
        "webdav" => webdav(r, a),
        "files" => files(r, a),
        "clipboard" => spice_flag(r, "clipboard", "copypaste", arg(a, 0)? == "on"),
        "filetransfer" => spice_flag(r, "filetransfer", "enable", arg(a, 0)? == "on"),
        "usbredir" => usbredir(r, a),
        "fs-add" => fs_add(r, a),
        "fs-del" => fs_del(r, a),
        "controller-add" => controller_add(r, a),
        "tpm" => tpm(r, a),
        "scsi-virtio" => scsi_virtio(r, a),
        "sound" => sound(r, a),
        "nic-user" => nic_user(r, a),
        "pf-set" => pf_set(r, a),
        "nic-mac" => nic_mac(r, a),
        "nic-model" => nic_model(r, a),
        "nic-bridge" => retarget(r, arg(a, 0)?, "bridge", arg(a, 1)?),
        "nic-network" => retarget(r, arg(a, 0)?, "network", arg(a, 1)?),
        "desc" => desc(r, a),
        "firmware" => firmware(r, a),
        "rename" => set_name(r, arg(a, 0)?),
        "disk-repath" => disk_repath(r, a),
        "clone" => clone(r, a),
        _ => unreachable!("ORDERS and this match name the same orders"),
    }?;
    Ok(root.write(PREFIXES))
}

pub fn main(args: Vec<String>) -> i32 {
    default_sigpipe();
    let mut xml = Vec::new();
    let order = args.first().cloned().unwrap_or_default();
    // an unknown order must not sit waiting for input
    if ORDERS.split('|').any(|o| o == order) && std::io::stdin().read_to_end(&mut xml).is_err() {
        eprintln!("vexyon-vm-xml: cannot read stdin");
        return 1;
    }
    match run(&order, args.get(1..).unwrap_or(&[]), &dec(&xml)) {
        Ok(out) => {
            let _ = put(&out);
            0
        }
        Err(e) => {
            eprintln!("vexyon-vm-xml: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOM: &str = "<domain type='kvm'><name>a</name><uuid>u</uuid><os><type>hvm</type></os><devices>\
<interface type='network'><mac address='52:54:00:AA:00:01'/><source network='default' portid='x'/><target dev='vnet0'/></interface>\
</devices></domain>";

    fn go(o: &str, a: &[&str]) -> Result<String, String> {
        run(o, &a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), DOM)
    }

    #[test]
    fn every_order_is_wired() {
        for o in ORDERS.split('|') {
            // enough arguments for any of them; what matters is that none is
            // missing from the match
            let _ = go(o, &["52:54:00:aa:00:01", "bridge", "x", "y"]);
        }
        assert!(go("nope", &[]).is_err());
    }

    #[test]
    fn missing_arguments_are_an_error() {
        assert!(go("rename", &[]).is_err());
        assert!(go("gl3d", &["virgl"]).is_err());
    }

    #[test]
    fn moving_a_card_keeps_the_card() {
        let x = go("iface-retarget", &["52:54:00:aa:00:01", "bridge", "br0"]).unwrap();
        assert!(x.starts_with("<interface type=\"bridge\">"));
        assert!(x.contains("<mac address=\"52:54:00:AA:00:01\" />") && x.contains("<target dev=\"vnet0\" />"));
        assert!(x.contains("<source bridge=\"br0\" />"));
    }

    #[test]
    fn tuning_and_installing() {
        let w = go("tune", &["windows"]).unwrap();
        for t in ["<stimer state=\"on\" />", "offset=\"localtime\"", "<timer name=\"hpet\" present=\"no\" />"] {
            assert!(w.contains(t), "{t}");
        }
        assert_eq!(run("tune", &["windows".into()], &w).unwrap(), w, "twice is the same as once");
        let c = run("cd-add", &["/a.iso".into(), "/b.iso".into()], DOM).unwrap();
        assert!(c.contains("dev=\"sda\"") && c.contains("dev=\"sdb\""));
        let d = run("cd-del", &["/a.iso".into()], &c).unwrap();
        assert!(!d.contains("/a.iso") && d.contains("/b.iso"));
        let v = "<domain><vcpu current='2'>4</vcpu><cpu><topology sockets='2' cores='2' threads='1'/></cpu></domain>";
        let v = run("vcpus", &["6".into()], v).unwrap();
        assert!(v.contains("<vcpu>6</vcpu>") && v.contains("sockets=\"1\" cores=\"6\" threads=\"1\""), "{v}");
    }

    #[test]
    fn frames_are_shared_only_on_one_gpu() {
        let x = "<domain><metadata><v:vm xmlns:v='https://github.com/vexyon/vm' frames='shared'/></metadata><devices>\
<graphics type='spice' autoport='yes'><listen type='address'/></graphics><video><model type='virtio'/></video></devices></domain>";
        let go = |a: &[&str]| run("gpu3d", &a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), x).unwrap();
        let same = go(&["/dev/dri/renderD128", "/dev/dri/renderD128"]);
        assert!(same.contains("<listen type=\"none\" />") && !same.contains("egl-headless") && !same.contains("autoport"));
        for a in [&["/dev/dri/renderD129", "/dev/dri/renderD128"][..], &["/dev/dri/renderD128"]] {
            assert!(go(a).contains("egl-headless") && !go(a).contains("listen type=\"none\""));
        }
    }

    #[test]
    fn port_forwards_are_checked() {
        let xml = go("nic-user", &["52:54:00:aa:00:01"]).unwrap();
        let pf = |s: &str| run("pf-set", &["52:54:00:aa:00:01".into(), s.into()], &xml);
        assert!(pf("tcp:8080:80").is_ok());
        assert!(pf("udp:53:53:::1").unwrap().contains("address=\"::1\""));
        for bad in ["tcp:0:80", "tcp:80", "icmp:1:1", "tcp:1:1:8.8.8.8", "tcp:70000:1", "tcp:+1:1"] {
            assert!(pf(bad).is_err(), "{bad}");
        }
    }
}
