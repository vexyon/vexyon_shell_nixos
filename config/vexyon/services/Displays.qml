pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.services

// ============================================================================
//  Displays — monitor topology + saved display profiles.
//
//  Reads live monitor state from `hyprctl monitors all -j`, and the saved profiles
//  from shell.json `displays`. A profile bundles a per-monitor config map keyed
//  by connector name. Changes apply live (`hyprctl eval 'hl.monitor({…})'`) AND
//  persist to Config so the bridge writes them into vexyon-monitors.lua (they
//  survive a restart). Monitor config never selects a GPU — the session is
//  pinned to the iGPU via vexyon-gpu.lua (AQ_DRM_DEVICES), so nothing here can
//  wake the dGPU.
//
//  Profile auto-detect: each profile stores a `fingerprint` (sorted connector
//  names). When the connected hardware fingerprint equals a profile's, that
//  profile "matches" and is auto-applied.
// ============================================================================
Singleton {
    id: root

    // live monitors: [{ name, make, model, desc, width, height, refresh, scale,
    //                   transform, vrr, x, y, disabled, modes:[{res,refresh,label}] }]
    property var monitors: []
    property bool ready: false
    property string _lastAutoApplied: ""

    signal monitorsChanged2()

    // -------- transform / vrr / scale option tables (UI + validation) --------
    readonly property var transforms: [
        { v: 0, l: I18n.t("Normal") }, { v: 1, l: "90°" }, { v: 2, l: "180°" }, { v: 3, l: "270°" },
        { v: 4, l: I18n.t("Flipped") }, { v: 5, l: I18n.t("Flipped 90°") }, { v: 6, l: I18n.t("Flipped 180°") }, { v: 7, l: I18n.t("Flipped 270°") }
    ]
    readonly property var vrrModes: [
        { v: 0, l: I18n.t("Off") }, { v: 1, l: I18n.t("On") }, { v: 2, l: I18n.t("Fullscreen only") }
    ]
    readonly property var scalePresets: [
        { v: 1.0, l: "1.0×" }, { v: 1.25, l: "1.25×" }, { v: 1.5, l: "1.5×" },
        { v: 1.75, l: "1.75×" }, { v: 2.0, l: "2.0×" }, { v: 2.5, l: "2.5×" }, { v: 3.0, l: "3.0×" }
    ]
    readonly property var bitdepths: [ { v: 8, l: "8 bits" }, { v: 10, l: "10 bits" } ]
    // HDR desktop (cm = "hdr"): how bright and how saturated SDR content (the
    // desktop, most windows) is drawn inside HDR. Hyprland's default for both
    // is 1.0; its wiki puts typical brightness between 1.0 and 2.0.
    readonly property var sdrBrightnessPresets: [
        { v: 1.0, l: "1.0×" }, { v: 1.1, l: "1.1×" }, { v: 1.2, l: "1.2×" }, { v: 1.35, l: "1.35×" },
        { v: 1.5, l: "1.5×" }, { v: 1.75, l: "1.75×" }, { v: 2.0, l: "2.0×" }
    ]
    readonly property var sdrSaturationPresets: [
        { v: 0.9, l: "0.9×" }, { v: 0.95, l: "0.95×" }, { v: 1.0, l: "1.0×" }, { v: 1.05, l: "1.05×" }, { v: 1.1, l: "1.1×" }
    ]

    // ======================= live monitor reading ==========================
    //  `all`: the monitors that are switched off too. Plain `monitors` lists
    //  only the enabled ones, so a monitor turned off here vanished from
    //  Settings with no way to turn it back on, and the hardware fingerprint
    //  stopped matching its profile. A monitor off since login reports 0x0
    //  (Hyprland never set a mode on it); see _fillForEnable(). FALLBACK is
    //  Hyprland's own headless output for when no monitor is left, not a screen.
    Process {
        id: lister
        command: ["hyprctl", "monitors", "all", "-j"]
        stdout: StdioCollector {
            onStreamFinished: {
                try {
                    var arr = JSON.parse(this.text);
                    var out = [];
                    for (var i = 0; i < arr.length; i++) {
                        var m = arr[i];
                        if (m.name === "FALLBACK") continue;
                        var modes = [];
                        var am = m.availableModes || [];
                        for (var j = 0; j < am.length; j++) {
                            // "1920x1080@60.00Hz" -> res "1920x1080", refresh 60
                            var mt = am[j].match(/^(\d+x\d+)@([\d.]+)Hz$/);
                            if (!mt) continue;
                            var rf = Math.round(parseFloat(mt[2]) * 100) / 100;
                            modes.push({ res: mt[1], refresh: rf, label: mt[1] + " @ " + (Math.round(rf * 100) / 100) + " Hz" });
                        }
                        out.push({
                            name: m.name,
                            make: m.make || "",
                            model: m.model || m.name,
                            // full EDID description (make + model + serial) — the
                            // stable identity used for default-workspace binding.
                            description: m.description || "",
                            desc: (m.make ? m.make + " " : "") + (m.model || ""),
                            width: m.width, height: m.height,
                            refresh: Math.round(m.refreshRate * 100) / 100,
                            scale: m.scale,
                            transform: m.transform || 0,
                            vrr: m.vrr === true ? 1 : 0,
                            x: m.x, y: m.y,
                            disabled: m.disabled === true,
                            // HDR, as Hyprland sees it: the EDID has an HDR
                            // metadata block and BT.2020 (supportsHDR() needs
                            // both). null = unknown: Hyprland before 0.57 has
                            // no hardwareDetails. cmPreset/tenBit are what is
                            // running now.
                            hdrCapable: m.hardwareDetails ? !!(m.hardwareDetails.hdr && m.hardwareDetails.bt2020) : null,
                            cmPreset: m.colorManagementPreset || "",
                            tenBit: String(m.currentFormat || "").indexOf("2101010") >= 0,
                            modes: modes
                        });
                    }
                    root.monitors = out;
                    root.ready = true;
                    root.monitorsChanged2();
                    root.autoApply();
                } catch (e) { console.warn("[Displays] parse failed:", e); }
            }
        }
    }
    function refresh() { lister.running = true; }
    Component.onCompleted: refresh()

    // ======================= profiles (shell.json) =========================
    function profiles() { return Config.get("displays", "profiles", []) || []; }
    function activeName() { return Config.get("displays", "activeProfile", ""); }
    function formatByModel() { return Config.get("displays", "formatByModel", false); }

    function getProfile(name) {
        var ps = root.profiles();
        for (var i = 0; i < ps.length; i++) if (ps[i].name === name) return ps[i];
        return null;
    }
    function activeProfile() { return root.getProfile(root.activeName()); }

    // connector fingerprint of the currently-connected hardware
    function fingerprint() {
        var names = [];
        for (var i = 0; i < root.monitors.length; i++) names.push(root.monitors[i].name);
        names.sort();
        return names.join("|");
    }

    // the saved profile (name) whose fingerprint matches current hardware, or ""
    function matchedName() {
        var fp = root.fingerprint();
        if (fp === "") return "";
        var ps = root.profiles();
        for (var i = 0; i < ps.length; i++) if (ps[i].fingerprint === fp) return ps[i].name;
        return "";
    }

    // display label for a monitor per the "format" toggle
    function displayLabel(mon) {
        return root.formatByModel() ? (mon.model !== "" ? mon.model : mon.name) : mon.name;
    }

    // effective config for a monitor: stored (active profile) OR derived from live
    function monCfg(monName) {
        var p = root.activeProfile();
        if (p && p.monitors && p.monitors[monName]) {
            var c = p.monitors[monName];
            var o = {
                enabled: c.enabled !== false,
                resolution: c.resolution, refresh: c.refresh, scale: c.scale,
                transform: c.transform || 0, vrr: c.vrr || 0,
                x: c.x || 0, y: c.y || 0, bitdepth: c.bitdepth || 8
            };
            // `hdr` only once chosen here: an older profile without it emits
            // no `cm` and keeps whatever the rest of the config says.
            if (c.hdr !== undefined) o.hdr = c.hdr === true;
            if (c.sdrBrightness !== undefined) o.sdrBrightness = Number(c.sdrBrightness);
            if (c.sdrSaturation !== undefined) o.sdrSaturation = Number(c.sdrSaturation);
            return o;
        }
        // derive from live
        var m = root.monitorByName(monName);
        if (!m) return null;
        return {
            enabled: !m.disabled,
            resolution: m.width + "x" + m.height, refresh: m.refresh, scale: m.scale,
            transform: m.transform, vrr: m.vrr, x: m.x, y: m.y, bitdepth: m.tenBit ? 10 : 8
        };
    }

    // HDR desktop on for this monitor (saved choice, else what is running)
    function hdrOn(monName) {
        var c = root.monCfg(monName);
        if (c && c.hdr !== undefined) return c.hdr === true;
        var m = root.monitorByName(monName);
        return !!m && (m.cmPreset === "hdr" || m.cmPreset === "hdredid");
    }

    // Any monitor in HDR: the bridge then turns Hyprland's automatic switch
    // (render:cm_auto_hdr, one option for all monitors) off.
    function anyHdr() {
        for (var i = 0; i < root.monitors.length; i++) {
            var c = root.monCfg(root.monitors[i].name);
            if (c && c.enabled && c.hdr === true) return true;
        }
        return false;
    }

    function monitorByName(name) {
        for (var i = 0; i < root.monitors.length; i++) if (root.monitors[i].name === name) return root.monitors[i];
        return null;
    }

    // ============== default workspace per monitor (stable-keyed) ============
    //  El usuario elige qué workspace es el "de casa" de cada monitor. La clave
    //  NO puede ser el conector (DP-1/DP-2/DP-3): en la torre real el orden de
    //  puerto no coincide con el orden físico (DP-1 izquierda, DP-3 centro,
    //  DP-2 derecha) y un reenchufe puede reordenarlos. Usamos la `description`
    //  del EDID (marca + modelo + nº de serie), que es lo único estable entre
    //  reinicios y reconexiones — y lo único que distingue dos paneles del mismo
    //  modelo (la torre tiene dos GIGA-BYTE GS27FA idénticos salvo serie).
    //
    //  Se guarda en shell.json displays.defaultWorkspaces = { "<desc>": n },
    //  fuera de los perfiles: la asignación es del monitor físico, no del perfil
    //  ni del puerto. El bridge la convierte en hl.workspace_rule(...).

    // clave estable de un monitor (description; conector solo como último recurso)
    function stableId(mon) {
        if (!mon) return "";
        return (mon.description && mon.description !== "") ? mon.description : mon.name;
    }

    function defaultWorkspaces() { return Config.get("displays", "defaultWorkspaces", {}) || ({}); }

    // workspace asignado a un monitor, o 0 si ninguno
    function defaultWorkspaceFor(mon) {
        var m = root.defaultWorkspaces();
        var v = m[root.stableId(mon)];
        return (v === undefined || v === null) ? 0 : Number(v);
    }

    // opciones del selector: "Automático" (0) + 1..workspaceCount
    function workspaceOptions() {
        var n = Config.get("layout", "workspaceCount", 10);
        n = Math.max(1, Math.min(Number(n) || 10, 10));
        var o = [ { v: 0, l: I18n.t("Automatic") } ];
        for (var i = 1; i <= n; i++) o.push({ v: i, l: String(i) });
        return o;
    }

    // Asigna (ws = 0 -> quitar). Dos monitores con el MISMO número serían
    // ambiguos (Hyprland aplicaría la última regla y el otro monitor se quedaría
    // sin su workspace "de casa" en silencio), así que lo evitamos en origen:
    // asignar un número que ya tenía otro monitor se lo quita a ese otro.
    // Regla documentada: gana el último asignado.
    function setDefaultWorkspace(mon, ws) {
        var key = root.stableId(mon);
        if (key === "") return;
        var m = JSON.parse(JSON.stringify(root.defaultWorkspaces()));
        ws = Number(ws) || 0;
        if (ws === 0) delete m[key];
        else {
            for (var k in m) if (k !== key && Number(m[k]) === ws) delete m[k];
            m[key] = ws;
        }
        Config.set("displays", "defaultWorkspaces", m);
        root.applyDefaultWorkspaces();
    }

    // Aplica en vivo todas las reglas guardadas, solo para que el cambio se note
    // al instante (el bridge tarda hasta POLL_INTERVAL en regenerar + recargar).
    // Una regla cuyo monitor no está conectado se acepta sin error y sencillamente
    // no casa con nada (verificado en Hyprland 0.55.4), así que emitimos el mapa
    // entero: al reconectar el monitor la asignación vuelve sola.
    //
    // Quitar una asignación NO se puede hacer en vivo (no hay "unset rule"), pero
    // no hace falta: `hyprctl reload` borra todas las workspace rules y las relee
    // del .lua regenerado (verificado), así que el bridge cierra ese caso.
    Process { id: wsRuleApplier }
    function applyDefaultWorkspaces() {
        var m = root.defaultWorkspaces();
        var calls = [];
        for (var k in m) {
            var ws = Number(m[k]);
            if (!ws) continue;
            calls.push(root.wsRuleCall(k, ws));
        }
        if (calls.length === 0) return;
        wsRuleApplier.command = ["hyprctl", "eval", calls.join(" ")];
        wsRuleApplier.running = true;
    }

    // Mirrors lua_workspace_rule() in the bridge.
    function wsRuleCall(key, ws) {
        // desc: hace match por descripción EDID; un conector suelto (fallback)
        // se pasa tal cual.
        var sel = (key.indexOf("-") > 0 && key.indexOf(" ") < 0) ? key : "desc:" + key;
        return 'hl.workspace_rule({ workspace = "' + ws + '", monitor = "'
             + sel.replace(/"/g, '\\"') + '", default = true })';
    }

    // ======================= monitor call + apply ==========================
    // Build the hl.monitor(...) Lua call from a config object. Mirrors
    // lua_monitor_call() in the bridge so live-apply and persisted config
    // agree (hyprctl keyword is dead on Lua roots: "keyword can't work with
    // non-legacy parsers. Use eval.").
    function monCall(name, c) {
        if (c.enabled === false)
            return 'hl.monitor({ output = "' + name + '", disabled = true })';
        // un modo sin sentido (0x0 de un monitor apagado desde el arranque)
        // se pide como "preferred" en vez de mandar a Hyprland un modo roto
        var mode = root.validRes(c.resolution) && Number(c.refresh) > 0 ? c.resolution + "@" + c.refresh : "preferred";
        var s = 'hl.monitor({ output = "' + name + '"'
              + ', mode = "' + mode + '"'
              + ', position = "' + (c.x || 0) + "x" + (c.y || 0) + '"'
              + ', scale = "' + root.fmtScale(c.scale) + '"'
              + ", transform = " + (c.transform || 0)
              + ", vrr = " + (c.vrr || 0);
        // Explicit, never left out: hl.monitor() MERGES into the rule the
        // output already has (Hyprland 0.57 LuaBindingsConfigRules.cpp), so a
        // field left out keeps its old value live — going back to 8 bits or
        // out of HDR did nothing until the next reload.
        // HDR needs 10 bits: in 8 Hyprland warns "Wide color gamut is enabled
        // but the display is not in 10bit mode".
        var hdr = c.hdr === true;
        s += ", bitdepth = " + (hdr || Number(c.bitdepth) === 10 ? 10 : 8);
        if (c.hdr !== undefined) {
            s += ', cm = "' + (hdr ? "hdr" : "srgb") + '"';
            s += ", sdrbrightness = " + root.fmtNum(c.sdrBrightness, 1)
               + ", sdrsaturation = " + root.fmtNum(c.sdrSaturation, 1);
        }
        return s + " })";
    }
    function fmtNum(v, def) {
        var n = Number(v);
        if (!isFinite(n) || n <= 0) n = def;
        return (Math.round(n * 1000) / 1000).toString();
    }
    function fmtScale(s) {
        var n = Number(s);
        if (!isFinite(n) || n <= 0) return "1";
        // trim trailing zeros: 1 -> "1", 1.25 -> "1.25"
        return (Math.round(n * 1000000) / 1000000).toString();
    }

    //  Tras aplicar en vivo, releer el estado real. Sin esto la lista `monitors`
    //  se quedaba con lo de antes y la UI de Pantallas (en particular el croquis
    //  de Disposición, que ahora dibuja la ROTACIÓN) no se enteraba del cambio
    //  hasta reabrir la página. Es por EVENTO — se dispara al terminar el
    //  hyprctl, no hay sondeo. autoApply() está guardado por fingerprint, así
    //  que este refresh no puede realimentarse.
    //  Varias llamadas van en UN `hyprctl eval`, y lo que llega mientras otro
    //  está en marcha espera a que acabe: un Process solo corre un comando a la
    //  vez, y aplicar un perfil (un applyLive() por monitor seguido) aplicaba
    //  solo el primer monitor — los demás lo encontraban ocupado y se perdían.
    property var _queued: []
    Process {
        id: applier
        onExited: {
            if (root._queued.length === 0) { root.refresh(); return; }
            var q = root._queued;
            root._queued = [];
            root._eval(q);
        }
    }
    function _eval(calls) {
        if (calls.length === 0) return;
        if (applier.running) { root._queued = root._queued.concat(calls); return; }
        applier.command = ["hyprctl", "eval", calls.join(" ")];
        applier.running = true;
    }
    function applyLive(name, c) { root._eval([root.monCall(name, c)]); }

    // ======================= profile mutation ==============================
    function _writeProfiles(ps) { Config.set("displays", "profiles", ps); }

    // ensure a default profile exists so edits have a home; seed from live hw
    function ensureProfile() {
        if (root.profiles().length > 0 && root.activeName() !== "") return;
        if (!root.ready || root.monitors.length === 0) return;
        if (root.profiles().length === 0) root.createProfile(I18n.t("Default"));
        else if (root.activeName() === "") Config.set("displays", "activeProfile", root.profiles()[0].name);
    }

    function createProfile(name) {
        var mons = {};
        for (var i = 0; i < root.monitors.length; i++) {
            var m = root.monitors[i];
            mons[m.name] = {
                enabled: !m.disabled,
                resolution: m.width + "x" + m.height, refresh: m.refresh, scale: m.scale,
                transform: m.transform, vrr: m.vrr, x: m.x, y: m.y, bitdepth: m.tenBit ? 10 : 8
            };
            // a monitor already in HDR keeps it in the new profile
            if (m.cmPreset === "hdr") mons[m.name].hdr = true;
        }
        var p = { name: name, fingerprint: root.fingerprint(), monitors: mons };
        var ps = root.profiles().slice();
        // replace if a profile with this name already exists
        var replaced = false;
        for (var k = 0; k < ps.length; k++) if (ps[k].name === name) { ps[k] = p; replaced = true; }
        if (!replaced) ps.push(p);
        root._writeProfiles(ps);
        Config.set("displays", "activeProfile", name);
    }

    function deleteProfile(name) {
        var ps = root.profiles().filter(function(p) { return p.name !== name; });
        root._writeProfiles(ps);
        if (root.activeName() === name)
            Config.set("displays", "activeProfile", ps.length > 0 ? ps[0].name : "");
    }

    function setActive(name) {
        Config.set("displays", "activeProfile", name);
        root.applyProfile(name);
    }

    // ======================= confirm / revert (10s safety) =================
    //  Un cambio de monitor (resolución, refresco, escala, posición, transform,
    //  VRR, bits) se aplica EN VIVO al instante pero queda "a prueba": arranca
    //  una cuenta atrás de 10s. Si el usuario no confirma, se revierte solo a la
    //  última config que funcionaba (patrón GNOME/Windows — evita quedarse con
    //  una pantalla inutilizable). El estado previo se guarda antes del PRIMER
    //  cambio de la tanda; cambios encadenados dentro de la ventana reinician el
    //  contador pero conservan el snapshot original.
    property bool pendingRevert: false
    property int  revertSeconds: 10
    property var  _revertProfiles: null   // copia de profiles() antes del 1er cambio
    property string _revertActive: ""     // activeProfile antes del 1er cambio

    Timer {
        id: revertTimer
        interval: 1000; repeat: true; running: root.pendingRevert
        onTriggered: {
            root.revertSeconds -= 1;
            if (root.revertSeconds <= 0) root.revertChange();
        }
    }

    function _beginPending() {
        if (root.pendingRevert) { root.revertSeconds = 10; return; } // reinicia el contador
        root._revertProfiles = JSON.parse(JSON.stringify(root.profiles()));
        root._revertActive = root.activeName();
        root.revertSeconds = 10;
        root.pendingRevert = true;
    }
    function confirmChange() {
        // el usuario acepta: ya está persistido/aplicado, solo cerramos la ventana
        root.pendingRevert = false;
        root._revertProfiles = null;
    }
    function revertChange() {
        if (!root.pendingRevert) return;
        root.pendingRevert = false;
        if (root._revertProfiles !== null) {
            Config.set("displays", "profiles", root._revertProfiles);
            if (root._revertActive !== root.activeName())
                Config.set("displays", "activeProfile", root._revertActive);
            // re-aplica en vivo la config buena (todos los monitores del perfil)
            root.applyProfile(root._revertActive);
            root._revertProfiles = null;
        }
    }

    // write one field of one monitor in the active profile, persist + apply live
    function setMonitorField(monName, key, value) {
        var o = {}; o[key] = value;
        root.setMonitorFields(monName, o);
    }

    // write several fields of one monitor at once (single persist + apply)
    function setMonitorFields(monName, fields) {
        root.ensureProfile();
        root._beginPending();   // snapshot del estado bueno + arranca/reinicia la cuenta atrás
        var ps = root.profiles().slice();
        var an = root.activeName();
        for (var i = 0; i < ps.length; i++) {
            if (ps[i].name !== an) continue;
            var p = JSON.parse(JSON.stringify(ps[i]));
            if (!p.monitors) p.monitors = {};
            if (!p.monitors[monName]) p.monitors[monName] = root.monCfg(monName) || {};
            for (var key in fields) p.monitors[monName][key] = fields[key];
            if (fields.enabled === true) root._fillForEnable(monName, p.monitors[monName], p);
            ps[i] = p;
            root._writeProfiles(ps);
            root.applyLive(monName, p.monitors[monName]);
            return;
        }
    }

    //  Turning a monitor on needs a real mode and a place. One that has been
    //  off since login has neither (0x0 at 0,0, or nothing saved): it gets
    //  its largest mode at its highest refresh, and goes to the right of the
    //  monitors that are on. A monitor with a saved mode keeps it and its place.
    function validRes(r) { return /^[1-9][0-9]*x[1-9][0-9]*$/.test(String(r || "")); }
    function _fillForEnable(name, c, p) {
        if (root.validRes(c.resolution) && Number(c.refresh) > 0) return;
        var m = root.monitorByName(name), best = null;
        var ms = m ? m.modes : [];
        for (var i = 0; i < ms.length; i++) {
            var wh = ms[i].res.split("x"), area = Number(wh[0]) * Number(wh[1]);
            if (!best || area > best.area || (area === best.area && ms[i].refresh > best.refresh))
                best = { res: ms[i].res, refresh: ms[i].refresh, area: area };
        }
        if (!best) return;
        c.resolution = best.res;
        c.refresh = best.refresh;
        if (!(Number(c.scale) > 0)) c.scale = 1;
        var right = 0;
        for (var k = 0; k < root.monitors.length; k++) {
            var on = root.monitors[k].name;
            if (on === name) continue;
            var o = (p.monitors && p.monitors[on]) || root.monCfg(on);
            if (!o || o.enabled === false || !root.validRes(o.resolution)) continue;
            var d = String(o.resolution).split("x");
            var w = ((o.transform || 0) % 2 === 1 ? Number(d[1]) : Number(d[0])) / (Number(o.scale) || 1);
            right = Math.max(right, (o.x || 0) + Math.round(w));
        }
        c.x = right;
        c.y = 0;
    }

    //  Turning off the last monitor that is on would leave no screen to turn
    //  any of them back on from.
    function canDisable(name) {
        for (var i = 0; i < root.monitors.length; i++) {
            var n = root.monitors[i].name;
            if (n === name) continue;
            var c = root.monCfg(n);
            if (c && c.enabled !== false) return true;
        }
        return false;
    }

    // apply every monitor in a profile live, in one hyprctl eval
    function applyProfile(name) {
        var p = root.getProfile(name);
        if (!p || !p.monitors) return;
        var calls = [];
        for (var mn in p.monitors) calls.push(root.monCall(mn, p.monitors[mn]));
        root._eval(calls);
    }

    // auto-apply the profile matching current hardware (once per fingerprint)
    function autoApply() {
        var mn = root.matchedName();
        if (mn === "") return;
        var fp = root.fingerprint();
        if (root._lastAutoApplied === fp) return;
        root._lastAutoApplied = fp;
        if (root.activeName() !== mn) Config.set("displays", "activeProfile", mn);
        root.applyProfile(mn);
    }
}
