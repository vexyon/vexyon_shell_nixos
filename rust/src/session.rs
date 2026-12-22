//! Small programs around the session: vexyon-session, vexyon-open-browser,
//! vexyon-screenshot.

use crate::util::*;

/// vexyon-session start|stop — ties the Vexyon session to systemd's
/// graphical-session.target.
///
/// Hyprland exports its environment to systemd and D-Bus but does not start
/// graphical-session.target, and nothing else in a greetd → vexyon-start →
/// Hyprland session does. Since xdg-desktop-portal 1.21 the portal's unit is
/// Requisite= on it, so without it every portal request (file choosers,
/// screen sharing, the dark-mode setting) fails. vexyon-session.target
/// (install.sh / the NixOS module) BindsTo= it, as sway-session.target does.
///   start  run by the shell once it is up (shell.qml): the compositor's
///          environment is in systemd by then. Nothing is started when a
///          session manager (uwsm…) already did it.
///   stop   at logout and before a GPU restart (vexyon-start runs the same
///          lines). It stops graphical-session.target itself, and only when
///          this session started it: StopWhenUnneeded alone would keep it up
///          as long as the portal runs, bound to a dead display.
pub fn session_main(a: Vec<String>) -> i32 {
    const VARS: [&str; 6] = [
        "WAYLAND_DISPLAY", "DISPLAY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "XDG_SESSION_DESKTOP",
        "HYPRLAND_INSTANCE_SIGNATURE",
    ];
    let active = |t: &str| quiet_ok("systemctl", &["--user", "is-active", "--quiet", t]);
    match a.first().map(String::as_str) {
        Some("start") => {
            let have: Vec<&str> = VARS.iter().copied().filter(|v| env(v).is_some()).collect();
            if !have.is_empty() {
                let mut c = vec!["--user", "import-environment"];
                c.extend(&have);
                quiet("systemctl", &c);
                quiet("dbus-update-activation-environment", &have);
            }
            if active("graphical-session.target") {
                return 0;
            }
            !quiet_ok("systemctl", &["--user", "start", "--no-block", "vexyon-session.target"]) as i32
        }
        Some("stop") => {
            if active("vexyon-session.target") {
                quiet("systemctl", &["--user", "stop", "--no-block", "graphical-session.target", "vexyon-session.target"]);
            }
            0
        }
        _ => {
            eprintln!("usage: vexyon-session start|stop");
            2
        }
    }
}

/// vexyon-open-browser — behavior.defaultBrowser, or the first one installed.
pub fn open_browser_main(_: Vec<String>) -> i32 {
    let pref = read_json(&shell_json()).and_then(|c| dig_str(&c, &["behavior", "defaultBrowser"])).unwrap_or_default();
    let known = [
        "brave", "brave-browser", "google-chrome-stable", "google-chrome", "chromium", "zen-browser", "zen",
        "firefox-developer-edition", "firefox",
    ];
    let first = Some(pref.as_str()).filter(|x| !x.is_empty() && *x != "auto");
    if let Some(b) = first.into_iter().chain(known).find_map(which) {
        return exec(&b, &[]);
    }
    if which("xdg-open").is_some() {
        return exec("xdg-open", &["about:blank"]);
    }
    quiet("notify-send", &["Vexyon", "No web browser found"]);
    1
}

/// Vexyon's snipping tool.
///   vexyon-screenshot                -> open the region-select overlay
///   vexyon-screenshot last           -> use the last region again
///   vexyon-screenshot full           -> the whole output
///   vexyon-screenshot grab "X,Y WxH" -> a region chosen in the overlay
///                                       (ScreenshotOverlay.qml)
/// Saves to behavior.screenshotDir, copies to the clipboard, and remembers
/// the region.
pub fn screenshot_main(a: Vec<String>) -> i32 {
    let h = home();
    let state = format!("{h}/.cache/vexyon/last-crop");
    let dir = read_json(&shell_json())
        .and_then(|c| dig_str(&c, &["behavior", "screenshotDir"]))
        .filter(|d| !d.is_empty())
        .map(|d| d.strip_prefix('~').map(|r| format!("{h}{r}")).unwrap_or(d))
        .unwrap_or_else(|| format!("{h}/Pictures/Screenshots"));

    // The region selector IS the shell's own overlay, which calls this again
    // with `grab`. Without a running shell: the whole output.
    let overlay = || {
        let qml = env("VEXYON_QML_ROOT").unwrap_or_else(|| format!("{h}/.config/vexyon"));
        let up = quiet_ok("qs", &["-p", &qml, "ipc", "call", "vexyon", "toggle", "screenshot"]);
        if !up {
            eprintln!("vexyon-screenshot: shell not running; capturing the whole output");
        }
        up
    };
    let geom = match a.first().map(String::as_str).unwrap_or("region") {
        // The overlay has already hidden all it draws and stays mapped, fully
        // transparent, until this ends: grim gets a clean region.
        "grab" => match a.get(1).filter(|g| !g.is_empty()) {
            Some(g) => g.clone(),
            None => return 0,
        },
        "last" => match read_text(&state).filter(|s| !s.is_empty()) {
            Some(s) => s,
            None if overlay() => return 0,
            None => String::new(),
        },
        "full" => String::new(),
        _ if overlay() => return 0,
        _ => String::new(),
    };

    if let Err(e) = std::fs::create_dir_all(p(&dir)) {
        eprintln!("vexyon-screenshot: {dir}: {}", strerror(&e));
        return 1;
    }
    let out = format!("{dir}/{}", now("Screenshot_%Y-%m-%d_%H-%M-%S.png"));
    let mut g = Vec::new();
    if !geom.is_empty() {
        let _ = write_atomic(&state, &enc(&geom), 0o644);
        g.extend(["-g", geom.as_str()]);
    }
    g.push(&out);
    match cmd("grim", &g).status() {
        Ok(s) if s.success() => {}
        Ok(s) => return s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("grim: {}", strerror(&e));
            return 127;
        }
    }
    if let Ok(f) = std::fs::File::open(p(&out)) {
        let null = std::process::Stdio::null;
        let _ = cmd("wl-copy", &["--type", "image/png"]).stdin(f).stdout(null()).stderr(null()).status();
    }
    quiet("notify-send", &["Vexyon", &format!("Screenshot saved\n{out}"), "-i", &out]);
    let _ = put(&format!("{out}\n"));
    0
}
