//! vexyon-vm-ova — export and import VMs as OVA.
//!
//! An .ova is an uncompressed TAR with an .ovf descriptor, sometimes a .mf
//! with hashes, and the disks, usually VMDK. It is not libvirt's own format:
//! the conversion is explicit and NOT complete, and what cannot be carried
//! over is said on stderr (@@WARN) instead of being lost in silence.
//! Needs only `qemu-img`, which comes with QEMU.
//!
//!     export DOMAIN.xml DISK.qcow2 OUT.ova [TMPDIR]
//!     inspect IN.ova
//!     import  IN.ova NAME DEST_DIR
//!     meter   TOTAL_BYTES IN|- OUT
//!
//! PROGRESS, one line at a time on stdout, pushed by the data itself:
//!     @@PHASE <n> <of> <key>    phase n of <of> starts; <key> is translated
//!     @@PROG  <done> <total>    bytes (total 0 = unknown)
//!     @@PCT   <0..100>          when it is qemu-img -p who knows
//! `meter` gives real bytes to `virsh vol-download` / `vol-upload`, which
//! cannot report progress but do accept a pipe.

use crate::dom::{qn, El, Name, XML_NS};
use crate::util::*;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::Stdio;

const OVF: &str = "http://schemas.dmtf.org/ovf/envelope/1";
const RASD: &str = "http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_ResourceAllocationSettingData";
const VSSD: &str = "http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_VirtualSystemSettingData";

type Res<T = ()> = Result<T, String>;

fn e2s(e: io::Error) -> String {
    strerror(&e)
}

fn open(path: &str) -> Res<File> {
    File::open(p(path)).map_err(|e| format!("{path}: {}", strerror(&e)))
}

fn create(path: &str) -> Res<File> {
    File::create(p(path)).map_err(|e| format!("{path}: {}", strerror(&e)))
}

fn emit(line: &str) -> Res {
    put(&format!("{line}\n")).map_err(e2s)
}

/// Phases are numbered for the WHOLE operation: libvirt's part is done by the
/// shell, so it says where the count stands.
fn step(i: u32, key: &str) -> Res {
    let n = |k: &str| env(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    match n("VEXYON_PHASE_TOTAL") {
        0 => Ok(()),
        total => emit(&format!("@@PHASE\t{}\t{total}\t{key}", n("VEXYON_PHASE_BASE") + i)),
    }
}

fn prog(done: u64, total: u64) -> Res {
    emit(&format!("@@PROG\t{done}\t{total}"))
}

fn warn(msg: &str) {
    eprintln!("@@WARN {msg}");
}

fn need_qemu_img() -> Res {
    match which("qemu-img") {
        Some(_) => Ok(()),
        None => Err("qemu-img not found — it ships with QEMU, which a VM host needs anyway".into()),
    }
}

/// `qemu-img convert -p` writes "    (12.34/100%)" and a CARRIAGE RETURN. It
/// is read as it comes. stderr is mixed into stdout: with two pipes and only
/// one being read, a long error would fill the other and block qemu-img.
fn convert(src: &str, dst: &str, fmt: &str, opts: Option<&str>) -> Res {
    need_qemu_img()?;
    let (mut rd, wr) = io::pipe().map_err(e2s)?;
    let mut a = vec!["convert", "-p", "-O", fmt];
    if let Some(o) = opts {
        a.extend(["-o", o]);
    }
    a.extend([src, dst]);
    let mut c = cmd("qemu-img", &a);
    c.stdin(Stdio::null()).stdout(wr.try_clone().map_err(e2s)?).stderr(wr);
    let mut child = c.spawn().map_err(e2s)?;
    drop(c); // our copies of the writing end, or the read below never ends
    let (mut noise, mut line) = (Vec::<String>::new(), Vec::<u8>::new());
    let mut buf = [0u8; 4096];
    let mut flush = |line: &mut Vec<u8>| -> Res {
        let s = dec(line).trim().to_string();
        line.clear();
        let pct = s.strip_prefix('(').and_then(|x| x.strip_suffix("/100%)")).and_then(|x| x.parse::<f64>().ok());
        match pct {
            Some(v) => emit(&format!("@@PCT\t{v:.2}"))?,
            None if !s.is_empty() => noise.push(s),
            None => {}
        }
        Ok(())
    };
    loop {
        let n = match rd.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e2s(e)),
        };
        for &b in &buf[..n] {
            if b == b'\r' || b == b'\n' { flush(&mut line)? } else { line.push(b) }
        }
    }
    flush(&mut line)?;
    if !child.wait().map_err(e2s)?.success() {
        let why = noise.join("; ");
        return Err(format!("qemu-img convert failed: {}", if why.is_empty() { "unknown error" } else { &why }));
    }
    emit("@@PCT\t100.00")
}

