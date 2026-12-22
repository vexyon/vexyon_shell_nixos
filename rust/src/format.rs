//! vexyon-format — erase an external drive (USB stick, USB disk) and leave it
//! with one partition, formatted. The file manager's "Format drive…" runs it.
//!
//!     vexyon-format BLOCK TYPE LABEL   BLOCK: the drive's whole-disk udisks
//!                                      object (/org/freedesktop/UDisks2/
//!                                      block_devices/sdb); TYPE: exfat | vfat |
//!                                      ntfs | ext4. Prints the new partition's
//!                                      device (/dev/sdb1) and object path.
//!     vexyon-format --can              which TYPEs udisks can make here, JSON:
//!                                      {"exfat":{"ok":true,"need":""},…}
//! Exit: 0 done, 1 refused or failed (the reason on stderr), 2 usage.
//!
//! Everything goes through udisks2 (D-Bus, `busctl`), the same service Disks
//! and Dolphin use. Its polkit action for a drive that is not part of the
//! system is allowed for the active session without a password; the file
//! manager asks twice before calling this. udisks' own "tear-down" is NOT
//! used: it also asks for the admin password, so what is mounted or unlocked
//! on the drive is let go here first, as the user. This REFUSES anything that
//! is not a removable or USB drive, or that holds a mounted system path or
//! active swap, whatever the caller passes.

use crate::util::*;
use serde_json::{json, Map, Value};

const UD: &str = "org.freedesktop.UDisks2";
const TYPES: [&str; 4] = ["exfat", "vfat", "ntfs", "ext4"];

/// One D-Bus call: its JSON answer, or what went wrong.
fn call(secs: u32, args: &[&str]) -> Result<Value, String> {
    let t = format!("--timeout={secs}");
    let mut a = vec!["--system", "--json=short", &t];
    a.extend(args);
    let (st, out, err) = capture("busctl", &a, secs as u64 + 10).ok_or("busctl is needed.")?;
    if st.success() {
        return Ok(serde_json::from_slice(&out).unwrap_or(Value::Null));
    }
    Err(dec(&err).trim().trim_start_matches("Call failed: ").to_string())
}

/// The value of a property inside GetManagedObjects' answer.
fn prop<'a>(o: &'a Value, iface: &str, name: &str) -> &'a Value {
    static NONE: Value = Value::Null;
    o.get(format!("{UD}.{iface}")).and_then(|i| i.get(name)).and_then(|p| p.get("data")).unwrap_or(&NONE)
}

/// `ay`: a NUL-terminated byte array
fn bytes(v: &Value) -> String {
    let b: Vec<u8> = v.as_array().into_iter().flatten().filter_map(|x| Some(x.as_u64()? as u8)).collect();
    dec(b.split(|c| *c == 0).next().unwrap_or(&[]))
}

/// What the system is using: never to be erased.
fn system_path(m: &str) -> bool {
    let below = ["/boot", "/home", "/nix", "/usr", "/var"].iter().any(|d| m.starts_with(&format!("{d}/")) || m == *d);
    below || ["/", "/efi", "/etc", "/opt", "/srv", "/root"].contains(&m)
}

struct Drive {
    size: u64,
    /// file systems to unmount, then LUKS containers to lock
    mounted: Vec<String>,
    unlocked: Vec<String>,
}

