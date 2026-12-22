//! vexyon-fm-helper — the Vexyon File Manager's on-demand helper.
//!
//! Every call does one job, prints one line of JSON and exits. Nothing stays
//! resident except what the Wayland clipboard itself requires (see clip-set).
//!
//!     clip-set copy|cut PATH...    put files on the system clipboard
//!     clip-get                     what the clipboard holds (files only)
//!     clip-done                    a cut was pasted: take it off the clipboard
//!
//!     [--lang en|es] places        standard folders + sidebar bookmarks
//!                                  (--lang goes before any command; default en)
//!     user-dirs-init en|es         create the user folders ONCE, in that language
//!     user-dirs-sync en|es [wallpapers|screenshots|recordings VALUE]...
//!                                  keep user-dirs.dirs and the shell's own
//!                                  folders in that language; renames or removes
//!                                  EMPTY default folders of the other language
//!     bm-add [--at N] PATH...      add sidebar bookmarks
//!     bm-remove PATH               remove a bookmark (the folder is never touched)
//!     bm-move PATH N               move a bookmark to position N
//!     bm-moved FROM TO             Vexyon renamed or moved FROM to TO
//!
//!     icons                        the folder icon customisations
//!     icon-set PATH ID GLYPH       a library symbol (ID "md:…", GLYPH hex)
//!     icon-image PATH IMAGE        a local .svg or .png
//!     icon-reset PATH              back to the default icon
//!     icon-moved FROM TO           Vexyon renamed or moved FROM to TO
//!     icon-adopt PATH...           folders renamed outside Vexyon (same inode)
//!
//! CLIPBOARD
//! `cut` cannot be told from `copy` in text/uri-list, so what Vexyon put
//! there is remembered in $XDG_RUNTIME_DIR/vexyon/fm-clipboard.json with the
//! PID of the wl-copy that serves it: alive = still ours. GNOME's and KDE's
//! own marks are understood too. wl-copy stays because on Wayland the
//! clipboard's owner has to serve it.
//!
//! USER FOLDERS
//! The sidebar's standard folders are found by their NAME in $HOME, in the
//! shell's language, not through user-dirs.dirs: on the owner's machine that
//! pointed Downloads at ~/Descargas while the folder on disk was ~/Downloads.
//! They are created ONCE per user, by `user-dirs-init`, in the language picked
//! in the welcome screen, and only when user-dirs.dirs does not exist yet.
//! `user-dirs-sync` then keeps them in the shell's language: see there.
//!
//! Bookmarks live in $XDG_CONFIG_HOME/gtk-3.0/bookmarks, the file GTK file
//! choosers, Nautilus, Thunar and Nemo already share. Lines Vexyon cannot
//! show (sftp://, smb://…) are kept untouched.
//!
//! FOLDER ICONS
//! $XDG_DATA_HOME/vexyon/folder-icons.json, keyed by path, with the folder's
//! device and inode so a folder renamed or moved outside Vexyon (same file
//! system) is found again. Nothing is written inside the folders. Local
//! images are copied, after sanitising, to $XDG_DATA_HOME/vexyon/folder-icons/;
//! only that copy is ever loaded.

use crate::dom::{qn, El};
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::process::Stdio;
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

type Res<T = ()> = Result<T, String>;

const URI_LIST: &str = "text/uri-list";
const GNOME: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";

fn out(v: Value) {
    let _ = put(&format!("{v}\n"));
}

fn e2s(e: std::io::Error) -> String {
    strerror(&e)
}

fn run_dir() -> String {
    format!("{}/vexyon", xdg("XDG_RUNTIME_DIR", format!("/tmp/vexyon-{}", uid())))
}

/// Serialises read-modify-write between helpers started by different windows
/// at the same moment.
fn lock() -> Res<Lock> {
    use std::os::unix::fs::DirBuilderExt;
    let d = run_dir();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p(&d)).map_err(e2s)?;
    Lock::take(&format!("{d}/fm-helper.lock"), 0o600).map_err(e2s)
}

// ---- file:// URIs --------------------------------------------------------------------