const CHUNK: usize = 1 << 20;
const TICK: u64 = 4 << 20; // a line every 4 MiB: informs without flooding

/// Copies counting what goes through.
struct Metered<R> {
    inner: R,
    total: u64,
    done: u64,
    last: u64,
}

impl<R: Read> Metered<R> {
    fn new(inner: R, total: u64) -> Self {
        Metered { inner, total, done: 0, last: 0 }
    }
}

impl<R: Read> Read for Metered<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.done += n as u64;
        if self.done - self.last >= TICK {
            self.last = self.done;
            let _ = prog(self.done, self.total);
        }
        Ok(n)
    }
}

fn copy_metered(from: impl Read, mut to: impl Write, total: u64) -> Res<u64> {
    let mut m = Metered::new(from, total);
    let mut buf = vec![0u8; CHUNK];
    loop {
        match m.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => to.write_all(&buf[..n]).map_err(e2s)?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e2s(e)),
        }
    }
    prog(m.done, if total == 0 { m.done } else { total })?;
    Ok(m.done)
}

// ---- export ------------------------------------------------------------------------

struct Facts {
    name: String,
    mem: u64,
    vcpus: u64,
    desc: String,
    efi: bool,
}

fn facts(xml: &str) -> Res<Facts> {
    let r = El::parse(xml, false)?;
    let or = |s: String, d: &str| if s.is_empty() { d.to_string() } else { s };
    let mem = r.find("memory").and_then(|m| {
        let v: u64 = m.text.trim().parse().ok()?;
        Some(match m.at("unit").to_lowercase().as_str() {
            "mib" => v,
            "gib" => v * 1024,
            "b" => v >> 20,
            _ => v / 1024,
        })
    });
    Ok(Facts {
        name: or(r.child_text("name"), "vm"),
        mem: mem.unwrap_or(1024),
        vcpus: r.child_text("vcpu").parse().unwrap_or(1),
        desc: r.child_text("description"),
        efi: r.find("os").is_some_and(|o| o.at("firmware") == "efi"),
    })
}

