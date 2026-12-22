pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.services

// ============================================================================
//  Wallpaper — single source of truth for setting the desktop background via
//  swww. Centralizes: swww-daemon ensure, apply-with-transition, error capture
//  (swww img via execDetached used to fail SILENTLY — no exit code, no stderr),
//  saved-wallpaper restore on startup, and the transition-style selection that
//  Settings (P4/P5) reads & writes. One reused Process keeps memory flat.
// ============================================================================
Singleton {
    id: root

    // Currently-applied wallpaper path (mirrors Config behavior.wallpaper).
    readonly property string current: Config.get("behavior", "wallpaper", "")
    // Last swww failure (empty when ok) — surfaced by the picker.
    property string lastError: ""
    property bool applying: false
    // Image FILE on screen now ("" = none, a plain color). Consumed by the lock
    // screen's blurred backdrop.
    property string lastImage: ""

    // ---- Vexyon's own wallpapers: one ordinary image per theme --------------
    // vexyon-<theme>.jpg, copied ONCE into the user's wallpaper folder
    // (bin/vexyon-wallpapers keeps the list of what it gave), where they are
    // files like any other: a deleted one never comes back. While the wallpaper
    // is one of them, changing the theme changes to that theme's image, if it is
    // still there. Any other image is the user's and is never touched.
    readonly property string bin: {
        var d = Quickshell.env("VEXYON_BIN_DIR");
        return ((d && d !== "") ? d : Quickshell.env("HOME") + "/.config/vexyon/bin") + "/vexyon-wallpapers";
    }
    readonly property string packagedDir: {
        var s = Quickshell.env("VEXYON_SHARE");
        return ((s && s !== "") ? s : Quickshell.env("HOME") + "/.local/share/vexyon") + "/wallpapers";
    }
    function dir() {
        return String(Config.get("behavior", "wallpaperDir", "~/Pictures/Wallpapers"))
            .replace(/^~(?=\/|$)/, Quickshell.env("HOME")).replace(/(.)\/+$/, "$1");
    }
    // Nothing chosen yet: a new install, or the value the generated wallpaper
    // of earlier versions was saved as.
    function _unset(path) { return !path || String(path).indexOf("vexyon:") === 0; }
    function _themeFile(path) { return /\/vexyon-[A-Za-z0-9._-]+\.jpg$/.test(path); }

    // Selectable transition styles. `id` is what we persist in
    // behavior.wallpaperTransition; `swww` is the flag set passed to swww img.
    // Kept here so both the picker and Settings share one list.
    readonly property var transitions: [
        { id: "fade",  label: I18n.t("Fade"),            swww: ["--transition-type", "fade"] },
        { id: "grow",  label: I18n.t("Grow from center"), swww: ["--transition-type", "grow", "--transition-pos", "center"] },
        { id: "wipe",  label: I18n.t("Sweep"),            swww: ["--transition-type", "wipe", "--transition-angle", "30"] },
        { id: "wave",  label: I18n.t("Wave (dissolve)"),  swww: ["--transition-type", "wave"] },
        { id: "outer", label: I18n.t("Close to center"),   swww: ["--transition-type", "outer", "--transition-pos", "center"] },
        { id: "none",  label: I18n.t("Instant"),        swww: ["--transition-type", "none"] }
    ]

    function transitionId() {
        return Config.get("behavior", "wallpaperTransition", "grow");
    }
    function setTransition(id) { Config.set("behavior", "wallpaperTransition", id); }

    // Build the swww flag list for a transition id (falls back to grow).
    function transitionFlags(id) {
        for (var i = 0; i < transitions.length; i++)
            if (transitions[i].id === id) return transitions[i].swww;
        return transitions[1].swww; // grow
    }

    // Apply `path` and save it as the choice. `kind` optional (defaults to the
    // saved transition).
    function apply(path, kind) {
        if (root._unset(path)) return;
        Config.set("behavior", "wallpaper", path);
        root._show([path], kind);
    }

    // Show the first of `paths` that exists; none (deleted, unplugged disk):
    // the theme's plain background, which is not an error. Never saves anything.
    property var _next: null
    function _show(paths, kind) {
        // one at a time: a request that arrives meanwhile runs right after
        if (proc.running) { root._next = [paths, kind]; return; }
        root.applying = true;
        root.lastError = "";
        var id = (kind === undefined || kind === null || kind === "") ? transitionId() : kind;
        // Resolve the wallpaper daemon binary: prefer swww, fall back to awww
        // (the "An answer to your Wayland Wallpaper Woes" fork — CLI-compatible,
        // ships /usr/bin/awww + awww-daemon and only *provides* swww with no
        // swww binary). Ensure the daemon is up, then set the image.
        proc.command = ["bash", "-c",
            "BIN=$(command -v swww || command -v awww); " +
            "DAEMON=$(command -v swww-daemon || command -v awww-daemon); " +
            "if [ -z \"$BIN\" ]; then echo 'swww/awww no instalado' >&2; exit 127; fi; " +
            "if ! \"$BIN\" query >/dev/null 2>&1; then " +
            "  \"$DAEMON\" >/dev/null 2>&1 & disown; " +
            "  for i in $(seq 1 40); do \"$BIN\" query >/dev/null 2>&1 && break; sleep 0.1; done; " +
            "fi; " +
            "COLOR=$1; shift; " +
            "for IMG in \"$@\"; do [ -s \"$IMG\" ] || continue; " +
            "  echo \"$IMG\"; exec \"$BIN\" img \"$IMG\" " + transitionFlags(id).join(" ") +
            "  --transition-fps 60 --transition-duration 0.6; done; " +
            "echo; exec \"$BIN\" clear \"$COLOR\"",
            "wallpaper", String(Theme.base).slice(-6)].concat(paths);
        proc.running = true;
    }

    // The theme's own image, for a user who has not picked one yet. Until the
    // folders exist (the welcome screen is still open) it is shown from where it
    // was installed, without saving anything.
    function _showOwn(kind) {
        var name = "/vexyon-" + Theme.activeId + ".jpg";
        if (Config.get("state", "userDirsInit", false) !== true)
            root._show([root.packagedDir + name], kind);
        else
            root._give(function() { root._adopt(root.dir() + name, kind, true); });
    }

    // Save and show `path` if the file is there; if not, keep what is chosen.
    function _adopt(path, kind, plain) {
        look.run(path, function(there) {
            if (there) root.apply(path, kind);
            else if (plain) root._show([], kind);
        });
    }

    // Copies the images of installed themes that were never given before (all of
    // them the first time, one after installing a theme from the store).
    function _give(cb) { look.run("", cb); }

    function _followTheme() {
        var cur = root.current;
        if (root._unset(cur)) root._showOwn();
        else if (root._themeFile(cur)) {
            var to = cur.substring(0, cur.lastIndexOf("/")) + "/vexyon-" + Theme.activeId + ".jpg";
            // nothing on screen (all deleted): the plain color follows the theme
            if (to !== cur || root.lastImage === "") root._give(function() { root._adopt(to, "", root.lastImage === ""); });
        }
    }

    // Called once the user folders are ready (Places) and after a theme is
    // installed.
    function give() {
        root._give(function() {
            if (root._up && root._unset(root.current)) root._showOwn("none");
        });
    }

    Connections {
        target: Theme
        function onActiveIdChanged() { if (root._up && Config.ready) root._followTheme(); }
    }

    // Short helper runs, one after another: gives the images and says whether
    // `path` exists.
    Process {
        id: look
        property var queue: []
        property var cb: null
        function run(path, cb) { queue.push([path, cb]); _step(); }
        function _step() {
            if (running || cb || queue.length === 0) return;
            var q = queue.shift();
            cb = q[1] || function() {};
            command = q[0] === "" ? [root.bin, "give", root.dir()] : ["test", "-s", q[0]];
            running = true;
        }
        function _done(ok) {
            var f = cb; if (!f) return;
            cb = null; f(ok); Qt.callLater(_step);
        }
        onExited: function(code) { _done(code === 0); }
        // a program that cannot start only drops `running`
        onRunningChanged: if (!running) Qt.callLater(function() { if (!look.running) look._done(false); })
    }

    Process {
        id: proc
        stdout: StdioCollector { id: outCollector }
        stderr: StdioCollector { id: errCollector }
        onExited: function(exitCode, exitStatus) {
            root.applying = false;
            if (root._next) {
                Qt.callLater(function() { var n = root._next; root._next = null; if (n) root._show(n[0], n[1]); });
            }
            if (exitCode === 0) {
                root.lastError = "";
                // first line = the image shown, echoed by the script ("" = none)
                root.lastImage = outCollector.text.split("\n")[0];
            } else {
                root.lastError = errCollector.text.trim() || ("swww exit " + exitCode);
                console.warn("[Wallpaper] swww failed exit=" + exitCode + " stderr=" + root.lastError);
                // Surface it (the picker has usually closed by now).
                Quickshell.execDetached(["bash", "-c",
                    "command -v notify-send >/dev/null 2>&1 && " +
                    "notify-send -a Vexyon -u critical '" + I18n.t("Wallpaper") + "' " +
                    "'" + I18n.t("Could not apply (swww). Is swww installed and the daemon active?") + "' || true"]);
            }
        }
    }

    // Restore the saved wallpaper once at startup (no animation). swww loses
    // its image across a daemon restart / relogin, so nothing showed it before.
    // Must wait for Config to finish its async file load — reading it in a plain
    // Component.onCompleted returned "" (Config not ready yet), so the restore
    // never fired. Runs exactly once, the first time Config.ready is true.
    property bool _restored: false
    property bool _up: false
    function _maybeRestore() {
        if (root._restored || !Config.ready) return;
        root._restored = true;
        restoreTimer.start();
    }
    Component.onCompleted: root._maybeRestore()
    Connections {
        target: Config
        function onReadyChanged() { root._maybeRestore(); }
        function onChanged() { root._maybeRestore(); }
    }
    // Small delay so swww-daemon (exec-once) has a moment to come up.
    Timer {
        id: restoreTimer
        interval: 800; repeat: false
        onTriggered: {
            root._up = true;
            if (root._unset(root.current)) root._showOwn("none");
            else root._show([root.current], "none");
        }
    }
}