/// Bytes, not text: a file name does not have to be valid UTF-8.
pub fn path_to_uri(s: &str) -> String {
    let mut o = String::from("file://");
    for b in enc(s) {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn unquote(s: &str) -> String {
    let b = enc(s);
    let (mut o, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().filter(|h| h.iter().all(u8::is_ascii_hexdigit));
        match hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()) {
            Some(x) => {
                o.push(x);
                i += 3;
            }
            None => {
                o.push(b[i]);
                i += 1;
            }
        }
    }
    dec(&o)
}

/// Local path of a file:// URI, None for anything else.
fn uri_to_path(u: &str) -> Option<String> {
    let u = u.trim();
    if !u.get(..5)?.eq_ignore_ascii_case("file:") {
        return None;
    }
    let mut rest = &u[5..];
    if let Some(r) = rest.strip_prefix("//") {
        let slash = r.find('/')?;
        let host = &r[..slash];
        if !host.is_empty() && host != "localhost" && Some(host.to_string()) != read_trim("/proc/sys/kernel/hostname") {
            return None;
        }
        rest = &r[slash..];
    }
    if !rest.starts_with('/') {
        return None;
    }
    let rest = rest.split(['#', '?']).next().unwrap_or("");
    Some(normpath(&unquote(rest)))
}

/// RFC 2483: one URI per line, '#' lines are comments.
fn parse_uri_lines(text: &str) -> Vec<String> {
    text.split(['\r', '\n'])
        .map(|l| l.trim().trim_end_matches('\0').to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

// ---- clipboard ------------------------------------------------------------------------

fn wl(prog: &str, args: &[&str]) -> Option<String> {
    let (st, o, _) = capture(prog, args, 3)?;
    st.success().then(|| dec(&o))
}

fn read_type(t: &str) -> String {
    wl("wl-paste", &["--no-newline", "--type", t]).unwrap_or_default()
}

/// Is PID still a wl-copy? NixOS wraps it (".wl-copy-wrapped", same PID), so
/// the name is compared without that; " (deleted)" = upgraded underneath.
fn is_wlcopy(pid: i64) -> bool {
    let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else { return false };
    let exe = from_os(exe.as_os_str());
    let name = basename(exe.strip_suffix(" (deleted)").unwrap_or(&exe));
    name.trim_start_matches('.').replace("-wrapped", "") == "wl-copy"
}

fn mark_path() -> String {
    format!("{}/fm-clipboard.json", run_dir())
}

fn read_mark() -> Option<Value> {
    read_json(&mark_path()).filter(Value::is_object)
}

fn clip_set(mode: &str, paths: &[String]) -> Res {
    if !["copy", "cut"].contains(&mode) {
        return Err("mode must be copy or cut".into());
    }
    let mut clean: Vec<String> = Vec::new();
    for x in paths.iter().filter(|x| x.starts_with('/')) {
        let x = normpath(x);
        if !clean.contains(&x) {
            clean.push(x);
        }
    }
    if clean.is_empty() {
        return Err("nothing to copy".into());
    }
    if which("wl-copy").is_none() {
        return Err("wl-copy is not installed".into());
    }
    let uris: Vec<String> = clean.iter().map(|x| path_to_uri(x)).collect();
    let mut c = cmd("wl-copy", &["--foreground", "--type", URI_LIST]);
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid only; async-signal-safe between fork and exec.
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::setsid(); // it outlives this helper and the window
            Ok(())
        });
    }
    let mut ch = c.spawn().map_err(|e| format!("wl-copy: {}", strerror(&e)))?;
    if let Some(mut i) = ch.stdin.take() {
        i.write_all(format!("{}\r\n", uris.join("\r\n")).as_bytes()).map_err(|e| format!("wl-copy: {}", strerror(&e)))?;
    }
    // wl-copy reads everything, takes the selection and keeps serving it. If
    // it is still alive a moment later it owns the clipboard; if it died, it
    // could not (no Wayland display, no seat…).
    let end = Instant::now() + Duration::from_millis(250);
    let mut gone = None;
    while gone.is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
        gone = ch.try_wait().ok().flatten();
    }
    let mut pid = json!(ch.id());
    if let Some(st) = gone {
        // Fine only if it exited cleanly because a clipboard keeper
        // (wl-clip-persist and similar) took over our exact content.
        if !st.success() || parse_uri_lines(&read_type(URI_LIST)) != uris {
            return Err("the clipboard is not available".into());
        }
        pid = Value::Null;
    }
    {
        let _l = lock()?;
        let m = json!({"mode": mode, "pid": pid, "uris": uris}).to_string();
        write_atomic(&mark_path(), m.as_bytes(), 0o600).map_err(e2s)?;
    }
    out(json!({"mode": mode, "paths": clean, "source": "vexyon", "foreign": 0}));
    Ok(())
}

struct Clip {
    mode: String,
    paths: Vec<String>,
    source: &'static str,
    foreign: u32,
}

fn clip_read() -> Clip {
    let none = Clip { mode: String::new(), paths: vec![], source: "none", foreign: 0 };
    let types: Vec<String> = wl("wl-paste", &["--list-types"])
        .unwrap_or_default()
        .lines()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    let has = |t: &str| types.iter().any(|x| x == t);
    let (mut mode, mut uris, mut source) = (String::new(), Vec::new(), "none");
    if has(GNOME) {
        let mut l = parse_uri_lines(&read_type(GNOME));
        if l.first().is_some_and(|x| x == "copy" || x == "cut") {
            mode = l.remove(0);
            (uris, source) = (l, "gnome");
        }
    }
    if uris.is_empty() && has(URI_LIST) {
        uris = parse_uri_lines(&read_type(URI_LIST));
        if !uris.is_empty() {
            (mode, source) = ("copy".into(), "uri");
            if has(KDE_CUT) && read_type(KDE_CUT).trim() == "1" {
                (mode, source) = ("cut".into(), "kde");
            }
        }
    }
    if uris.is_empty() {
        // A file list that arrived as plain text (picked again from the
        // clipboard history): only when EVERY line is a file:// URI.
        if let Some(t) = ["text/plain;charset=utf-8", "text/plain"].into_iter().find(|t| has(t)) {
            let l = parse_uri_lines(&read_type(t));
            if !l.is_empty() && l.iter().all(|x| x.to_lowercase().starts_with("file://")) {
                (mode, uris, source) = ("copy".into(), l, "text");
            }
        }
    }
    if uris.is_empty() {
        return none;
    }
    if source == "uri" {
        if let Some(m) = read_mark().filter(|m| m.get("uris") == Some(&json!(uris))) {
            // Ours while the wl-copy that serves it is alive; with no PID (a
            // clipboard keeper took over) the same URI list has to do.
            let pid = m.get("pid").unwrap_or(&Value::Null);
            if pid.is_null() || pid.as_i64().is_some_and(is_wlcopy) {
                mode = dig_str(&m, &["mode"]).unwrap_or_else(|| "copy".into());
                source = "vexyon";
            }
        }
    }
    let (mut paths, mut foreign) = (Vec::new(), 0);
    for u in &uris {
        match uri_to_path(u) {
            None => foreign += 1,
            Some(x) if !paths.contains(&x) => paths.push(x),
            _ => {}
        }
    }
    if paths.is_empty() {
        mode.clear();
    }
    Clip { mode, paths, source, foreign }
}

/// After a cut was pasted the files are gone from where the clipboard points;
/// leave nothing a second paste would trip over. Only what is still exactly
/// that cut is cleared, never something copied since.
fn clip_done() -> Res {
    let c = clip_read();
    let mark = read_mark();
    {
        let _l = lock()?;
        let _ = std::fs::remove_file(p(&mark_path()));
    }
    if c.mode != "cut" {
        out(json!({"cleared": false}));
        return Ok(());
    }
    let pid = mark.as_ref().and_then(|m| m.get("pid")).and_then(Value::as_i64).filter(|x| is_wlcopy(*x));
    match pid {
        // SAFETY: a plain signal to a process just checked to be wl-copy.
        Some(x) if c.source == "vexyon" => unsafe {
            libc::kill(x as i32, libc::SIGTERM);
        },
        _ => {
            wl("wl-copy", &["--clear"]);
        }
    }
    out(json!({"cleared": true}));
    Ok(())
}

