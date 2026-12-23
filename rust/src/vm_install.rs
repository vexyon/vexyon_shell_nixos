//! vexyon-vm-install — installations that ask nothing.
//!
//!     vexyon-vm-install inspect ISO     what the disc installs, as JSON
//!     vexyon-vm-install make DIR ISO    the answers, into DIR
//!     vexyon-vm-install tools FILE EXE… the guest tools disc
//!
//! `make` reads its options (JSON) from stdin: they carry the password, which
//! must not show up in a process list. It writes seed.iso, the disc with the
//! answers, and for Linux also the installer's kernel, initrd and command
//! line, taken from the ISO: the VM starts them directly for the installation
//! only, so no disc has to be copied or changed. (A family whose answers fit
//! in the initrd needs no seed.iso.)

use crate::iso::{self, Data, Iso, Node};
use crate::util::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha512};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

pub const TOOLS_LABEL: &str = "VEXYON_TOOLS";

type Res<T> = Result<T, String>;

fn io(e: std::io::Error) -> String {
    strerror(&e)
}

// ---- what a disc is --------------------------------------------------------

struct Edition {
    index: u32,
    name: String,
    id: String,
    lang: String,
    build: u32,
    server: bool,
    core: bool,
}

/// The images inside install.wim/.esd, from the XML at the end of the file.
fn editions(iso: &Iso) -> Vec<Edition> {
    let Some(n) = ["sources/install.wim", "sources/install.esd", "sources/install.swm"].iter().find_map(|p| iso.find(p)) else {
        return vec![];
    };
    let Ok(h) = iso.read(&n, 0, 208) else { return vec![] };
    if h.len() < 96 || &h[..5] != b"MSWIM" {
        return vec![];
    }
    let le = |o: usize, n: usize| (0..n).fold(0u64, |a, i| a | (h[o + i] as u64) << (8 * i));
    let (size, off) = (le(72, 7), le(80, 8));
    let Ok(x) = iso.read(&n, off, size.min(8 << 20)) else { return vec![] };
    let x = String::from_utf16_lossy(&x.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
    let Ok(doc) = roxmltree::Document::parse(x.trim_start_matches('\u{feff}')) else { return vec![] };
    let sub = |n: roxmltree::Node, path: &[&str]| -> String {
        let mut cur = n;
        for p in path {
            match cur.children().find(|c| c.has_tag_name(*p)) {
                Some(c) => cur = c,
                None => return String::new(),
            }
        }
        cur.text().unwrap_or("").trim().to_string()
    };
    doc.root_element()
        .children()
        .filter(|c| c.has_tag_name("IMAGE"))
        .map(|i| {
            let kind = sub(i, &["WINDOWS", "INSTALLATIONTYPE"]);
            let shown = sub(i, &["DISPLAYNAME"]);
            Edition {
                index: i.attribute("INDEX").and_then(|v| v.parse().ok()).unwrap_or(1),
                name: if shown.is_empty() { sub(i, &["NAME"]) } else { shown },
                id: sub(i, &["WINDOWS", "EDITIONID"]),
                lang: sub(i, &["WINDOWS", "LANGUAGES", "DEFAULT"]),
                build: sub(i, &["WINDOWS", "VERSION", "BUILD"]).parse().unwrap_or(0),
                server: kind.starts_with("Server"),
                core: kind == "Server Core",
            }
        })
        .collect()
}

/// Folder of virtio-win with the drivers for this Windows.
fn driver_dir(build: u32, server: bool) -> &'static str {
    match (server, build) {
        (true, 26100..) => "2k25",
        (true, 20348..) => "2k22",
        (true, 17763..) => "2k19",
        (true, _) => "2k16",
        (false, 22000..) => "w11",
        (false, _) => "w10",
    }
}

fn windows_name(e: &Edition) -> &'static str {
    match driver_dir(e.build, e.server) {
        "2k25" => "Windows Server 2025",
        "2k22" => "Windows Server 2022",
        "2k19" => "Windows Server 2019",
        "2k16" => "Windows Server 2016",
        "w11" => "Windows 11",
        _ => "Windows 10",
    }
}

struct Linux {
    family: &'static str,
    name: String,
    kernel: Node,
    initrd: Node,
    /// what the disc's own menu passes to the kernel
    args: String,
}

/// The kernel arguments of the first entry of a boot menu.
fn menu_args(text: &str, keys: &[&str]) -> String {
    for l in text.lines() {
        let l = l.trim();
        for k in keys {
            if let Some(r) = l.strip_prefix(k).filter(|r| r.starts_with([' ', '\t'])) {
                let skip = usize::from(*k != "options");
                return r.split_whitespace().skip(skip).filter(|w| !w.starts_with("initrd=") && *w != "---").collect::<Vec<_>>().join(" ");
            }
        }
    }
    String::new()
}