/// Everything udisks knows, checked. Err = the reason to refuse.
fn check(objs: &Map<String, Value>, block: &str) -> Result<Drive, String> {
    let b = objs.get(block).filter(|o| o.get(format!("{UD}.Block")).is_some());
    let b = b.ok_or("This drive is no longer connected.")?;
    if b.get(format!("{UD}.Partition")).is_some() {
        return Err("Pass the whole drive, not one of its partitions.".into());
    }
    let d = prop(b, "Block", "Drive").as_str().and_then(|d| objs.get(d)).unwrap_or(&Value::Null);
    if prop(d, "Drive", "Removable") != &json!(true) && prop(d, "Drive", "ConnectionBus") != &json!("usb") {
        return Err("Only external drives (USB, removable) can be formatted here.".into());
    }
    if prop(b, "Block", "HintSystem") != &json!(false) {
        return Err("This drive is part of the system; it is not formatted here.".into());
    }
    // this block, every partition of its table, and what is unlocked from
    // them (LUKS), however deep
    let mut parts: Vec<&str> =
        objs.iter().filter(|(k, o)| *k == block || prop(o, "Partition", "Table") == &json!(block)).map(|(k, _)| k.as_str()).collect();
    let mut i = 0;
    while i < parts.len() {
        let on: Vec<&str> = objs
            .iter()
            .filter(|(k, o)| prop(o, "Block", "CryptoBackingDevice") == &json!(parts[i]) && !parts.contains(&k.as_str()))
            .map(|(k, _)| k.as_str())
            .collect();
        parts.extend(on);
        i += 1;
    }
    let (mut mounted, mut unlocked) = (Vec::new(), Vec::new());
    for k in parts {
        let o = &objs[k];
        if prop(o, "Swapspace", "Active") == &json!(true) {
            return Err("This drive holds active swap space.".into());
        }
        let at: Vec<String> = prop(o, "Filesystem", "MountPoints").as_array().into_iter().flatten().map(bytes).collect();
        if let Some(m) = at.iter().find(|m| system_path(m)) {
            return Err(format!("This drive holds {m}, which the system is using."));
        }
        if !at.is_empty() {
            mounted.push(k.to_string());
        }
        if prop(o, "Encrypted", "CleartextDevice").as_str().is_some_and(|c| c != "/" && !c.is_empty()) {
            unlocked.push(k.to_string());
        }
    }
    Ok(Drive { size: prop(b, "Block", "Size").as_u64().ok_or("udisks2 is not available.")?, mounted, unlocked })
}

fn format(block: &str, fs: &str, label: &str) -> Result<String, String> {
    let ok = block
        .strip_prefix("/org/freedesktop/UDisks2/block_devices/")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    if !ok {
        return Err(format!("Not a udisks drive: {block}"));
    }
    // FAT32 and ext4 count bytes, exFAT and NTFS characters.
    let (max, len) = match fs {
        "exfat" => (15, label.chars().count()),
        "vfat" => (11, enc(label).len()),
        "ntfs" => (32, label.chars().count()),
        _ => (16, enc(label).len()),
    };
    if len > max {
        return Err(format!("The name is too long for this format ({max} characters at most)."));
    }
    if which("busctl").is_none() {
        return Err("busctl is needed.".into());
    }
    let all = call(30, &["call", UD, "/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"]);
    let all = all.map_err(|_| "udisks2 is not available.".to_string())?;
    let objs = all.pointer("/data/0").and_then(Value::as_object).ok_or("udisks2 is not available.")?;
    let d = check(objs, block)?;

    // MBR addresses up to 2 TiB; above that GPT. Windows, macOS and Linux
    // read both.
    let gpt = d.size > 2 << 40;
    let ptype = match (gpt, fs) {
        (true, "ext4") => "0fc63daf-8483-4772-8e79-3d69d8477de4",
        (true, _) => "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
        (false, "vfat") => "0x0c",
        (false, "ext4") => "0x83",
        (false, _) => "0x07",
    };
    let erase = |e: String| format!("Could not erase the drive: {e}");
    // let go of the drive: unmount, then lock
    for o in &d.mounted {
        call(120, &["call", UD, o, &format!("{UD}.Filesystem"), "Unmount", "a{sv}", "0"]).map_err(erase)?;
    }
    for o in &d.unlocked {
        call(120, &["call", UD, o, &format!("{UD}.Encrypted"), "Lock", "a{sv}", "0"]).map_err(erase)?;
    }
    // a new, empty partition table
    let table = if gpt { "gpt" } else { "dos" };
    call(600, &["call", UD, block, &format!("{UD}.Block"), "Format", "sa{sv}", table, "0"]).map_err(erase)?;
    // one partition with the file system. ext4 is root's unless asked
    // otherwise; take-ownership hands it to the user.
    let iface = format!("{UD}.PartitionTable");
    let mut a = vec!["call", UD, block, &iface, "CreatePartitionAndFormat", "ttssa{sv}sa{sv}", "0", "0", ptype, "", "0", fs];
    if fs == "ext4" {
        a.extend(["2", "label", "s", label, "take-ownership", "b", "true"]);
    } else {
        a.extend(["1", "label", "s", label]);
    }
    let r = call(600, &a).map_err(|e| format!("Could not create the file system: {e}"))?;
    let part = r.pointer("/data/0").and_then(Value::as_str).filter(|x| !x.is_empty());
    let part = part.ok_or("udisks did not say which partition it created.")?;
    let dev = call(30, &["get-property", UD, part, &format!("{UD}.Block"), "Device"]);
    let dev = dev.ok().and_then(|v| v.get("data").map(bytes)).unwrap_or_default();
    Ok(format!("{dev}\n{part}\n"))
}

