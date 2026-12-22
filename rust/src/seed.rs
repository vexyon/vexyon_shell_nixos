//! vexyon-seed — the user's starting files. Copy-if-absent, idempotent.
//!
//!     vexyon-seed                          NixOS, from vexyon-start at login
//!     vexyon-seed keybinds SHELL DEFAULTS  only the new keybinds (install.sh)
//!
//! On Arch install.sh lays out the whole tree in ~/.config/vexyon, because
//! CODE and CONFIGURATION live in the same place there. On NixOS the code is
//! in the store, read-only, and only what the shell rewrites goes to $HOME:
//! shell.json, Hyprland's Lua roots, the themes and the store's catalogue.
//! NEVER over an existing file: the user's configuration rules.

use crate::util::*;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;

/// Every file under a directory, as paths relative to it.
fn files(dir: &str, rel: &str, out: &mut Vec<String>) {
    let mut names = listdir(&join(dir, rel));
    names.sort();
    for n in names {
        let r = join(rel, &n);
        if is_dir(&join(dir, &r)) { files(dir, &r, out) } else { out.push(r) }
    }
}

/// The store is read-only (444): without this the config is born immutable.
fn copy_writable(src: &str, dst: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(p(dirname(dst)))?;
    let _ = std::fs::remove_file(p(dst));
    std::fs::copy(p(src), p(dst))?;
    std::fs::set_permissions(p(dst), std::fs::Permissions::from_mode(0o644))
}

pub fn main(a: Vec<String>) -> i32 {
    if a.first().map(String::as_str) == Some("keybinds") {
        let (Some(cfg), Some(def)) = (a.get(1), a.get(2)) else {
            eprintln!("usage: vexyon-seed [keybinds SHELL_JSON DEFAULTS_JSON]");
            return 2;
        };
        return match late_keybinds(cfg, def) {
            Ok(msg) => {
                msg.iter().for_each(|m| println!("{m}"));
                0
            }
            Err(e) => {
                eprintln!("vexyon-seed: {e}");
                1
            }
        };
    }
    let Some(share) = env("VEXYON_SHARE") else {
        eprintln!("vexyon-seed: VEXYON_SHARE no definido");
        return 1;
    };
    let h = home();
    let (cfg, hypr, data) =
        (format!("{h}/.config/vexyon"), format!("{h}/.config/hypr"), format!("{h}/.local/share/vexyon"));
    for d in [&cfg, &hypr, &data] {
        if let Err(e) = std::fs::create_dir_all(p(d)) {
            eprintln!("vexyon-seed: {d}: {}", strerror(&e));
            return 1;
        }
    }
    // The shell makes the user folders ONCE, in its own language, when the
    // welcome screen closes. Until then nothing may make them in the system's.
    if let Err(e) = crate::fm_helper::ensure_user_dirs_conf() {
        eprintln!("vexyon-seed: user-dirs.conf: {}", strerror(&e));
    }

    let mut n = 0;
    let mut give = |src: &str, dst: &str| {
        if exists(dst) || !exists(src) {
            return;
        }
        match copy_writable(src, dst) {
            Ok(()) => n += 1,
            Err(e) => eprintln!("vexyon-seed: {dst}: {}", strerror(&e)),
        }
    };
    let shell = format!("{cfg}/shell.json");
    give(&format!("{share}/seed/shell.json"), &shell);
    // ALL the Lua roots, not only the static ones: hyprland.lua require()s
    // the generated ones without a condition, and with one missing the first
    // session has no shell. The bridge rewrites them as soon as it runs.
    for (src, dst) in [
        (format!("{share}/hypr"), hypr.clone()),
        (format!("{share}/seed/themes"), format!("{data}/themes")),
        (format!("{share}/seed/store"), format!("{data}/store")),
        (format!("{share}/seed/defaults"), format!("{data}/defaults")),
    ] {
        let mut l = Vec::new();
        files(&src, "", &mut l);
        for f in l {
            give(&join(&src, &f), &join(&dst, &f));
        }
    }

    // The INCLUDED themes and the store's catalogue belong to the PACKAGE: a
    // palette fix would never reach a $HOME that already has them. Refreshed
    // once per build (VEXYON_SHARE changes with each), not at every login.
    // Themes installed from the store are not in seed/ and are not touched.
    let stamp = format!("{data}/.seeded-from");
    if read_trim(&stamp).as_deref() != Some(&share) {
        for f in listdir(&format!("{share}/seed/themes")).into_iter().filter(|f| f.ends_with(".json")) {
            let _ = copy_writable(&format!("{share}/seed/themes/{f}"), &format!("{data}/themes/{f}"));
        }
        let cat = format!("{share}/seed/store/catalog.json");
        if exists(&cat) {
            let _ = copy_writable(&cat, &format!("{data}/store/catalog.json"));
        }
        let _ = write_atomic(&stamp, &enc(&format!("{share}\n")), 0o644);
    }

    kb_layout(&shell);
    if let Ok(msg) = late_keybinds(&shell, &format!("{data}/defaults/keybinds.json")) {
        msg.iter().for_each(|m| println!("vexyon-seed: {m}"));
    }

    // The system writes the GPU pin (udev / the module). hyprland.lua
    // require()s it: without the file there is no session.
    let gpu = format!("{hypr}/vexyon-gpu.lua");
    if !exists(&gpu) {
        let t = "-- Vexyon — GPU pin (GENERATED)\n-- No GPU pin yet: vexyon-seed placeholder.\n";
        n += write_atomic(&gpu, t.as_bytes(), 0o644).is_ok() as u32;
    }
    if n > 0 {
        println!("vexyon-seed: {n} fichero(s) sembrado(s)");
    }
    0
}