fn linux(iso: &Iso) -> Option<Linux> {
    let pair = |k: &str, i: &str| Some((iso.find(k)?, iso.find(i)?));
    let info = iso.text(".disk/info").unwrap_or_default();
    let name = info.split(" \"").next().unwrap_or("").split(" - ").next().unwrap_or("").trim().to_string();
    // subiquity and the desktop installer built on it; the flavours with
    // another installer do not have this file
    if iso.find("casper/install-sources.yaml").is_some() {
        let (kernel, initrd) = pair("casper/vmlinuz", "casper/initrd")?;
        let args = menu_args(&iso.text("boot/grub/grub.cfg").unwrap_or_default(), &["linux", "linuxefi"]);
        return Some(Linux { family: "ubuntu", name, kernel, initrd, args });
    }
    if info.starts_with("Debian") || info.starts_with("Kali") {
        let (kernel, initrd) = pair("install.amd/vmlinuz", "install.amd/initrd.gz")?;
        let family = if info.starts_with("Kali") { "kali" } else { "debian" };
        // Kali's discs answer for their own packages, with profiles that their
        // menu names; the answers file in it is replaced by ours, which
        // starts with theirs.
        let menu = menu_args(&iso.text("boot/grub/grub.cfg").unwrap_or_default(), &["linux"]);
        let args = menu.split(' ').filter(|w| w.starts_with("simple-cdd/")).collect::<Vec<_>>().join(" ");
        return Some(Linux { family, name, kernel, initrd, args });
    }
    // Anaconda's installer discs. The live ones (Workstation) have no
    // install.img: they do not read answers.
    if iso.find("images/install.img").is_some() {
        let (kernel, initrd) = pair("images/pxeboot/vmlinuz", "images/pxeboot/initrd.img")?;
        let info = iso.text(".treeinfo").unwrap_or_default();
        let get = |k: &str| {
            info.lines().find_map(|l| l.strip_prefix(k)?.trim().strip_prefix('=').map(|v| v.trim().to_string())).unwrap_or_default()
        };
        let mut name = format!("{} {}", get("family"), get("version")).trim().to_string();
        if name.is_empty() {
            // Fedora-E-dvd-x86_64-45: the first word and the version
            let w: Vec<&str> = iso.label.split('-').collect();
            name = w.iter().take(1).chain(w.iter().filter(|x| x.starts_with(|c: char| c.is_ascii_digit()))).copied().collect::<Vec<_>>().join(" ");
        }
        let family = if name.starts_with("Fedora") { "fedora" } else { "rhel" };
        return Some(Linux { family, name, kernel, initrd, args: format!("inst.stage2=hd:LABEL={}", iso.label.replace(' ', "\\x20")) });
    }
    if iso.label.starts_with("ARCH_") {
        let (kernel, initrd) = pair("arch/boot/x86_64/vmlinuz-linux", "arch/boot/x86_64/initramfs-linux.img")?;
        let mut entries = iso.find("loader/entries").and_then(|d| iso.list(&d).ok()).unwrap_or_default();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let mut args = entries.first().and_then(|e| iso.text(&format!("loader/entries/{}", e.name))).map(|t| menu_args(&t, &["options"])).unwrap_or_default();
        if args.is_empty() {
            args = format!("archisobasedir=arch archisolabel={}", iso.label);
        }
        return Some(Linux { family: "arch", name: "Arch Linux".into(), kernel, initrd, args });
    }
    None
}

fn inspect(path: &str) -> Res<Value> {
    let iso = Iso::open(path).map_err(io)?;
    let eds = editions(&iso);
    if let Some(e) = eds.first() {
        let list: Vec<Value> = eds
            .iter()
            .map(|e| json!({ "index": e.index, "name": e.name, "core": e.core, "lang": e.lang }))
            .collect();
        // The evaluation discs say it in the edition; a Server's default is
        // the one with a desktop.
        let pick = eds.iter().find(|e| !e.core).unwrap_or(e).index;
        let os = if e.build >= 22000 && !e.server || e.build >= 26100 { "win11" } else { "windows" };
        return Ok(json!({ "auto": true, "os": os, "family": "windows", "name": windows_name(e), "editions": list, "edition": pick }));
    }
    Ok(match linux(&iso) {
        Some(l) => json!({ "auto": true, "os": "linux", "family": l.family, "name": l.name,
                           "desktops": matches!(l.family, "debian" | "kali" | "fedora" | "rhel" | "arch") }),
        None if iso.find("sources/boot.wim").is_some() => json!({ "auto": false, "os": "windows", "family": "windows", "name": iso.label }),
        None => json!({ "auto": false, "os": "", "family": "", "name": iso.label }),
    })
}

// ---- the user's answers ----------------------------------------------------

struct Opts {
    user: String,
    password: String,
    host: String,
    uefi: bool,
    edition: u32,
    desktop: String,
    locale: String, // es_ES
    layout: String,
    variant: String,
    tz: String,
    virtio: String,
    tools: bool,
    tools_iso: String,
}

fn system_layout() -> (String, String) {
    let from = |t: &str, k: &str| -> String {
        t.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.split(',').next().unwrap_or("").trim().to_string())).unwrap_or_default()
    };
    let t = output("localectl", &["status"], 5).unwrap_or_default();
    let l = from(&t, "X11 Layout:");
    let v = from(&t, "X11 Variant:");
    (if l.is_empty() || l.contains("unset") { "us".into() } else { l }, if v.contains("unset") { String::new() } else { v })
}

/// Safe as a login name everywhere, Windows included.
fn valid_user(u: &str) -> bool {
    let b = u.as_bytes();
    !b.is_empty()
        && b.len() <= 20
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        && !matches!(u, "root" | "administrator" | "administrador" | "guest" | "system" | "admin" | "daemon" | "bin" | "sys" | "nobody")
}

fn opts(v: &Value, name: &str) -> Res<Opts> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let lang = env("LANG").unwrap_or_default();
    let mut locale = if s("locale").is_empty() { lang.split('.').next().unwrap_or("").to_string() } else { s("locale") };
    if !locale.contains('_') {
        locale = "en_US".into();
    }
    let (mut layout, mut variant) = (s("layout"), s("variant"));
    if layout.is_empty() {
        (layout, variant) = system_layout();
    }
    let tz = if s("tz").is_empty() {
        realpath("/etc/localtime").split_once("/zoneinfo/").map_or("UTC".into(), |x| x.1.to_string())
    } else {
        s("tz")
    };
    let word = |t: &str, extra: &str| t.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c));
    let (user, password) = (s("user"), s("password"));
    if !valid_user(&user) {
        return Err("@@BADUSER".into());
    }
    if password.is_empty() || password.chars().any(char::is_control) {
        return Err("@@BADPASS".into());
    }
    if !word(&locale, "_") || !word(&layout, "_-") || !word(&variant, "_-") || !word(&tz, "_-+/") {
        return Err("bad locale, keyboard or time zone".into());
    }
    let host: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let host = host.trim_matches('-').to_string();
    Ok(Opts {
        user,
        password,
        host: if host.is_empty() { "vm".into() } else { host },
        uefi: v["uefi"].as_bool().unwrap_or(false),
        edition: v["edition"].as_u64().unwrap_or(0) as u32,
        desktop: s("desktop"),
        locale,
        layout,
        variant,
        tz,
        virtio: s("virtio"),
        tools: !s("tools").is_empty(),
        tools_iso: s("tools"),
    })
}