// ---- XDG user folders ----------------------------------------------------------------------

/// Spanish = xdg-user-dirs' own es translation, so a Spanish Vexyon and a
/// Spanish GNOME agree on ~/Descargas. Same set and order as xdg-user-dirs
/// 0.20's defaults.
const DIRS: &[(&str, &str, &str)] = &[
    ("DESKTOP", "Desktop", "Escritorio"),
    ("DOWNLOAD", "Downloads", "Descargas"),
    ("TEMPLATES", "Templates", "Plantillas"),
    ("PUBLICSHARE", "Public", "Público"),
    ("DOCUMENTS", "Documents", "Documentos"),
    ("MUSIC", "Music", "Música"),
    ("PICTURES", "Pictures", "Imágenes"),
    ("VIDEOS", "Videos", "Vídeos"),
    ("PROJECTS", "Projects", "Proyectos"),
];
/// Where the shell keeps its own files, inside those folders: the defaults of
/// behavior.wallpaperDir / behavior.screenshotDir / recording.dir.
const SHELL_DIRS: &[(&str, &str, &str, &str)] = &[
    ("wallpapers", "PICTURES", "Wallpapers", "Fondos de pantalla"),
    ("screenshots", "PICTURES", "Screenshots", "Capturas de pantalla"),
    ("recordings", "VIDEOS", "Recordings", "Grabaciones de pantalla"),
];
/// The sidebar's standard folders, in its order.
const SIDEBAR: &[&str] = &["DESKTOP", "DOCUMENTS", "DOWNLOAD", "PICTURES", "MUSIC", "VIDEOS"];

fn lang_of(s: &str) -> &'static str {
    if s == "es" { "es" } else { "en" }
}

fn dir_name(lang: &str, key: &str) -> &'static str {
    DIRS.iter().find(|d| d.0 == key).map_or("", |d| if lang == "es" { d.2 } else { d.1 })
}

/// Every name this language uses for a folder. Spanish accepts "Videos" too
/// (the Latin American spelling).
fn dir_names(lang: &str, key: &str) -> Vec<&'static str> {
    let mut v = vec![dir_name(lang, key)];
    if lang == "es" && key == "VIDEOS" {
        v.push("Videos");
    }
    v
}

/// The other language's names of a folder, minus any this one also uses
/// ("Videos" is English AND a Spanish spelling: never "the other's").
fn other_names(lang: &str, key: &str) -> Vec<&'static str> {
    let own = dir_names(lang, key);
    dir_names(if lang == "es" { "en" } else { "es" }, key).into_iter().filter(|n| !own.contains(n)).collect()
}

fn user_dirs_file() -> String {
    format!("{}/user-dirs.dirs", config_home())
}

/// `XDG_KEY_DIR="VALUE"` -> (KEY, VALUE without its shell escapes)
fn user_dir_line(l: &str) -> Option<(&str, String)> {
    let (k, v) = l.trim().split_once('=')?;
    let key = k.trim_end().strip_prefix("XDG_")?.strip_suffix("_DIR")?;
    let v = v.trim_start().strip_prefix('"')?.strip_suffix('"')?;
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let (mut o, mut esc) = (String::new(), false);
    for c in v.chars() {
        if c == '\\' && !esc {
            esc = true;
        } else {
            esc = false;
            o.push(c);
        }
    }
    Some((key, o))
}

/// user-dirs.dirs as absolute paths. A folder that points at $HOME is
/// "disabled" and not listed.
fn read_user_dirs() -> Vec<(String, String)> {
    let h = home();
    let text = read_text(&user_dirs_file()).unwrap_or_default();
    let mut m: Vec<(String, String)> = Vec::new();
    for (k, v) in text.lines().filter_map(user_dir_line) {
        let v = match v.strip_prefix("$HOME") {
            Some(r) => format!("{h}{r}"),
            None if v.starts_with('/') => v,
            None => continue, // the spec allows nothing else
        };
        let v = normpath(&v);
        m.retain(|x| x.0 != k);
        if v != normpath(&h) {
            m.push((k.to_string(), v));
        }
    }
    m
}

fn write_locale(lang: &str) -> Res {
    // what xdg-user-dirs-gtk compares against before offering to rename
    let l = if lang == "es" { "es_ES\n" } else { "en_US\n" };
    write_atomic(&format!("{}/user-dirs.locale", config_home()), l.as_bytes(), 0o644).map_err(e2s)
}

/// xdg-user-dirs-update (run at login by Arch's xdg-user-dirs package and by
/// desktops' autostart) creates every missing folder in the SYSTEM's language:
/// a Spanish locale under an English shell gives ~/Documentos. Off for this
/// user, unless they wrote a user-dirs.conf.
pub fn ensure_user_dirs_conf() -> std::io::Result<()> {
    let f = format!("{}/user-dirs.conf", config_home());
    if exists(&f) {
        return Ok(());
    }
    write_atomic(
        &f,
        b"# Vexyon: the shell keeps the user folders in its language; do not let\n\
          # xdg-user-dirs-update create or rename them at login.\nenabled=False\n",
        0o644,
    )
}

fn user_dirs_init(lang: &str) -> Res {
    let lang = lang_of(lang);
    let h = home();
    let mk = |rel: &str| std::fs::create_dir_all(p(&join(&h, rel))).is_ok();
    let (mut created, mut shell) = (Vec::new(), Map::new());
    if !exists(&user_dirs_file()) {
        let mut t = format!("# Written by Vexyon (shell language: {lang}): the default folders stay in the shell's\n# language. A path you choose is never touched.\n\n");
        for (key, ..) in DIRS {
            let n = dir_name(lang, key);
            if mk(n) {
                created.push(join(&h, n));
            }
            t += &format!("XDG_{key}_DIR=\"$HOME/{n}\"\n");
        }
        write_atomic(&user_dirs_file(), t.as_bytes(), 0o644).map_err(e2s)?;
        write_locale(lang)?;
        for (id, parent, en, es) in SHELL_DIRS {
            let rel = format!("{}/{}", dir_name(lang, parent), if lang == "es" { es } else { en });
            if mk(&rel) {
                shell.insert(id.to_string(), json!(format!("~/{rel}")));
            }
        }
    }
    ensure_user_dirs_conf().map_err(e2s)?;
    out(json!({"lang": lang, "created": created, "shellDirs": shell}));
    Ok(())
}