fn build_ovf(f: &Facts, disk: &str, bytes: u64) -> String {
    let q = |t: &str| qn(OVF, t);
    // an element with ovf: attributes
    let el = |t: &str, a: &[(&str, &str)]| {
        let mut e = El::new(q(t));
        for (k, v) in a {
            e.set_name(q(k), v);
        }
        e
    };
    let leaf = |n: Name, t: &str| {
        let mut e = El::new(n);
        e.text = t.to_string();
        e
    };
    let size = bytes.to_string();

    let mut env = el("Envelope", &[("version", "1.0")]);
    env.set_name(qn(XML_NS, "lang"), "en-US");
    env.push(el("References", &[])).push(el("File", &[("href", disk), ("id", "file1"), ("size", &size)]));

    let d = env.push(el("DiskSection", &[]));
    d.push(leaf(q("Info"), "Virtual disk information"));
    d.push(el("Disk", &[
        ("capacity", &size),
        ("diskId", "vmdisk1"),
        ("fileRef", "file1"),
        ("format", "http://www.vmware.com/interfaces/specifications/vmdk.html#streamOptimized"),
    ]));

    let n = env.push(el("NetworkSection", &[]));
    n.push(leaf(q("Info"), "The list of logical networks"));
    n.push(el("Network", &[("name", "NAT")])).push(leaf(q("Description"), "NAT network"));

    let vs = env.push(el("VirtualSystem", &[("id", &f.name)]));
    vs.push(leaf(q("Info"), "A virtual machine"));
    vs.push(leaf(q("Name"), &f.name));
    if !f.desc.is_empty() {
        vs.push(leaf(q("Annotation"), &f.desc));
    }
    vs.push(el("OperatingSystemSection", &[("id", "94"), ("osType", "otherGuest")]))
        .push(leaf(q("Info"), "The kind of installed guest OS"));

    let hw = vs.push(el("VirtualHardwareSection", &[]));
    hw.push(leaf(q("Info"), "Virtual hardware requirements"));
    let sys = hw.push(el("System", &[]));
    for (k, v) in [
        ("ElementName", "Virtual Hardware Family"),
        ("InstanceID", "0"),
        ("VirtualSystemIdentifier", &f.name),
        ("VirtualSystemType", "virtualbox-2.2"),
    ] {
        sys.push(leaf(qn(VSSD, k), v));
    }
    let mut item = |inst: &str, typ: &str, name: &str, extra: &[(&str, &str)]| {
        let it = hw.push(el("Item", &[]));
        for (k, v) in [("ElementName", name), ("InstanceID", inst), ("ResourceType", typ)].iter().chain(extra) {
            it.push(leaf(qn(RASD, k), v));
        }
    };
    let (cpus, mem) = (f.vcpus.to_string(), f.mem.to_string());
    item("1", "3", &format!("{cpus} virtual CPU(s)"), &[("VirtualQuantity", &cpus)]);
    item("2", "4", &format!("{mem} MB of memory"), &[("VirtualQuantity", &mem), ("AllocationUnits", "byte * 2^20")]);
    item("3", "6", "SCSI Controller", &[("ResourceSubType", "VirtualSCSI")]);
    item("4", "17", "Hard Disk 1", &[("HostResource", "ovf:/disk/vmdisk1"), ("Parent", "3"), ("AddressOnParent", "0")]);
    item("5", "10", "Ethernet adapter on NAT", &[("Connection", "NAT"), ("ResourceSubType", "E1000")]);

    format!("<?xml version='1.0' encoding='UTF-8'?>\n{}", env.write(&[(OVF, "ovf"), (RASD, "rasd"), (VSSD, "vssd")]))
}

fn export(a: &[String]) -> Res {
    let [xml, disk, out, rest @ ..] = a else {
        return Err("usage: export <domain.xml> <disk> <out.ova> [tmpdir]".into());
    };
    let f = facts(&read_text(xml).ok_or_else(|| format!("cannot read {xml}"))?)?;
    if f.efi {
        warn("This VM boots with UEFI. VirtualBox/VMware need EFI turned on manually after importing, \
              and the NVRAM contents are not carried over.");
    }
    let tmp = rest.first().cloned().unwrap_or_else(|| format!("{out}.tmpdir"));
    std::fs::create_dir_all(p(&tmp)).map_err(e2s)?;
    let vmdk_name = format!("{}-disk1.vmdk", f.name);
    let vmdk = join(&tmp, &vmdk_name);
    // streamOptimized is what VirtualBox and VMware expect inside an OVA
    step(1, "convert-vmdk")?;
    convert(disk, &vmdk, "vmdk", Some("subformat=streamOptimized"))?;
    let size = std::fs::metadata(p(&vmdk)).map_err(e2s)?.len();
    let ovf = build_ovf(&f, &vmdk_name, size).into_bytes();

    // The .ovf goes FIRST: many importers look for it only there.
    step(2, "package")?;
    let mut t = tar::Builder::new(create(out)?);
    let mtime = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut member = |name: &str, len: u64, data: &mut dyn Read| {
        let mut h = tar::Header::new_gnu();
        h.set_size(len);
        h.set_mode(0o644);
        h.set_mtime(mtime);
        t.append_data(&mut h, p(name), data).map_err(e2s)
    };
    member(&format!("{}.ovf", f.name), ovf.len() as u64, &mut &ovf[..])?;
    member(&vmdk_name, size, &mut Metered::new(open(&vmdk)?, size))?;
    t.into_inner().and_then(|f| f.sync_all()).map_err(e2s)?;
    prog(size, size)?;
    let _ = std::fs::remove_dir_all(p(&tmp));

    warn("Snapshots, shared folders, USB assignments and host-specific devices are not part of the OVA and were left out.");
    emit(out)
}