/// crypt(3)'s SHA-512 ("$6$"), so the discs carry a hash wherever the
/// installer takes one.
fn crypt(pw: &str, salt: &str) -> String {
    let (p, s) = (pw.as_bytes(), salt.as_bytes());
    let rep = |d: &[u8], n: usize| d.iter().cycle().take(n).copied().collect::<Vec<u8>>();
    let b = Sha512::new().chain_update(p).chain_update(s).chain_update(p).finalize();
    let mut a = Sha512::new().chain_update(p).chain_update(s).chain_update(rep(&b, p.len()));
    let mut n = p.len();
    while n > 0 {
        if n & 1 == 1 { a.update(b) } else { a.update(p) }
        n >>= 1;
    }
    let mut c = a.finalize();
    let mut dp = Sha512::new();
    p.iter().for_each(|_| dp.update(p));
    let pp = rep(&dp.finalize(), p.len());
    let mut ds = Sha512::new();
    (0..16 + c[0] as usize).for_each(|_| ds.update(s));
    let ss = rep(&ds.finalize(), s.len());
    for i in 0..5000 {
        let mut h = Sha512::new();
        if i % 2 == 1 { h.update(&pp) } else { h.update(c) }
        if i % 3 != 0 { h.update(&ss) }
        if i % 7 != 0 { h.update(&pp) }
        if i % 2 == 1 { h.update(c) } else { h.update(&pp) }
        c = h.finalize();
    }
    const T: &[u8] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut out = format!("$6${salt}$");
    let mut put = |v: u32, n: usize| (0..n).for_each(|i| out.push(T[(v >> (6 * i) & 63) as usize] as char));
    let (mut x, mut y, mut z) = (0usize, 21usize, 42usize);
    for _ in 0..21 {
        put((c[x] as u32) << 16 | (c[y] as u32) << 8 | c[z] as u32, 4);
        (x, y, z) = (y + 1, z + 1, x + 1);
    }
    put(c[63] as u32, 2);
    out
}

fn hashed(pw: &str) -> Res<String> {
    let mut r = [0u8; 12];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut r)).map_err(io)?;
    Ok(crypt(pw, &r.iter().map(|b| format!("{b:02x}")).collect::<String>()[..16]))
}