/// A real folder, not a link, not a mount point, that no bookmark names.
fn ours_to_move(path: &str, keep: &[String]) -> bool {
    let dev = |s: &str| std::fs::symlink_metadata(p(s)).map(|m| m.dev()).ok();
    is_dir(path) && !is_link(path) && dev(path) == dev(dirname(path)) && !keep.contains(&normpath(path))
}

/// Remove it if it is EMPTY: rmdir refuses anything else, hidden files too.
fn drop_if_empty(path: &str, keep: &[String]) -> bool {
    ours_to_move(path, keep) && std::fs::remove_dir(p(path)).is_ok()
}

/// Rename an EMPTY folder that only had the wrong name.
fn rename_if_empty(path: &str, target: &str, keep: &[String]) -> bool {
    let empty = std::fs::read_dir(p(path)).is_ok_and(|mut d| d.next().is_none());
    ours_to_move(path, keep) && empty && !lexists(target) && std::fs::rename(p(path), p(target)).is_ok()
}

/// Vexyon's wallpapers (vexyon-<theme>.jpg) are not the user's files: when
/// they are all the folder holds they move with it, instead of keeping a
/// ~/Pictures alive under a Spanish shell.
fn move_own_wallpapers(old: &str, new: &str) {
    let names = listdir(old);
    let ours = |n: &String| n.starts_with("vexyon-") && n.ends_with(".jpg") && is_file(&join(old, n));
    if names.is_empty() || !names.iter().all(ours) || std::fs::create_dir_all(p(new)).is_err() {
        return;
    }
    for n in names {
        let to = join(new, &n);
        if !lexists(&to) {
            let _ = std::fs::rename(p(&join(old, &n)), p(&to));
        }
    }
}

/// user-dirs.dirs, and the shell's own folders, follow the shell's language.
///
/// Apps read user-dirs.dirs to know where Documents or Downloads are, and the
/// ones that save there (browsers; Wine, Proton and Steam make all of them at
/// once) create the folder. An entry left at "$HOME/Documentos" under an
/// English shell is what kept bringing ~/Documentos, ~/Descargas… back.
///
/// For every entry that names the OTHER language's default folder:
///   * this language's folder exists, or the other one is missing -> point at
///     this language's name;
///   * the other folder is EMPTY    -> renamed to this language's name;
///   * the other folder holds files -> left as it is: the user's files.
///
/// Then any EMPTY folder with the other language's name that no entry points
/// at is renamed too, or removed when this language's one exists. Folders with
/// anything inside, links, mount points, bookmarked folders and paths the user
/// chose are never touched. Nothing is created.
///
/// `vals`: the current wallpaper / screenshot / recording folders. One still
/// at the other language's default moves to this one's when its folder is
/// missing or empty.
fn user_dirs_sync(lang: &str, vals: &[(&str, &str)]) -> Res {
    let lang = lang_of(lang);
    ensure_user_dirs_conf().map_err(e2s)?;
    let h = normpath(&home());
    let keep: Vec<String> = bookmarks(&bookmark_lines()).into_iter().map(|b| b.path).collect();
    let (mut changed, mut renamed, mut removed) = (Vec::new(), Vec::new(), Vec::new());
    let mut shell = Map::new();

    // the shell's own folders first: emptying them may empty their parent
    for (id, val) in vals {
        let Some((_, parent, en, es)) = SHELL_DIRS.iter().find(|d| d.0 == *id) else { continue };
        let val = val.trim_end_matches('/');
        let (own, other) = if lang == "es" { (es, en) } else { (en, es) };
        let Some((up, sub)) = val.strip_prefix("~/").and_then(|v| v.split_once('/')) else { continue };
        // "~/Pictures/Wallpapers" under Spanish: ours to change only when it
        // is exactly a default of the other language
        let other_lang = if lang == "es" { "en" } else { "es" };
        if sub != *other || !dir_names(other_lang, parent).contains(&up) {
            continue;
        }
        // keep the parent when it already has a name of this language
        let up2 = if dir_names(lang, parent).contains(&up) { up } else { dir_name(lang, parent) };
        let old = join(&h, &val[2..]);
        if is_dir(&old) {
            if *id == "wallpapers" && !keep.contains(&old) {
                move_own_wallpapers(&old, &join(&h, &format!("{up2}/{own}")));
            }
            if !drop_if_empty(&old, &keep) {
                continue; // it holds files: theirs
            }
            removed.push(val[2..].to_string());
        }
        shell.insert(id.to_string(), json!(format!("~/{up2}/{own}")));
    }

    let mut pointed: BTreeSet<String> = BTreeSet::new();
    if let Some(text) = read_text(&user_dirs_file()) {
        let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        for l in &mut lines {
            let Some((key, val)) = user_dir_line(l).map(|(k, v)| (k.to_string(), v)) else { continue };
            let want = dir_name(lang, &key);
            let Some(name) = val.strip_prefix("$HOME/").map(|n| n.trim_end_matches('/')).filter(|n| !n.is_empty()) else {
                continue;
            };
            if want.is_empty() {
                continue;
            }
            if !other_names(lang, &key).contains(&name) {
                pointed.insert(name.to_string()); // this language's, or theirs
                continue;
            }
            let (cur, tgt) = (join(&h, name), join(&h, want));
            if is_dir(&cur) && !is_dir(&tgt) {
                if !rename_if_empty(&cur, &tgt, &keep) {
                    pointed.insert(name.to_string()); // it holds files: theirs
                    continue;
                }
                renamed.push(json!([name, want]));
            }
            pointed.insert(want.to_string());
            *l = format!("XDG_{key}_DIR=\"$HOME/{want}\"");
            changed.push(key);
        }
        if !changed.is_empty() {
            for l in &mut lines {
                if l.starts_with("# Vexyon never rewrites it") || l.starts_with("# Vexyon only repoints a default") {
                    *l = "# Vexyon keeps the default folders in the shell's language.".into();
                }
            }
            write_atomic(&user_dirs_file(), &enc(&lines.join("\n")), 0o644).map_err(e2s)?;
            write_locale(lang)?;
        }
    }
    for (key, ..) in DIRS {
        let want = dir_name(lang, key);
        for name in other_names(lang, key) {
            if pointed.contains(name) {
                continue;
            }
            let (cur, tgt) = (join(&h, name), join(&h, want));
            if pointed.contains(want) && rename_if_empty(&cur, &tgt, &keep) {
                renamed.push(json!([name, want]));
            } else if drop_if_empty(&cur, &keep) {
                removed.push(name.to_string());
            }
        }
    }
    out(json!({"changed": changed, "renamed": renamed, "removed": removed, "shellDirs": shell}));
    Ok(())
}