// ---- import ------------------------------------------------------------------------

struct Ovf {
    name: String,
    mem: u64,
    vcpus: u64,
    disks: Vec<String>,
    bus: Option<&'static str>,
    fw: Option<&'static str>,
}

/// WHICH DISK CONTROLLER THE .ova DECLARES. Windows leaves VirtualBox/VMware
/// on SATA (AHCI) or IDE with drivers ONLY for that; on virtio it cannot find
/// its system disk and stops at INACCESSIBLE_BOOT_DEVICE. The codes are
/// CIM_ResourceAllocationSettingData's (DSP0004): 5 IDE, 6 SCSI, 20 "other
/// storage device", which both use for SATA. The subtype is where "virtio"
/// shows. With several, the most specific wins: IDE is nearly always there
/// just for the CD drive.
fn ovf_bus(items: &[&El]) -> Option<&'static str> {
    let kinds: Vec<&str> = items
        .iter()
        .filter_map(|it| {
            let t = |k: &str| it.text_of(&qn(RASD, k)).unwrap_or("").trim().to_lowercase();
            let (rt, sub) = (t("ResourceType"), t("ResourceSubType"));
            Some(match rt.as_str() {
                _ if sub.contains("virtio") => "virtio",
                "20" => "sata",
                _ if sub.contains("ahci") || sub.contains("sata") => "sata",
                "6" => "scsi",
                "5" => "ide",
                _ => return None,
            })
        })
        .collect();
    ["virtio", "sata", "scsi", "ide"].into_iter().find(|k| kinds.contains(k))
}

/// OVF says nothing about firmware; each vendor puts it somewhere:
/// VirtualBox in <vbox:Machine firmwareType="EFI">, VMware in
/// <vmw:Config ovf:key="firmware" ovf:value="efi"/>. Not the last word: the
/// disk's partition table is (see disk_firmware).
fn ovf_firmware(all: &[&El]) -> Option<&'static str> {
    let name = |s: &str| if s.to_lowercase().contains("efi") { "uefi" } else { "bios" };
    all.iter().find_map(|e| {
        if let Some(f) = e.get("firmwareType").filter(|f| !f.is_empty()) {
            return Some(name(f));
        }
        (e.attr(&qn(OVF, "key")) == Some("firmware")).then(|| name(e.attr(&qn(OVF, "value")).unwrap_or("")))
    })
}