pub fn main(a: Vec<String>) -> i32 {
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["--can", ..] => {
            let mut m = Map::new();
            for t in TYPES {
                // (bs): can it, and if not, which program is missing
                let r = call(30, &["call", UD, "/org/freedesktop/UDisks2/Manager", &format!("{UD}.Manager"), "CanFormat", "s", t]);
                let v = match r.as_ref().ok().and_then(|v| v.pointer("/data/0")) {
                    Some(d) => json!({"ok": d.get(0) == Some(&json!(true)), "need": d.get(1).cloned().unwrap_or(json!(""))}),
                    None => json!({"ok": false, "need": "udisks2"}),
                };
                m.insert(t.into(), v);
            }
            println!("{}", Value::Object(m));
            0
        }
        [block, fs, label] if TYPES.contains(fs) => match format(block, fs, label) {
            Ok(s) => {
                let _ = put(&s);
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        _ => {
            eprintln!("usage: vexyon-format BLOCK exfat|vfat|ntfs|ext4 LABEL | --can");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: &str = "/org/freedesktop/UDisks2/block_devices/";

    fn objs(removable: bool, system: bool, mount: &str, swap: bool) -> Value {
        let ay = |s: &str| json!(s.bytes().chain([0]).collect::<Vec<u8>>());
        let d = |v: Value| json!({"type": "x", "data": v});
        json!({
            "/drive": {"org.freedesktop.UDisks2.Drive": {"Removable": d(json!(removable)), "ConnectionBus": d(json!(""))}},
            format!("{B}sdb"): {"org.freedesktop.UDisks2.Block": {"Drive": d(json!("/drive")), "HintSystem": d(json!(system)),
                "Size": d(json!(8000000000u64)), "CryptoBackingDevice": d(json!("/"))}},
            format!("{B}sdb1"): {"org.freedesktop.UDisks2.Block": {"CryptoBackingDevice": d(json!("/"))},
                "org.freedesktop.UDisks2.Partition": {"Table": d(json!(format!("{B}sdb")))},
                "org.freedesktop.UDisks2.Encrypted": {"CleartextDevice": d(json!(format!("{B}dm_2d0")))}},
            format!("{B}dm_2d0"): {"org.freedesktop.UDisks2.Block": {"CryptoBackingDevice": d(json!(format!("{B}sdb1")))},
                "org.freedesktop.UDisks2.Filesystem": {"MountPoints": d(json!([ay(mount)]))},
                "org.freedesktop.UDisks2.Swapspace": {"Active": d(json!(swap))}}
        })
    }

    fn go(o: &Value, b: &str) -> Result<Drive, String> {
        check(o.as_object().unwrap(), &format!("{B}{b}"))
    }

    #[test]
    fn only_external_drives_that_nothing_uses() {
        let ok = go(&objs(true, false, "/run/media/me/USB", false), "sdb").ok().unwrap();
        assert_eq!(ok.mounted, [format!("{B}dm_2d0")]);
        assert_eq!(ok.unlocked, [format!("{B}sdb1")]);
        assert!(go(&objs(false, false, "/x", false), "sdb").is_err());
        assert!(go(&objs(true, true, "/x", false), "sdb").is_err());
        assert!(go(&objs(true, false, "/x", true), "sdb").is_err());
        assert!(go(&objs(true, false, "/x", false), "sdb1").is_err());
        assert!(go(&objs(true, false, "/x", false), "sdz").is_err());
        for m in ["/", "/home", "/home/me", "/boot/efi", "/nix/store", "/var/lib"] {
            assert!(go(&objs(true, false, m, false), "sdb").is_err(), "{m}");
        }
    }
}