// ---- bookmarks (GTK format: "URI[ label]" per line) -------------------------------------------

struct Bm {
    line: usize,
    path: String,
    label: String,
}

fn bookmarks_file() -> String {
    format!("{}/gtk-3.0/bookmarks", config_home())
}

fn bookmark_lines() -> Vec<String> {
    let t = read_text(&bookmarks_file()).unwrap_or_default();
    t.split('\n').filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
}

fn split_bm(l: &str) -> (&str, &str) {
    let (u, lab) = l.trim().split_once(' ').unwrap_or((l.trim(), ""));
    (u, lab.trim())
}

fn bm_path(l: &str) -> Option<String> {
    uri_to_path(split_bm(l).0)
}

/// The local folders among the lines.
fn bookmarks(lines: &[String]) -> Vec<Bm> {
    let one = |(line, l): (usize, &String)| Some(Bm { line, path: bm_path(l)?, label: split_bm(l).1.to_string() });
    lines.iter().enumerate().filter_map(one).collect()
}

fn write_bookmarks(lines: &[String]) -> Res {
    let t: String = lines.iter().map(|l| format!("{l}\n")).collect();
    write_atomic(&bookmarks_file(), &enc(&t), 0o644).map_err(e2s)
}

/// (key, path, name) of the standard folders of the shell's language that
/// exist in $HOME, by name (in Unicode NFC, so a "Música" copied from macOS
/// as NFD still counts).
fn std_dirs(lang: &str) -> Vec<(&'static str, String, String)> {
    let h = normpath(&home());
    let mut names = listdir(&h);
    names.sort();
    let mut by: BTreeMap<String, &String> = BTreeMap::new();
    for n in &names {
        by.entry(n.nfc().collect()).or_insert(n);
    }
    SIDEBAR
        .iter()
        .filter_map(|key| {
            dir_names(lang, key).into_iter().find_map(|w| {
                let real = *by.get(w)?;
                let path = join(&h, real);
                is_dir(&path).then(|| (*key, path, real.clone()))
            })
        })
        .collect()
}

fn builtin(lang: &str) -> Vec<String> {
    let mut v = vec![normpath(&home())];
    v.extend(std_dirs(lang).into_iter().map(|d| d.1));
    v
}

/// The bookmarks the sidebar shows: each once, built-in folders never.
fn shown(lines: &[String], lang: &str) -> Vec<Bm> {
    let mut seen = builtin(lang);
    let mut v = Vec::new();
    for b in bookmarks(lines) {
        if !seen.contains(&b.path) {
            seen.push(b.path.clone());
            v.push(b);
        }
    }
    v
}

fn places(lang: &str, extra: Value) {
    let dirs: Map<String, Value> =
        read_user_dirs().into_iter().map(|(k, x)| (k, json!({"path": x, "exists": is_dir(&x)}))).collect();
    let bms: Vec<Value> = shown(&bookmark_lines(), lang)
        .into_iter()
        .map(|b| {
            let name = if basename(&b.path).is_empty() { &b.path } else { basename(&b.path) };
            let label = if b.label.is_empty() { name } else { &b.label };
            json!({"path": b.path, "label": label, "custom": !b.label.is_empty(), "exists": is_dir(&b.path)})
        })
        .collect();
    let std: Vec<Value> =
        std_dirs(lang).into_iter().map(|(k, x, n)| json!({"key": k, "path": x, "name": n})).collect();
    let mut r = json!({"home": normpath(&home()), "lang": lang, "std": std, "dirs": dirs, "bookmarks": bms});
    merge(&mut r, extra);
    out(r);
}

fn merge(a: &mut Value, b: Value) {
    if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
        a.extend(b);
    }
}

/// Position N among the bookmarks the sidebar shows -> index in `lines`.
fn line_at(lines: &[String], lang: &str, n: i64) -> usize {
    let s = shown(lines, lang);
    match usize::try_from(n).ok().and_then(|n| s.get(n)) {
        Some(b) => b.line,
        None => s.last().map_or(lines.len(), |b| b.line + 1),
    }
}

fn bm_add(lang: &str, mut args: &[String]) -> Res {
    let mut at = -1;
    if args.len() >= 2 && args[0] == "--at" {
        at = args[1].parse().map_err(|_| "bad position")?;
        args = &args[2..];
    }
    let (mut new, mut rejected): (Vec<String>, Vec<Value>) = (Vec::new(), Vec::new());
    {
        let _l = lock()?;
        let built = builtin(lang);
        let mut lines = bookmark_lines();
        let have: Vec<String> = bookmarks(&lines).into_iter().map(|b| b.path).collect();
        for raw in args {
            let x = normpath(raw);
            let why = if !raw.starts_with('/') {
                "invalid"
            } else if !is_dir(&x) {
                "notdir"
            } else if built.contains(&x) {
                "builtin"
            } else if have.contains(&x) || new.contains(&x) {
                "duplicate"
            } else {
                new.push(x);
                continue;
            };
            rejected.push(json!({"path": if why == "invalid" { raw } else { &x }, "why": why}));
        }
        if !new.is_empty() {
            let pos = line_at(&lines, lang, at);
            lines.splice(pos..pos, new.iter().map(|x| path_to_uri(x)));
            write_bookmarks(&lines)?;
        }
    }
    places(lang, json!({"added": new, "rejected": rejected}));
    Ok(())
}