fn save(path: &str, cfg: &Value) -> Result<(), String> {
    let t = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())? + "\n";
    write_atomic(path, t.as_bytes(), 0o644).map_err(|e| strerror(&e))
}

/// Hyprland does NOT inherit the system's keyboard layout: without this the
/// session stays on "us" and a password with symbols cannot be typed. The
/// NixOS module exports the system's; a SEED, only while shell.json has none.
fn kb_layout(shell: &str) {
    let (Some(kb), var) = (env("VEXYON_KB_LAYOUT"), env("VEXYON_KB_VARIANT")) else { return };
    if kb == "us" && var.is_none() {
        return; // already the shell's default
    }
    let Some(mut cfg) = read_json(shell).filter(Value::is_object) else { return };
    if dig(&cfg, &["behavior", "keyboardLayout"]).is_some() {
        return;
    }
    if !cfg.get("behavior").is_some_and(Value::is_object) {
        cfg["behavior"] = json!({});
    }
    cfg["behavior"]["keyboardLayout"] = json!(kb);
    if let Some(v) = &var {
        cfg["behavior"]["keyboardVariant"] = json!(v);
    }
    if save(shell, &cfg).is_ok() {
        println!("vexyon-seed: teclado sembrado del sistema: {kb}{}", var.map(|v| format!(" ({v})")).unwrap_or_default());
    }
}