fn parse_ovf(data: &[u8]) -> Res<Ovf> {
    let text = dec(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data));
    let root = El::parse(&text, true).map_err(|e| format!("the .ovf descriptor cannot be read: {e}"))?;
    let all = root.all();
    let of = |t: &str| all.iter().copied().filter(|e| e.name == qn(OVF, t)).collect::<Vec<_>>();
    let name = of("VirtualSystem").first().and_then(|v| {
        let n = v.text_of(&qn(OVF, "Name")).unwrap_or("").trim();
        if n.is_empty() { v.attr(&qn(OVF, "id")).map(str::to_string) } else { Some(n.to_string()) }
    });
    let items = of("Item");
    let (mut mem, mut vcpus) = (1024, 1);
    for it in &items {
        let t = |k: &str| it.text_of(&qn(RASD, k)).unwrap_or("").trim();
        let Some(q) = t("VirtualQuantity").parse::<f64>().ok().filter(|q| *q >= 0.0 && *q < 1e15) else { continue };
        let q = q as u64;
        match t("ResourceType") {
            "3" => vcpus = q.max(1),
            "4" => {
                let u = t("AllocationUnits").to_lowercase();
                let q = if u.contains("2^30") || u.contains("gigabyte") {
                    q * 1024
                } else if u.contains("2^10") || u.contains("kilobyte") {
                    q / 1024
                } else {
                    q
                };
                mem = q.max(64);
            }
            _ => {}
        }
    }
    Ok(Ovf {
        name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| "imported".into()),
        mem,
        vcpus,
        disks: of("File").iter().filter_map(|f| f.attr(&qn(OVF, "href"))).filter(|h| !h.is_empty()).map(str::to_string).collect(),
        bus: ovf_bus(&items),
        fw: ovf_firmware(&all),
    })
}

/// WHAT THE DISK REALLY NEEDS: GPT boots with UEFI, MBR with BIOS. Getting
/// it wrong looks exactly like getting the controller wrong. The first
/// sectors are read with `qemu-img dd`: nothing is mounted, no root.
fn disk_firmware(path: &str) -> Option<&'static str> {
    let head = join(dirname(path), &format!(".vexyon-head-{}.raw", std::process::id()));
    let ok = quiet_ok("qemu-img", &["dd", "bs=512", "count=68", &format!("if={path}"), &format!("of={head}")]);
    let data = std::fs::read(p(&head)).unwrap_or_default();
    let _ = std::fs::remove_file(p(&head));
    if !ok || data.len() < 1024 {
        return None;
    }
    // A protective MBR has the 0x55AA signature too, so GPT goes first.
    if &data[512..520] == b"EFI PART" {
        Some("uefi")
    } else if data[510..512] == [0x55, 0xaa] {
        Some("bios")
    } else {
        None
    }
}

fn unreadable(e: io::Error) -> String {
    let why = match e.raw_os_error() {
        Some(_) => strerror(&e),
        None if e.kind() == io::ErrorKind::UnexpectedEof || e.to_string().contains("EOF") => "unexpected end of data".into(),
        None => "not an OVA archive".into(),
    };
    format!("this .ova could not be read ({why}). It may be truncated or corrupt.")
}

/// The descriptor of an .ova, and whether a given member name is inside.
fn read_ova(path: &str) -> Res<(Ovf, Vec<String>)> {
    let mut ar = tar::Archive::new(open(path)?);
    let (mut ovf, mut names) = (None, Vec::new());
    for e in ar.entries().map_err(unreadable)? {
        let mut e = e.map_err(unreadable)?;
        let name = dec(&e.path_bytes());
        if ovf.is_none() && name.to_lowercase().ends_with(".ovf") {
            let mut v = Vec::new();
            e.by_ref().take(64 << 20).read_to_end(&mut v).map_err(unreadable)?;
            ovf = Some(v);
        }
        names.push(name);
    }
    match ovf {
        Some(v) => Ok((parse_ovf(&v)?, names)),
        None => Err("this .ova has no .ovf descriptor inside — it may be corrupt".into()),
    }
}

fn inspect(a: &[String]) -> Res {
    let ova = a.first().ok_or("usage: inspect <in.ova>")?;
    let (o, _) = read_ova(ova)?;
    let mut s = format!(
        "name\t{}\nmem\t{}\nvcpus\t{}\nbus\t{}\nfirmware\t{}",
        o.name, o.mem, o.vcpus, o.bus.unwrap_or(""), o.fw.unwrap_or("")
    );
    for d in &o.disks {
        s += &format!("\ndisk\t{d}");
    }
    emit(&s)
}