fn bm_remove(lang: &str, path: &str) -> Res {
    let path = normpath(path);
    let removed = {
        let _l = lock()?;
        let mut lines = bookmark_lines();
        let n = lines.len();
        lines.retain(|l| bm_path(l).as_deref() != Some(&path));
        if lines.len() != n {
            write_bookmarks(&lines)?;
        }
        lines.len() != n
    };
    places(lang, json!({"removed": removed}));
    Ok(())
}

/// `path` with `src` replaced by `dst` when it is src or inside it.
fn rebase(path: &str, src: &str, dst: &str) -> Option<String> {
    let r = path.strip_prefix(src)?;
    (r.is_empty() || r.starts_with('/')).then(|| format!("{dst}{r}"))
}

/// Vexyon renamed or moved SRC to DST: its bookmarks (and those of folders
/// inside it) point at the new place, same position, same label.
fn bm_moved(lang: &str, src: &str, dst: &str) -> Res {
    let (src, dst) = (normpath(src), normpath(dst));
    let mut changed = false;
    if is_dir(&dst) && !exists(&src) {
        let _l = lock()?;
        let mut lines = bookmark_lines();
        for l in &mut lines {
            let Some(new) = bm_path(l).and_then(|x| rebase(&x, &src, &dst)) else { continue };
            let label = split_bm(l).1;
            *l = if label.is_empty() { path_to_uri(&new) } else { format!("{} {label}", path_to_uri(&new)) };
            changed = true;
        }
        if changed {
            write_bookmarks(&lines)?;
        }
    }
    places(lang, json!({"changed": changed}));
    Ok(())
}

fn bm_move(lang: &str, path: &str, n: &str) -> Res {
    let n = n.parse().map_err(|_| "bad position")?;
    let path = normpath(path);
    {
        let _l = lock()?;
        let lines = bookmark_lines();
        let is_it = |l: &String| bm_path(l).as_deref() == Some(&path);
        if let Some(mine) = lines.iter().find(|l| is_it(l)) {
            let mut rest: Vec<String> = lines.iter().filter(|l| !is_it(l)).cloned().collect();
            let pos = line_at(&rest, lang, n);
            rest.insert(pos, mine.clone());
            if rest != lines {
                write_bookmarks(&rest)?;
            }
        }
    }
    places(lang, json!({}));
    Ok(())
}

// ---- folder icons -------------------------------------------------------------------------------

type Icons = BTreeMap<String, Value>;

fn icon_dir() -> String {
    format!("{}/vexyon/folder-icons", data_home())
}

fn icon_db() -> String {
    format!("{}/vexyon/folder-icons.json", data_home())
}

fn load_icons() -> Icons {
    // through dec: a path in it may not be UTF-8
    let v: Option<Value> = read_text(&icon_db()).and_then(|t| serde_json::from_str(&t).ok());
    v.and_then(|v| v.get("folders").and_then(Value::as_object).cloned())
        .map(|m| m.into_iter().collect())
        .unwrap_or_default()
}

/// "<20 hex>.svg" or ".png": the name of a stored image
fn image_name(n: &str) -> bool {
    n.split_once('.').is_some_and(|(h, e)| {
        h.len() == 20 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) && ["svg", "png"].contains(&e)
    })
}

fn save_icons(f: &Icons) -> Res {
    let used: Vec<&str> = f.values().filter_map(|r| r.get("icon")?.as_str()?.strip_prefix("img:")).collect();
    for n in listdir(&icon_dir()) {
        if image_name(&n) && !used.contains(&n.as_str()) {
            let _ = std::fs::remove_file(p(&join(&icon_dir(), &n)));
        }
    }
    let t = serde_json::to_string_pretty(&json!({"version": 1, "folders": f})).unwrap_or_default();
    write_atomic(&icon_db(), &enc(&t), 0o644).map_err(e2s)
}

fn identity(path: &str) -> Option<(u64, u64)> {
    std::fs::metadata(p(path)).ok().map(|m| (m.dev(), m.ino()))
}

fn icons_out(f: &Icons, extra: Value) {
    let mut r = json!({"folders": f, "imageDir": icon_dir()});
    merge(&mut r, extra);
    out(r);
}

fn set_record(path: &str, icon: &str, glyph: &str) -> Res {
    let path = normpath(path);
    let id = identity(&path).filter(|_| path.starts_with('/') && is_dir(&path)).ok_or("not a folder")?;
    let _l = lock()?;
    let mut f = load_icons();
    f.insert(path, json!({"icon": icon, "glyph": glyph, "dev": id.0, "ino": id.1}));
    save_icons(&f)?;
    icons_out(&f, json!({}));
    Ok(())
}

fn icon_set(path: &str, icon: &str, glyph: &str) -> Res {
    let id = icon.strip_prefix("md:").unwrap_or("");
    let id_ok = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    // Nerd Font private-use ranges only (Font Awesome / Linux logos / MDI)
    let cp = (4..=5).contains(&glyph.len()).then(|| u32::from_str_radix(glyph, 16).ok()).flatten().unwrap_or(0);
    if !id_ok || !((0xE000..=0xF8FF).contains(&cp) || (0xF0001..=0xF1AF0).contains(&cp)) {
        return Err("unknown icon".into());
    }
    set_record(path, icon, glyph)
}

fn icon_reset(path: &str) -> Res {
    let _l = lock()?;
    let mut f = load_icons();
    if f.remove(&normpath(path)).is_some() {
        save_icons(&f)?;
    }
    icons_out(&f, json!({}));
    Ok(())
}