/// NEW keybinds in an existing install: shell.json is never overwritten, so a
/// bind added to Vexyon later would never arrive. Each one of the list whose
/// id does not exist is added ONCE, and skipped when the user already has
/// that combination. The list is EXPLICIT on purpose: "every default that is
/// missing" would bring back what the user deleted.
fn late_keybinds(shell: &str, defaults: &str) -> Result<Vec<String>, String> {
    const LATE: [&str; 3] = ["vmmanager", "calculator", "recorder"];
    let mut cfg = read_json(shell).filter(Value::is_object).ok_or_else(|| format!("cannot read {shell}"))?;
    let defaults = read_json(defaults).ok_or_else(|| format!("cannot read {defaults}"))?;
    let combo = |k: &Value| {
        let mut m: Vec<String> =
            k.get("mods").and_then(Value::as_array).into_iter().flatten().filter_map(|x| Some(x.as_str()?.into())).collect();
        m.sort();
        (m, k.get("key").and_then(Value::as_str).unwrap_or("").to_string())
    };
    let at = |mods: &[&str], key: &str| (mods.iter().map(|s| s.to_string()).collect::<Vec<_>>(), key.to_string());
    if !cfg.get("state").is_some_and(Value::is_object) {
        cfg["state"] = json!({});
    }
    let mut done: Vec<Value> = dig(&cfg, &["state", "migrations"]).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut kbs: Vec<Value> = cfg.get("keybinds").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut said = Vec::new();

    // The recorder's default moved twice (Super+Shift+R -> Super+Shift+V in
    // 3.0, then Super+R). An existing bind moves only while it sits on an old
    // default and the new one is free, and only once: a later deliberate
    // choice is never undone.
    let mut changed = false;
    let shift = |k: &str| at(&["SHIFT", "SUPER"], k);
    for (id, from, to, mods, msg) in [
        ("recorder-super-shift-v", vec![shift("R")], shift("V"), json!(["SUPER", "SHIFT"]), "recorder moved from Super+Shift+R to Super+Shift+V"),
        ("recorder-super-r", vec![shift("V"), shift("R")], at(&["SUPER"], "R"), json!(["SUPER"]), "recorder moved to Super+R"),
    ] {
        if done.contains(&json!(id)) {
            continue;
        }
        let taken = kbs.iter().any(|k| combo(k) == to);
        let hit = kbs.iter_mut().find(|k| k.get("id") == Some(&json!("recorder")) && from.contains(&combo(k)));
        if let Some(k) = hit.filter(|_| !taken) {
            k["mods"] = mods;
            k["key"] = json!(to.1);
            said.push(msg.to_string());
        }
        done.push(json!(id));
        changed = true;
    }

    let mut added = Vec::new();
    for k in defaults.as_array().into_iter().flatten() {
        let id = k.get("id").and_then(Value::as_str).unwrap_or("");
        let wanted = k.get("category") == Some(&json!("Media")) || LATE.contains(&id);
        if !wanted || kbs.iter().any(|x| x.get("id") == k.get("id") || combo(x) == combo(k)) {
            continue;
        }
        added.push(id.to_string());
        kbs.push(k.clone());
    }
    if !added.is_empty() {
        said.insert(0, format!("seeded: {}", added.join(", ")));
        changed = true;
    }
    if changed {
        cfg["keybinds"] = json!(kbs);
        cfg["state"]["migrations"] = json!(done);
        save(shell, &cfg)?;
    }
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybinds_are_added_once_and_never_over_the_users() {
        let d = std::env::temp_dir().join(format!("vx-seed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = |n: &str| from_os(d.join(n).as_os_str());
        let def = json!([
            {"id": "play", "category": "Media", "mods": [], "key": "XF86AudioPlay"},
            {"id": "calculator", "mods": ["SUPER", "SHIFT"], "key": "C"},
            {"id": "vmmanager", "mods": ["SUPER"], "key": "V"},
            {"id": "other", "mods": ["SUPER"], "key": "Z"}]);
        std::fs::write(f("d"), def.to_string()).unwrap();
        let cfg = json!({"keybinds": [{"id": "mine", "mods": ["SHIFT", "SUPER"], "key": "C"},
                                      {"id": "recorder", "mods": ["SUPER", "SHIFT"], "key": "R"}]});
        std::fs::write(f("c"), cfg.to_string()).unwrap();
        late_keybinds(&f("c"), &f("d")).unwrap();
        let v = read_json(&f("c")).unwrap();
        let ids: Vec<_> = v["keybinds"].as_array().unwrap().iter().map(|k| k["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["mine", "recorder", "play", "vmmanager"]);
        assert_eq!((&v["keybinds"][1]["mods"], &v["keybinds"][1]["key"]), (&json!(["SUPER"]), &json!("R")));
        let before = std::fs::read(f("c")).unwrap();
        assert!(late_keybinds(&f("c"), &f("d")).unwrap().is_empty());
        assert_eq!(std::fs::read(f("c")).unwrap(), before);
        std::fs::remove_dir_all(d).unwrap();
    }
}
