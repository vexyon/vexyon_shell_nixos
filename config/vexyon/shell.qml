//@ pragma UseQApplication
//@ pragma IconTheme Papirus-Dark
// ============================================================================
//  Vexyon — shell entry point. Wires every layer together. Modules never talk
//  to the system directly; they read tokens from Theme and state from services.
// ============================================================================
import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import qs.services
import qs.modules

ShellRoot {
    id: shell

    // External control surface: `qs -p <shell.qml> ipc call vexyon <fn>`.
    // Handy for scripting and for panel toggles from outside the shell.
    IpcHandler {
        target: "vexyon"
        function lock() { Lock.lock() }
        function unlock() { Lock.unlock() }
        function toggle(name: string) { Panels.toggle(name) }
        function theme(id: string) { Theme.apply(id) }
        // Config desde fuera SIN tocar shell.json a mano (el watch de FileView
        // no aguanta sustituciones externas repetidas; Config.set sí es fiable).
        // Coerción: "true"/"false" -> bool, numérico -> number, resto string.
        function set(section: string, key: string, value: string): void {
            var v = value;
            if (value === "true") v = true;
            else if (value === "false") v = false;
            else if (value !== "" && !isNaN(Number(value))) v = Number(value);
            Config.set(section, key, v);
        }
        // El gestor de archivos como selector de ficheros del sistema: lo pide
        // `vexyon-pick` (portal xdg, scripts), que espera la respuesta
        // en su FIFO (services/FilePicker.qml).
        function pick(id: string, options: string): void {
            if (!FilePicker.validId(id)) return;
            var w = fmFactory.createObject(shell, Object.assign({ pickId: id }, FilePicker.options(options)));
            if (!w) FilePicker.reply(id, null);
        }
        function unpick(id: string): void { if (FilePicker.validId(id)) FilePicker.withdrawn(id); }
    }

    // Silence the reload popup; the bridge/hyprctl reload is expected churn.
    Connections {
        target: Quickshell
        function onReloadCompleted() { Quickshell.inhibitReloadPopup() }
        function onReloadFailed(err) { Quickshell.inhibitReloadPopup() }
    }

    // Carpetas de usuario: se crean UNA vez, en el idioma de la shell, en
    // cuanto se cierra la bienvenida (donde se elige el idioma). Una
    // instalación que ya la pasó las recibe en el primer arranque de esta
    // versión. Ver Places.initUserDirs(); hasta entonces no se toca Places.
    readonly property bool _userDirsDue: Config.ready
        && Config.get("state", "firstRun", true) === false
        && Config.get("state", "userDirsInit", false) !== true
    on_UserDirsDueChanged: if (_userDirsDue) Places.initUserDirs()
    // Ya creadas: una vez por arranque, user-dirs.dirs sigue el idioma de la
    // shell para las carpetas que el usuario borró (Places.syncUserDirs).
    readonly property bool _userDirsSyncDue: Config.ready && Config.get("state", "userDirsInit", false) === true
    property bool _userDirsSynced: false
    on_UserDirsSyncDueChanged: if (_userDirsSyncDue && !_userDirsSynced) { _userDirsSynced = true; Places.syncUserDirs(); }

    // graphical-session.target, without which the desktop portal does not
    // start (file choosers, screen sharing): bin/vexyon-session explains it.
    readonly property string _sessionBin: {
        var d = Quickshell.env("VEXYON_BIN_DIR");
        return ((d && d !== "") ? d : Quickshell.env("HOME") + "/.config/vexyon/bin") + "/vexyon-session";
    }

    // Force the core singletons to instantiate at startup.
    Component.onCompleted: {
        Quickshell.execDetached(["bash", shell._sessionBin, "start"]);
        if (_userDirsDue) Places.initUserDirs();
        if (_userDirsSyncDue && !_userDirsSynced) { _userDirsSynced = true; Places.syncUserDirs(); }
        console.log("[Vexyon] shell loaded. active theme:", Theme.activeId);
        // Touch Wallpaper so its singleton instantiates now -> startup restore
        // of the saved background runs (swww loses its image across relogin).
        console.log("[Vexyon] wallpaper:", Wallpaper.current);
    }

    // ---- Global keyboard shortcuts (Hyprland binds them via quickshell:<name>) ----
    GlobalShortcut { appid: "quickshell"; name: "launcher";      onPressed: Panels.toggle("launcher") }
    GlobalShortcut { appid: "quickshell"; name: "controlcenter"; onPressed: Panels.toggleFallback("quickSettings") }
    GlobalShortcut { appid: "quickshell"; name: "wallpaper";     onPressed: Panels.toggle("wallpaper") }
    GlobalShortcut { appid: "quickshell"; name: "powermenu";     onPressed: Panels.toggle("powermenu") }
    GlobalShortcut { appid: "quickshell"; name: "lock";          onPressed: Lock.lock() }
    GlobalShortcut { appid: "quickshell"; name: "screenshot";    onPressed: Panels.open("screenshot") }
    GlobalShortcut { appid: "quickshell"; name: "themeswitcher"; onPressed: Panels.toggleFallback("themeQuick") }
    GlobalShortcut { appid: "quickshell"; name: "calculator";    onPressed: Panels.toggle("calculator") }
    // El mismo selector pedido desde dentro del shell (gestor de VMs,
    // Ajustes): FilePicker.ask().
    Connections {
        target: FilePicker
        function onRequested(id, options) {
            var w = fmFactory.createObject(shell, Object.assign({ pickId: id }, options));
            if (!w) FilePicker.reply(id, null);
        }
    }
    // Super+E: cada pulsación abre una instancia NUEVA e independiente del
    // gestor de archivos (se cierra con Super+Q; la instancia se autodestruye).
    Component { id: fmFactory; FileManager {} }
    GlobalShortcut { appid: "quickshell"; name: "filemanager";   onPressed: fmFactory.createObject(shell) }

    // Super+V: gestor de VMs, con salida por si el módulo no está activo.
    //  ⚠️ Se pregunta a `Modules.vmOn`, NUNCA a `Vm.enabled`: tocar el
    //  singleton aquí lo instanciaría en cada arranque y se acabó el coste
    //  cero con el módulo apagado. Es el mismo motivo por el que los otros
    //  tres sitios que preguntan por virtualización (catálogo de widgets,
    //  lanzador y los LazyLoader de abajo) tampoco lo tocan.
    //  Apagado NO significa no hacer nada: lleva a Ajustes → Virtualización,
    //  que dice si el módulo está apagado o pendiente de reinicio y lo
    //  enciende. Encenderlo lo hace el usuario, no el atajo.
    GlobalShortcut {
        appid: "quickshell"; name: "vmmanager"
        onPressed: {
            if (Modules.vmOn) Panels.open("vmManager");
            else Panels.openSettingsAt("virtualization");
        }
    }

    // Super+R (antes Super+Shift+V / Super+Shift+R): grabación de pantalla. Grabando → para. Si no → abre el
    // selector (qué grabar). Apagado en Ajustes → lleva a Ajustes → Grabación
    // de pantalla, igual que Super+V con las VMs.
    //  ⚠️ Modules PRIMERO y return antes de tocar `Recorder`: con el
    //  módulo apagado el singleton no se crea nunca.
    GlobalShortcut {
        appid: "quickshell"; name: "recorder"
        onPressed: {
            if (!Modules.recorderOn) { Panels.openSettingsAt("recording"); return; }
            if (Recorder.recording) Recorder.stop();
            else if (Panels.recordRegion) Panels.close("recordRegion");
            else Panels.toggle("recorder");
        }
    }

    // ---- Multimedia keys (XF86*) — bound by the bridge with bindl/bindel so
    // they work while locked and repeat when held. Volume/mic go through the
    // existing PipeWire services, brightness through brightnessctl, media
    // through the in-process MPRIS service (covers headset buttons too).
    // Explicit Osd.show() covers edge presses that change nothing (e.g. volume
    // already at 100%); server-side changes also pop it via Osd's Connections.
    GlobalShortcut { appid: "quickshell"; name: "volumeUp";       onPressed: { Audio.step(0.05);      Osd.show("volume"); } }
    GlobalShortcut { appid: "quickshell"; name: "volumeDown";     onPressed: { Audio.step(-0.05);     Osd.show("volume"); } }
    GlobalShortcut { appid: "quickshell"; name: "volumeMute";     onPressed: { Audio.toggleMute();    Osd.show("volume"); } }
    GlobalShortcut { appid: "quickshell"; name: "micMute";        onPressed: { Mic.toggleMute();      Osd.show("mic"); } }
    GlobalShortcut { appid: "quickshell"; name: "brightnessUp";   onPressed: { Brightness.step(5);    Osd.show("brightness"); } }
    GlobalShortcut { appid: "quickshell"; name: "brightnessDown"; onPressed: { Brightness.step(-5);   Osd.show("brightness"); } }
    GlobalShortcut { appid: "quickshell"; name: "mediaPlayPause"; onPressed: Media.toggle() }
    GlobalShortcut { appid: "quickshell"; name: "mediaPause";     onPressed: Media.pause() }
    GlobalShortcut { appid: "quickshell"; name: "mediaNext";      onPressed: Media.next() }
    GlobalShortcut { appid: "quickshell"; name: "mediaPrev";      onPressed: Media.previous() }

    // ---- Layers ----
    Bar {}
    Launcher {}
    QuickSettingsPanel {}
    WeatherPanel {}
    NotificationCenterPanel {}
    SystemMonitorPanel {}
    MediaPanel {}
    VolumePanel {}
    NetworkPanel {}
    BatteryPanel {}
    CalendarPanel {}
    ClipboardPanel {}
    ThemeQuickPanel {}
    Settings {}
    TrayMenu {}
    PowerMenu {}
    LockScreen {}
    WallpaperPicker {}
    // Onboarding: solo existe durante el primer arranque — misma condición
    // que su `visible` de siempre. Tras dismiss (firstRun=false) el Loader lo
    // destruye y ese árbol no vuelve a ocupar RAM nunca.
    LazyLoader {
        active: Config.ready && Config.get("state", "firstRun", true) === true
        Onboarding {}
    }
    // Virtualización: gestor de VMs + panel de barra. AMBOS detrás del mismo
    // LazyLoader, con la MISMA forma que el de Onboarding de arriba. Con el
    // módulo «Virtual machines» apagado en este arranque el Loader está
    // inactivo y estos dos árboles NO EXISTEN: ni ventana, ni PanelWindow, ni
    // el singleton Vm (nadie lo referencia), ni un solo proceso. El módulo se
    // aplica por arranque (Modules.vmOn no cambia hasta reiniciar), así que
    // apagarlo deja el gestor usable hasta entonces.
    //
    // ⚠️ Se consulta `Modules.vmOn` y no `Vm.enabled`: preguntar al
    // singleton lo instanciaría, que es justo lo que este Loader evita.
    LazyLoader {
        active: Modules.vmOn
        VmManager {}
    }
    LazyLoader {
        active: Modules.vmOn
        VmPanel {}
    }
    // Calculadora: solo existe mientras está abierta. Panels.toggle fija
    // openScreen (monitor enfocado) ANTES de activar el Loader, así la
    // ventana nace ya en su pantalla.
    LazyLoader {
        active: Panels.calculator
        Calculator {}
    }
    // Grabación: el selector solo existe mientras está abierto, y nunca con
    // el módulo apagado (Modules.recorderOn, no Recorder.enabled).
    LazyLoader {
        active: Panels.recorder && Modules.recorderOn
        RecorderPanel {}
    }
    ScreenshotOverlay {}
    MonitorRevertDialog {}
    OsdOverlay {}
}