/// Move the record of `src`, and of everything customised inside it, to `dst`.
fn rekey(f: &mut Icons, src: &str, dst: &str) -> bool {
    let hit: Vec<(String, String)> = f.keys().filter_map(|k| Some((k.clone(), rebase(k, src, dst)?))).collect();
    for (old, new) in &hit {
        if let Some(mut r) = f.remove(old) {
            if let Some((d, i)) = identity(new) {
                r["dev"] = json!(d);
                r["ino"] = json!(i);
            }
            f.insert(new.clone(), r);
        }
    }
    !hit.is_empty()
}

fn icon_moved(src: &str, dst: &str) -> Res {
    let (src, dst) = (normpath(src), normpath(dst));
    let _l = lock()?;
    let mut f = load_icons();
    let changed = is_dir(&dst) && !exists(&src) && rekey(&mut f, &src, &dst);
    if changed {
        save_icons(&f)?;
    }
    icons_out(&f, json!({"changed": changed}));
    Ok(())
}

/// A folder in a listing has the device+inode of a stored one whose path no
/// longer leads to it: another program renamed or moved it. Follow it.
fn icon_adopt(paths: &[String]) -> Res {
    let _l = lock()?;
    let mut f = load_icons();
    let mut changed = false;
    for x in paths {
        let x = normpath(x);
        let Some(id) = identity(&x).filter(|_| !f.contains_key(&x)) else { continue };
        let old = f
            .iter()
            .find(|(k, r)| {
                let n = |a: &str| r.get(a).and_then(Value::as_u64);
                // still there = a bind mount or the like, not a move
                (n("dev"), n("ino")) == (Some(id.0), Some(id.1)) && identity(k) != Some(id)
            })
            .map(|(k, _)| k.clone());
        if let Some(old) = old {
            changed |= rekey(&mut f, &old, &x);
        }
    }
    if changed {
        save_icons(&f)?;
    }
    icons_out(&f, json!({"changed": changed}));
    Ok(())
}

// ---- local images: untrusted input -----------------------------------------------------------------

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const MAX_SVG: usize = 1 << 20;
const MAX_PNG: usize = 4 << 20;

const SVG_ELEMENTS: &[&str] = &[
    "svg", "g", "defs", "symbol", "use", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
    "linearGradient", "radialGradient", "stop", "clipPath", "mask", "text", "tspan",
];
const SVG_ATTRS: &[&str] = &[
    "id", "d", "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "fx", "fy", "width", "height",
    "viewBox", "preserveAspectRatio", "points", "transform", "fill", "fill-opacity", "fill-rule", "stroke",
    "stroke-width", "stroke-opacity", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray",
    "stroke-dashoffset", "opacity", "clip-path", "clip-rule", "mask", "offset", "stop-color", "stop-opacity",
    "gradientUnits", "gradientTransform", "spreadMethod", "clipPathUnits", "maskUnits", "maskContentUnits",
    "font-family", "font-size", "font-weight", "font-style", "text-anchor", "dominant-baseline", "visibility",
    "display", "color", "version", "style",
];

/// "#id": something in the same document
fn local_ref(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)))
}

fn clean_value(name: &str, v: &str) -> bool {
    if ["fill", "stroke", "clip-path", "mask"].contains(&name) {
        let inner = v.trim().strip_prefix("url(").and_then(|x| x.strip_suffix(')')).map(str::trim);
        if inner.is_some_and(|i| local_ref(i.trim_matches(['\'', '"']))) {
            return true;
        }
    }
    // without spaces, so "url (" and "expression\n(" do not slip through
    let low: String = v.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    !["javascript:", "data:", "expression(", "@import", "url("].iter().any(|b| low.contains(b))
}

fn clean_style(s: &str) -> String {
    s.split(';')
        .filter_map(|d| d.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim()))
        .filter(|(k, v)| k != "style" && SVG_ATTRS.contains(&k.as_str()) && clean_value(k, v))
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// A new element with only allowed attributes and children. Anything else is
/// dropped with its whole subtree: script, style, foreignObject, image, a,
/// animate, unknown namespaces…
fn clean_element(src: &El) -> El {
    let mut e = El::new(src.name.clone());
    let texty = ["text", "tspan"].contains(&src.name.local.as_str());
    for (k, v) in &src.attrs {
        if k.local == "href" && (k.ns.is_empty() || k.ns == XLINK_NS) {
            if local_ref(v) {
                e.set_name(qn(XLINK_NS, "href"), v);
            }
        } else if k.ns.is_empty() && SVG_ATTRS.contains(&k.local.as_str()) {
            if k.local == "style" {
                let s = clean_style(v);
                if !s.is_empty() {
                    e.set("style", &s);
                }
            } else if clean_value(&k.local, v) {
                e.set(&k.local, v);
            }
        }
    }
    if texty {
        e.text = src.text.clone();
    }
    for c in src.kids.iter().filter(|c| c.name.ns == SVG_NS && SVG_ELEMENTS.contains(&c.name.local.as_str())) {
        let mut n = clean_element(c);
        if texty {
            n.tail = c.tail.clone();
        }
        e.push(n);
    }
    e
}

fn sanitize_svg(raw: &[u8]) -> Res<Vec<u8>> {
    if raw.len() > MAX_SVG {
        return Err("the SVG is larger than 1 MiB".into());
    }
    let text = std::str::from_utf8(raw).map_err(|_| "not a valid SVG file")?;
    let low = text.to_ascii_lowercase();
    // No DTD at all: no entities, no external references, no entity bombs.
    if low.contains("<!doctype") || low.contains("<!entity") {
        return Err("the SVG declares a DTD or entities".into());
    }
    let root = El::parse(text, false).map_err(|_| "not a valid SVG file")?;
    if root.name != qn(SVG_NS, "svg") {
        return Err("not an SVG image".into());
    }
    let mut c = clean_element(&root);
    if c.at("viewBox").is_empty() {
        let n = |k: &str| {
            let v = c.at(k).trim_start();
            let end = v.find(|ch: char| !ch.is_ascii_digit() && ch != '.').unwrap_or(v.len());
            v[..end].to_string()
        };
        let (w, h) = (n("width"), n("height"));
        if !w.is_empty() && !h.is_empty() {
            c.set("viewBox", &format!("0 0 {w} {h}"));
        }
    }
    Ok(c.write(&[(SVG_NS, ""), (XLINK_NS, "xlink")]).into_bytes())
}