// ---- Windows ---------------------------------------------------------------

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn b64(b: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { T[(v >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

/// XKB layout -> Windows keyboard.
fn kbd(layout: &str) -> &'static str {
    match layout {
        "es" => "040a:0000040a",
        "latam" => "080a:0000080a",
        "gb" | "uk" => "0809:00000809",
        "fr" => "040c:0000040c",
        "de" => "0407:00000407",
        "it" => "0410:00000410",
        "pt" => "0816:00000816",
        "br" => "0416:00000416",
        "be" => "080c:0000080c",
        "ch" => "0807:00000807",
        "nl" => "0413:00020409",
        "se" => "041d:0000041d",
        "no" => "0414:00000414",
        "dk" => "0406:00000406",
        "fi" => "040b:0000040b",
        "pl" => "0415:00000415",
        "cz" => "0405:00000405",
        "hu" => "040e:0000040e",
        "ro" => "0418:00010418",
        "tr" => "041f:0000041f",
        "gr" => "0408:00000408",
        "ru" => "0419:00000419",
        "ua" => "0422:00020422",
        "jp" => "0411:00000411",
        "kr" => "0412:00000412",
        "ca" => "1009:00000c0c",
        _ => "0409:00000409",
    }
}

/// IANA time zone -> Windows' name, for the ones people here are likely in.
fn win_tz(tz: &str) -> &'static str {
    match tz {
        "Europe/Madrid" | "Africa/Ceuta" | "Europe/Paris" | "Europe/Brussels" | "Europe/Copenhagen" => "Romance Standard Time",
        "Europe/Andorra" | "Europe/Berlin" | "Europe/Rome" | "Europe/Amsterdam" | "Europe/Vienna" | "Europe/Zurich" | "Europe/Stockholm"
        | "Europe/Oslo" | "Europe/Luxembourg" | "Europe/Monaco" | "Europe/Malta" => "W. Europe Standard Time",
        "Europe/Prague" | "Europe/Budapest" | "Europe/Bratislava" | "Europe/Ljubljana" | "Europe/Belgrade" => "Central Europe Standard Time",
        "Europe/Warsaw" | "Europe/Zagreb" | "Europe/Sarajevo" | "Europe/Skopje" => "Central European Standard Time",
        "Europe/London" | "Europe/Lisbon" | "Europe/Dublin" | "Atlantic/Canary" | "Atlantic/Madeira" | "Atlantic/Faroe" => "GMT Standard Time",
        "Europe/Athens" | "Europe/Bucharest" => "GTB Standard Time",
        "Europe/Helsinki" | "Europe/Kyiv" | "Europe/Riga" | "Europe/Tallinn" | "Europe/Vilnius" | "Europe/Sofia" => "FLE Standard Time",
        "Europe/Istanbul" => "Turkey Standard Time",
        "Europe/Moscow" => "Russian Standard Time",
        "America/New_York" | "America/Detroit" | "America/Toronto" => "Eastern Standard Time",
        "America/Chicago" => "Central Standard Time",
        "America/Denver" => "Mountain Standard Time",
        "America/Los_Angeles" | "America/Vancouver" => "Pacific Standard Time",
        "America/Mexico_City" => "Central Standard Time (Mexico)",
        "America/Bogota" | "America/Lima" => "SA Pacific Standard Time",
        "America/Argentina/Buenos_Aires" => "Argentina Standard Time",
        "America/Santiago" => "Pacific SA Standard Time",
        "America/Caracas" => "Venezuela Standard Time",
        "America/Sao_Paulo" => "E. South America Standard Time",
        "Asia/Tokyo" => "Tokyo Standard Time",
        "Asia/Shanghai" => "China Standard Time",
        "Asia/Kolkata" => "India Standard Time",
        "Australia/Sydney" | "Australia/Melbourne" => "AUS Eastern Standard Time",
        _ => "UTC",
    }
}

fn autounattend(o: &Opts, e: &Edition) -> String {
    let comp = |name: &str, body: &str| {
        format!(
            "<component name=\"{name}\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">{body}</component>\n"
        )
    };
    let secret = |tag: &str| {
        let b: Vec<u8> = format!("{}{tag}", o.password).encode_utf16().flat_map(u16::to_le_bytes).collect();
        format!("<{tag}><Value>{}</Value><PlainText>false</PlainText></{tag}>", b64(&b))
    };
    let lang = xml(if e.lang.is_empty() { "en-US" } else { &e.lang });
    let region = o.locale.replace('_', "-");
    let key = kbd(&o.layout);
    let intl = format!(
        "<InputLocale>{key}</InputLocale><SystemLocale>{region}</SystemLocale><UILanguage>{lang}</UILanguage><UserLocale>{region}</UserLocale>"
    );
    let part = |n: u32, kind: &str, size: &str| {
        let size = if size.is_empty() { "<Extend>true</Extend>".into() } else { format!("<Size>{size}</Size>") };
        format!("<CreatePartition wcm:action=\"add\"><Order>{n}</Order>{size}<Type>{kind}</Type></CreatePartition>")
    };
    let fmt = |n: u32, body: &str| format!("<ModifyPartition wcm:action=\"add\"><Order>{n}</Order><PartitionID>{n}</PartitionID>{body}</ModifyPartition>");
    let (create, modify, target) = if o.uefi {
        (
            part(1, "EFI", "300") + &part(2, "MSR", "16") + &part(3, "Primary", ""),
            fmt(1, "<Format>FAT32</Format><Label>System</Label>") + &fmt(2, "") + &fmt(3, "<Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter>"),
            3,
        )
    } else {
        (
            part(1, "Primary", "500") + &part(2, "Primary", ""),
            fmt(1, "<Active>true</Active><Format>NTFS</Format><Label>System</Label>") + &fmt(2, "<Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter>"),
            2,
        )
    };
    // Evaluation and volume discs ask for no key. The others want one to
    // choose the edition: Microsoft's published setup keys do only that,
    // Windows stays not activated.
    let gvlk = match e.id.as_str() {
        "Professional" => "W269N-WFGWX-YVC9B-4J6C9-T83GX",
        "Education" => "NW6C2-QMPVW-D7KKK-3GKT6-VCFB2",
        "Enterprise" => "NPPR9-FWDCX-D2C8J-H872K-2YT43",
        "ServerStandard" if e.build >= 26100 => "TVRH6-WHNXV-R9WG3-9XRFY-MY832",
        "ServerDatacenter" if e.build >= 26100 => "D764K-2NDRG-47T6Q-P8T8W-YP6DF",
        "ServerStandard" if e.build >= 20348 => "VDYBN-27WPP-V4HQT-9VMD4-VMK7H",
        "ServerDatacenter" if e.build >= 20348 => "WX4NM-KYWYW-QJJR4-XV3QB-6VM33",
        "ServerStandard" => "N69G4-B89J2-4G8F4-WWYCC-J464C",
        "ServerDatacenter" => "WMDGN-G9PQG-XVVXX-R3X43-63DFG",
        _ => "",
    };
    let pkey = if gvlk.is_empty() { String::new() } else { format!("<ProductKey><Key>{gvlk}</Key><WillShowUI>OnError</WillShowUI></ProductKey>") };
    let pe = comp("Microsoft-Windows-International-Core-WinPE", &format!("<SetupUILanguage><UILanguage>{lang}</UILanguage></SetupUILanguage>{intl}"))
        + &comp(
            "Microsoft-Windows-Setup",
            &format!(
                "<DiskConfiguration><WillShowUI>OnError</WillShowUI><Disk wcm:action=\"add\"><DiskID>0</DiskID><WillWipeDisk>true</WillWipeDisk>\
                 <CreatePartitions>{create}</CreatePartitions><ModifyPartitions>{modify}</ModifyPartitions></Disk></DiskConfiguration>\
                 <ImageInstall><OSImage><InstallFrom><MetaData wcm:action=\"add\"><Key>/IMAGE/INDEX</Key><Value>{}</Value></MetaData></InstallFrom>\
                 <InstallTo><DiskID>0</DiskID><PartitionID>{target}</PartitionID></InstallTo></OSImage></ImageInstall>\
                 <UserData><AcceptEula>true</AcceptEula><FullName>{}</FullName>{pkey}</UserData>\
                 <DynamicUpdate><Enable>false</Enable></DynamicUpdate>",
                e.index,
                xml(&o.user)
            ),
        );
    let host: String = o.host.chars().take(15).collect();
    let spec = comp("Microsoft-Windows-Shell-Setup", &format!("<ComputerName>{}</ComputerName><TimeZone>{}</TimeZone>", host.trim_end_matches('-'), win_tz(&o.tz)));
    // No "do you want this PC to be discoverable" panel over the desktop.
    let spec = spec + &comp("Microsoft-Windows-Deployment",
        "<RunSynchronous><RunSynchronousCommand wcm:action=\"add\"><Order>1</Order><Path>reg add HKLM\\SYSTEM\\CurrentControlSet\\Control\\Network\\NewNetworkWindowOff /f</Path></RunSynchronousCommand></RunSynchronous>");
    // A Server also has the Administrator, who gets the same password.
    let admin = if e.server { secret("AdministratorPassword") } else { String::new() };
    let first = if o.tools {
        "<FirstLogonCommands><SynchronousCommand wcm:action=\"add\"><Order>1</Order><CommandLine>cmd /c for %d in (D E F G H I J K) do if exist %d:\\vexyon-guest.exe %d:\\vexyon-guest.exe install --unattended</CommandLine>\
         <Description>Vexyon Guest Tools</Description></SynchronousCommand></FirstLogonCommands>"
    } else {
        ""
    };
    let oobe = comp("Microsoft-Windows-International-Core", &intl)
        + &comp(
            "Microsoft-Windows-Shell-Setup",
            &format!(
                "<OOBE><HideEULAPage>true</HideEULAPage><HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>\
                 <HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE><ProtectYourPC>3</ProtectYourPC></OOBE>\
                 <UserAccounts>{admin}<LocalAccounts><LocalAccount wcm:action=\"add\"><Name>{u}</Name><DisplayName>{u}</DisplayName><Group>Administrators</Group>{pw}</LocalAccount></LocalAccounts></UserAccounts>\
                 <AutoLogon><Enabled>true</Enabled><LogonCount>1</LogonCount><Username>{u}</Username>{pw}</AutoLogon>{first}",
                u = xml(&o.user),
                pw = secret("Password")
            ),
        );
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n\
         <settings pass=\"windowsPE\">{pe}</settings>\n<settings pass=\"specialize\">{spec}</settings>\n<settings pass=\"oobeSystem\">{oobe}</settings>\n</unattend>\n"
    )
}

/// The disk and network drivers, where Setup looks for them by itself and
/// from where it also puts them in the installed Windows.
fn add_drivers(files: &mut BTreeMap<String, Data>, virtio: &str, dir: &str) -> Res<()> {
    let v = Iso::open(virtio).map_err(io)?;
    for d in ["viostor", "vioscsi", "NetKVM"] {
        let Some(n) = v.find(&format!("{d}/{dir}/amd64")) else { continue };
        for f in v.list(&n).map_err(io)? {
            let ext = f.name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if !f.dir && matches!(ext.as_str(), "inf" | "sys" | "cat" | "dll" | "exe") {
                files.insert(format!("$WinPEDriver$/{d}/{}", f.name), Data::Bytes(v.read_all(&f).map_err(io)?));
            }
        }
    }
    Ok(())
}

// ---- Linux -----------------------------------------------------------------

/// The same line in every installer: run the tools from their disc, inside
/// the system just installed. Never fails: a VM without tools is still a VM.
fn tools_line() -> String {
    format!(
        "mkdir -p /mnt/vexyon-tools; mount -o ro /dev/disk/by-label/{TOOLS_LABEL} /mnt/vexyon-tools && sh /mnt/vexyon-tools/install.sh --unattended; umount /mnt/vexyon-tools; true"
    )
}

fn ubuntu(o: &Opts) -> Res<String> {
    let late = if o.tools {
        json!([
            "mkdir -p /target/mnt/vexyon-tools",
            format!("mount -o ro /dev/disk/by-label/{TOOLS_LABEL} /target/mnt/vexyon-tools || true"),
            "curtin in-target --target=/target -- sh /mnt/vexyon-tools/install.sh --unattended || true",
            "umount /target/mnt/vexyon-tools || true"
        ])
    } else {
        json!([])
    };
    // JSON is YAML
    Ok(format!(
        "#cloud-config\n{}\n",
        json!({ "autoinstall": {
            "version": 1,
            "locale": format!("{}.UTF-8", o.locale),
            "keyboard": { "layout": o.layout, "variant": o.variant },
            "timezone": o.tz,
            "identity": { "realname": o.user, "username": o.user, "hostname": o.host, "password": hashed(&o.password)? },
            "storage": { "layout": { "name": "direct" } },
            "late-commands": late,
            "shutdown": "poweroff"
        } })
    ))
}

/// `whole`: the disc brings everything. Kali's network repository moves every
/// day and may not agree with the disc: a whole one is installed from itself,
/// and the repository comes afterwards.
fn preseed(o: &Opts, kali: bool, whole: bool, theirs: &str) -> Res<String> {
    let desktop = |d: &str| match (kali, d) {
        (_, "none") => "standard".to_string(),
        (true, "gnome") => "standard, desktop-gnome, meta-default".into(),
        (true, "kde") => "standard, desktop-kde, meta-default".into(),
        (true, _) => "standard, desktop-xfce, meta-default".into(),
        (false, "kde") => "standard, desktop, kde-desktop".into(),
        (false, "xfce") => "standard, desktop, xfce-desktop".into(),
        (false, _) => "standard, desktop, gnome-desktop".into(),
    };
    let (mirror, dir) = if kali { ("http.kali.org", "/kali") } else { ("deb.debian.org", "/debian") };
    let mut t = theirs.to_string();
    t += &format!(
        "\nd-i debian-installer/locale string {loc}.UTF-8\n\
         d-i keyboard-configuration/xkb-keymap select {lay}\n\
         keyboard-configuration keyboard-configuration/modelcode string pc105\n\
         keyboard-configuration keyboard-configuration/layoutcode string {lay}\n\
         keyboard-configuration keyboard-configuration/variantcode string {var}\n\
         keyboard-configuration keyboard-configuration/layout select -\n\
         keyboard-configuration keyboard-configuration/variant select -\n\
         d-i netcfg/choose_interface select auto\n\
         d-i netcfg/get_hostname string {host}\n\
         d-i netcfg/get_domain string\n\
         d-i netcfg/hostname string {host}\n\
         d-i hw-detect/load_firmware boolean false\n\
         d-i mirror/country string manual\n\
         d-i mirror/http/hostname string {mirror}\n\
         d-i mirror/http/directory string {dir}\n\
         d-i mirror/http/proxy string\n\
         d-i passwd/root-login boolean false\n\
         d-i passwd/user-fullname string {u}\n\
         d-i passwd/username string {u}\n\
         d-i passwd/user-password-crypted password {pw}\n\
         d-i clock-setup/utc boolean true\n\
         d-i time/zone string {tz}\n\
         d-i partman-auto/method string regular\n\
         d-i partman-auto/choose_recipe select atomic\n\
         d-i partman-auto/disk string /dev/vda\n\
         d-i partman-lvm/device_remove_lvm boolean true\n\
         d-i partman-md/device_remove_md boolean true\n\
         d-i partman-efi/non_efi_system boolean true\n\
         d-i partman-partitioning/confirm_write_new_label boolean true\n\
         d-i partman/choose_partition select finish\n\
         d-i partman/confirm boolean true\n\
         d-i partman/confirm_nooverwrite boolean true\n\
         d-i apt-setup/cdrom/set-first boolean false\n\
         d-i apt-setup/cdrom/set-next boolean false\n\
         d-i apt-setup/cdrom/set-failed boolean false\n\
         d-i apt-setup/use_mirror boolean {net}\n\
         d-i apt-setup/no_mirror boolean {nonet}\n\
         d-i apt-setup/disable-cdrom-entries boolean true\n\
         tasksel tasksel/first multiselect {tasks}\n\
         popularity-contest popularity-contest/participate boolean false\n\
         d-i pkgsel/upgrade select none\n\
         d-i grub-installer/only_debian boolean true\n\
         d-i grub-installer/with_other_os boolean false\n\
         d-i grub-installer/bootdev string /dev/vda\n\
         d-i finish-install/reboot_in_progress note\n\
         d-i cdrom-detect/eject boolean false\n\
         d-i debian-installer/exit/poweroff boolean true\n",
        loc = o.locale,
        lay = o.layout,
        var = o.variant,
        host = o.host,
        u = o.user,
        pw = hashed(&o.password)?,
        tz = o.tz,
        tasks = desktop(&o.desktop),
        net = !whole,
        nonet = whole,
    );
    if kali {
        // it has no "security" and "updates" of its own, and Debian's do not serve
        t += "d-i apt-setup/services-select multiselect\n";
    }
    // The package asks for the layout again unless these two count as answered,
    // and then it takes the plain variant: a real one is written at the end.
    let mut last = vec![];
    if !o.variant.is_empty() {
        last.push(format!("sed -i 's/^XKBVARIANT=.*/XKBVARIANT=\"{}\"/' /target/etc/default/keyboard", o.variant));
    }
    if whole {
        last.push(format!("ls /target/etc/apt/sources.list.d/*.sources >/dev/null 2>&1 || echo 'deb http://{mirror}{dir} kali-rolling main contrib non-free non-free-firmware' > /target/etc/apt/sources.list"));
    }
    if o.tools {
        last.push("cp /vexyon-guest /target/usr/local/bin/vexyon-guest && in-target /usr/local/bin/vexyon-guest install --unattended".into());
    }
    if !last.is_empty() {
        t += &format!("d-i preseed/late_command string {}; true\n", last.join("; "));
    }
    Ok(t)
}

fn kickstart(o: &Opts, fedora: bool, dvd: bool) -> Res<String> {
    let repo = if fedora {
        "url --mirrorlist=https://mirrors.fedoraproject.org/mirrorlist?repo=fedora-$releasever&arch=$basearch\n\
         repo --name=updates --mirrorlist=https://mirrors.fedoraproject.org/mirrorlist?repo=updates-released-f$releasever&arch=$basearch\n"
    } else if dvd {
        "cdrom\n"
    } else {
        ""
    };
    let group = match (o.desktop.as_str(), fedora) {
        ("none", true) => "@^server-product-environment",
        ("kde", true) => "@^kde-desktop-environment",
        ("xfce", true) => "@^xfce-desktop-environment",
        (_, true) => "@^workstation-product-environment",
        ("none", false) => "@^server-product-environment",
        (_, false) => "@^graphical-server-environment",
    };
    let target = if o.desktop == "none" { "" } else { "xconfig --startxonboot\n" };
    let post = if o.tools { format!("%post\n{}\n%end\n", tools_line()) } else { String::new() };
    Ok(format!(
        "text\n{repo}lang {loc}.UTF-8\nkeyboard --xlayouts='{lay}'\ntimezone {tz} --utc\nnetwork --bootproto=dhcp --hostname={host}\n\
         rootpw --lock\nuser --name={u} --gecos={u} --groups=wheel --iscrypted --password={pw}\nfirstboot --disable\n{target}\
         zerombr\nclearpart --all --initlabel --drives=vda\nignoredisk --only-use=vda\nautopart\nbootloader\npoweroff\n\
         %packages\n{group}\n%end\n{post}",
        loc = o.locale,
        lay = o.layout,
        tz = o.tz,
        host = o.host,
        u = o.user,
        pw = hashed(&o.password)?,
    ))
}

/// Arch has no answer file that lasts between versions of archinstall: the
/// steps of its installation guide, run by the live system's cloud-init.
fn arch(o: &Opts) -> Res<String> {
    let desktop = match o.desktop.as_str() {
        "none" => "",
        "gnome" => "gnome gdm",
        "xfce" => "xfce4 xfce4-goodies lightdm lightdm-gtk-greeter xorg-server",
        _ => "plasma-meta konsole dolphin sddm",
    };
    let dm = match o.desktop.as_str() {
        "none" => "",
        "gnome" => "gdm",
        "xfce" => "lightdm",
        _ => "sddm",
    };
    let tools = if o.tools {
        format!("mkdir -p /mnt/mnt/vexyon-tools\nmount -o ro /dev/disk/by-label/{TOOLS_LABEL} /mnt/mnt/vexyon-tools && arch-chroot /mnt sh /mnt/vexyon-tools/install.sh --unattended || true\numount /mnt/mnt/vexyon-tools || true\n")
    } else {
        String::new()
    };
    Ok(format!(
        r#"#!/bin/bash
# Vexyon: Arch Linux without questions. Shown on the VM's screen.
exec > >(tee /var/log/vexyon-install.log > /dev/tty1) 2>&1
set -ex
D=/dev/vda
if [ -d /sys/firmware/efi ]; then
  sfdisk $D <<< $'label: gpt\nsize=512M, type=U\ntype=L'
  mkfs.fat -F32 ${{D}}1; mkfs.ext4 -qF ${{D}}2; mount ${{D}}2 /mnt; mount --mkdir ${{D}}1 /mnt/boot
else
  sfdisk $D <<< $'label: dos\ntype=83, bootable'
  mkfs.ext4 -qF ${{D}}1; mount ${{D}}1 /mnt
fi
until curl -fsS -o /dev/null https://archlinux.org/; do sleep 2; done
systemctl start --wait reflector.service || true
until systemctl is-active -q pacman-init.service; do sleep 1; done
pacman -Sy --noconfirm archlinux-keyring
pacstrap -K /mnt base linux mesa networkmanager grub efibootmgr sudo nano pipewire-pulse wireplumber {desktop}
genfstab -U /mnt >> /mnt/etc/fstab
echo '{loc}.UTF-8 UTF-8' >> /mnt/etc/locale.gen
echo 'en_US.UTF-8 UTF-8' >> /mnt/etc/locale.gen
echo 'LANG={loc}.UTF-8' > /mnt/etc/locale.conf
echo '{host}' > /mnt/etc/hostname
ln -sf /usr/share/zoneinfo/{tz} /mnt/etc/localtime
arch-chroot /mnt locale-gen
systemd-firstboot --root=/mnt --keymap={lay} --force || true
mkdir -p /mnt/etc/X11/xorg.conf.d
printf 'Section "InputClass"\n Identifier "kbd"\n MatchIsKeyboard "on"\n Option "XkbLayout" "{lay}"\n Option "XkbVariant" "{var}"\nEndSection\n' > /mnt/etc/X11/xorg.conf.d/00-keyboard.conf
arch-chroot /mnt useradd -m -G wheel -p '{pw}' {u}
echo '%wheel ALL=(ALL:ALL) ALL' > /mnt/etc/sudoers.d/10-wheel
chmod 440 /mnt/etc/sudoers.d/10-wheel
systemctl --root=/mnt enable NetworkManager {dm}
if [ -d /sys/firmware/efi ]; then
  arch-chroot /mnt grub-install --target=x86_64-efi --efi-directory=/boot --removable
else
  arch-chroot /mnt grub-install --target=i386-pc $D
fi
arch-chroot /mnt grub-mkconfig -o /boot/grub/grub.cfg
{tools}sync
umount -R /mnt || true
systemctl poweroff
"#,
        loc = o.locale,
        host = o.host,
        tz = o.tz,
        lay = o.layout,
        var = o.variant,
        pw = hashed(&o.password)?,
        u = o.user,
    ))
}

/// A cpio archive: glued to the installer's initrd, the kernel unpacks both.
fn cpio(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut o = vec![];
    for (n, d, mode) in files.iter().copied().chain([("TRAILER!!!", &[][..], 0)]) {
        let mode = if mode == 0 { 0 } else { 0o100000 | mode };
        o.extend(b"070701");
        for v in [1, mode, 0, 0, 1, 0, d.len() as u32, 0, 0, 0, 0, n.len() as u32 + 1, 0] {
            o.extend(format!("{v:08x}").bytes());
        }
        o.extend(n.bytes());
        o.push(0);
        o.resize(o.len().div_ceil(4) * 4, 0);
        o.extend(d);
        o.resize(o.len().div_ceil(4) * 4, 0);
    }
    o.resize(o.len().div_ceil(512) * 512, 0);
    o
}

// ---- make ------------------------------------------------------------------

fn create(dir: &str, name: &str) -> Res<File> {
    let path = join(dir, name);
    let _ = std::fs::remove_file(p(&path));
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(p(&path)).map_err(io)
}

fn make(dir: &str, path: &str) -> Res<Value> {
    let mut t = String::new();
    std::io::stdin().read_to_string(&mut t).map_err(io)?;
    let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
    // Installed by hand: only the drivers, no answers.
    let manual = v["manual"].as_bool().unwrap_or(false);
    let v = if manual { json!({ "user": "x", "password": "x", "virtio": v["virtio"] }) } else { v };
    let o = opts(&v, v["name"].as_str().unwrap_or(""))?;
    let iso = Iso::open(path).map_err(io)?;
    std::fs::create_dir_all(p(dir)).map_err(io)?;
    std::fs::set_permissions(p(dir), std::fs::Permissions::from_mode(0o700)).map_err(io)?;
    let mut files: BTreeMap<String, Data> = BTreeMap::new();
    let text = |s: String| Data::Bytes(s.into_bytes());
    let mut label = "VEXYON_SEED";

    let eds = editions(&iso);
    let family;
    if !eds.is_empty() {
        family = "windows";
        let e = eds.iter().find(|e| e.index == o.edition).or_else(|| eds.iter().find(|e| !e.core)).unwrap_or(&eds[0]);
        if !manual {
            files.insert("autounattend.xml".into(), text(autounattend(&o, e)));
        }
        if !o.virtio.is_empty() {
            add_drivers(&mut files, &o.virtio, driver_dir(e.build, e.server))?;
        }
    } else if manual {
        // a Windows disc this program cannot read: every driver there is
        family = "windows";
        add_drivers(&mut files, &o.virtio, if iso.find("sources/boot.wim").is_some() { "w10" } else { return Err("@@NOAUTO".into()) })?;
    } else {
        let l = linux(&iso).ok_or("@@NOAUTO")?;
        family = l.family;
        let mut extra = vec![];
        let args = match l.family {
            "ubuntu" => {
                label = "CIDATA";
                files.insert("user-data".into(), text(ubuntu(&o)?));
                format!("{} autoinstall", l.args)
            }
            "arch" => {
                label = "CIDATA";
                files.insert("install".into(), text(arch(&o)?));
                files.insert("user-data".into(), text("#cloud-config\nruncmd:\n  - [ sh, -c, 'mount -m -o ro /dev/disk/by-label/CIDATA /run/seed && cp /run/seed/install /root/vexyon-install; umount /run/seed; systemd-run --no-block -u vexyon-install bash /root/vexyon-install' ]\n".into()));
                l.args.clone()
            }
            "fedora" | "rhel" => {
                extra = cpio(&[("ks.cfg", kickstart(&o, l.family == "fedora", iso.find("BaseOS").is_some())?.as_bytes(), 0o600)]);
                format!("{} inst.ks=file:/ks.cfg", l.args)
            }
            f => {
                // Debian's installer looks for packages in every CD drive, and
                // stops to say that ours have none: no discs for it. The
                // guest tools go in here too.
                let whole = l.args.contains("offline");
                let theirs = iso.text("simple-cdd/default.preseed").filter(|_| !l.args.is_empty()).unwrap_or_default();
                let answers = preseed(&o, f == "kali", whole, &theirs)?;
                let guest = match Iso::open(&o.tools_iso).ok().filter(|_| o.tools) {
                    Some(t) => t.find("vexyon-guest").and_then(|n| t.read_all(&n).ok()).unwrap_or_default(),
                    None => vec![],
                };
                extra = cpio(&[("preseed.cfg", answers.as_bytes(), 0o600), ("vexyon-guest", &guest, 0o755)]);
                // before the preseed is read: what the first questions need
                format!("auto=true priority=critical locale={}.UTF-8 keymap={} hostname={} {} ---", o.locale, o.layout, o.host, l.args)
            }
        };
        if label == "CIDATA" {
            files.insert("meta-data".into(), text(format!("instance-id: vexyon-{}\nlocal-hostname: {}\n", now("%s"), o.host)));
        }
        iso.copy_to(&l.kernel, &mut create(dir, "kernel")?).map_err(io)?;
        let mut f = create(dir, "initrd")?;
        iso.copy_to(&l.initrd, &mut f).map_err(io)?;
        let pad = l.initrd.size.div_ceil(4) * 4 - l.initrd.size;
        f.write_all(&vec![0; pad as usize]).and_then(|_| f.write_all(&extra)).map_err(io)?;
        create(dir, "cmdline")?.write_all(args.trim().as_bytes()).map_err(io)?;
    }
    if !files.is_empty() {
        iso::write(&mut create(dir, "seed.iso")?, label, &files).map_err(io)?;
    }
    // Vm.qml puts the tools disc in when it sees this
    if o.tools && !matches!(family, "debian" | "kali") {
        create(dir, "tools")?;
    }
    Ok(json!({ "family": family }))
}

/// tools OUT NAME=FILE… : the guest tools disc. NAME=ISO::PATH takes the file
/// from inside another disc (virtio-win's installer).
fn tools(a: &[String]) -> Res<Value> {
    let out = a.first().ok_or("usage: tools OUT NAME=FILE…")?;
    let mut files = BTreeMap::new();
    for x in &a[1..] {
        let (n, f) = x.split_once('=').ok_or("NAME=FILE")?;
        let d = match f.split_once("::") {
            Some((iso, path)) => {
                let iso = Iso::open(iso).map_err(io)?;
                let node = iso.find(path).ok_or_else(|| format!("{path}: not in the disc"))?;
                Data::Bytes(iso.read_all(&node).map_err(io)?)
            }
            None => Data::File(PathBuf::from(f)),
        };
        files.insert(n.to_string(), d);
    }
    let mut f = File::create(p(out)).map_err(io)?;
    iso::write(&mut f, TOOLS_LABEL, &files).map_err(io)?;
    Ok(json!({ "ok": true }))
}

pub fn main(a: Vec<String>) -> i32 {
    let r = match (a.first().map(String::as_str), a.len()) {
        (Some("inspect"), 2) => inspect(&a[1]),
        (Some("make"), 3) => make(&a[1], &a[2]),
        (Some("tools"), 3..) => tools(&a[1..]),
        _ => Err("usage: vexyon-vm-install inspect ISO | make DIR ISO | tools OUT NAME=FILE…".into()),
    };
    match r {
        Ok(v) => put(&format!("{v}\n")).map_or(1, |_| 0),
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o() -> Opts {
        Opts {
            user: "pepa".into(), password: "a<b&\"c'$x".into(), host: "vm".into(), uefi: true, edition: 1, desktop: "".into(), locale: "es_ES".into(),
            layout: "es".into(), variant: "".into(), tz: "Europe/Madrid".into(), virtio: "".into(), tools: true, tools_iso: "".into(),
        }
    }

    #[test]
    fn password_hash_is_crypt_sha512() {
        // vectors of the SHA-crypt specification, and one longer than a block
        assert_eq!(crypt("Hello world!", "saltstring"), "$6$saltstring$svn8UoSVapNtMuq1ukKS4tPQd8iKwSMHWjl/O817G3uBnIFNjnQJuesI68u4OTLiBFdcbYEdFCoEOfaS35inz1");
    }

    #[test]
    fn answers_are_well_formed_whatever_the_password() {
        for (uefi, server) in [(true, false), (false, true)] {
            let e = Edition { index: 2, name: "".into(), id: "Professional".into(), lang: "es-ES".into(), build: 26100, server, core: false };
            let x = autounattend(&Opts { uefi, ..o() }, &e);
            roxmltree::Document::parse(&x).unwrap();
            assert!(!x.contains("a&lt;b"), "the password is not in the clear");
            assert_eq!(x.contains("AdministratorPassword"), server);
        }
        let y = ubuntu(&o()).unwrap();
        serde_json::from_str::<Value>(y.strip_prefix("#cloud-config\n").unwrap()).unwrap();
        for t in [preseed(&o(), true, true, ""), kickstart(&o(), true, false), arch(&o())] {
            assert!(!t.unwrap().contains("a<b"));
        }
    }

    #[test]
    fn menus_and_users() {
        assert_eq!(menu_args("menuentry x {\n\tlinux\t/casper/vmlinuz  --- quiet splash\n", &["linux"]), "quiet splash");
        assert_eq!(menu_args("title a\noptions archisobasedir=arch x=1\n", &["options"]), "archisobasedir=arch x=1");
        assert!(valid_user("pepa_1") && !valid_user("Pepa") && !valid_user("root") && !valid_user("a b") && !valid_user(""));
        assert_eq!(b64(b"ab"), "YWI=");
        assert_eq!(cpio(&[("a", b"xyz", 0o600)]).len() % 512, 0);
    }
}