fn import(a: &[String]) -> Res {
    let [ova, name, dest, ..] = a else {
        return Err("usage: import <in.ova> <name> <dest-dir>".into());
    };
    let tmp = join(dest, ".vexyon-ova-tmp");
    std::fs::create_dir_all(p(&tmp)).map_err(e2s)?;
    let r = import_in(ova, name, dest, &tmp);
    let _ = std::fs::remove_dir_all(p(&tmp));
    r
}

fn import_in(ova: &str, name: &str, dest: &str, tmp: &str) -> Res {
    let (o, names) = read_ova(ova)?;
    let first = o.disks.first().ok_or("the .ovf lists no disks")?;
    // The VM that gets defined has one disk. More are said, not lost.
    if o.disks.len() > 1 {
        warn(&format!(
            "This OVA has {} disks; only the first was imported. Attach the rest by hand if you need them.",
            o.disks.len()
        ));
    }
    let member = names
        .iter()
        .find(|m| basename(m) == basename(first))
        .ok_or_else(|| format!("the disk named in the .ovf is not inside the .ova: {first}"))?;
    // One member only, to a path chosen here: a name in the archive cannot
    // write anywhere else.
    let src = join(tmp, "disk");
    step(1, "extract")?;
    let mut ar = tar::Archive::new(open(ova)?);
    let mut done = false;
    for e in ar.entries().map_err(unreadable)? {
        let e = e.map_err(unreadable)?;
        if dec(&e.path_bytes()) != *member {
            continue;
        }
        let size = e.size();
        if copy_metered(e, create(&src)?, size)? != size {
            return Err("this .ova could not be read (unexpected end of data). It may be truncated or corrupt.".into());
        }
        done = true;
        break;
    }
    if !done {
        return Err(format!("the disk named in the .ovf is not inside the .ova: {first}"));
    }
    let qcow = join(dest, &format!("{name}.qcow2"));
    step(2, "convert-qcow2")?;
    convert(&src, &qcow, "qcow2", None)?;

    if o.bus.is_none() {
        warn("The .ova does not say which disk controller it used, so the disk was attached as SATA — \
              the safe choice, because every modern guest has drivers for it.");
    }
    let fw = disk_firmware(&qcow).or(o.fw).unwrap_or("bios");
    if let Some(said) = o.fw.filter(|f| *f != fw) {
        warn(&format!(
            "The .ova declares {} firmware but the disk is partitioned for {}, which is what decides whether \
             it can boot. Going with the disk.",
            said.to_uppercase(),
            fw.to_uppercase()
        ));
    }
    warn("Network cards, sound and USB from the OVF are approximated: the VM is created with libvirt's usual \
          defaults (NAT network). Check them before the first boot.");
    emit(&format!(
        "name\t{name}\nmem\t{}\nvcpus\t{}\ndisk\t{qcow}\nbus\t{}\nfirmware\t{fw}",
        o.mem, o.vcpus, o.bus.unwrap_or("sata")
    ))
}

/// meter TOTAL IN|- OUT. When OUT is a named pipe, opening it waits for
/// libvirt at the other end: without a reader there is nothing to copy.
fn meter(a: &[String]) -> Res {
    let [total, src, dst, ..] = a else {
        return Err("usage: meter <total-bytes> <in|-> <out>".into());
    };
    let total = total.parse().unwrap_or(0);
    let from: Box<dyn Read> = if src == "-" { Box::new(io::stdin()) } else { Box::new(open(src)?) };
    copy_metered(from, create(dst)?, total).map(|_| ())
}

pub fn main(args: Vec<String>) -> i32 {
    let rest = args.get(1..).unwrap_or(&[]);
    let r = match args.first().map(String::as_str) {
        Some("export") => export(rest),
        Some("inspect") => inspect(rest),
        Some("import") => import(rest),
        Some("meter") => meter(rest),
        _ => Err("usage: vexyon-vm-ova <export|import|inspect|meter> …".into()),
    };
    match r {
        Ok(()) => 0,
        // ONE line: at the other end of stderr is the window's red band
        Err(e) => {
            eprintln!("{}", e.replace('\n', " "));
            1
        }
    }
}