fn check_png(raw: &[u8]) -> Res {
    if raw.len() > MAX_PNG {
        return Err("the PNG is larger than 4 MiB".into());
    }
    if raw.get(12..16) != Some(b"IHDR") || raw.len() < 24 {
        return Err("not a valid PNG file".into());
    }
    let n = |i: usize| u32::from_be_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
    if !(1..=4096).contains(&n(16)) || !(1..=4096).contains(&n(20)) {
        return Err("the PNG is larger than 4096×4096".into());
    }
    Ok(())
}

fn icon_image(path: &str, image: &str) -> Res {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut raw = Vec::new();
    std::fs::File::open(p(image)).and_then(|f| f.take(MAX_PNG as u64 + 1).read_to_end(&mut raw)).map_err(e2s)?;
    let first = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw).iter().find(|b| !b.is_ascii_whitespace());
    let (data, ext) = if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
        check_png(&raw)?;
        (raw, "png")
    } else if first == Some(&b'<') {
        (sanitize_svg(&raw)?, "svg")
    } else {
        return Err("not an SVG or PNG image".into());
    };
    let hash: String = Sha256::digest(&data).iter().take(10).map(|b| format!("{b:02x}")).collect();
    let name = format!("{hash}.{ext}");
    let target = join(&icon_dir(), &name);
    if !exists(&target) {
        write_atomic(&target, &data, 0o644).map_err(e2s)?;
    }
    set_record(path, &format!("img:{name}"), "")
}

// ----------------------------------------------------------------------------------------------------

fn run(mut a: &[String]) -> Res<i32> {
    let mut lang = "en";
    if a.len() >= 2 && a[0] == "--lang" {
        lang = lang_of(&a[1]);
        a = &a[2..];
    }
    let s: Vec<&str> = a.iter().map(String::as_str).collect();
    match s.as_slice() {
        ["clip-set", mode, _, ..] => clip_set(mode, &a[2..])?,
        ["clip-get", ..] => {
            let c = clip_read();
            out(json!({"mode": c.mode, "paths": c.paths, "source": c.source, "foreign": c.foreign}));
        }
        ["clip-done", ..] => clip_done()?,
        ["places", ..] => places(lang, json!({})),
        ["user-dirs-init", l] => user_dirs_init(l)?,
        ["user-dirs-sync", l, rest @ ..] if rest.len() % 2 == 0 => {
            user_dirs_sync(l, &rest.chunks(2).map(|c| (c[0], c[1])).collect::<Vec<_>>())?
        }
        ["bm-add", _, ..] => bm_add(lang, &a[1..])?,
        ["bm-remove", x] => bm_remove(lang, x)?,
        ["bm-moved", x, y] => bm_moved(lang, x, y)?,
        ["bm-move", x, n] => bm_move(lang, x, n)?,
        ["icons", ..] => icons_out(&load_icons(), json!({})),
        ["icon-set", x, id, g] => icon_set(x, id, &g.to_lowercase())?,
        ["icon-image", x, img] => icon_image(x, img)?,
        ["icon-reset", x] => icon_reset(x)?,
        ["icon-moved", x, y] => icon_moved(x, y)?,
        ["icon-adopt", _, ..] => icon_adopt(&a[1..])?,
        _ => {
            out(json!({"error": "usage: see the header of rust/src/fm_helper.rs"}));
            return Ok(2);
        }
    }
    Ok(0)
}

pub fn main(args: Vec<String>) -> i32 {
    run(&args).unwrap_or_else(|e| {
        out(json!({"error": e}));
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris() {
        assert_eq!(path_to_uri("/a b/ñ"), "file:///a%20b/%C3%B1");
        assert_eq!(uri_to_path("file:///a%20b/%C3%B1?x#y").unwrap(), "/a b/ñ");
        assert_eq!(uri_to_path("FILE://localhost/x/../y").unwrap(), "/y");
        assert_eq!(uri_to_path("sftp://h/x"), None);
        assert_eq!(uri_to_path("file://elsewhere.example/x"), None);
        let odd = dec(b"/caf\xe9");
        assert_eq!(uri_to_path(&path_to_uri(&odd)).unwrap(), odd);
    }

    #[test]
    fn svg_keeps_drawing_and_nothing_else() {
        let s = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24px" height="24" onload="x()">
<script>alert(1)</script><image href="http://x/"/><style>*{}</style>
<path d="M0 0" fill="url(#g)" stroke="url(http://x)" style="fill:red;background:url(x);opacity:.5"/>
<use href="#a"/><use href="http://x/#a"/><g fill="u&#x52;l (http://x)"/></svg>"##;
        let t = String::from_utf8(sanitize_svg(s).unwrap()).unwrap();
        for bad in ["script", "alert", "image", "onload", "http://x", "background", "<style"] {
            assert!(!t.contains(bad), "{bad} in {t}");
        }
        assert!(t.contains("viewBox=\"0 0 24 24\"") && t.contains("fill=\"url(#g)\""));
        assert!(t.contains("style=\"fill:red;opacity:.5\"") && t.contains("xlink:href=\"#a\""));
        assert!(sanitize_svg(b"<!DOCTYPE svg><svg/>").is_err());
        assert!(sanitize_svg(b"<html/>").is_err());
    }

    #[test]
    fn videos_is_nobody_elses_folder() {
        assert!(other_names("en", "VIDEOS") == ["Vídeos"]);
        assert!(other_names("es", "VIDEOS").is_empty());
    }

    #[test]
    fn user_dir_lines() {
        assert_eq!(user_dir_line(" XDG_MUSIC_DIR = \"$HOME/M\\$x\" "), Some(("MUSIC", "$HOME/M$x".into())));
        assert_eq!(user_dir_line("# XDG_MUSIC_DIR=\"x\""), None);
    }
}
