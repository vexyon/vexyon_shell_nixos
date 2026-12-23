import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.services
import qs.components

// ============================================================================
//  VmManager — gestor de máquinas virtuales (libvirt/QEMU). Ventana normal
//  (FloatingWindow), no una capa: Hyprland la coloca y la ordena como a
//  cualquier otra ventana. Es el TERCER FloatingWindow del árbol, tras Ajustes
//  y el gestor de ficheros.
//
//  MONITOR ENFOCADO: un cliente Wayland NO elige salida para un toplevel xdg
//  (medido en la S71: pedir `screen` no sirve de nada). Lo que sí hace falta —y
//  ya está puesto para TODA ventana del shell— es la regla
//  `workspace = "unset"` sobre `class = "org.quickshell"` que emite el bridge:
//  apaga `misc:initial_workspace_tracking` para el shell, y sin ella la PRIMERA
//  ventana xdg del proceso aterriza en el monitor del LOGIN en vez de en el
//  enfocado. Esta ventana la hereda por su clase, sin tocar nada.
//
//  RESPONSIVE DE VERDAD: el usuario embaldosa a mano (media pantalla, un
//  cuarto, el monitor vertical de 1080×1920, Super+Shift+F a pantalla
//  completa). Aquí no hay ni un tamaño en píxeles asumido:
//   * dos paneles (lista | detalle) por encima de `narrowW`, UN panel con
//     navegación atrás por debajo — la lista y el detalle nunca compiten por
//     un ancho que no existe.
//   * las barras de acciones son `Flow`, no `Row`: los botones bajan de línea
//     en vez de salirse o recortarse.
//   * todo el contenido largo vive dentro de un Flickable con `clip`.
//   * los diálogos miden `min(deseado, ventana - margen)` en LOS DOS ejes y
//     su cuerpo también rueda.
//
//  CERO SONDEO: no hay ningún Timer. Se relee al abrir la ventana, al terminar
//  cualquier acción (Vm.actionDone) y con el botón de recargar. Nada más.
// ============================================================================
FloatingWindow {
    id: vm
    visible: Panels.vmManager
    title: "Vexyon VM"
    implicitWidth: 1080
    implicitHeight: 720
    color: Theme.base

    // ---- puntos de ruptura -------------------------------------------------
    readonly property bool narrow: width < 760
    readonly property bool tiny: width < 460
    readonly property int listW: Math.round(Math.max(190, Math.min(300, width * 0.28)))

    property string selected: ""
    // en modo estrecho: false = se ve la lista, true = se ve el detalle
    property bool showDetail: false
    // pestaña del detalle
    property string tab: "general"
    property string prevTab: "general"

    readonly property var sel: {
        for (var i = 0; i < Vm.vms.length; i++) if (Vm.vms[i].name === vm.selected) return Vm.vms[i];
        return null;
    }

    function pick(name) {
        vm.selected = name;
        vm.showDetail = true;
        // El detalle SIEMPRE: la tarjeta de resumen de arriba (SO, disco, red)
        // sale de él en todas las pestañas. Antes, con Instantáneas abierta,
        // solo se leían las instantáneas y el resumen salía a medias.
        Vm.loadDetail(name);
        if (vm.tab === "snapshots") Vm.snapshots_(name);
    }

    // ---- carpetas de VMs (como los grupos de VirtualBox) -------------------
    //  Solo ORDEN y AGRUPACIÓN en la lista; libvirt no se entera de nada. Se
    //  guarda en shell.json (vm.tree) como una lista ordenada cuyos elementos
    //  son el nombre de una VM o una carpeta { folder, open, vms: [nombres] }.
    //  Un nivel de carpetas, sin anidar.
    //  Lo que no está en el árbol (VM recién creada, importada o definida con
    //  virsh) sale al final, fuera de carpeta. Un nombre del árbol que ya no
    //  existe simplemente no se pinta, y se poda al borrar una VM.
    readonly property var tree: {
        var t = Config.get("vm", "tree", []);
        return Array.isArray(t) ? t : [];
    }
    //  Filas planas para la lista: { kind: "folder", name, open, count,
    //  running } o { kind: "vm", vm, folder }. Una VM dentro de una carpeta
    //  plegada no tiene fila.
    readonly property var rows: {
        var byName = {}, seen = {}, out = [], i, j;
        for (i = 0; i < Vm.vms.length; i++) byName[Vm.vms[i].name] = Vm.vms[i];
        for (i = 0; i < vm.tree.length; i++) {
            var it = vm.tree[i];
            if (typeof it === "string") {
                if (byName[it] && !seen[it]) { seen[it] = true; out.push({ kind: "vm", vm: byName[it], folder: "" }); }
                continue;
            }
            if (!it || typeof it.folder !== "string") continue;
            var mem = [], run = 0, list = Array.isArray(it.vms) ? it.vms : [];
            for (j = 0; j < list.length; j++) {
                var n = list[j];
                if (!byName[n] || seen[n]) continue;
                seen[n] = true; mem.push(byName[n]);
                if (byName[n].state === "running") run++;
            }
            var open = it.open !== false;
            out.push({ kind: "folder", name: it.folder, open: open, count: mem.length, running: run });
            if (open) for (j = 0; j < mem.length; j++) out.push({ kind: "vm", vm: mem[j], folder: it.folder });
        }
        for (i = 0; i < Vm.vms.length; i++)
            if (!seen[Vm.vms[i].name]) out.push({ kind: "vm", vm: Vm.vms[i], folder: "" });
        return out;
    }
    readonly property var folderNames: {
        var f = [];
        for (var i = 0; i < vm.tree.length; i++)
            if (vm.tree[i] && typeof vm.tree[i] === "object" && typeof vm.tree[i].folder === "string") f.push(vm.tree[i].folder);
        return f;
    }
    function folderOf(name) {
        for (var i = 0; i < vm.tree.length; i++) {
            var it = vm.tree[i];
            if (it && typeof it === "object" && Array.isArray(it.vms) && it.vms.indexOf(name) >= 0) return it.folder;
        }
        return "";
    }
    //  La primera VM según el orden del usuario (la que se elige sola).
    function firstVm() {
        for (var i = 0; i < vm.rows.length; i++) if (vm.rows[i].kind === "vm") return vm.rows[i].vm.name;
        return Vm.vms.length > 0 ? Vm.vms[0].name : "";
    }

    //  El árbol tal y como se ve: sin nombres que ya no existen y con las VMs
    //  que aún no estaban metidas al final (así las posiciones son las de la
    //  lista). Toda edición parte de aquí y se guarda con _editTree.
    function _fullTree() {
        var t = JSON.parse(JSON.stringify(vm.tree)), has = {}, live = {}, i;
        for (i = 0; i < Vm.vms.length; i++) live[Vm.vms[i].name] = true;
        var keep = function(n) { if (!live[n] || has[n]) return false; has[n] = true; return true; };
        t = t.filter(function(it) {
            if (typeof it === "string") return keep(it);
            if (!vm._isFolder(it)) return false;
            it.vms = (Array.isArray(it.vms) ? it.vms : []).filter(keep);
            return true;
        });
        for (i = 0; i < Vm.vms.length; i++) if (!has[Vm.vms[i].name]) t.push(Vm.vms[i].name);
        return t;
    }
    function _editTree(fn) {
        if (Vm.vms.length === 0) return;
        var t = vm._fullTree();
        fn(t);
        Config.set("vm", "tree", t);
    }
    function _isFolder(it) { return it !== null && typeof it === "object" && typeof it.folder === "string"; }
    function _folderIdx(t, f) {
        for (var i = 0; i < t.length; i++) if (vm._isFolder(t[i]) && t[i].folder === f) return i;
        return -1;
    }
    //  Saca una VM de donde esté. Devuelve { folder, index } de dónde estaba.
    function _take(t, name) {
        for (var i = 0; i < t.length; i++) {
            if (t[i] === name) { t.splice(i, 1); return { folder: "", index: i }; }
            if (vm._isFolder(t[i]) && Array.isArray(t[i].vms)) {
                var k = t[i].vms.indexOf(name);
                if (k >= 0) { t[i].vms.splice(k, 1); return { folder: t[i].folder, index: k }; }
            }
        }
        return null;
    }
    function folderNameError(name, except) {
        var n = String(name || "").trim();
        if (n === "") return I18n.t("Write a name.");
        if (n.length > 60) return I18n.t("The name is too long.");
        if (n !== except && vm.folderNames.indexOf(n) >= 0) return I18n.t("There is already a folder with that name.");
        return "";
    }
    //  Carpeta nueva; con `withVm`, nace donde estaba esa VM y la lleva dentro.
    function newFolder(name, withVm) {
        name = String(name).trim();
        if (vm.folderNameError(name, "") !== "") return;
        vm._editTree(function(t) {
            var f = { folder: name, open: true, vms: [] };
            if (withVm) {
                var was = vm._take(t, withVm);
                f.vms.push(withVm);
                var at = !was ? t.length
                       : was.folder === "" ? was.index
                       : vm._folderIdx(t, was.folder) + 1;
                t.splice(at, 0, f);
            } else t.push(f);
        });
    }
    function renameFolder(oldName, newName) {
        newName = String(newName).trim();
        if (newName === oldName || vm.folderNameError(newName, oldName) !== "") return;
        vm._editTree(function(t) { var i = vm._folderIdx(t, oldName); if (i >= 0) t[i].folder = newName; });
    }
    //  Borrar una carpeta NO borra sus VMs: salen al sitio de la carpeta.
    function deleteFolder(name) {
        vm._editTree(function(t) {
            var i = vm._folderIdx(t, name);
            if (i < 0) return;
            var inner = Array.isArray(t[i].vms) ? t[i].vms : [];
            t.splice.apply(t, [i, 1].concat(inner));
        });
    }
    function toggleFolder(name) {
        vm._editTree(function(t) { var i = vm._folderIdx(t, name); if (i >= 0) t[i].open = t[i].open === false; });
    }
    //  "" = fuera de carpeta (justo detrás de la carpeta de la que sale).
    function moveVmTo(name, folder) {
        vm._editTree(function(t) {
            var was = vm._take(t, name);
            if (folder !== "") {
                var i = vm._folderIdx(t, folder);
                if (i >= 0) { t[i].vms.push(name); t[i].open = true; return; }
            }
            var at = was && was.folder !== "" ? vm._folderIdx(t, was.folder) + 1 : (was ? was.index : t.length);
            t.splice(at, 0, name);
        });
    }
    //  Subir/bajar un puesto dentro de su sitio (en la raíz, una carpeta
    //  cuenta como un puesto).
    function shiftVm(name, delta) {
        vm._editTree(function(t) {
            var list = t, f = vm.folderOf(name);
            if (f !== "") list = t[vm._folderIdx(t, f)].vms;
            var i = list.indexOf(name), j = i + delta;
            if (i < 0 || j < 0 || j >= list.length) return;
            list.splice(i, 1); list.splice(j, 0, name);
        });
    }
    function shiftFolder(name, delta) {
        vm._editTree(function(t) {
            var i = vm._folderIdx(t, name), j = i + delta;
            if (i < 0 || j < 0 || j >= t.length) return;
            var it = t.splice(i, 1)[0]; t.splice(j, 0, it);
        });
    }
    function canShift(kind, name, delta) {
        var t = vm._fullTree(), list = t, i;
        if (kind === "folder") i = vm._folderIdx(t, name);
        else {
            for (var k = 0; k < t.length; k++)
                if (vm._isFolder(t[k]) && t[k].vms.indexOf(name) >= 0) { list = t[k].vms; break; }
            i = list.indexOf(name);
        }
        return i >= 0 && i + delta >= 0 && i + delta < list.length;
    }
    //  Arrastrar y soltar. `mode`: "into" (sobre una carpeta), "before" o
    //  "after" la fila `target`, o "end" (el hueco bajo la lista: al final,
    //  fuera de carpeta).
    function dropOn(kind, name, target, mode) {
        if (!target) return;
        vm._editTree(function(t) {
            if (mode === "end") {
                var e = kind === "vm" ? (vm._take(t, name) ? name : null)
                                      : (vm._folderIdx(t, name) >= 0 ? t.splice(vm._folderIdx(t, name), 1)[0] : null);
                if (e !== null) t.push(e);
                return;
            }
            if (kind === "vm") {
                if (target.kind === "vm" && target.vm.name === name) return;
                if (target.kind === "folder" && mode === "into") {
                    vm._take(t, name);
                    var fi = vm._folderIdx(t, target.name);
                    if (fi >= 0) { t[fi].vms.push(name); t[fi].open = true; }
                    return;
                }
                vm._take(t, name);
                if (target.kind === "folder") {
                    var a = vm._folderIdx(t, target.name);
                    t.splice(mode === "after" ? a + 1 : a, 0, name);
                    return;
                }
                var tn = target.vm.name;
                var list = target.folder !== "" ? t[vm._folderIdx(t, target.folder)].vms : t;
                var k = list.indexOf(tn);
                if (k < 0) { list.push(name); return; }
                list.splice(mode === "after" ? k + 1 : k, 0, name);
                return;
            }
            // carpeta: solo se mueve en la raíz
            var fname = name;
            var tgtTop = target.kind === "folder" ? target.name : (target.folder !== "" ? target.folder : "");
            if (tgtTop === fname) return;
            var src = vm._folderIdx(t, fname);
            if (src < 0) return;
            var item = t.splice(src, 1)[0];
            var at = tgtTop !== "" ? vm._folderIdx(t, tgtTop) : t.indexOf(target.vm.name);
            if (at < 0) { t.push(item); return; }
            // soltar sobre una VM de dentro de otra carpeta = detrás de esa carpeta
            var after = mode === "after" || (target.kind === "vm" && target.folder !== "");
            t.splice(after ? at + 1 : at, 0, item);
        });
    }
    //  Tras renombrar, clonar o borrar una VM. Sobre el árbol guardado TAL
    //  CUAL, al terminar la acción y sin esperar a releer la lista: _fullTree
    //  quitaría el nombre viejo (ya no existe) antes de poder cambiarlo.
    //  Quitar del árbol una VM borrada evita que otra nueva con ese nombre
    //  reaparezca dentro de su carpeta.
    function _rawTreeEdit(fn) {
        var t = JSON.parse(JSON.stringify(vm.tree));
        if (fn(t)) Config.set("vm", "tree", t);
    }
    function _rawFind(t, name) {
        for (var i = 0; i < t.length; i++) {
            if (t[i] === name) return { list: t, index: i };
            if (vm._isFolder(t[i]) && Array.isArray(t[i].vms)) {
                var k = t[i].vms.indexOf(name);
                if (k >= 0) return { list: t[i].vms, index: k };
            }
        }
        return null;
    }
    function treeAfterAction(op, from, to) {
        vm._rawTreeEdit(function(t) {
            var at = vm._rawFind(t, from);
            if (!at) return false;
            if (op === "rename") at.list[at.index] = to;
            else if (op === "clone") at.list.splice(at.index + 1, 0, to);   // el clon, detrás del original
            else at.list.splice(at.index, 1);                               // borrada
            return true;
        });
    }
    property var _pendTree: null    // { op: "rename"|"clone"|"delete", from, to }

    //  Menú contextual de la lista (clic derecho o el botón ⋮ de la fila).
    //  `ctx` = null o { kind: "vm"|"folder"|"bg", name, x, y }.
    property var ctx: null
    function openCtx(item, mx, my, kind, name) {
        var p = item.mapToItem(vmBody, mx, my);
        vm.ctx = { kind: kind, name: name || "", x: p.x, y: p.y };
    }
    readonly property var ctxItems: {
        var c = vm.ctx, out = [];
        if (!c) return out;
        if (c.kind === "bg") return [{ label: I18n.t("New folder…"), act: "newfolder" }];
        if (c.kind === "folder") {
            out.push({ label: I18n.t("Rename folder…"), act: "frename" });
            if (vm.canShift("folder", c.name, -1)) out.push({ label: I18n.t("Move up"), act: "fup" });
            if (vm.canShift("folder", c.name, 1)) out.push({ label: I18n.t("Move down"), act: "fdown" });
            out.push({ label: I18n.t("New folder…"), act: "newfolder" });
            out.push({ label: I18n.t("Delete folder (keeps its VMs)"), act: "fdelete", danger: true });
            return out;
        }
        var cur = vm.folderOf(c.name);
        for (var i = 0; i < vm.folderNames.length; i++)
            if (vm.folderNames[i] !== cur)
                out.push({ label: I18n.t("Move to “%1”").arg(vm.folderNames[i]), act: "to", arg: vm.folderNames[i] });
        out.push({ label: I18n.t("Move to a new folder…"), act: "tonew" });
        if (cur !== "") out.push({ label: I18n.t("Take out of the folder"), act: "out" });
        if (vm.canShift("vm", c.name, -1)) out.push({ label: I18n.t("Move up"), act: "up" });
        if (vm.canShift("vm", c.name, 1)) out.push({ label: I18n.t("Move down"), act: "down" });
        return out;
    }
    //  Diferido: cerrar el menú vacía el modelo de su Repeater y destruye el
    //  delegate en mitad del manejador. El cierre (closure) se crea AQUÍ, en la
    //  raíz, no en el delegate: uno creado allí muere con él ("vm is not
    //  defined").
    function ctxPicked(act, arg) {
        var c = vm.ctx;
        vm.ctx = null;
        Qt.callLater(function() { vm.ctxAction(act, arg, c); });
    }
    function ctxAction(act, arg, c) {
        switch (act) {
        case "newfolder":
            vm.askFolderName(I18n.t("New folder"), "", function(n) { vm.newFolder(n, null); });
            break;
        case "tonew":
            vm.askFolderName(I18n.t("New folder"), "", function(n) { vm.newFolder(n, c.name); });
            break;
        case "frename":
            vm.askFolderName(I18n.t("Rename folder"), c.name, function(n) { vm.renameFolder(c.name, n); });
            break;
        case "fdelete": vm.deleteFolder(c.name); break;
        case "fup": vm.shiftFolder(c.name, -1); break;
        case "fdown": vm.shiftFolder(c.name, 1); break;
        case "to": vm.moveVmTo(c.name, arg); break;
        case "out": vm.moveVmTo(c.name, ""); break;
        case "up": vm.shiftVm(c.name, -1); break;
        case "down": vm.shiftVm(c.name, 1); break;
        }
    }
    function askFolderName(title, cur, done) {
        vm.ask2(title, I18n.t("Folders only arrange the list. The VMs themselves do not change."),
            [ { key: "name", label: I18n.t("Folder name"), value: cur } ],
            cur === "" ? I18n.t("Create") : I18n.t("Rename"),
            function(v) { if (vm.folderNameError(v.name, cur) === "") done(String(v.name).trim()); },
            function(v) { var e = vm.folderNameError(v.name, cur); return e === "" ? null : { error: e }; });
    }

    //  Arrastre en curso: null o { kind, name, label }. `dropAt` = { row, mode }.
    property var dragging: null
    property real dragY: 0
    property var dropAt: null

    // ---- diálogo genérico de campos ---------------------------------------
    //  Un solo diálogo reutilizable en vez de seis casi iguales (añadir disco,
    //  renombrar, clonar, carpeta compartida, insertar ISO…). `fields` es
    //  [{ key, label, value, numeric, placeholder }] y `act` recibe un objeto
    //  { key: valorEscrito }.
    property var prompt: null
    //  `preview` (opcional): función(valores) -> { text, warn, error }, que se
    //  recalcula con cada cambio y se enseña debajo de los campos; con `error`
    //  el botón de aceptar se apaga. Un campo con `showIf(valores)` solo se
    //  enseña cuando devuelve true, y oculto se entrega vacío.
    function ask2(title, note, fields, label, act, preview) {
        vm.prompt = { title: title, note: note, fields: fields, label: label, act: act,
                      preview: preview || null };
    }
    //  Sube con cada cambio de cualquier campo del diálogo: es lo que hace que
    //  `showIf` y la vista previa se recalculen.
    property int promptRev: 0
    //  Índice del primer campo de texto del diálogo (los de opciones no
    //  tienen cursor): ahí empieza el foco.
    function firstTextField() {
        var f = vm.prompt ? vm.prompt.fields : [];
        for (var i = 0; i < f.length; i++)
            if (f[i].choices === undefined || f[i].choices === null) return i;
        return -1;
    }
    function promptVals() {
        var vals = {}, f = vm.prompt ? vm.prompt.fields : [];
        for (var i = 0; i < f.length; i++) {
            var it = promptFields.itemAt(i);
            vals[f[i].key] = it ? String(it.text).trim() : "";
        }
        return vals;
    }
    //  Vista previa de "Crear red": qué dirección se queda el anfitrión y qué
    //  reparte el DHCP, ANTES de crear nada. Es el mismo Vm.netPlan() que usa
    //  createNetwork(), así que lo que se ve es exactamente lo que se crea.
    function netPreview(v) {
        if (v.mode === "internal")
            return { text: I18n.t("No host address and no DHCP: the host is not on this network, only the VMs are."),
                     warn: "", error: "" };
        var p = Vm.netPlan(v.mode, v.subnet, v.host, v.dhcp === "yes");
        if (p.error !== "") return { text: "", warn: "", error: p.error };
        var t = I18n.t("Host address") + ": " + p.host
              + (v.host === "" ? " (" + I18n.t("automatic") + ")" : "")
              + "  ·  " + p.cidr + "  ·  DHCP: "
              + (p.dhcp ? p.ranges.map(function(r) { return r.start + " – " + r.end; }).join(", ")
                        : I18n.t("off"));
        if (v.mode === "nat") t += "\n" + I18n.t("The host is the VMs' gateway to the internet at this address.");
        return { text: t, warn: p.warnings.join("\n"), error: "" };
    }
    //  "Cambiar de red" de UN adaptador: elige red de libvirt o puente del
    //  anfitrión y llama a Vm.setNicSource, que conserva el adaptador (misma
    //  MAC, mismo dispositivo en el invitado). Ver Vm.setNicSource.
    function askNicSource(nic) {
        var ch = [];
        for (var i = 0; i < Vm.networks.length; i++)
            ch.push({ key: "network:" + Vm.networks[i].name, label: Vm.networks[i].name,
                      note: vm.netModeLabel(Vm.networks[i].mode) });
        for (var j = 0; j < Vm.userBridges.length; j++)
            ch.push({ key: "bridge:" + Vm.userBridges[j], label: Vm.userBridges[j],
                      note: I18n.t("Host bridge: the VM sits directly on the physical network behind it.") });
        var cur = nic.type + ":" + nic.source;
        vm.ask2(I18n.t("Change the network of this adapter"),
            I18n.t("Same adapter, same MAC address: the guest keeps its network card and only the network behind it changes. On a running VM it is applied at once."),
            [ { key: "to", label: I18n.t("Connect it to"), value: cur, choices: ch } ],
            I18n.t("Change"),
            function(v) {
                var k = v.to.indexOf(":");
                if (k < 0 || v.to === cur) return;
                Vm.setNicSource(vm.selected, nic.mac, v.to.slice(0, k), v.to.slice(k + 1));
            });
    }
    //  Nombre legible del modo de una red. `hostonly`/`internal` no son
    //  palabras de libvirt: las deduce Vm mirando si hay <forward> y si hay
    //  <ip>, porque libvirt no las distingue por sí mismo.
    //  Modo de una red por su nombre, mirando la lista que ya tiene el servicio.
    //  ¿sigue estando la red `default`? Se mira la lista que ya trae el
    //  servicio; `net-list --all` incluye también las paradas, así que esto
    //  significa "no existe la definición", no "está apagada".
    //  Modelo con el que se crean los adaptadores NUEVOS (los dos botones de
    //  "Añadir adaptador", en red gestionada y en puente). Antes iba fijo a
    //  virtio, que en Windows es un adaptador sin driver.
    property string newNicModel: "virtio"
    property string newNicMode: "nat"
    //  Resumen de la VM elegida: SO, RAM, CPU, disco y red, en chips.
    readonly property var summaryChips: {
        if (!vm.sel) return [];
        var c = [];
        var os = Vm.detailOf === vm.selected ? Vm.osLabel(Vm.detail.os) : "";
        if (os !== "") c.push({ g: Icons.desktop, l: I18n.t("OS"), v: os });
        c.push({ g: Icons.server, l: "RAM", v: vm.fmtMem(vm.sel.maxMemKib) });
        c.push({ g: Icons.microchip, l: "CPU", v: vm.sel.vcpus + " vCPU" });
        if (Vm.detailOf === vm.selected) {
            var disks = Vm.detail.disks, gb = 0, n = 0;
            for (var i = 0; i < disks.length; i++)
                if (disks[i].device === "disk") { n++; gb += (disks[i].capacity || 0) / 1073741824; }
            if (n > 0) c.push({ g: Icons.drive, l: I18n.t("Disk"), v: (gb >= 10 ? Math.round(gb) : Math.round(gb * 10) / 10) + " GiB" + (n > 1 ? " (" + n + ")" : "") });
            var nics = Vm.detail.nics;
            if (nics.length > 0) {
                var m = vm.nicModeOf(nics[0]);
                var lbl = m === "nat" ? I18n.t("NAT") : m === "bridged" ? I18n.t("Bridged")
                        : m === "private" ? I18n.t("Private NAT") : nics[0].source;
                c.push({ g: Icons.ethernet, l: I18n.t("Network"), v: lbl + (nics[0].addrs.length ? " · " + nics[0].addrs[0].split("/")[0] : "")
                         + (nics.length > 1 ? " (+" + (nics.length - 1) + ")" : "") });
            } else c.push({ g: Icons.noNetwork, l: I18n.t("Network"), v: I18n.t("none") });
        }
        return c;
    }
    // System → «Opciones avanzadas» abierto: el TPM va en él.
    readonly property bool sysAdvOpen: sysFold.open
    readonly property bool hasDefaultNet: {
        for (var i = 0; i < Vm.networks.length; i++)
            if (Vm.networks[i].name === Vm.protectedNet) return true;
        return false;
    }
    function netModeOf(name) {
        for (var i = 0; i < Vm.networks.length; i++)
            if (Vm.networks[i].name === name) return Vm.networks[i].mode;
        return "nat";        // no está en la lista: el rótulo de siempre
    }
    function netModeLabel(m) {
        switch (m) {
        case "nat":      return I18n.t("NAT (out to the internet)");
        case "hostonly": return I18n.t("Host-only");
        case "internal": return I18n.t("Internal");
        case "route":    return I18n.t("Routed");
        case "bridge":   return I18n.t("Bridged");
        case "open":     return I18n.t("Open");
        }
        return m;
    }

    function fmtBytes(b) {
        if (!b) return "—";
        var u = ["B", "KiB", "MiB", "GiB", "TiB"], i = 0, v = b;
        while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
        return (i === 0 || v >= 10 ? Math.round(v) : v.toFixed(1)) + " " + u[i];
    }
    // Cifra corta de la derecha de la barra de progreso. Con bytes se enseñan
    // LOS DOS (hechos y totales) además del porcentaje: en una copia de 9 GB
    // saber que van 3,2 GB dice mucho más que un 35 % a secas.
    readonly property string progDetail: {
        if (Vm.progPct >= 0) return Math.round(Vm.progPct) + " %";
        if (Vm.progTotal > 0)
            return vm.fmtBytes(Vm.progDone) + " / " + vm.fmtBytes(Vm.progTotal)
                 + "   " + Math.round(Vm.progFraction * 100) + " %";
        if (Vm.progDone > 0) return vm.fmtBytes(Vm.progDone);
        return "";
    }

    // Aviso reutilizable: la VM está encendida y esto no se aplica en caliente.
    readonly property bool running: vm.sel && vm.sel.state === "running"

    onTabChanged: {
        if (vm.selected === "") return;
        if (vm.tab === "snapshots") Vm.snapshots_(vm.selected);
        else Vm.loadDetail(vm.selected);
        if (vm.tab === "ports") Vm.loadHostUsb();
    }

    //  Mientras esta ventana está abierta, el servicio escucha los eventos de
    //  libvirt (ver Vm.eventsWanted): así la lista se entera de lo que pase
    //  fuera del shell — apagar el invitado desde dentro, un `virsh destroy`
    //  desde otra terminal, un cuelgue. Se suelta al cerrar, y si no queda
    //  ninguna VM encendida el proceso que escucha desaparece.
    // Texto bajo los botones de la GPU dedicada (ver Vm.dgpu).
    // Aceleración 3D (ver Vm.dgpu): qué hace, o por qué está gris.
    // Pantalla: memoria de vídeo del modelo actual y si el invitado es Windows.
    readonly property bool vramModel: Vm.detail.video !== null
                                      && ["qxl", "vga", "vmvga", "bochs"].indexOf(Vm.detail.video.model) !== -1
    readonly property string vramNow: !Vm.detail.video ? ""
        : "" + Math.round((Vm.detail.video.model === "qxl" ? Vm.detail.video.vgamem : Vm.detail.video.vram) / 1024)
    readonly property bool selWin: /^win|microsoft\.com/.test(String(Vm.detail.os || ""))
    readonly property string pciWarning: I18n.t("While this VM runs, the GPU belongs to it: libvirt takes it from this computer at start and gives it back at shutdown. Nothing here may be using it (a game, CUDA, an app on the dedicated GPU); Vexyon checks that before starting. Install the GPU's own driver inside the guest. Its picture comes out of the GPU's own video outputs: a laptop's dedicated GPU usually has none, so the VM window keeps showing the virtual display.")
    function gpuVendor(v) {
        return v === "0x10de" ? "NVIDIA GPU" : v === "0x1002" ? "AMD GPU" : v === "0x8086" ? "Intel GPU" : "GPU " + v;
    }
    readonly property bool can3d: (Vm.dgpu.state === "on" || Vm.dgpu.state === "main")
                                  && Vm.dgpu.render !== "" && Vm.dgpu.gl3d !== "0"
    function dgpuNote() {
        var g = Vm.dgpu;
        if (g.state === "off") {
            var why = g.why === "envycontrol-integrated" ? I18n.t("envycontrol is in integrated mode")
                    : g.why === "supergfxctl-integrated" ? I18n.t("supergfxctl is in Integrated mode")
                    : g.why === "supergfxctl-vfio" ? I18n.t("supergfxctl has reserved it for passthrough, Vfio mode")
                    : g.driver === "vfio-pci" ? I18n.t("it is bound to vfio-pci, reserved for passthrough")
                    : I18n.t("no graphics driver is loaded for it");
            return I18n.t("Dedicated GPU is currently disabled") + ": " + why + ". "
                 + I18n.t("3D acceleration needs it; the normal start works as always.");
        }
        if (g.render === "")
            return I18n.t("3D acceleration is not available: the GPU has no render node (/dev/dri/renderD*).");
        if (g.gl3d === "0")
            return I18n.t("3D acceleration is not available: this QEMU was built without 3D display support. The QEMU the Vexyon installer sets up has it (qemu-desktop on Arch, qemu_kvm on NixOS).");
        return I18n.t("Start with 3D acceleration: the VM draws its graphics on %1 for that start only, whatever is set in Display → 3D acceleration. Linux guests only: Windows has no 3D driver for it and shows a basic display.")
                   .arg(g.name !== "" ? g.name : I18n.t("the GPU"));
    }

    property bool _watching: false
    function _watch(on) {
        if (on === vm._watching) return;
        vm._watching = on;
        if (on) Vm.addWatcher(); else Vm.removeWatcher();
    }
    Component.onDestruction: vm._watch(false)

    onVisibleChanged: {
        if (visible) {
            Vm.prime();      // recuerda la petición si Config aún no está lista
            vm._watch(true);
            Vm.refresh();
            Vm.detectGpu();  // ¿hay GPU para la aceleración 3D? Una vez por apertura
            if (vm.selected !== "") Vm.loadDetail(vm.selected);
        } else {
            vm._watch(false);
            // Cerrar (botón X o Super+Q): Qt pone visible=false. Resincronizar
            // el bus de paneles, si no `Panels.vmManager` queda en true y la
            // ventana no vuelve a abrirse (mismo arreglo que Ajustes).
            if (Panels.vmManager) Panels.vmManager = false;
            vm.confirm = null;
            vm.creating = false;
            vm.prompt = null;
        }
    }

    // Al terminar cualquier acción: si la VM seleccionada ha desaparecido
    // (borrada), soltar la selección. POR EVENTO, no por temporizador.
    Connections {
        target: Vm
        function onRefreshed() {
            if (vm.selected !== "" && !Vm.nameTaken(vm.selected)) {
                vm.selected = "";
                vm.showDetail = false;
            }
            if (vm.selected === "" && !vm.narrow && Vm.vms.length > 0) {
                vm.selected = vm.firstVm();
                Vm.loadDetail(vm.selected);
            }
        }
        function onActionDone(action, ok) {
            //  pick(), no solo `selected`: sin loadDetail las pestañas seguían
            //  enseñando el hardware de la VM que estaba elegida antes.
            if (ok && action === "create") { vm.creating = false; vm.pick(vm.newName); }
            // Tras renombrar, la VM vieja ya no existe: soltar la selección para
            // que onRefreshed elija la primera y no se quede apuntando a un
            // nombre muerto.
            if (ok && (action === "rename")) { vm.selected = ""; vm.showDetail = false; }
            //  Carpetas: la VM renombrada se queda en su sitio, el clon va
            //  detrás del original y una VM borrada sale del árbol.
            var pt = vm._pendTree;
            if (pt && pt.op === action) {
                vm._pendTree = null;
                if (ok) vm.treeAfterAction(pt.op, pt.from, pt.to);
            }
            //  Con un diagnóstico de redes a la vista, se rehace tras cada acción
            //  de red o de adaptador para no enseñar algo ya arreglado. Por
            //  evento, nunca con temporizador.
            if (Vm.netDiagRan && (action.indexOf("net-") === 0 || action.indexOf("nic-") === 0))
                Vm.diagnoseNetworks();
        }
    }

    // ---- estado de los diálogos -------------------------------------------
    //  `confirm` = null o { title, body, danger, label, act }. TODA acción
    //  destructiva (apagado forzado, reinicio en frío, borrar VM, borrar
    //  snapshot) pasa obligatoriamente por aquí: el usuario ya se ha llevado un
    //  `virsh reset` por delante sin querer.
    property var confirm: null
    function ask(title, body, label, danger, act) {
        vm.confirm = { title: title, body: body, label: label, danger: danger, act: act };
    }

    property bool creating: false
    property string newName: ""

    function stateColor(s) {
        return s === "running" ? Theme.green
             : s === "paused"  ? Theme.yellow
             : s === "shut off" ? Theme.overlay2 : Theme.subtext0;
    }
    function stateLabel(s) {
        return s === "running"  ? I18n.t("Running")
             : s === "paused"   ? I18n.t("Paused")
             : s === "shut off" ? I18n.t("Shut off")
             : s === "crashed"  ? I18n.t("Crashed") : s;
    }
    function fmtMem(kib) {
        if (!kib) return "—";
        var mib = Math.round(kib / 1024);
        return mib >= 1024 ? (mib / 1024).toFixed(mib % 1024 === 0 ? 0 : 1) + " GiB" : mib + " MiB";
    }

    // ---- botón de acción reutilizable -------------------------------------
    //  Mide su propio texto: sin anchos fijos, así una etiqueta traducida más
    //  larga (ES) no se recorta nunca.
    component ActBtn : Rectangle {
        id: ab
        property string glyph: ""
        property string label: ""
        property color tint: Theme.text
        property bool danger: false
        property bool enabled: true
        signal clicked()
        implicitHeight: 32
        implicitWidth: abRow.implicitWidth + 22
        radius: Theme.radius
        opacity: ab.enabled ? 1 : 0.4
        color: !ab.enabled ? Theme.surface0
             : abMa.pressed ? Theme.surface2
             : abMa.containsMouse ? (ab.danger ? Qt.rgba(Theme.red.r, Theme.red.g, Theme.red.b, 0.18) : Theme.surface1)
             : Theme.surface0
        border.width: 1
        border.color: ab.danger && abMa.containsMouse ? Theme.red : Theme.overlay0
        Behavior on color { ColorAnimation { duration: Theme.dur(120) } }
        scale: abMa.pressed && ab.enabled ? 0.96 : 1
        Behavior on scale { NumberAnimation { duration: Theme.dur(90); easing.type: Theme.easing } }
        RowLayout {
            id: abRow
            anchors.centerIn: parent
            spacing: 7
            Text {
                visible: ab.glyph !== ""
                text: ab.glyph; color: ab.tint
                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
            }
            Text {
                visible: ab.label !== ""
                text: ab.label; color: ab.danger ? Theme.red : Theme.text
                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
            }
        }
        MouseArea {
            id: abMa
            anchors.fill: parent; hoverEnabled: true
            enabled: ab.enabled
            cursorShape: Qt.PointingHandCursor
            onClicked: ab.clicked()
        }
    }

    // Cabecera de sección dentro de una pestaña.
    component Sec : Text {
        Layout.fillWidth: true
        Layout.topMargin: 8
        color: Theme.subtext1
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSize - 2
        font.bold: true
    }

    // Aviso en línea. `tone`: "info" (gris) o "warn" (ámbar, con icono) — se
    // usa para todo lo que necesita algo del INVITADO o no se aplica en vivo,
    // que es justo lo que no puede quedar implícito.
    component Note : RowLayout {
        id: nt
        property string text: ""
        property string tone: "info"
        Layout.fillWidth: true
        spacing: 8
        Text {
            Layout.alignment: Qt.AlignTop
            visible: nt.tone === "warn"
            text: Icons.info
            color: Theme.yellow
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSize - 2
        }
        Text {
            Layout.fillWidth: true
            text: nt.text
            color: nt.tone === "warn" ? Theme.yellow : Theme.subtext0
            wrapMode: Text.Wrap
            font.family: Theme.fontFamily
            font.pixelSize: Theme.fontSize - 3
        }
    }

    // ---- campo de texto reutilizable ---------------------------------------
    component Field : Rectangle {
        id: fld
        property string label: ""
        property alias text: fi.text
        property string placeholder: ""
        property bool numeric: false
        property bool secret: false
        property bool valid: true
        // "" = campo normal; "file"/"folder"/"save" añaden un botón de examinar
        // que abre el gestor de archivos de Vexyon como selector
        // (FilePicker.ask), el mismo que usan las apps por el portal.
        property string pick: ""
        // Qué tipo de fichero busca este campo: "iso" | "disk" | "ova" | "xml".
        // Solo sirve para acotar lo que enseña el selector; el campo se sigue
        // pudiendo escribir a mano y admite cualquier ruta.
        property string pickKind: ""
        //  Intro en el campo (el diálogo que lo use decide qué hace) y Esc.
        //  Tab / Mayús+Tab pasan al campo siguiente / anterior.
        signal accepted()
        signal escaped()
        function focusInput() { fi.forceActiveFocus(); }
        Layout.fillWidth: true
        implicitHeight: 56
        radius: Theme.radius
        color: Theme.surface0
        border.width: 1
        border.color: !fld.valid ? Theme.red : (fi.activeFocus ? Theme.accent : Theme.overlay0)
        Behavior on border.color { ColorAnimation { duration: Theme.dur(120) } }
        ColumnLayout {
            anchors.fill: parent
            anchors.leftMargin: 12; anchors.rightMargin: 12
            anchors.topMargin: 7; anchors.bottomMargin: 7
            spacing: 1
            Text {
                text: fld.label; color: Theme.subtext0
                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
            }
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 6
                TextInput {
                    id: fi
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    color: Theme.text
                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                    selectionColor: Theme.accent
                    selectedTextColor: Theme.onAccent
                    clip: true
                    verticalAlignment: TextInput.AlignVCenter
                    validator: fld.numeric ? intVal : null
                    echoMode: fld.secret ? TextInput.Password : TextInput.Normal
                    activeFocusOnTab: true
                    onAccepted: fld.accepted()
                    Keys.onEscapePressed: fld.escaped()
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: fi.text === ""
                        text: fld.placeholder; color: Theme.overlay1
                        font: fi.font
                    }
                }
                IconButton {
                    visible: fld.pick !== ""
                    Layout.alignment: Qt.AlignVCenter
                    icon: fld.pick === "folder" ? Icons.folder : Icons.documents
                    iconColor: Theme.subtext0
                    implicitWidth: 26; implicitHeight: 26
                    onClicked: vm.openPicker(fld)
                }
            }
        }
    }

    // ---- selector de ficheros --------------------------------------------
    //  Escribir rutas a mano era la fuente de todo el problema de la `~`. Con
    //  el selector la ruta llega SIEMPRE absoluta y existente.
    //  `selectedFile` es una URL file:// — hay que quitarle el esquema antes de
    //  que la vea libvirt.
    property var pickTarget: null

    // Filtros por tipo de campo, para no hacer rebuscar entre todo el disco.
    // Las extensiones van en minúscula Y mayúscula a propósito: el diálogo NO
    // nativo de Qt casa los comodines respetando mayúsculas, y una ISO bajada
    // de una web perfectamente puede llamarse `.ISO`.
    // La última entrada es SIEMPRE "todos los ficheros": una imagen con un
    // nombre raro tiene que poder elegirse igual.
    function pickFilters(kind) {
        var all = I18n.t("All files") + " (*)";
        switch (kind) {
        case "iso":
            return [ I18n.t("Disk images") + " (*.iso *.ISO *.img *.IMG)",
                     I18n.t("ISO images") + " (*.iso *.ISO)", all ];
        case "disk":
            return [ I18n.t("Disk images")
                     + " (*.qcow2 *.QCOW2 *.img *.IMG *.raw *.RAW *.vmdk *.VMDK *.vdi *.VDI *.qed *.vhd *.vhdx)",
                     all ];
        case "ova":
            return [ I18n.t("Virtual machine archives") + " (*.ova *.OVA)", all ];
        case "xml":
            return [ I18n.t("libvirt domain XML") + " (*.xml *.XML)", all ];
        default:
            return [ all ];
        }
    }

    //  Empieza donde apunta el campo (su carpeta, o él mismo si es una
    //  carpeta); vacío, en la carpeta personal. Guardar propone el nombre que
    //  ya tenga escrito.
    function openPicker(field) {
        vm.pickTarget = field;
        var cur = Vm.expandPath(String(field.text || "").trim());
        var abs = cur.charAt(0) === "/";
        var mode = field.pick === "folder" ? "folder" : field.pick === "save" ? "save" : "file";
        var dir = !abs ? Quickshell.env("HOME")
                : mode === "folder" ? cur : cur.substring(0, cur.lastIndexOf("/")) || "/";
        FilePicker.ask({
            mode: mode,
            dir: dir,
            title: mode === "folder" ? "Choose a folder" : "Choose a file",
            name: mode === "save" && abs ? cur.substring(cur.lastIndexOf("/") + 1) : "",
            filters: mode === "folder" ? [] : FilePicker.filtersFrom(vm.pickFilters(field.pickKind))
        }, function(paths) {
            // el campo puede haberse ido (diálogo cerrado) mientras se elegía
            if (paths && vm.pickTarget === field) { try { field.text = paths[0]; } catch (e) {} }
        });
    }
    IntValidator { id: intVal; bottom: 1; top: 999999 }

    // ---- modo experto -------------------------------------------------------
    //  Lo técnico (MAC, IPs, modelos, XML, línea de QEMU) no estorba por
    //  defecto: va en los bloques «Opciones avanzadas», que con el modo
    //  experto salen ya abiertos. Se recuerda en shell.json (vm.expert).
    readonly property bool expert: Config.get("vm", "expert", false) === true
    function setExpert(on) { Config.set("vm", "expert", on === true); }

    // Bloque plegable «Opciones avanzadas»: cerrado por defecto, abierto en
    // modo experto; el usuario lo puede abrir o cerrar a mano.
    component Fold : ColumnLayout {
        id: fd
        property string title: I18n.t("Advanced options")
        property bool open: vm.expert
        default property alias body: fdBody.data
        Layout.fillWidth: true
        spacing: 8
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 30
            radius: Theme.radius
            color: fdMa.containsMouse ? Theme.surface1 : "transparent"
            RowLayout {
                anchors.fill: parent; anchors.leftMargin: 4; spacing: 6
                Text {
                    text: fd.open ? Icons.chevronDown : Icons.chevronRight
                    color: Theme.subtext0; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                }
                Text {
                    Layout.fillWidth: true
                    text: fd.title; color: Theme.subtext1
                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2; font.bold: true
                }
            }
            MouseArea { id: fdMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: fd.open = !fd.open }
        }
        ColumnLayout {
            id: fdBody
            Layout.fillWidth: true
            Layout.leftMargin: 10
            visible: fd.open
            spacing: 8
        }
    }

    // ---- modos de adaptador (fase 1) ----------------------------------------
    //  nat | bridged | private | other — lo que el adaptador ES para el usuario.
    function nicModeOf(nic) {
        if (nic.type === "user") return "private";
        if (nic.type === "network" && nic.source === "default") return "nat";
        if (nic.type === "network" && nic.source === Vm.lanNet) return "bridged";
        return "other";
    }
    readonly property var nicModeOptions: [
        { key: "nat", label: I18n.t("NAT") },
        { key: "bridged", label: I18n.t("Bridged"), off: Vm.hostIfacesRead && Vm.lanState !== "ok" },
        { key: "private", label: I18n.t("Private NAT + port forwarding") },
        { key: "other", label: I18n.t("Other network…") }
    ]
    function nicModeText(mode, nic) {
        switch (mode) {
        case "nat": return I18n.t("Shares this computer's connection. VMs on NAT see each other, and this computer reaches them by their address.");
        case "bridged":
            if (Vm.lanState !== "ok")
                return I18n.t("On your local network with its own address from your router.");
            return I18n.t("On your local network with its own address from your router, through the wired card %1. Other computers and VMs reach it; this computer itself cannot (a limit of how the bridge is made, which never touches this computer's own connection).").arg(Vm.lanIface);
        case "private": return I18n.t("This VM alone behind this computer's address, like VirtualBox's NAT. Reach it through forwarded ports. Docker and the firewall do not affect it.");
        }
        return I18n.t("On the libvirt network or host bridge \"%1\".").arg(nic ? nic.source : "");
    }
    //  Por qué no se puede el puente aquí, con la alternativa.
    readonly property string lanWhyNot: {
        switch (Vm.lanState) {
        case "wifi": return I18n.t("This computer is on Wi-Fi only. A bridge does not work over Wi-Fi: the access point accepts only your card's own address. To reach the VM from other computers, use Private NAT with port forwarding.");
        case "nocable": return I18n.t("The wired network card has no cable connected. Plug it in to use bridged mode, or use Private NAT with port forwarding.");
        case "none": return I18n.t("This computer has no wired network card. Use Private NAT with port forwarding to reach the VM from other computers.");
        }
        return "";
    }

    // ---- selector segmentado (firmware, red…) ------------------------------
    component Segmented : Flow {
        id: seg
        property var options: []      // [{ key, label }]
        property string value: ""
        signal picked(string key)
        spacing: 6
        Repeater {
            model: seg.options
            delegate: Rectangle {
                required property var modelData
                readonly property bool on: modelData.key === seg.value
                readonly property bool off: modelData.off === true
                opacity: off && !on ? 0.4 : 1
                implicitWidth: segTxt.implicitWidth + 22
                implicitHeight: 30
                radius: Theme.radius
                color: on ? Theme.accent : (sMa.containsMouse ? Theme.surface2 : Theme.surface0)
                border.width: 1
                border.color: on ? Theme.accent : Theme.overlay0
                Behavior on color { ColorAnimation { duration: Theme.dur(120) } }
                Text {
                    id: segTxt
                    anchors.centerIn: parent
                    text: modelData.label
                    color: parent.on ? Theme.onAccent : Theme.text
                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                }
                MouseArea {
                    id: sMa
                    anchors.fill: parent; hoverEnabled: true
                    cursorShape: parent.off ? Qt.ArrowCursor : Qt.PointingHandCursor
                    onClicked: if (!parent.off) seg.picked(modelData.key)
                }
            }
        }
    }

    // ======================================================================
    //  Cuerpo
    // ======================================================================
    Rectangle {
        id: vmBody
        anchors.fill: parent
        color: Theme.base

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // ---------------- cabecera ----------------
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 52
                color: Theme.mantle
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14; anchors.rightMargin: 10
                    spacing: 10

                    // atrás (solo en estrecho, viendo el detalle)
                    IconButton {
                        visible: vm.narrow && vm.showDetail
                        icon: Icons.back
                        onClicked: vm.showDetail = false
                    }
                    Text {
                        text: Icons.desktop; color: Theme.accent
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 5
                        visible: !(vm.narrow && vm.showDetail)
                    }
                    Text {
                        Layout.fillWidth: true
                        text: (vm.narrow && vm.showDetail && vm.selected !== "")
                              ? vm.selected : I18n.t("Virtual machines")
                        color: Theme.text
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 3
                        font.bold: true
                        elide: Text.ElideRight
                    }
                    // Indicador de trabajo en curso: sustituye a cualquier
                    // tentación de sondear "¿ya?" con un temporizador.
                    Text {
                        visible: Vm.busy
                        text: I18n.t("Working…"); color: Theme.subtext0
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                    }
                    //  Modo experto: abre de entrada todos los «Opciones
                    //  avanzadas» y enseña el XML y la línea de QEMU.
                    Rectangle {
                        implicitWidth: exRow.implicitWidth + 16; implicitHeight: 28
                        radius: Theme.radius
                        color: vm.expert ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.2)
                                         : (exMa.containsMouse ? Theme.surface1 : "transparent")
                        border.width: 1; border.color: vm.expert ? Theme.accent : Theme.overlay0
                        RowLayout {
                            id: exRow
                            anchors.centerIn: parent
                            spacing: 6
                            Text { text: Icons.sliders; color: vm.expert ? Theme.accent : Theme.subtext0; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2 }
                            Text { text: I18n.t("Expert mode"); color: vm.expert ? Theme.text : Theme.subtext0; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2 }
                        }
                        MouseArea { id: exMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: vm.setExpert(!vm.expert) }
                    }
                    //  Redes de libvirt del anfitrión: no son de ninguna VM.
                    IconButton {
                        icon: Icons.ethernet
                        iconColor: vm.tab === "networks" ? Theme.accent : Theme.text
                        onClicked: {
                            if (vm.tab === "networks") { vm.tab = vm.prevTab; return; }
                            vm.prevTab = vm.tab;
                            vm.tab = "networks";
                            if (vm.narrow) vm.showDetail = true;
                        }
                    }
                    IconButton {
                        icon: Icons.plus
                        iconColor: Theme.accent
                        onClicked: { vm.newName = ""; vm.creating = true; }
                    }
                    //  Carpeta nueva para ordenar la lista.
                    IconButton {
                        icon: Icons.folder
                        visible: Vm.vms.length > 0
                        onClicked: vm.ctxAction("newfolder", "", null)
                    }
                    IconButton {
                        icon: Icons.archive
                        onClicked: vm.ask2(I18n.t("Import a VM from an .ova"),
                            I18n.t("Reads a VirtualBox/VMware .ova. Its disk is converted to qcow2 and a new VM is defined. Network, sound and USB are approximated — check them before the first boot."),
                            [ { key: "path", label: I18n.t("Path to the .ova file"), pick: "file", pickKind: "ova", value: "" },
                              { key: "name", label: I18n.t("Name for the new VM"), value: "imported" },
                              { key: "bus", label: I18n.t("Disk controller"), value: "auto",
                                choices: [
                                  { key: "auto", label: I18n.t("From the .ova (recommended)"),
                                    note: I18n.t("Keeps the controller the .ova declares. This is what the guest already has drivers for.") },
                                  { key: "sata", label: I18n.t("SATA") },
                                  { key: "ide",  label: I18n.t("IDE") },
                                  { key: "virtio", label: I18n.t("virtio (fastest, needs drivers)"),
                                    note: I18n.t("Fastest, but a guest without virtio storage drivers will not boot — Windows shows INACCESSIBLE_BOOT_DEVICE. Inject the drivers first.") } ] } ],
                            I18n.t("Import"),
                            function(v) {
                                if (v.path !== "" && v.name !== "" && Vm.validName(v.name) && !Vm.nameTaken(v.name))
                                    Vm.importOva(v.path, v.name, v.bus);
                            })
                    }
                    IconButton {
                        icon: Icons.up
                        onClicked: vm.ask2(I18n.t("Import a VM definition"),
                            I18n.t("Defines a VM from a libvirt domain XML file. The disks it refers to must already exist."),
                            [ { key: "path", label: I18n.t("Path to the .xml file"), pick: "file", pickKind: "xml",
                                value: Quickshell.env("HOME") + "/" } ],
                            I18n.t("Import"),
                            function(v) { if (v.path !== "") Vm.importVm(v.path); })
                    }
                    IconButton { icon: Icons.refresh; onClicked: Vm.refresh() }
                    IconButton { icon: Icons.close; onClicked: Panels.close("vmManager") }
                }
            }
            Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Theme.surface1 }

            // ---------------- progreso de una operación larga ----------------
            //  Importar o exportar un .ova mueve gigabytes y tarda minutos: sin
            //  esto se pulsa el botón y la ventana se queda quieta, sin decir si
            //  va, por dónde va ni cuánto falta.
            //
            //  Vive AQUÍ, en la cabecera de la ventana donde se lanzó la
            //  operación, y NO es un diálogo: no tapa nada, no roba el foco y se
            //  puede seguir mirando el resto del gestor (y cerrar la ventana: la
            //  operación no la lleva la ventana, la lleva el servicio, así que
            //  sigue y al volver a abrir el progreso sigue ahí).
            //
            //  Todo lo que enseña viene de las líneas que escribe la propia
            //  operación mientras copia. NO hay temporizador ni nadie mirando
            //  cuánto ha crecido un fichero.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: visible ? progCol.implicitHeight + 18 : 0
                visible: Vm.progressing
                color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.12)
                ColumnLayout {
                    id: progCol
                    anchors.fill: parent
                    anchors.leftMargin: 14; anchors.rightMargin: 14
                    anchors.topMargin: 9;   anchors.bottomMargin: 9
                    spacing: 6
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        Text {
                            Layout.fillWidth: true
                            text: (Vm.progSteps > 0
                                   ? I18n.t("Step") + " " + Vm.progStep + "/" + Vm.progSteps + " · " : "")
                                  + I18n.t(Vm.phaseText(Vm.progPhase))
                            color: Theme.text
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            elide: Text.ElideRight
                        }
                        Text {
                            text: vm.progDetail
                            color: Theme.subtext0
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        }
                    }
                    // Determinada cuando la fase sabe cuánto queda. Cuando no lo
                    // sabe se deja una franja apagada a lo ancho: es honesto, y
                    // desde luego mejor que inventarse un porcentaje.
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 6
                        radius: 3
                        color: Theme.surface1
                        Rectangle {
                            height: parent.height
                            radius: parent.radius
                            width: Vm.progFraction >= 0 ? parent.width * Vm.progFraction : parent.width
                            color: Vm.progFraction >= 0 ? Theme.accent : Theme.surface2
                            Behavior on width { NumberAnimation { duration: 140 } }
                        }
                    }
                }
            }

            // ---------------- operación larga terminada BIEN ----------------
            //  Contrapunto de la banda roja: una exportación que tarda cinco
            //  minutos tiene que decir "ya está, y está aquí", no simplemente
            //  dejar de enseñar la barra.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: visible ? okTxt.implicitHeight + 16 : 0
                visible: Vm.lastSuccess !== ""
                color: Qt.rgba(Theme.green.r, Theme.green.g, Theme.green.b, 0.14)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14; anchors.rightMargin: 8
                    spacing: 8
                    Text {
                        id: okTxt
                        Layout.fillWidth: true
                        text: Vm.lastSuccess; color: Theme.green
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        wrapMode: Text.Wrap
                    }
                    IconButton { icon: Icons.close; iconColor: Theme.green; onClicked: Vm.lastSuccess = "" }
                }
            }

            // ---------------- error de la última acción ----------------
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: visible ? errTxt.implicitHeight + 16 : 0
                visible: Vm.lastError !== ""
                color: Qt.rgba(Theme.red.r, Theme.red.g, Theme.red.b, 0.14)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14; anchors.rightMargin: 8
                    spacing: 8
                    Text {
                        id: errTxt
                        Layout.fillWidth: true
                        text: Vm.lastError; color: Theme.red
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        wrapMode: Text.Wrap
                    }
                    IconButton { icon: Icons.close; iconColor: Theme.red; onClicked: Vm.lastError = "" }
                }
            }

            // ---------------- aviso "guardado, pero no en caliente" ----------------
            //  NO es un error: la config se guardó. Distinto color y distinto
            //  texto justamente para que no se confunda con un fallo.
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: visible ? noteTxt.implicitHeight + 16 : 0
                visible: Vm.lastNote !== ""
                color: Qt.rgba(Theme.yellow.r, Theme.yellow.g, Theme.yellow.b, 0.14)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 14; anchors.rightMargin: 8
                    spacing: 8
                    Text {
                        id: noteTxt
                        Layout.fillWidth: true
                        text: Vm.noteText(Vm.lastNote); color: Theme.yellow
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        wrapMode: Text.Wrap
                    }
                    IconButton { icon: Icons.close; iconColor: Theme.yellow; onClicked: Vm.lastNote = "" }
                }
            }

            // ---------------- contenido ----------------
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // ---- lista de VMs ----
                Item {
                    Layout.fillHeight: true
                    Layout.preferredWidth: vm.narrow ? -1 : vm.listW
                    Layout.fillWidth: vm.narrow
                    visible: !vm.narrow || !vm.showDetail

                    ColumnLayout {
                        anchors.fill: parent
                        spacing: 0

                        // libvirt no responde / falta algo
                        Item {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            visible: Vm.detected && !Vm.requirementsMet
                            ColumnLayout {
                                anchors.centerIn: parent
                                width: Math.min(parent.width - 32, 380)
                                spacing: 10
                                Text {
                                    Layout.fillWidth: true
                                    text: Icons.info; color: Theme.yellow
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 10
                                    horizontalAlignment: Text.AlignHCenter
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("libvirt is not ready on this system.")
                                    color: Theme.text; wrapMode: Text.Wrap
                                    horizontalAlignment: Text.AlignHCenter
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("Settings → Virtualization shows exactly what is missing and how to fix it.")
                                    color: Theme.subtext0; wrapMode: Text.Wrap
                                    horizontalAlignment: Text.AlignHCenter
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                }
                                ActBtn {
                                    Layout.alignment: Qt.AlignHCenter
                                    glyph: Icons.gear; label: I18n.t("Open Settings")
                                    onClicked: { Panels.close("vmManager"); Panels.openSettingsAt("virtualization"); }
                                }
                            }
                        }

                        // lista vacía
                        Item {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            visible: Vm.requirementsMet && Vm.vms.length === 0
                            ColumnLayout {
                                anchors.centerIn: parent
                                width: Math.min(parent.width - 32, 320)
                                spacing: 10
                                Text {
                                    Layout.fillWidth: true
                                    text: Icons.desktop; color: Theme.overlay1
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 14
                                    horizontalAlignment: Text.AlignHCenter
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("No virtual machines yet")
                                    color: Theme.subtext0; wrapMode: Text.Wrap
                                    horizontalAlignment: Text.AlignHCenter
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                }
                                ActBtn {
                                    Layout.alignment: Qt.AlignHCenter
                                    glyph: Icons.plus; label: I18n.t("Create a VM")
                                    tint: Theme.accent
                                    onClicked: { vm.newName = ""; vm.creating = true; }
                                }
                            }
                        }

                        //  Filas: carpetas (plegables) y VMs. Clic derecho o ⋮
                        //  abre el menú; mantener pulsado y arrastrar mueve una
                        //  VM (a otro sitio o dentro de una carpeta) o una
                        //  carpeta entera.
                        ListView {
                            id: vmList
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            visible: Vm.vms.length > 0
                            clip: true
                            spacing: 4
                            topMargin: 8; bottomMargin: 8
                            leftMargin: 8; rightMargin: 8
                            model: vm.rows
                            boundsBehavior: Flickable.StopAtBounds
                            interactive: vm.dragging === null

                            //  Dónde caería lo arrastrado si se suelta en `y`
                            //  (coordenadas de la vista).
                            function dropFor(y) {
                                var cy = y + vmList.contentY;
                                var idx = vmList.indexAt(vmList.width / 2, cy);
                                if (idx < 0) {
                                    // entre filas o por debajo de la última; en el hueco
                                    // de abajo = al final de la lista, fuera de carpeta
                                    if (vm.rows.length === 0) return null;
                                    var last = vmList.itemAtIndex(vm.rows.length - 1);
                                    if (last && cy > last.y + last.height) return { row: vm.rows.length - 1, mode: "end" };
                                    idx = vmList.indexAt(vmList.width / 2, cy + vmList.spacing);
                                    if (idx < 0) return null;
                                }
                                var it = vmList.itemAtIndex(idx), r = vm.rows[idx];
                                if (!it || !r) return null;
                                var f = (cy - it.y) / Math.max(1, it.height);
                                if (vm.dragging.kind === "vm" && r.kind === "folder" && f >= 0.3)
                                    return { row: idx, mode: "into" };
                                // la última VM de una carpeta abierta: su mitad de abajo
                                // la deja aún dentro; para sacarla, encima de la siguiente fila
                                return { row: idx, mode: f < 0.5 ? "before" : "after" };
                            }
                            function dragMove(y) {
                                vm.dragY = y;
                                vm.dropAt = vmList.dropFor(y);
                                // desplazar al acercarse a los bordes
                                if (y < 24) vmList.contentY = Math.max(-vmList.topMargin, vmList.contentY - 12);
                                else if (y > vmList.height - 24)
                                    vmList.contentY = Math.max(-vmList.topMargin,
                                        Math.min(vmList.contentHeight - vmList.height + vmList.bottomMargin, vmList.contentY + 12));
                            }
                            function dragEnd() {
                                var d = vm.dragging, at = vm.dropAt;
                                vm.dragging = null; vm.dropAt = null;
                                if (d && at && vm.rows[at.row]) {
                                    var tgt = vm.rows[at.row];
                                    Qt.callLater(function() { vm.dropOn(d.kind, d.name, tgt, at.mode); });
                                }
                            }

                            // fondo: clic derecho en el hueco = carpeta nueva
                            MouseArea {
                                id: listBg
                                parent: vmList
                                anchors.fill: parent
                                z: -1
                                acceptedButtons: Qt.RightButton
                                onClicked: function(mouse) { vm.openCtx(listBg, mouse.x, mouse.y, "bg", ""); }
                            }

                            delegate: Item {
                                id: vrow
                                required property var modelData
                                required property int index
                                readonly property bool isFolder: modelData.kind === "folder"
                                readonly property string rowName: isFolder ? modelData.name : modelData.vm.name
                                readonly property bool isSel: !isFolder && modelData.vm.name === vm.selected
                                readonly property bool inFolder: !isFolder && modelData.folder !== ""
                                readonly property bool isDragged: vm.dragging !== null
                                    && vm.dragging.kind === modelData.kind && vm.dragging.name === rowName
                                readonly property string dropMode: vm.dropAt && vm.dropAt.row === index ? vm.dropAt.mode : ""
                                width: ListView.view.width - 16
                                height: isFolder ? 36 : 54

                                Rectangle {
                                    id: vbox
                                    anchors.fill: parent
                                    anchors.leftMargin: vrow.inFolder ? 16 : 0
                                    radius: Theme.radius
                                    opacity: vrow.isDragged ? 0.4 : 1
                                    color: vrow.isFolder
                                           ? (vrow.dropMode === "into" ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                              : vMa.containsMouse ? Theme.surface1 : "transparent")
                                           : vrow.isSel ? Theme.accent
                                           : (vMa.containsMouse ? Theme.surface1 : Theme.surface0)
                                    border.width: vrow.dropMode === "into" ? 1 : 0
                                    border.color: Theme.accent
                                    Behavior on color { ColorAnimation { duration: Theme.dur(120) } }

                                    // ---- carpeta ----
                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 8; anchors.rightMargin: 32
                                        spacing: 8
                                        visible: vrow.isFolder
                                        Text {
                                            text: vrow.isFolder && vrow.modelData.open ? Icons.chevronDown : Icons.chevronRight
                                            color: Theme.subtext0
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                        }
                                        Text {
                                            text: Icons.folder; color: Theme.accent
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            text: vrow.isFolder ? vrow.modelData.name : ""
                                            color: Theme.text; elide: Text.ElideRight
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1; font.bold: true
                                        }
                                        //  Plegada, dice cuántas lleva y cuántas
                                        //  están encendidas: no se pierde de vista
                                        //  una VM en marcha.
                                        Rectangle {
                                            visible: vrow.isFolder && vrow.modelData.running > 0
                                            Layout.alignment: Qt.AlignVCenter
                                            width: 8; height: 8; radius: 4
                                            color: Theme.green
                                        }
                                        Text {
                                            text: !vrow.isFolder ? ""
                                                  : vrow.modelData.running > 0
                                                    ? vrow.modelData.running + "/" + vrow.modelData.count
                                                    : String(vrow.modelData.count)
                                            color: Theme.subtext0
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                        }
                                    }

                                    // ---- VM ----
                                    RowLayout {
                                        anchors.fill: parent
                                        anchors.leftMargin: 12; anchors.rightMargin: 30
                                        spacing: 10
                                        visible: !vrow.isFolder
                                        Rectangle {
                                            Layout.alignment: Qt.AlignVCenter
                                            width: 9; height: 9; radius: 4.5
                                            color: vrow.isFolder ? "transparent" : vm.stateColor(vrow.modelData.vm.state)
                                        }
                                        ColumnLayout {
                                            Layout.fillWidth: true
                                            spacing: 1
                                            Text {
                                                Layout.fillWidth: true
                                                text: vrow.isFolder ? "" : vrow.modelData.vm.name
                                                color: vrow.isSel ? Theme.onAccent : Theme.text
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                font.bold: true
                                                elide: Text.ElideRight
                                            }
                                            Text {
                                                Layout.fillWidth: true
                                                text: vrow.isFolder ? ""
                                                      : vm.stateLabel(vrow.modelData.vm.state) + " · "
                                                        + vrow.modelData.vm.vcpus + " vCPU · "
                                                        + vm.fmtMem(vrow.modelData.vm.maxMemKib)
                                                color: vrow.isSel ? Theme.onAccent : Theme.subtext0
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                elide: Text.ElideRight
                                                opacity: vrow.isSel ? 0.85 : 1
                                            }
                                        }
                                    }

                                    MouseArea {
                                        id: vMa
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: vm.dragging ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                                        property real px: 0
                                        property real py: 0
                                        property bool moved: false
                                        onPressed: function(mouse) { px = mouse.x; py = mouse.y; moved = false; }
                                        onPositionChanged: function(mouse) {
                                            if (!pressed || !(mouse.buttons & Qt.LeftButton)) return;
                                            var p = vMa.mapToItem(vmList, mouse.x, mouse.y);
                                            if (vm.dragging === null) {
                                                if (Math.abs(mouse.y - py) + Math.abs(mouse.x - px) < 10) return;
                                                moved = true;
                                                vm.dragging = { kind: vrow.modelData.kind, name: vrow.rowName, folder: vrow.isFolder };
                                            }
                                            vmList.dragMove(p.y);
                                        }
                                        onReleased: function(mouse) {
                                            if (vm.dragging !== null) { vmList.dragEnd(); return; }
                                        }
                                        onCanceled: { vm.dragging = null; vm.dropAt = null; }
                                        onClicked: function(mouse) {
                                            if (moved) return;
                                            if (mouse.button === Qt.RightButton) {
                                                vm.openCtx(vMa, mouse.x, mouse.y, vrow.modelData.kind, vrow.rowName);
                                                return;
                                            }
                                            if (vrow.isFolder) vm.toggleFolder(vrow.rowName);
                                            else vm.pick(vrow.rowName);
                                        }
                                    }
                                    //  El mismo menú sin ratón de dos botones.
                                    IconButton {
                                        id: rowMenuBtn
                                        anchors.right: parent.right; anchors.rightMargin: 4
                                        anchors.verticalCenter: parent.verticalCenter
                                        implicitWidth: 24; implicitHeight: 24
                                        visible: vMa.containsMouse || rowMenuBtn.containsMouse || (vm.ctx !== null && vm.ctx.name === vrow.rowName)
                                        icon: Icons.dragHandle
                                        iconColor: vrow.isSel ? Theme.onAccent : Theme.subtext0
                                        onClicked: vm.openCtx(rowMenuBtn, rowMenuBtn.width / 2, rowMenuBtn.height, vrow.modelData.kind, vrow.rowName)
                                    }
                                }

                                // línea de inserción ("end": a todo lo ancho, sin sangría)
                                Rectangle {
                                    visible: vrow.dropMode === "before" || vrow.dropMode === "after" || vrow.dropMode === "end"
                                    x: vrow.dropMode === "end" ? 0 : vbox.x
                                    width: vrow.width - x; height: 2; radius: 1
                                    y: vrow.dropMode === "before" ? -3 : vrow.height + 1
                                    color: Theme.accent
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    Layout.preferredWidth: 1
                    Layout.fillHeight: true
                    color: Theme.surface1
                    visible: !vm.narrow
                }

                // ---- detalle ----
                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: !vm.narrow || vm.showDetail

                    // sin selección (solo puede pasar en ancho)
                    Text {
                        anchors.centerIn: parent
                        visible: vm.sel === null && vm.tab !== "networks"
                        text: I18n.t("Select a virtual machine")
                        color: Theme.overlay2
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                    }

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 14
                        spacing: 12
                        visible: vm.sel !== null || vm.tab === "networks"

                        // ---- resumen limpio de la VM (lo primero que se ve) ----
                        Rectangle {
                            Layout.fillWidth: true
                            visible: vm.tab !== "networks"
                            implicitHeight: sumCol.implicitHeight + 22
                            radius: Theme.radius + 2
                            color: Theme.surface0
                            border.width: 1; border.color: Theme.overlay0
                            ColumnLayout {
                                id: sumCol
                                anchors.left: parent.left; anchors.right: parent.right
                                anchors.top: parent.top; anchors.margins: 11
                                spacing: 8
                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 10
                                    Text {
                                        Layout.fillWidth: true
                                        text: vm.selected
                                        color: Theme.text; elide: Text.ElideRight
                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 3; font.bold: true
                                    }
                                    Rectangle {
                                        implicitWidth: stTxt.implicitWidth + 18; implicitHeight: 24
                                        radius: 12
                                        color: !vm.sel ? Theme.surface1
                                             : vm.sel.state === "running" ? Qt.rgba(Theme.green.r, Theme.green.g, Theme.green.b, 0.18)
                                             : vm.sel.state === "paused" ? Qt.rgba(Theme.yellow.r, Theme.yellow.g, Theme.yellow.b, 0.18)
                                             : Theme.surface1
                                        Text {
                                            id: stTxt
                                            anchors.centerIn: parent
                                            text: vm.sel ? vm.stateLabel(vm.sel.state) : ""
                                            color: !vm.sel ? Theme.subtext0 : vm.sel.state === "running" ? Theme.green
                                                 : vm.sel.state === "paused" ? Theme.yellow : Theme.subtext0
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2; font.bold: true
                                        }
                                    }
                                }
                                Flow {
                                    Layout.fillWidth: true
                                    spacing: 8
                                    Repeater {
                                        model: vm.summaryChips
                                        delegate: Rectangle {
                                            required property var modelData
                                            implicitWidth: chRow.implicitWidth + 18; implicitHeight: 28
                                            radius: Theme.radius
                                            color: Theme.surface1
                                            RowLayout {
                                                id: chRow
                                                anchors.centerIn: parent
                                                spacing: 6
                                                Text { text: modelData.g; color: Theme.accent; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2 }
                                                Text { text: modelData.l; color: Theme.subtext0; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3 }
                                                Text { text: modelData.v; color: Theme.text; font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2; font.bold: true }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // ---- botones principales ----
                        Flow {
                            Layout.fillWidth: true
                            visible: vm.tab !== "networks"
                            spacing: 6
                            ActBtn {
                                glyph: Icons.play; label: I18n.t("Start")
                                tint: Theme.green
                                visible: !vm.sel || vm.sel.state !== "paused"
                                enabled: !Vm.busy && vm.sel && vm.sel.state === "shut off"
                                onClicked: Vm.start(vm.selected)
                            }
                            ActBtn {
                                glyph: Icons.play; label: I18n.t("Resume")
                                tint: Theme.green
                                visible: vm.sel && vm.sel.state === "paused"
                                enabled: !Vm.busy
                                onClicked: Vm.resume(vm.selected)
                            }
                            ActBtn {
                                glyph: Icons.pause; label: I18n.t("Pause")
                                tint: Theme.yellow
                                enabled: !Vm.busy && vm.sel && vm.sel.state === "running"
                                onClicked: Vm.suspend(vm.selected)
                            }
                            ActBtn {
                                glyph: Icons.power; label: I18n.t("Shut down")
                                enabled: !Vm.busy && vm.sel && (vm.sel.state === "running" || vm.sel.state === "paused")
                                onClicked: Vm.shutdown(vm.selected)
                            }
                            //  La consola: la pantalla (virt-viewer) si está; si no,
                            //  la de texto. Sin virt-viewer NO se rompe nada.
                            ActBtn {
                                glyph: Icons.desktop; label: I18n.t("Open display")
                                tint: Theme.blue
                                visible: Vm.has.viewer
                                enabled: vm.sel && vm.sel.state !== "shut off"
                                onClicked: Vm.openViewer(vm.selected)
                            }
                            ActBtn {
                                glyph: Icons.bars; label: I18n.t("Text console")
                                tint: Theme.mauve
                                visible: !Vm.has.viewer
                                enabled: vm.sel && vm.sel.state !== "shut off"
                                onClicked: Vm.openConsole(vm.selected)
                            }
                        }
                        // ---- el resto, más discreto ----
                        Flow {
                            Layout.fillWidth: true
                            visible: vm.tab !== "networks"
                            spacing: 6
                            // Aceleración 3D en la dGPU (híbrida) o en la GPU principal
                            // cuando ya es la dGPU (MUX, torre). Arranque transitorio:
                            // la definición guardada de la VM no cambia.
                            ActBtn {
                                glyph: Icons.play
                                label: Vm.dgpu.state === "on" ? I18n.t("Start with 3D (dedicated GPU)")
                                                              : I18n.t("Start with 3D acceleration")
                                tint: Theme.green
                                visible: Vm.dgpu.state !== "none" && Vm.has.viewer
                                enabled: vm.can3d && !Vm.busy && vm.sel && vm.sel.state === "shut off"
                                onClicked: Vm.start(vm.selected, true)
                            }
                            //  Grabar la VM = el grabador de pantalla de la shell
                            //  (módulo «recorder»), en su paso «Ventana»: se elige la
                            //  ventana de la VM. Nada nuevo corriendo.
                            ActBtn {
                                glyph: Icons.record; label: I18n.t("Record the VM window")
                                tint: Theme.red
                                visible: Modules.recorderOn && Vm.has.viewer
                                enabled: vm.sel && vm.sel.state === "running"
                                onClicked: Panels.recorder = true
                            }
                            ActBtn {
                                glyph: Icons.bars; label: I18n.t("Text console")
                                tint: Theme.mauve
                                visible: Vm.has.viewer
                                enabled: vm.sel && vm.sel.state !== "shut off"
                                onClicked: Vm.openConsole(vm.selected)
                            }
                            // ---- destructivas: SIEMPRE con confirmación ----
                            ActBtn {
                                glyph: Icons.power; label: I18n.t("Force off")
                                danger: true; tint: Theme.red
                                enabled: !Vm.busy && vm.sel && vm.sel.state !== "shut off"
                                onClicked: vm.ask(I18n.t("Force off?"),
                                    I18n.t("Cuts power to the VM as if you pulled the plug. Unsaved work inside the guest is lost."),
                                    I18n.t("Force off"), true, function() { Vm.destroy_(vm.selected); })
                            }
                            ActBtn {
                                glyph: Icons.reboot; label: I18n.t("Hard reset")
                                danger: true; tint: Theme.red
                                enabled: !Vm.busy && vm.sel && vm.sel.state === "running"
                                onClicked: vm.ask(I18n.t("Hard reset?"),
                                    I18n.t("Resets the VM immediately, without letting the guest shut down. Unsaved work inside the guest is lost."),
                                    I18n.t("Hard reset"), true, function() { Vm.reset_(vm.selected); })
                            }
                        }
                        // Qué hace (y qué NO) la aceleración 3D, o por qué está gris.
                        Text {
                            Layout.fillWidth: true
                            visible: vm.tab !== "networks" && Vm.dgpu.state !== "none" && Vm.has.viewer
                            text: vm.dgpuNote()
                            color: !vm.can3d ? Theme.yellow : Theme.subtext0
                            wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                        }
                        // ---- redes del anfitrión: no son de una VM ----
                        RowLayout {
                            Layout.fillWidth: true
                            visible: vm.tab === "networks"
                            spacing: 10
                            Text {
                                Layout.fillWidth: true
                                text: I18n.t("Host networks")
                                color: Theme.text
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 2; font.bold: true
                            }
                            ActBtn {
                                visible: vm.sel !== null
                                glyph: Icons.back; label: I18n.t("Back to the VM")
                                onClicked: vm.tab = vm.prevTab
                            }
                        }

                        // ---- pestañas ----
                        //  `Flow` para que en una ventana estrecha bajen de
                        //  línea en vez de apretarse; más aire alrededor y
                        //  pastillas más altas, que era la queja.
                        Flow {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            Layout.bottomMargin: 4
                            visible: vm.tab !== "networks"
                            spacing: 8
                            Repeater {
                                //  Las secciones de VirtualBox. Lo básico arriba en cada
                                //  una y «Opciones avanzadas» plegado debajo.
                                model: [
                                    { k: "general",   l: I18n.t("General") },
                                    { k: "system",    l: I18n.t("System") },
                                    { k: "display",   l: I18n.t("Display") },
                                    { k: "storage",   l: I18n.t("Storage") },
                                    { k: "network",   l: I18n.t("Network") },
                                    { k: "ports",     l: I18n.t("Ports and USB") },
                                    { k: "shared",    l: I18n.t("Shared folders") },
                                    { k: "snapshots", l: I18n.t("Snapshots") }
                                ]
                                delegate: Rectangle {
                                    required property var modelData
                                    readonly property bool on: vm.tab === modelData.k
                                    implicitWidth: tTxt.implicitWidth + 28
                                    implicitHeight: 34
                                    radius: Theme.radius
                                    color: on ? Theme.surface2 : (tMa.containsMouse ? Theme.surface1 : "transparent")
                                    Text {
                                        id: tTxt
                                        anchors.centerIn: parent
                                        text: modelData.l
                                        color: parent.on ? Theme.text : Theme.subtext0
                                        font.family: Theme.fontFamily
                                        font.pixelSize: Theme.fontSize - 2
                                        font.bold: parent.on
                                    }
                                    MouseArea {
                                        id: tMa
                                        anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onClicked: {
                                            vm.tab = modelData.k;
                                            if (modelData.k === "snapshots") Vm.snapshots_(vm.selected);
                                        }
                                    }
                                }
                            }
                        }

                        // ---- cuerpo de la pestaña (siempre rueda) ----
                        Flickable {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            contentHeight: tabBody.implicitHeight
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds

                            ColumnLayout {
                                id: tabBody
                                width: parent.width
                                spacing: 10

                                // ======== resumen ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "general"
                                    spacing: 8
                                    Repeater {
                                        model: vm.sel ? [
                                            { l: I18n.t("State"),      v: vm.stateLabel(vm.sel.state) },
                                            { l: I18n.t("vCPUs"),      v: "" + vm.sel.vcpus },
                                            { l: I18n.t("Max memory"), v: vm.fmtMem(vm.sel.maxMemKib) },
                                            { l: I18n.t("Memory in use"), v: vm.fmtMem(vm.sel.curMemKib) },
                                            { l: I18n.t("Autostart"),  v: vm.sel.autostart ? I18n.t("On") : I18n.t("Off") },
                                            { l: "UUID",               v: vm.sel.uuid }
                                        ] : []
                                        delegate: RowLayout {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            spacing: 10
                                            Text {
                                                Layout.preferredWidth: Math.min(150, tabBody.width * 0.4)
                                                text: modelData.l; color: Theme.subtext0
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                elide: Text.ElideRight
                                            }
                                            Text {
                                                Layout.fillWidth: true
                                                text: modelData.v; color: Theme.text
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                elide: Text.ElideRight
                                            }
                                        }
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.topMargin: 4
                                        spacing: 10
                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("Start this VM when the host boots")
                                            color: Theme.subtext0; wrapMode: Text.Wrap
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                        }
                                        Toggle {
                                            checked: vm.sel ? vm.sel.autostart : false
                                            onToggled: function(v) { Vm.setAutostart(vm.selected, v); }
                                        }
                                    }
                                    Sec { text: I18n.t("NOTES") }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        Field {
                                            id: descField
                                            label: I18n.t("Description")
                                            placeholder: Vm.detail.desc !== "" ? Vm.detail.desc : I18n.t("What this VM is for…")
                                        }
                                        ActBtn {
                                            Layout.alignment: Qt.AlignBottom
                                            Layout.bottomMargin: 12
                                            glyph: Icons.check; label: I18n.t("Save")
                                            enabled: !Vm.busy
                                            onClicked: { Vm.setDescription(vm.selected, descField.text); descField.text = ""; }
                                        }
                                    }

                                    Sec { text: I18n.t("MANAGE") }
                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: 6
                                        ActBtn {
                                            glyph: Icons.pencil; label: I18n.t("Rename")
                                            enabled: !Vm.busy && !vm.running
                                            onClicked: vm.ask2(I18n.t("Rename this VM"),
                                                I18n.t("Only the VM's name changes; its disks keep their current file names."),
                                                [ { key: "name", label: I18n.t("New name"), value: vm.selected } ],
                                                I18n.t("Rename"),
                                                function(v) {
                                                    if (v.name !== "" && v.name !== vm.selected && Vm.validName(v.name) && !Vm.nameTaken(v.name)) {
                                                        vm._pendTree = { op: "rename", from: vm.selected, to: v.name };
                                                        Vm.renameVm(vm.selected, v.name);
                                                    }
                                                })
                                        }
                                        ActBtn {
                                            glyph: Icons.copy; label: I18n.t("Clone")
                                            enabled: !Vm.busy && !vm.running
                                            onClicked: vm.ask2(I18n.t("Clone this VM"),
                                                I18n.t("Makes a full copy of the disk and defines a new VM with its own identity."),
                                                [ { key: "name", label: I18n.t("Name for the copy"), value: vm.selected + "-copy" } ],
                                                I18n.t("Clone"),
                                                function(v) {
                                                    if (v.name !== "" && Vm.validName(v.name) && !Vm.nameTaken(v.name)) {
                                                        vm._pendTree = { op: "clone", from: vm.selected, to: v.name };
                                                        Vm.cloneVm(vm.selected, v.name);
                                                    }
                                                })
                                        }
                                        ActBtn {
                                            glyph: Icons.copy; label: I18n.t("Linked clone")
                                            enabled: !Vm.busy && !vm.running
                                                     && Vm.detail.disks.filter(function(d) { return d.device === "disk"; }).length === 1
                                            onClicked: vm.ask2(I18n.t("Linked clone of this VM"),
                                                I18n.t("The clone does not copy the disk: it keeps only what changes, so it takes seconds and almost no space. This VM's current disk becomes a frozen base shared by both, and each VM writes to its own difference disk. Needs the VM off, one disk and no snapshots."),
                                                [ { key: "name", label: I18n.t("Name for the clone"), value: vm.selected + "-linked" } ],
                                                I18n.t("Linked clone"),
                                                function(v) {
                                                    if (v.name !== "" && Vm.validName(v.name) && !Vm.nameTaken(v.name))
                                                        Vm.linkedCloneVm(vm.selected, v.name);
                                                })
                                        }
                                        ActBtn {
                                            glyph: Icons.archive; label: I18n.t("Export as .ova")
                                            tint: Theme.teal
                                            enabled: !Vm.busy && !vm.running
                                            onClicked: vm.ask2(I18n.t("Export this VM as an .ova"),
                                                I18n.t("An .ova can be opened by VirtualBox and VMware. The disk is converted to VMDK, which takes a while and needs free space for a temporary copy."),
                                                [ { key: "path", label: I18n.t("Save to"), pick: "save", pickKind: "ova",
                                                    value: Quickshell.env("HOME") + "/" + vm.selected + ".ova" } ],
                                                I18n.t("Export"),
                                                function(v) { if (v.path !== "") Vm.exportOva(vm.selected, v.path); })
                                        }
                                        ActBtn {
                                            glyph: Icons.download; label: I18n.t("Export XML")
                                            enabled: !Vm.busy
                                            onClicked: vm.ask2(I18n.t("Export this VM's definition"),
                                                I18n.t("Writes libvirt's domain XML. It describes the VM, not its disk."),
                                                [ { key: "path", label: I18n.t("Save to"), pick: "save", pickKind: "xml",
                                                    value: Quickshell.env("HOME") + "/" + vm.selected + ".xml" } ],
                                                I18n.t("Export"),
                                                function(v) { if (v.path !== "") Vm.exportVm(vm.selected, v.path); })
                                        }
                                    }
                                    Note {
                                        visible: vm.running
                                        tone: "warn"
                                        text: I18n.t("Renaming and cloning need the VM shut off — while it runs, QEMU holds a write lock on the disk image.")
                                    }

                                    ActBtn {
                                        Layout.topMargin: 8
                                        glyph: Icons.trash; label: I18n.t("Delete VM")
                                        danger: true; tint: Theme.red
                                        enabled: !Vm.busy
                                        onClicked: vm.ask(I18n.t("Delete this VM?"),
                                            I18n.t("Removes the VM definition, its snapshots and its disk image. This cannot be undone."),
                                            I18n.t("Delete"), true, function() {
                                                vm._pendTree = { op: "delete", from: vm.selected, to: "" };
                                                Vm.remove(vm.selected, true);
                                            })
                                    }

                                    // ---- experto: XML de libvirt y línea de QEMU ----
                                    Fold {
                                        id: xmlFold
                                        title: I18n.t("Expert: libvirt XML and QEMU command line")
                                        onOpenChanged: if (open && vm.selected !== "") Vm.loadExpert(vm.selected)
                                        Component.onCompleted: if (open && vm.selected !== "") Vm.loadExpert(vm.selected)
                                        Connections {
                                            target: vm
                                            function onSelectedChanged() { if (xmlFold.open && vm.selected !== "") Vm.loadExpert(vm.selected); }
                                        }
                                        Note {
                                            text: I18n.t("The VM's saved definition, as libvirt keeps it. Editing it changes the VM directly: libvirt checks it when you apply, and the change takes effect at the next start.")
                                        }
                                        Rectangle {
                                            Layout.fillWidth: true
                                            implicitHeight: Math.min(420, xmlEdit.implicitHeight + 16)
                                            radius: Theme.radius
                                            color: Theme.mantle
                                            border.width: 1; border.color: xmlEdit.activeFocus ? Theme.accent : Theme.overlay0
                                            Flickable {
                                                id: xmlFlick
                                                anchors.fill: parent; anchors.margins: 8
                                                contentWidth: width; contentHeight: xmlEdit.implicitHeight
                                                clip: true; boundsBehavior: Flickable.StopAtBounds
                                                TextEdit {
                                                    id: xmlEdit
                                                    width: xmlFlick.width
                                                    text: Vm.expertOf === vm.selected ? Vm.expertXml : ""
                                                    color: Theme.text
                                                    font.family: "monospace"; font.pixelSize: Theme.fontSize - 3
                                                    wrapMode: TextEdit.WrapAnywhere
                                                    selectByMouse: true
                                                    selectionColor: Theme.accent
                                                    selectedTextColor: Theme.onAccent
                                                }
                                            }
                                        }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            ActBtn {
                                                glyph: Icons.check; label: I18n.t("Apply XML"); tint: Theme.accent
                                                enabled: !Vm.busy && xmlEdit.text !== "" && xmlEdit.text !== Vm.expertXml
                                                onClicked: vm.ask(I18n.t("Apply the edited XML?"),
                                                    I18n.t("This replaces the VM's definition with what you wrote. libvirt refuses it if it is not valid."),
                                                    I18n.t("Apply"), false,
                                                    function() { Vm.applyXml(vm.selected, xmlEdit.text); })
                                            }
                                            ActBtn {
                                                glyph: Icons.refresh; label: I18n.t("Reload")
                                                enabled: !Vm.busy
                                                onClicked: { xmlEdit.text = ""; Vm.loadExpert(vm.selected); }
                                            }
                                            ActBtn {
                                                glyph: Icons.clipboard; label: I18n.t("Copy XML")
                                                onClicked: Quickshell.execDetached(["wl-copy", xmlEdit.text])
                                            }
                                        }
                                        Text {
                                            text: I18n.t("QEMU command line"); color: Theme.subtext1
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2; font.bold: true
                                        }
                                        Rectangle {
                                            Layout.fillWidth: true
                                            implicitHeight: Math.min(260, qemuTxt.implicitHeight + 16)
                                            radius: Theme.radius
                                            color: Theme.mantle
                                            border.width: 1; border.color: Theme.overlay0
                                            Flickable {
                                                anchors.fill: parent; anchors.margins: 8
                                                contentWidth: width; contentHeight: qemuTxt.implicitHeight
                                                clip: true; boundsBehavior: Flickable.StopAtBounds
                                                TextEdit {
                                                    id: qemuTxt
                                                    width: parent.width
                                                    readOnly: true
                                                    text: Vm.expertOf !== vm.selected ? ""
                                                          : (Vm.expertQemuBusy ? I18n.t("Generating…") : Vm.expertQemu)
                                                    color: Theme.subtext1
                                                    font.family: "monospace"; font.pixelSize: Theme.fontSize - 3
                                                    wrapMode: TextEdit.WrapAnywhere
                                                    selectByMouse: true
                                                    selectionColor: Theme.accent
                                                }
                                            }
                                        }
                                        ActBtn {
                                            glyph: Icons.clipboard; label: I18n.t("Copy command line")
                                            enabled: !Vm.expertQemuBusy && Vm.expertQemu !== ""
                                            onClicked: Quickshell.execDetached(["wl-copy", Vm.expertQemu])
                                        }
                                    }
                                }

                                // ======== sistema ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "system"
                                    spacing: 10

                                    Note {
                                        visible: vm.running
                                        text: I18n.t("This VM is running. Memory and vCPUs apply live where libvirt allows it; everything else on this page takes effect on next boot.")
                                    }

                                    // ---- instalación en marcha / «Optimizar» ----
                                    Note {
                                        visible: (Vm.detail.install || "") !== ""
                                        text: Vm.detail.install === "windows" || Vm.detail.install === "linux"
                                              ? I18n.t("The system will be installed by itself the first time this VM starts.")
                                              : I18n.t("The system is being installed by itself. Do not turn the VM off; when it finishes, its discs are taken out and the one with your password is deleted.")
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        visible: vm.selWin && !Vm.detail.tuned && (Vm.detail.install || "") === ""
                                        spacing: 8
                                        Sec { text: I18n.t("OPTIMIZE") }
                                        Note {
                                            text: I18n.t("This VM was made without what makes Windows fast: Hyper-V enlightenments, a single processor with several cores, its clock in local time, the virtio display that follows the window, and giving back the disk space it frees. Optimize adds it; the disk and the network card stay as they are. The current definition is saved first. Then run the guest tools disc inside Windows, for the display's driver.")
                                        }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            ActBtn {
                                                glyph: Icons.check; label: I18n.t("Optimize"); tint: Theme.teal
                                                enabled: !Vm.busy && !vm.running
                                                onClicked: Vm.optimize(vm.selected)
                                            }
                                        }
                                        Note {
                                            visible: vm.running
                                            tone: "warn"
                                            text: I18n.t("Shut the VM down first.")
                                        }
                                    }

                                    Sec { text: I18n.t("MEMORY AND CPU") }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        Field {
                                            id: hwMem
                                            label: I18n.t("Memory (MiB)")
                                            numeric: true
                                            placeholder: vm.sel ? "" + Math.round(vm.sel.maxMemKib / 1024) : "2048"
                                        }
                                        ActBtn {
                                            Layout.alignment: Qt.AlignBottom
                                            Layout.bottomMargin: 12
                                            glyph: Icons.check; label: I18n.t("Apply")
                                            enabled: !Vm.busy && hwMem.text !== ""
                                            onClicked: {
                                                var mib = parseInt(hwMem.text, 10);
                                                if (vm.running) Vm.setMem(vm.selected, mib, true);
                                                else Vm.setMaxMem(vm.selected, mib);
                                                hwMem.text = "";
                                            }
                                        }
                                    }
                                    Note {
                                        visible: vm.running
                                        tone: "warn"
                                        text: I18n.t("While running, memory can only move within its current maximum. Shut the VM down to raise the maximum.")
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        Field {
                                            id: hwCpu
                                            label: I18n.t("vCPUs")
                                            numeric: true
                                            placeholder: vm.sel ? "" + vm.sel.vcpus : "2"
                                        }
                                        ActBtn {
                                            Layout.alignment: Qt.AlignBottom
                                            Layout.bottomMargin: 12
                                            glyph: Icons.check; label: I18n.t("Apply")
                                            enabled: !Vm.busy && hwCpu.text !== ""
                                            onClicked: {
                                                Vm.setVcpus(vm.selected, parseInt(hwCpu.text, 10), vm.running);
                                                hwCpu.text = "";
                                            }
                                        }
                                    }

                                    Fold {
                                        id: sysFold
                                        Sec { text: I18n.t("CPU TOPOLOGY") }
                                        Note { text: I18n.t("Sockets × cores × threads must equal the vCPU count. Leave at 0 to let libvirt decide.") }
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 8
                                            Field { id: topoS; label: I18n.t("Sockets"); numeric: true
                                                    placeholder: Vm.detail.cpu && Vm.detail.cpu.sockets !== "" ? Vm.detail.cpu.sockets : "0" }
                                            Field { id: topoC; label: I18n.t("Cores"); numeric: true
                                                    placeholder: Vm.detail.cpu && Vm.detail.cpu.cores !== "" ? Vm.detail.cpu.cores : "0" }
                                            Field { id: topoT; label: I18n.t("Threads"); numeric: true
                                                    placeholder: Vm.detail.cpu && Vm.detail.cpu.threads !== "" ? Vm.detail.cpu.threads : "0" }
                                            ActBtn {
                                                Layout.alignment: Qt.AlignBottom
                                                Layout.bottomMargin: 12
                                                glyph: Icons.check; label: I18n.t("Apply")
                                                enabled: !Vm.busy
                                                onClicked: Vm.setCpuTopology(vm.selected,
                                                    parseInt(topoS.text || "0", 10) || 0,
                                                    parseInt(topoC.text || "0", 10) || 0,
                                                    parseInt(topoT.text || "0", 10) || 0)
                                            }
                                        }

                                        Sec { text: I18n.t("FIRMWARE") }
                                        Segmented {
                                            Layout.fillWidth: true
                                            value: Vm.detail.firmware
                                            options: [ { key: "bios", label: "BIOS" }, { key: "uefi", label: "UEFI" } ]
                                            onPicked: function(k) {
                                                if (k === Vm.detail.firmware) return;
                                                vm.ask(I18n.t("Change firmware?"),
                                                    I18n.t("A guest installed under one firmware usually will not boot under the other. Only change this on a VM you have not installed yet."),
                                                    I18n.t("Change"), true, function() { Vm.setFirmware(vm.selected, k); });
                                            }
                                        }

                                        Sec { text: I18n.t("BOOT ORDER") }
                                        Note { text: I18n.t("The VM tries each entry in order. Use the arrows to reorder.") }
                                        Repeater {
                                            model: Vm.detail.boot
                                            delegate: RowLayout {
                                                required property var modelData
                                                required property int index
                                                Layout.fillWidth: true
                                                spacing: 8
                                                Text {
                                                    Layout.preferredWidth: 20
                                                    text: (index + 1) + "."
                                                    color: Theme.subtext0
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: modelData === "hd" ? I18n.t("Hard disk")
                                                        : modelData === "cdrom" ? I18n.t("Optical drive")
                                                        : modelData === "network" ? I18n.t("Network (PXE)") : modelData
                                                    color: Theme.text
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                ActBtn {
                                                    glyph: Icons.arrowUp; enabled: !Vm.busy && index > 0
                                                    onClicked: {
                                                        var l = Vm.detail.boot.slice();
                                                        var t = l[index]; l[index] = l[index - 1]; l[index - 1] = t;
                                                        Vm.setBootOrder(vm.selected, l);
                                                    }
                                                }
                                                ActBtn {
                                                    glyph: Icons.arrowDown
                                                    enabled: !Vm.busy && index < Vm.detail.boot.length - 1
                                                    onClicked: {
                                                        var l = Vm.detail.boot.slice();
                                                        var t = l[index]; l[index] = l[index + 1]; l[index + 1] = t;
                                                        Vm.setBootOrder(vm.selected, l);
                                                    }
                                                }
                                                ActBtn {
                                                    glyph: Icons.close; danger: true; tint: Theme.red
                                                    enabled: !Vm.busy && Vm.detail.boot.length > 1
                                                    onClicked: {
                                                        var l = Vm.detail.boot.slice();
                                                        l.splice(index, 1);
                                                        Vm.setBootOrder(vm.selected, l);
                                                    }
                                                }
                                            }
                                        }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Repeater {
                                                model: [ { k: "hd", l: I18n.t("Hard disk") },
                                                         { k: "cdrom", l: I18n.t("Optical drive") },
                                                         { k: "network", l: I18n.t("Network (PXE)") } ]
                                                delegate: ActBtn {
                                                    required property var modelData
                                                    glyph: Icons.plus
                                                    label: modelData.l
                                                    enabled: !Vm.busy && Vm.detail.boot.indexOf(modelData.k) === -1
                                                    onClicked: {
                                                        var l = Vm.detail.boot.slice();
                                                        l.push(modelData.k);
                                                        Vm.setBootOrder(vm.selected, l);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // ======== almacenamiento ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "storage"
                                    spacing: 10


                                    Sec { text: I18n.t("DISKS") }
                                    Repeater {
                                        model: Vm.detail.disks.filter(function(d) { return d.device === "disk"; })
                                        delegate: Rectangle {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            implicitHeight: dkCol.implicitHeight + 16
                                            radius: Theme.radius
                                            color: Theme.surface0
                                            border.width: 1; border.color: Theme.overlay0
                                            ColumnLayout {
                                                id: dkCol
                                                readonly property var disk: modelData
                                                anchors.left: parent.left; anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                anchors.leftMargin: 12; anchors.rightMargin: 12
                                                spacing: 4
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 8
                                                    Text {
                                                        text: Icons.drive; color: Theme.blue
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: modelData.target + "  ·  " + modelData.bus
                                                              + "  ·  " + vm.fmtBytes(modelData.capacity)
                                                              + (modelData.format !== "" ? "  ·  " + modelData.format : "")
                                                        color: Theme.text
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                        font.bold: true
                                                        elide: Text.ElideRight
                                                    }
                                                }
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: modelData.path
                                                    color: Theme.subtext0
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    elide: Text.ElideMiddle
                                                }
                                                Flow {
                                                    Layout.fillWidth: true
                                                    spacing: 6
                                                    ActBtn {
                                                        glyph: Icons.close; label: I18n.t("Detach")
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Detach this disk?"),
                                                            I18n.t("The disk is removed from the VM. The image file is kept and can be attached again later."),
                                                            I18n.t("Detach"), false,
                                                            function() { Vm.detachDisk(vm.selected, modelData.target); })
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.trash; label: I18n.t("Detach and delete file")
                                                        danger: true; tint: Theme.red
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Delete this disk image?"),
                                                            I18n.t("The disk is detached AND its image file is erased from disk. Everything stored on it is lost. This cannot be undone."),
                                                            I18n.t("Delete image"), true,
                                                            function() { Vm.detachAndDeleteDisk(vm.selected, modelData.target, modelData.path); })
                                                    }
                                                }
                                                //  Herramientas de disco: solo para imágenes del pool de
                                                //  Vexyon (/var/lib/libvirt/images), que es lo que libvirt
                                                //  puede convertir y descargar sin root.
                                                Fold {
                                                    title: I18n.t("Disk tools")
                                                    visible: modelData.path.indexOf("/var/lib/libvirt/images/") === 0
                                                    Flow {
                                                        Layout.fillWidth: true
                                                        spacing: 6
                                                        ActBtn {
                                                            glyph: Icons.plus; label: I18n.t("Enlarge…")
                                                            enabled: !Vm.busy
                                                            onClicked: vm.ask2(I18n.t("Enlarge this disk"),
                                                                I18n.t("Only bigger: a disk is never shrunk, and not while the VM has snapshots. Inside the guest, grow the partition afterwards (Windows: Disk Management → Extend volume; Linux: growpart and resize2fs, or your desktop's disk tool)."),
                                                                [ { key: "gb", label: I18n.t("New size (GiB)"),
                                                                    value: "" + (Math.ceil(modelData.capacity / 1073741824) + 10) } ],
                                                                I18n.t("Enlarge"),
                                                                function(v) {
                                                                    var g = parseInt(v.gb, 10);
                                                                    if (g > modelData.capacity / 1073741824) Vm.growDisk(vm.selected, modelData.target, modelData.path, g);
                                                                })
                                                        }
                                                        ActBtn {
                                                            glyph: Icons.archive; label: I18n.t("Compact")
                                                            visible: modelData.format === "qcow2"
                                                            enabled: !Vm.busy && !vm.running
                                                            onClicked: vm.ask(I18n.t("Compact this disk?"),
                                                                I18n.t("Makes a new copy of the disk without its unused space and switches the VM to it; the old file is deleted only after that worked. A linked clone's disk becomes independent of its base. Needs the VM off and no snapshots. To free more, zero the free space inside the guest first."),
                                                                I18n.t("Compact"), false,
                                                                function() { Vm.convertDisk(vm.selected, modelData.target, modelData.path, "qcow2"); })
                                                        }
                                                        ActBtn {
                                                            glyph: Icons.copy
                                                            label: modelData.format === "raw" ? I18n.t("Convert to qcow2") : I18n.t("Convert to raw")
                                                            enabled: !Vm.busy && !vm.running && (modelData.format === "raw" || modelData.format === "qcow2")
                                                            onClicked: {
                                                                var to = modelData.format === "raw" ? "qcow2" : "raw";
                                                                vm.ask(I18n.t("Convert this disk?"),
                                                                    I18n.t("Makes a copy in the other format and switches the VM to it; the old file is deleted only after that worked. qcow2 allows snapshots and grows as it fills; raw is a plain image, slightly faster, the full size on disk. Needs the VM off and no snapshots."),
                                                                    I18n.t("Convert"), false,
                                                                    function() { Vm.convertDisk(vm.selected, modelData.target, modelData.path, to); });
                                                            }
                                                        }
                                                    }
                                                    Text {
                                                        text: I18n.t("Export a copy for another program"); color: Theme.subtext0
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                    }
                                                    Flow {
                                                        Layout.fillWidth: true
                                                        spacing: 6
                                                        Repeater {
                                                            model: [ { f: "vdi", l: "VDI (VirtualBox)" }, { f: "vmdk", l: "VMDK (VMware)" },
                                                                     { f: "qcow2", l: "qcow2" }, { f: "raw", l: "raw" } ]
                                                            delegate: ActBtn {
                                                                required property var modelData
                                                                glyph: Icons.download; label: modelData.l
                                                                enabled: !Vm.busy && !vm.running
                                                                onClicked: {
                                                                    var dk = dkCol.disk, fmt = modelData.f;
                                                                    vm.ask2(I18n.t("Export a copy of this disk"),
                                                                        I18n.t("A copy in that format, saved as your own file. The VM and its disk do not change. Needs the VM off."),
                                                                        [ { key: "path", label: I18n.t("Save as"),
                                                                            value: Quickshell.env("HOME") + "/" + vm.selected + "-" + dk.target + "." + fmt } ],
                                                                        I18n.t("Export"),
                                                                        function(v) { if (v.path !== "") Vm.exportDisk(vm.selected, dk.path, fmt, v.path); });
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: 6
                                        ActBtn {
                                            glyph: Icons.plus; label: I18n.t("New disk"); tint: Theme.accent
                                            enabled: !Vm.busy
                                            onClicked: vm.ask2(I18n.t("Add a new disk"),
                                                I18n.t("Creates a new qcow2 image in libvirt's default pool and attaches it."),
                                                [ { key: "name", label: I18n.t("Image name"), value: vm.selected + "-disk2" },
                                                  { key: "size", label: I18n.t("Size (GiB)"), value: "10", numeric: true },
                                                  { key: "bus",  label: I18n.t("Bus (virtio / sata / scsi)"), value: "virtio" } ],
                                                I18n.t("Create and attach"),
                                                function(v) { Vm.addDisk(vm.selected, v.name, parseInt(v.size, 10) || 10, v.bus || "virtio"); })
                                        }
                                        ActBtn {
                                            glyph: Icons.folder; label: I18n.t("Attach existing image")
                                            enabled: !Vm.busy
                                            onClicked: vm.ask2(I18n.t("Attach an existing image"),
                                                I18n.t("Point at a qcow2 or raw image already on disk."),
                                                [ { key: "path", label: I18n.t("Path to the image"), value: "", pick: "file", pickKind: "disk" },
                                                  { key: "bus",  label: I18n.t("Bus (virtio / sata / scsi)"), value: "virtio" } ],
                                                I18n.t("Attach"),
                                                function(v) { if (v.path !== "") Vm.attachExistingDisk(vm.selected, v.path, v.bus || "virtio"); })
                                        }
                                    }

                                    Sec { text: I18n.t("OPTICAL DRIVES") }
                                    Repeater {
                                        model: Vm.detail.disks.filter(function(d) { return d.device === "cdrom"; })
                                        delegate: Rectangle {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            implicitHeight: cdCol.implicitHeight + 16
                                            radius: Theme.radius
                                            color: Theme.surface0
                                            border.width: 1; border.color: Theme.overlay0
                                            ColumnLayout {
                                                id: cdCol
                                                anchors.left: parent.left; anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                anchors.leftMargin: 12; anchors.rightMargin: 12
                                                spacing: 4
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 8
                                                    Text {
                                                        text: Icons.archive; color: Theme.mauve
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: modelData.target + "  ·  "
                                                              + (modelData.path === "" ? I18n.t("Empty") : modelData.path)
                                                        color: Theme.text
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                        elide: Text.ElideMiddle
                                                    }
                                                }
                                                Flow {
                                                    Layout.fillWidth: true
                                                    spacing: 6
                                                    ActBtn {
                                                        glyph: Icons.archive; label: I18n.t("Insert ISO")
                                                        tint: Theme.mauve
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask2(I18n.t("Insert an ISO"), "",
                                                            [ { key: "iso", label: I18n.t("Path to an .iso file"), value: "", pick: "file", pickKind: "iso" } ],
                                                            I18n.t("Insert"),
                                                            function(v) { if (v.iso !== "") Vm.insertCd(vm.selected, modelData.target, v.iso); })
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.download; label: I18n.t("Insert guest tools")
                                                        tint: Theme.teal
                                                        visible: Vm.guestToolsIso !== "" && modelData.path === ""
                                                        enabled: !Vm.busy
                                                        onClicked: Vm.insertGuestTools(vm.selected)
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.close; label: I18n.t("Eject")
                                                        enabled: !Vm.busy && modelData.path !== ""
                                                        onClicked: Vm.ejectCd(vm.selected, modelData.target)
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.trash; label: I18n.t("Remove drive")
                                                        danger: true; tint: Theme.red
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Remove this optical drive?"),
                                                            I18n.t("The drive is removed from the VM. No file is deleted."),
                                                            I18n.t("Remove"), false,
                                                            function() { Vm.detachDisk(vm.selected, modelData.target); })
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    ActBtn {
                                        glyph: Icons.plus; label: I18n.t("Add optical drive")
                                        enabled: !Vm.busy
                                        onClicked: vm.ask2(I18n.t("Add an optical drive"),
                                            I18n.t("Leave the path empty to add an empty drive."),
                                            [ { key: "iso", label: I18n.t("Path to an .iso file (optional)"), value: "", pick: "file", pickKind: "iso" } ],
                                            I18n.t("Add"),
                                            function(v) { Vm.addCdrom(vm.selected, v.iso); })
                                    }

Fold {
                                        Sec { text: I18n.t("CONTROLLERS") }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Repeater {
                                                model: Vm.detail.ctrls.filter(function(c) { return c.type !== "pci" && c.type !== "usb"; })
                                                delegate: Rectangle {
                                                    required property var modelData
                                                    implicitWidth: cTxt.implicitWidth + 20
                                                    implicitHeight: 26
                                                    radius: Theme.radius
                                                    color: Theme.surface0
                                                    border.width: 1; border.color: Theme.overlay0
                                                    Text {
                                                        id: cTxt
                                                        anchors.centerIn: parent
                                                        text: modelData.type + (modelData.model !== "" ? " · " + modelData.model : "")
                                                              + " #" + modelData.index
                                                        color: Theme.subtext1
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                }
                                            }
                                        }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            ActBtn {
                                                glyph: Icons.plus; label: I18n.t("Add virtio-SCSI controller")
                                                enabled: !Vm.busy
                                                onClicked: Vm.addController(vm.selected, "scsi", "virtio-scsi")
                                            }
                                        }

                                        //  ⚠️ El "cargo el driver y sigue sin salir ningún
                                        //  disco" tenía DOS mitades, y las dos se dicen aquí:
                                        //
                                        //   1. `virsh attach-disk --targetbus scsi` no declara
                                        //      modelo y libvirt elegía **lsilogic**, para la
                                        //      que ni Windows ni virtio-win tienen driver
                                        //      (vioscsi solo se engancha a virtio-scsi). Eso ya
                                        //      está arreglado: Vm.scsiGuard fuerza virtio-scsi
                                        //      antes de enchufar cualquier disco SCSI.
                                        //   2. virtio-blk y virtio-scsi NECESITAN el driver de
                                        //      virtio-win, que NO viene en el ISO de Windows y
                                        //      hay que descargar aparte. Sin él no hay nada que
                                        //      cargar en "Cargar controlador", por mucho que se
                                        //      abra esa pantalla. SATA no necesita nada.
                                        Note {
                                            text: I18n.t("Windows has no built-in driver for virtio or virtio-SCSI disks. Put the system disk on SATA and the installer sees it with no driver at all. For virtio, the guest tools disc (Display → Guest tools; already in a drive on Windows VMs made here) has the driver: in the installer's \"Load driver\" screen pick viostor (or vioscsi) from it.")
                                        }
}
                                }

                                // ======== red de la VM ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "network"
                                    spacing: 10

                                    onVisibleChanged: if (visible) Vm.loadBridges()
                                    Component.onCompleted: if (visible) Vm.loadBridges()

                                    Sec { text: I18n.t("NETWORK ADAPTERS") }
                                    Note {
                                        visible: Vm.detail.nics.length === 0
                                        text: I18n.t("This VM has no network adapter. Add one below.")
                                    }
                                    Repeater {
                                        model: Vm.detail.nics
                                        delegate: Rectangle {
                                            id: nicCard
                                            required property var modelData
                                            required property int index
                                            readonly property string mode: vm.nicModeOf(modelData)
                                            readonly property bool off: !vm.sel || vm.sel.state === "shut off"
                                            Layout.fillWidth: true
                                            implicitHeight: nicCol.implicitHeight + 20
                                            radius: Theme.radius
                                            color: Theme.surface0
                                            border.width: 1; border.color: Theme.overlay0
                                            ColumnLayout {
                                                id: nicCol
                                                anchors.left: parent.left; anchors.right: parent.right
                                                anchors.top: parent.top; anchors.topMargin: 10
                                                anchors.leftMargin: 12; anchors.rightMargin: 12
                                                spacing: 8
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 8
                                                    Rectangle {
                                                        width: 9; height: 9; radius: 4.5
                                                        color: nicCard.modelData.link === "down" ? Theme.overlay2 : Theme.green
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: I18n.t("Adapter %1").arg(nicCard.index + 1)
                                                              + (nicCard.modelData.addrs.length ? "  ·  " + nicCard.modelData.addrs[0] : "")
                                                        color: Theme.text
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                        font.bold: true
                                                        elide: Text.ElideRight
                                                    }
                                                }
                                                Segmented {
                                                    Layout.fillWidth: true
                                                    value: nicCard.mode
                                                    options: vm.nicModeOptions
                                                    onPicked: function(k) {
                                                        if (k === nicCard.mode) return;
                                                        if (k === "other") { vm.askNicSource(nicCard.modelData); return; }
                                                        if (k === "bridged" && Vm.lanState !== "ok") return;
                                                        Vm.setNicMode(vm.selected, nicCard.modelData.mac, k);
                                                    }
                                                }
                                                Note { text: vm.nicModeText(nicCard.mode, nicCard.modelData) }
                                                Note {
                                                    visible: Vm.hostIfacesRead && Vm.lanState !== "ok" && nicCard.mode !== "private"
                                                    tone: "warn"
                                                    text: vm.lanWhyNot
                                                }

                                                // ---- reenvío de puertos (NAT privada) ----
                                                ColumnLayout {
                                                    Layout.fillWidth: true
                                                    visible: nicCard.mode === "private"
                                                    spacing: 6
                                                    Text {
                                                        text: I18n.t("Port forwarding"); color: Theme.subtext1
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2; font.bold: true
                                                    }
                                                    Note {
                                                        visible: nicCard.modelData.forwards.length === 0
                                                        text: I18n.t("No forwarded ports yet. Example: host port 2222 to guest port 22 gives SSH to the VM at this computer's address, port 2222.")
                                                    }
                                                    Repeater {
                                                        model: nicCard.modelData.forwards
                                                        delegate: RowLayout {
                                                            required property var modelData
                                                            required property int index
                                                            Layout.fillWidth: true
                                                            spacing: 8
                                                            Text {
                                                                Layout.fillWidth: true
                                                                text: modelData.proto.toUpperCase() + "  " + modelData.host + "  →  " + modelData.guest
                                                                      + (modelData.addr === "127.0.0.1" ? "   (" + I18n.t("this computer only") + ")" : "")
                                                                color: Theme.text
                                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                            }
                                                            ActBtn {
                                                                glyph: Icons.trash; danger: true; tint: Theme.red
                                                                enabled: !Vm.busy
                                                                onClicked: {
                                                                    var l = [], fw = nicCard.modelData.forwards;
                                                                    for (var i = 0; i < fw.length; i++)
                                                                        if (i !== index) l.push({ proto: fw[i].proto, host: fw[i].host, guest: fw[i].guest, local: fw[i].addr === "127.0.0.1" });
                                                                    Vm.setPortForwards(vm.selected, nicCard.modelData.mac, l);
                                                                }
                                                            }
                                                        }
                                                    }
                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 8
                                                        Segmented {
                                                            id: pfProto
                                                            value: "tcp"
                                                            options: [ { key: "tcp", label: "TCP" }, { key: "udp", label: "UDP" } ]
                                                            onPicked: function(k) { pfProto.value = k; }
                                                        }
                                                        Field { id: pfHost; label: I18n.t("Host port"); numeric: true; placeholder: "2222" }
                                                        Field { id: pfGuest; label: I18n.t("Guest port"); numeric: true; placeholder: "22" }
                                                    }
                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 8
                                                        Toggle { id: pfLocal; checked: false; onToggled: function(v) { pfLocal.checked = v; } }
                                                        Text {
                                                            Layout.fillWidth: true
                                                            text: I18n.t("Only from this computer")
                                                            color: Theme.subtext0; wrapMode: Text.Wrap
                                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                        }
                                                        ActBtn {
                                                            glyph: Icons.plus; label: I18n.t("Add rule"); tint: Theme.teal
                                                            readonly property int hp: parseInt(pfHost.text, 10) || 0
                                                            readonly property int gp: parseInt(pfGuest.text, 10) || 0
                                                            enabled: !Vm.busy && hp >= 1 && hp <= 65535 && gp >= 1 && gp <= 65535
                                                            onClicked: {
                                                                var l = [], fw = nicCard.modelData.forwards;
                                                                for (var i = 0; i < fw.length; i++) {
                                                                    if (fw[i].proto === pfProto.value && String(fw[i].host) === String(hp)) {
                                                                        Vm.lastError = I18n.t("Host port %1/%2 is already forwarded.").arg(hp).arg(pfProto.value.toUpperCase());
                                                                        return;
                                                                    }
                                                                    l.push({ proto: fw[i].proto, host: fw[i].host, guest: fw[i].guest, local: fw[i].addr === "127.0.0.1" });
                                                                }
                                                                l.push({ proto: pfProto.value, host: hp, guest: gp, local: pfLocal.checked });
                                                                Vm.setPortForwards(vm.selected, nicCard.modelData.mac, l);
                                                                pfHost.text = ""; pfGuest.text = "";
                                                            }
                                                        }
                                                    }
                                                    Note {
                                                        text: I18n.t("This computer always reaches forwarded ports. Other computers reach them only if this computer's firewall lets that port in: Vexyon never opens ports in your firewall.")
                                                    }
                                                    Note {
                                                        visible: !nicCard.off
                                                        tone: "warn"
                                                        text: I18n.t("Forwarded ports change when the VM next starts.")
                                                    }
                                                }

                                                Flow {
                                                    Layout.fillWidth: true
                                                    spacing: 6
                                                    ActBtn {
                                                        glyph: Icons.wifi; label: I18n.t("Connect cable"); tint: Theme.green
                                                        visible: vm.running && nicCard.modelData.link === "down"
                                                        enabled: !Vm.busy
                                                        onClicked: Vm.setLink(vm.selected, true)
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.noNetwork; label: I18n.t("Disconnect cable"); tint: Theme.peach
                                                        visible: vm.running && nicCard.modelData.link !== "down"
                                                        enabled: !Vm.busy
                                                        onClicked: Vm.setLink(vm.selected, false)
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.trash; label: I18n.t("Remove")
                                                        danger: true; tint: Theme.red
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Remove this network adapter?"),
                                                            I18n.t("The VM loses this network interface. To move it to another network instead, change its mode above: that keeps the same adapter and MAC address."),
                                                            I18n.t("Remove"), true,
                                                            function() { Vm.removeNic(vm.selected, nicCard.modelData.mac); })
                                                    }
                                                }

                                                // ---- avanzado / experto ----
                                                Fold {
                                                    //  ⚠️ EL MODELO DE LA TARJETA. Windows NO trae driver en
                                                    //  caja para virtio-net: sin NetKVM el adaptador sale como
                                                    //  desconocido y el invitado se queda SIN RED.
                                                    Text {
                                                        text: I18n.t("Card model"); color: Theme.subtext0
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                    }
                                                    Segmented {
                                                        Layout.fillWidth: true
                                                        value: nicCard.modelData.model
                                                        options: [ { key: "virtio", label: "virtio-net" },
                                                                   { key: "e1000e", label: "e1000e" },
                                                                   { key: "rtl8139", label: "rtl8139" } ]
                                                        onPicked: function(k) {
                                                            if (k !== nicCard.modelData.model)
                                                                Vm.setNicModel(vm.selected, nicCard.modelData.mac, k);
                                                        }
                                                    }
                                                    Note {
                                                        visible: nicCard.modelData.model === "virtio"
                                                        text: I18n.t("virtio-net is the fastest. Windows needs the NetKVM driver from the guest tools for it; until then use e1000e.")
                                                    }
                                                    RowLayout {
                                                        Layout.fillWidth: true
                                                        spacing: 8
                                                        Field {
                                                            id: macField
                                                            label: I18n.t("MAC address")
                                                            text: nicCard.modelData.mac
                                                            valid: /^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$/.test(text) && !(parseInt(text.slice(0, 2), 16) & 1)
                                                        }
                                                        ActBtn {
                                                            label: I18n.t("Random")
                                                            enabled: nicCard.off && !Vm.busy
                                                            onClicked: {
                                                                var h = function() { return ("0" + Math.floor(Math.random() * 256).toString(16)).slice(-2); };
                                                                macField.text = "52:54:00:" + h() + ":" + h() + ":" + h();
                                                            }
                                                        }
                                                        ActBtn {
                                                            label: I18n.t("Apply")
                                                            enabled: nicCard.off && !Vm.busy && macField.valid
                                                                     && macField.text.toLowerCase() !== String(nicCard.modelData.mac).toLowerCase()
                                                            onClicked: Vm.setNicMac(vm.selected, nicCard.modelData.mac, macField.text)
                                                        }
                                                    }
                                                    Note {
                                                        visible: !nicCard.off
                                                        text: I18n.t("The MAC address can be changed with the VM shut down.")
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: I18n.t("IP addresses") + ": " + (nicCard.modelData.addrs.length ? nicCard.modelData.addrs.join(", ")
                                                              : (nicCard.off ? I18n.t("VM shut down")
                                                                 : nicCard.mode === "bridged" || nicCard.mode === "private"
                                                                   ? I18n.t("not visible from here without the guest tools (qemu-guest-agent)")
                                                                   : I18n.t("none yet")))
                                                        color: Theme.subtext0; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: "type=" + nicCard.modelData.type + "  source=" + (nicCard.modelData.source || "—")
                                                              + (nicCard.modelData.backend ? "  backend=" + nicCard.modelData.backend : "")
                                                        color: Theme.overlay2; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.ethernet; label: I18n.t("Other network or host bridge…"); tint: Theme.teal
                                                        enabled: !Vm.busy
                                                        onClicked: vm.askNicSource(nicCard.modelData)
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    Sec { text: I18n.t("ADD AN ADAPTER") }
                                    Note {
                                        text: I18n.t("An added adapter is an extra network card in the guest, with its own MAC address.")
                                    }
                                    Segmented {
                                        Layout.fillWidth: true
                                        value: vm.newNicMode
                                        options: vm.nicModeOptions.slice(0, 3)
                                        onPicked: function(k) { vm.newNicMode = k; }
                                    }
                                    Note {
                                        visible: vm.newNicMode === "bridged" && Vm.hostIfacesRead && Vm.lanState !== "ok"
                                        tone: "warn"
                                        text: vm.lanWhyNot
                                    }
                                    Fold {
                                        title: I18n.t("Card model for the new adapter")
                                        Segmented {
                                            Layout.fillWidth: true
                                            value: vm.newNicModel
                                            options: [ { key: "virtio", label: I18n.t("virtio-net (Linux)") },
                                                       { key: "e1000e", label: I18n.t("e1000e (Windows)") },
                                                       { key: "rtl8139", label: "rtl8139" } ]
                                            onPicked: function(k) { vm.newNicModel = k; }
                                        }
                                        Flow {
                                            Layout.fillWidth: true
                                            spacing: 6
                                            Repeater {
                                                model: Vm.networks.filter(function(n) { return n.name !== "default" && n.name !== Vm.lanNet; })
                                                delegate: ActBtn {
                                                    required property var modelData
                                                    glyph: Icons.plus
                                                    label: I18n.t("Add adapter on ") + modelData.name
                                                    enabled: !Vm.busy
                                                    onClicked: Vm.addNic(vm.selected, modelData.name, vm.newNicModel)
                                                }
                                            }
                                            Repeater {
                                                model: Vm.userBridges
                                                delegate: ActBtn {
                                                    required property var modelData
                                                    glyph: Icons.plus
                                                    label: I18n.t("Add adapter on ") + modelData
                                                    tint: Theme.teal
                                                    enabled: !Vm.busy
                                                    onClicked: Vm.addBridgeNic(vm.selected, modelData, vm.newNicModel)
                                                }
                                            }
                                        }
                                    }
                                    ActBtn {
                                        glyph: Icons.plus; label: I18n.t("Add adapter"); tint: Theme.teal
                                        enabled: !Vm.busy && (vm.newNicMode !== "bridged" || Vm.lanState === "ok")
                                        onClicked: Vm.addNicMode(vm.selected, vm.newNicMode, vm.newNicModel)
                                    }
                                }

                                // ======== pantalla / puertos / TPM / carpetas (antes «Dispositivos») ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "display"
                                    spacing: 10


                                    Sec { text: I18n.t("DISPLAY") }
                                    Segmented {
                                        Layout.fillWidth: true
                                        value: Vm.detail.video ? Vm.detail.video.model : "qxl"
                                        options: [ { key: "qxl", label: "QXL" },
                                                   { key: "virtio", label: "virtio-gpu" },
                                                   { key: "vga", label: "VGA" } ]
                                        onPicked: function(k) { Vm.setVideo(vm.selected, k, k === "qxl" ? 65536 : 0); }
                                    }
                                    //  ⚠️ ESTA ELECCIÓN ES LA QUE DECIDE SI LA PANTALLA
                                    //  DEL INVITADO LLENA LA VENTANA, y no es cuestión de
                                    //  rendimiento. Medido aquí con el mismo invitado
                                    //  (Ubuntu 26.04 en vivo) y spice-vdagent corriendo
                                    //  dentro en los dos casos: con qxl el invitado se
                                    //  queda clavado en 1024x768 aunque el anfitrión le
                                    //  mande la petición; con virtio-gpu pasa a 2536x1325,
                                    //  que es exactamente el área de dibujo de la ventana.
                                    Note { text: I18n.t("On a Linux guest, virtio-gpu is what makes the display follow the window size. QXL cannot do it in a Wayland session — spice-vdagent changes the mode through XRandR, which Wayland does not have.") }
                                    Note {
                                        visible: vm.selWin
                                        text: I18n.t("Windows follows the window with virtio-gpu too, once the guest tools are installed inside: they bring its driver and the service that changes the resolution. Without them it stays at a fixed one.")
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "system" && vm.sysAdvOpen
                                    spacing: 10

                                    //  ⚠️ EL TPM QUE FALTABA. Windows 11 aborta su
                                    //  comprobación de requisitos con "El equipo debe
                                    //  admitir TPM 2.0" si el dominio no declara uno, y
                                    //  el asistente no ponía NINGUNO (medido: el
                                    //  `virsh dumpxml` de la win11 creada aquí no tenía
                                    //  la etiqueta <tpm>). El firmware ya estaba bien:
                                    //  con UEFI, `firmware='efi'` a secas resuelve al
                                    //  cargador con arranque seguro y libvirt añade
                                    //  <smm state='on'/> sola (comprobado en esta torre).
                                    //  O sea: lo único que faltaba era esto.
                                    Sec { text: I18n.t("TPM") }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 10
                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("Emulated TPM 2.0")
                                            color: Theme.text; wrapMode: Text.Wrap
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                        }
                                        Toggle {
                                            checked: Vm.hasTpm2
                                            enabled: !Vm.busy
                                            opacity: enabled ? 1 : 0.5
                                            onToggled: function(v) { Vm.setTpm(vm.selected, v); }
                                        }
                                    }
                                    Note {
                                        text: I18n.t("Windows 11 refuses to install without a 2.0 TPM. It is emulated by swtpm on this computer, so nothing is installed inside the guest. Windows 11 also needs UEFI firmware, which is set in the System tab.")
                                    }
                                    Note {
                                        visible: Vm.detected && !Vm.has.swtpm
                                        tone: "warn"
                                        text: I18n.t("swtpm is not installed on this computer. Without it the TPM cannot be emulated and a VM with one will refuse to start.")
                                    }
                                    Note {
                                        visible: Vm.hasTpm2 && Vm.detail.firmware !== "uefi"
                                        tone: "warn"
                                        text: I18n.t("This VM has a TPM but is set to BIOS firmware. Windows 11 needs both, and it will still report the machine as unsupported until the firmware is UEFI.")
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "ports"
                                    spacing: 10

                                    Sec { text: I18n.t("AUDIO") }
                                    Segmented {
                                        Layout.fillWidth: true
                                        value: Vm.detail.sound === "" ? "none" : Vm.detail.sound
                                        options: [ { key: "ich9", label: "Intel HD (ich9)" },
                                                   { key: "ac97", label: "AC97" },
                                                   { key: "none", label: I18n.t("No sound card") } ]
                                        onPicked: function(k) { Vm.setSound(vm.selected, k); }
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "display"
                                    spacing: 10

                                    // ---- «Guest Additions» ----
                                    //  Windows: TODO va en virtio-win-guest-tools.exe del ISO de
                                    //  virtio-win (drivers virtio, QXL, agente SPICE 0.10.5 y
                                    //  qemu-guest-agent: leído del manifiesto de su instalador).
                                    //  El ISO lo instala el módulo / el instalador; aquí solo se mete.
                                    Sec { text: I18n.t("GUEST TOOLS") }
                                    Note {
                                        text: I18n.t("Windows: open the guest tools disc inside the VM and run vexyon-guest.exe. It installs the virtio drivers (disk, network, display), the SPICE agent (shared clipboard, files dropped on the window), the QEMU guest agent and shared folders. VMs that install by themselves already get all of it.")
                                    }
                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: 6
                                        ActBtn {
                                            glyph: Icons.download
                                            label: I18n.t("Insert the guest tools disc"); tint: Theme.teal
                                            enabled: !Vm.busy && Vm.guestToolsIso !== "" && !Vm.guestToolsInserted
                                            onClicked: Vm.insertGuestTools(vm.selected)
                                        }
                                    }
                                    Note {
                                        visible: Vm.guestToolsInserted
                                        text: I18n.t("The guest tools disc is already in this VM's CD drive.")
                                    }
                                    Note {
                                        visible: Vm.detected && Vm.guestToolsIso === ""
                                        tone: "warn"
                                        text: I18n.t("The guest tools disc (virtio-win) is missing on this computer. Re-run Vexyon's installer (Arch) or rebuild (NixOS) to put it back.")
                                    }
                                    Note {
                                        text: I18n.t("Linux never runs a disc by itself. With the disc in, this once, in a terminal inside the VM (Debian, Ubuntu, Kali, Fedora, Arch, openSUSE, Alpine; on NixOS it shows what to add to its configuration):")
                                    }
                                    TextEdit {
                                        Layout.fillWidth: true
                                        text: Vm.toolsLinuxCommand
                                        readOnly: true; selectByMouse: true
                                        color: Theme.text; wrapMode: TextEdit.WrapAnywhere
                                        selectionColor: Theme.accent; selectedTextColor: Theme.onAccent
                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                    }

                                    Sec { text: I18n.t("CLIPBOARD AND AUTO-RESIZE") }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 10
                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("Share clipboard with the guest (text and images)")
                                            color: Theme.text; wrapMode: Text.Wrap
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                        }
                                        Toggle {
                                            checked: Vm.clipboardOn
                                            onToggled: function(v) { Vm.setClipboard(vm.selected, v); }
                                        }
                                    }
                                    Note {
                                        tone: Vm.hasSpiceAgent ? "info" : "warn"
                                        text: I18n.t("Needs the SPICE agent running INSIDE the guest (the guest tools above). Without it neither the shared clipboard nor the display resizing to fill the window can work — the host side alone is not enough.")
                                    }
                                    Note {
                                        text: I18n.t("Auto-resize also needs the virtio-gpu display (above). New VMs made here have it.")
                                    }
                                    Fold {
                                        Repeater {
                                            model: [
                                                { l: I18n.t("Copy and paste files with Ctrl+C / Ctrl+V, both ways (Vexyon Guest Tools)"), on: Vm.hasFiles, f: function(v) { Vm.setFiles(vm.selected, v); } },
                                                { l: I18n.t("SPICE agent channel"), on: Vm.hasSpiceAgent, f: function(v) { Vm.setSpiceAgent(vm.selected, v); } },
                                                { l: I18n.t("QEMU guest agent channel (IP addresses, clean shutdown)"), on: Vm.hasGuestAgent, f: function(v) { Vm.setGuestAgent(vm.selected, v); } },
                                                { l: I18n.t("Drop files on the VM window to copy them in"), on: Vm.fileTransferOn, f: function(v) { Vm.setFileTransfer(vm.selected, v); } }
                                            ]
                                            delegate: RowLayout {
                                                required property var modelData
                                                Layout.fillWidth: true
                                                spacing: 10
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: modelData.l
                                                    color: Theme.text; wrapMode: Text.Wrap
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                Toggle {
                                                    checked: modelData.on
                                                    onToggled: function(v) { modelData.f(v); }
                                                }
                                            }
                                        }
                                    }
                                    // ---- memoria de vídeo ----
                                    //  Medido en libvirt 12.2 + QEMU 10.2 (arranca con cada
                                    //  valor): qxl 16–64 MiB de framebuffer (vgamem), vga
                                    //  hasta 256 MiB, vmvga y bochs igual que vga.
                                    //  virtio-gpu no tiene memoria de vídeo fija.
                                    Sec { text: I18n.t("VIDEO MEMORY") }
                                    Segmented {
                                        Layout.fillWidth: true
                                        visible: vm.vramModel
                                        value: vm.vramNow
                                        options: (Vm.detail.video && Vm.detail.video.model === "qxl")
                                            ? [ { key: "16", label: "16 MiB" }, { key: "32", label: "32 MiB" }, { key: "64", label: "64 MiB" } ]
                                            : [ { key: "16", label: "16 MiB" }, { key: "32", label: "32 MiB" }, { key: "64", label: "64 MiB" },
                                                { key: "128", label: "128 MiB" }, { key: "256", label: "256 MiB" } ]
                                        onPicked: function(k) { Vm.setVram(vm.selected, k); }
                                    }
                                    Note {
                                        visible: Vm.detail.video !== null && Vm.detail.video.model === "qxl"
                                        text: I18n.t("QXL: 16 MiB is enough up to 2560×1600, 32 MiB for one 4K screen, 64 MiB for two. The guest sees the change at its next start.")
                                    }
                                    Note {
                                        visible: vm.vramModel && Vm.detail.video.model !== "qxl"
                                        text: I18n.t("The framebuffer of this display: more memory allows higher resolutions. The guest sees the change at its next start.")
                                    }
                                    Note {
                                        visible: Vm.detail.video !== null && Vm.detail.video.model === "virtio"
                                        text: I18n.t("virtio-gpu has no fixed video memory: it draws in the guest's own RAM, so there is nothing to set here. For 3D, the host memory window below plays that role.")
                                    }
                                    Fold {
                                        title: I18n.t("Other display models")
                                        Segmented {
                                            Layout.fillWidth: true
                                            value: Vm.detail.video ? Vm.detail.video.model : ""
                                            options: [ { key: "vmvga", label: "VMware SVGA" }, { key: "bochs", label: "Bochs" } ]
                                            onPicked: function(k) { Vm.setVideo(vm.selected, k, 16384); }
                                        }
                                        Note { text: I18n.t("For old or unusual guests. VMware SVGA only helps a guest that has VMware's display driver; Bochs is a plain display for UEFI guests without other drivers. Neither does 3D.") }
                                    }

                                    // ---- aceleración 3D ----
                                    Sec { text: I18n.t("3D ACCELERATION") }
                                    //  Los drivers que hay (diciembre de 2026): viogpu3d (virtio-win
                                    //  PR #943, sin fusionar) y su derivado Triton necesitan QEMU y
                                    //  virglrenderer PARCHEADOS; vgpu3d va con los de la distribución,
                                    //  pero dibuja con Venus, o sea con seccomp_sandbox=0 para TODAS
                                    //  las VMs (ver Vm.dgpu.venus), y con Windows en modo de prueba.
                                    //  Decisión pendiente del dueño: PROJECT_STATE.md.
                                    Note {
                                        visible: vm.selWin
                                        tone: "warn"
                                        text: I18n.t("Windows guests get no 3D here. The drivers that share the GPU are experimental: they need a patched QEMU, or lowering the protection of every VM on this computer (seccomp), and Windows in test mode, without Secure Boot. Vexyon does not do that by itself. For 3D in Windows, pass a second GPU to the VM (below).")
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        visible: !vm.selWin
                                        spacing: 8
                                        RowLayout {
                                            Layout.fillWidth: true
                                            spacing: 10
                                            Text {
                                                Layout.fillWidth: true
                                                text: I18n.t("3D acceleration on every start")
                                                color: Theme.text; wrapMode: Text.Wrap
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                            }
                                            Toggle {
                                                checked: Vm.detail.accel === true
                                                enabled: !Vm.busy && (Vm.can3d || Vm.detail.accel === true)
                                                opacity: enabled ? 1 : 0.5
                                                onToggled: function(v) { Vm.setAccel(vm.selected, v); }
                                            }
                                        }
                                        Note { text: I18n.t("The VM draws with this computer's GPU, which goes on using it: smooth animations and OpenGL (virgl). New Linux VMs have it on. If a start with 3D fails, the VM starts without it and you are told. “Start with 3D acceleration” does it once, on the dedicated GPU. While 3D is on, snapshots need the VM off.") }
                                        Note {
                                            visible: Vm.dgpu.state === "none"
                                            tone: "warn"
                                            text: I18n.t("This computer has no dedicated GPU, so “Start with 3D acceleration” is not offered.")
                                        }
                                        Segmented {
                                            Layout.fillWidth: true
                                            value: Vm.detail.gl3d.mode
                                            options: [ { key: "virgl", label: I18n.t("OpenGL (virgl)") },
                                                       { key: "venus", label: I18n.t("OpenGL + Vulkan (Venus)"), off: Vm.dgpu.venus !== "1" },
                                                       { key: "native", label: I18n.t("Native (Intel and AMD)"), off: Vm.nvidiaNode(Vm.dgpu.session) } ]
                                            onPicked: function(k) {
                                                if ((k === "venus" && Vm.dgpu.venus !== "1") || (k === "native" && Vm.nvidiaNode(Vm.dgpu.session))) return;
                                                var g = Vm.detail.gl3d;
                                                Vm.setGl3d(vm.selected, k, k !== "virgl" && g.hostmem === "0" ? "4096" : g.hostmem,
                                                           k !== "virgl" || g.blob === "on");
                                            }
                                        }
                                        Note {
                                            visible: Vm.dgpu.venus !== "1"
                                            tone: Vm.detail.gl3d.mode === "venus" ? "warn" : "info"
                                            text: I18n.t("Vulkan (Venus) cannot be used on this computer: libvirt does not let QEMU create the process that draws it (seccomp), and allowing it would lower the protection of every VM. A VM set to it uses OpenGL.")
                                        }
                                        Note {
                                            visible: Vm.detail.gl3d.mode === "venus" && Vm.dgpu.venus === "1"
                                            tone: "warn"
                                            text: I18n.t("Venus is experimental. It needs, on this computer, a Vulkan driver for that GPU and a virglrenderer built with Venus, and Mesa 24.2 or newer inside the guest. If the VM does not start or shows errors, go back to OpenGL.")
                                        }
                                        Note {
                                            visible: Vm.detail.gl3d.mode === "native"
                                            tone: "warn"
                                            text: I18n.t("Native: the guest uses the real Mesa driver of an Intel or AMD GPU. Experimental, and not tested by Vexyon. It needs QEMU 11 and virglrenderer 1.3 here, and inside kernel 6.14 and Mesa 26.1 (Intel) or 25.0 (AMD). If there is no picture, go back to OpenGL.")
                                        }
                                        Fold {
                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 10
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: I18n.t("Hand frames to the window without copying them")
                                                    color: Theme.text; wrapMode: Text.Wrap
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                Toggle {
                                                    checked: Vm.detail.frames === "shared"
                                                    onToggled: function(v) { Vm.setFrames(vm.selected, v ? "shared" : "copied"); }
                                                }
                                            }
                                            Note { text: I18n.t("Less processor on a 4K window (13 % of a core instead of 48 %, measured). In exchange the guest's GPU waits for each frame to be shown, so games and benchmarks do not go beyond the screen's rate. Off, the picture is as smooth.") }
                                            RowLayout {
                                                Layout.fillWidth: true
                                                spacing: 10
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: I18n.t("Blob resources (buffers shared instead of copied)")
                                                    color: Theme.text; wrapMode: Text.Wrap
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                Toggle {
                                                    checked: Vm.detail.gl3d.blob === "on"
                                                    enabled: Vm.detail.gl3d.mode === "virgl"
                                                    onToggled: function(v) { Vm.setGl3d(vm.selected, Vm.detail.gl3d.mode, Vm.detail.gl3d.hostmem, v); }
                                                }
                                            }
                                            Text {
                                                text: I18n.t("Host memory window (hostmem)"); color: Theme.subtext0
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                            }
                                            Segmented {
                                                Layout.fillWidth: true
                                                value: Vm.detail.gl3d.hostmem
                                                options: [ { key: "0", label: I18n.t("No window"), off: Vm.detail.gl3d.mode !== "virgl" },
                                                           { key: "1024", label: "1 GiB" }, { key: "2048", label: "2 GiB" },
                                                           { key: "4096", label: "4 GiB" }, { key: "8192", label: "8 GiB" } ]
                                                onPicked: function(k) {
                                                    if (k === "0" && Vm.detail.gl3d.mode !== "virgl") return;
                                                    Vm.setGl3d(vm.selected, Vm.detail.gl3d.mode, k, Vm.detail.gl3d.blob === "on");
                                                }
                                            }
                                            Note { text: I18n.t("Blob resources and the host memory window let the guest map GPU buffers directly instead of copying them; Venus needs both (4 GiB by default). The window is address space, not RAM taken up front; blob resources make the guest's memory shared, which libvirt sets up by itself.") }
                                        }
                                    }

                                    // ---- passthrough de GPU (VFIO) ----
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        onVisibleChanged: if (visible) Vm.probePci()
                                        Component.onCompleted: if (visible) Vm.probePci()
                                        Sec { text: I18n.t("GPU PASSTHROUGH (VFIO)") }
                                        Note { text: I18n.t("Gives a whole physical GPU to the VM: real 3D for any guest, Windows included, with the GPU's own driver inside. The GPU of this computer's display is never offered.") }
                                        Note {
                                            visible: Vm.pci.probed && Vm.pci.gpus.length < 2
                                            tone: "warn"
                                            text: I18n.t("This computer has only one GPU. Passing it to a VM would leave this computer without a display, so passthrough is not offered.")
                                        }
                                        Note {
                                            visible: Vm.pci.probed && Vm.pci.gpus.length >= 2 && !Vm.pci.iommu
                                            tone: "warn"
                                            text: I18n.t("The IOMMU (Intel VT-d / AMD-Vi) is off, and passthrough needs it. Turn it on in the firmware (BIOS/UEFI) settings; that is the one thing Vexyon cannot do for you.")
                                        }
                                        Repeater {
                                            model: Vm.pci.gpus.length >= 2 && Vm.pci.iommu ? Vm.pci.gpus : []
                                            delegate: ColumnLayout {
                                                id: pg
                                                required property var modelData
                                                readonly property string why: Vm.pciWhyNot(modelData)
                                                readonly property bool inVm: Vm.detail.pcidevs.indexOf(modelData.addr) !== -1
                                                Layout.fillWidth: true
                                                spacing: 4
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 10
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: (pg.modelData.name !== "" ? pg.modelData.name : vm.gpuVendor(pg.modelData.vendor))
                                                              + "  ·  " + pg.modelData.addr
                                                              + (pg.modelData.driver !== "" ? "  ·  " + pg.modelData.driver : "")
                                                        color: Theme.text; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                    }
                                                    ActBtn {
                                                        visible: pg.why === "" && !pg.inVm
                                                        glyph: Icons.plus; label: I18n.t("Pass to this VM"); tint: Theme.teal
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Pass this GPU to the VM?"), vm.pciWarning,
                                                            I18n.t("Pass to this VM"), false,
                                                            function() { Vm.addPci(vm.selected, pg.modelData.funcs); })
                                                    }
                                                    ActBtn {
                                                        visible: pg.inVm
                                                        glyph: Icons.trash; label: I18n.t("Remove from this VM"); tint: Theme.red
                                                        enabled: !Vm.busy
                                                        onClicked: Vm.delPci(vm.selected, pg.modelData.funcs)
                                                    }
                                                }
                                                Note {
                                                    visible: pg.why === "display"
                                                    text: I18n.t("This is the GPU of this computer's display: not offered.")
                                                }
                                                Note {
                                                    visible: pg.why === "group"
                                                    tone: "warn"
                                                    text: I18n.t("It shares its IOMMU group with other devices (%1): passing it would take them too, so it is not offered.").arg(pg.modelData.others.join(", "))
                                                }
                                            }
                                        }
                                        Note {
                                            visible: Vm.detail.pcidevs.length > 0
                                            tone: "warn"
                                            text: vm.pciWarning
                                        }
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "ports"
                                    spacing: 10
                                    // El inventario USB se relee al ENTRAR en la
                                    // pestaña. `onTabChanged` de la ventana solo
                                    // cubre los cambios de pestaña; esto cubre
                                    // además el caso de que la pestaña ya fuera
                                    // la activa al construirse la vista.
                                    onVisibleChanged: if (visible) Vm.loadHostUsb()
                                    Component.onCompleted: if (visible) Vm.loadHostUsb()

                                    Sec { text: I18n.t("USB PASSTHROUGH") }
                                    Note {
                                        tone: "warn"
                                        text: I18n.t("While a device is passed through it belongs to the VM and stops working on this computer. Do not pass through the keyboard or mouse you are using.")
                                    }
                                    Note { text: I18n.t("A device added here works like a VirtualBox USB filter: it is matched by vendor and product, on any port, and taken by the VM at each start if it is plugged in; if it is not, the VM starts without it. Plugged in later, attach it again here or from the VM window's USB menu.") }
                                    Repeater {
                                        model: Vm.detail.usbdevs
                                        delegate: RowLayout {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            spacing: 8
                                            Text {
                                                Layout.fillWidth: true
                                                text: Vm.usbLabel(modelData.vendor, modelData.product)
                                                color: Theme.text; elide: Text.ElideRight
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                            }
                                            ActBtn {
                                                glyph: Icons.close; label: I18n.t("Detach")
                                                danger: true; tint: Theme.red
                                                enabled: !Vm.busy
                                                onClicked: Vm.detachUsb(vm.selected, modelData.vendor, modelData.product)
                                            }
                                        }
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("Devices on this computer")
                                            color: Theme.subtext0
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                        }
                                        ActBtn { glyph: Icons.refresh; onClicked: Vm.loadHostUsb() }
                                    }
                                    Repeater {
                                        model: Vm.hostUsb
                                        delegate: RowLayout {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            spacing: 8
                                            Text {
                                                Layout.fillWidth: true
                                                text: modelData.label
                                                color: Theme.subtext1; elide: Text.ElideRight
                                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                            }
                                            ActBtn {
                                                glyph: Icons.plus; label: I18n.t("Pass through")
                                                enabled: !Vm.busy && !Vm.usbAttached(modelData.vendor, modelData.product)
                                                onClicked: vm.ask(I18n.t("Pass this device to the VM?"),
                                                    modelData.label + "\n\n" + I18n.t("It will stop working on this computer until you detach it again."),
                                                    I18n.t("Pass through"), true,
                                                    function() { Vm.attachUsb(vm.selected, modelData.vendor, modelData.product); })
                                            }
                                        }
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "shared"
                                    spacing: 10

                                    Sec { text: I18n.t("FILES BETWEEN THIS COMPUTER AND THE VM") }
                                    Note {
                                        tone: "warn"
                                        text: I18n.t("Copying files with Ctrl+C in your file manager and Ctrl+V inside the VM (or back) is not possible: the SPICE clipboard carries text and images only. That is a limit of SPICE, not something to switch on.")
                                    }
                                    Note {
                                        text: I18n.t("What works: drag files from your file manager onto the VM's display window to copy them in (needs the SPICE agent); a shared folder with virtiofs below (Linux; Windows needs WinFsp and the virtio-win viofs service); or a folder shared from the display window (WebDAV, below).")
                                    }
                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 10
                                        Text {
                                            Layout.fillWidth: true
                                            text: I18n.t("Share a folder from the display window (WebDAV)")
                                            color: Theme.text; wrapMode: Text.Wrap
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                        }
                                        Toggle {
                                            checked: Vm.hasWebdav
                                            onToggled: function(v) { Vm.setWebdav(vm.selected, v); }
                                        }
                                    }
                                    Note {
                                        visible: Vm.hasWebdav
                                        text: I18n.t("In the display window: menu → Preferences → Share folder. Inside the guest, spice-webdavd must be installed (Windows: its installer from spice-space.org; Linux: the spice-webdavd package); the folder then appears as a network drive.")
                                    }

                                    Sec { text: I18n.t("SHARED FOLDERS") }
                                    Note {
                                        tone: "warn"
                                        text: I18n.t("Shared folders use virtiofs. The host side is set up here, but the guest must mount the tag itself — nothing appears inside the guest automatically. The VM also needs shared memory, which is added for you.")
                                    }
                                    // ⚠️ Sin virtiofsd en el ANFITRIÓN, una VM con
                                    // carpeta compartida NO ARRANCA. Añadir una
                                    // aquí dejaría la VM sin poder encenderse, así
                                    // que el botón se apaga y se dice qué instalar.
                                    Note {
                                        visible: Vm.detected && !Vm.has.virtiofs
                                        tone: "warn"
                                        text: I18n.t("virtiofsd is not installed on this computer. A VM with a shared folder will refuse to start without it, so this is disabled.")
                                    }
                                    //  3.0: virtiofsd lo instala Vexyon. Si falta,
                                    //  se dice cómo volver a ponerlo, no qué teclear.
                                    Note {
                                        visible: Vm.detected && !Vm.has.virtiofs && Vm.platform === "nixos"
                                        text: I18n.t("Vexyon's NixOS module installs it. If it is missing, your configuration sets its own virtualisation.libvirtd.qemu.vhostUserPackages: add pkgs.virtiofsd to that list, or remove the line, and rebuild.")
                                    }
                                    Note {
                                        visible: Vm.detected && !Vm.has.virtiofs && Vm.platform === "arch"
                                        text: I18n.t("Vexyon's installer installs it. Run ./install.sh again to put back what is missing.")
                                    }
                                    Repeater {
                                        model: Vm.detail.fs
                                        delegate: RowLayout {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            spacing: 8
                                            ColumnLayout {
                                                Layout.fillWidth: true
                                                spacing: 0
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: modelData.tag
                                                    color: Theme.text; font.bold: true; elide: Text.ElideRight
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                }
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: modelData.source
                                                    color: Theme.subtext0; elide: Text.ElideMiddle
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                }
                                            }
                                            ActBtn {
                                                glyph: Icons.trash; label: I18n.t("Remove")
                                                danger: true; tint: Theme.red
                                                enabled: !Vm.busy
                                                onClicked: Vm.removeSharedFolder(vm.selected, modelData.tag)
                                            }
                                        }
                                    }
                                    Repeater {
                                        model: Vm.detail.fs.length > 0 ? [ Vm.detail.fs[0].tag ] : []
                                        delegate: Note {
                                            required property var modelData
                                            text: I18n.t("Inside the guest, mount it with:") + "  sudo mount -t virtiofs " + modelData + " /mnt"
                                        }
                                    }
                                    ActBtn {
                                        glyph: Icons.plus; label: I18n.t("Add shared folder")
                                        enabled: !Vm.busy && Vm.has.virtiofs
                                        onClicked: vm.ask2(I18n.t("Share a folder with the guest"),
                                            I18n.t("The tag is the name the guest mounts, not a path."),
                                            [ { key: "path", label: I18n.t("Folder on this computer"), value: Quickshell.env("HOME"), pick: "folder" },
                                              { key: "tag",  label: I18n.t("Tag the guest will mount"), value: "share" } ],
                                            I18n.t("Share"),
                                            function(v) { if (v.path !== "" && v.tag !== "") Vm.addSharedFolder(vm.selected, v.path, v.tag); })
                                    }
                                }

                                // ======== snapshots ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "snapshots"
                                    spacing: 8

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 8
                                        Field { id: snapName; label: I18n.t("Snapshot name"); placeholder: "snap1" }
                                        ActBtn {
                                            Layout.alignment: Qt.AlignBottom
                                            Layout.bottomMargin: 12
                                            glyph: Icons.plus; label: I18n.t("Create")
                                            tint: Theme.accent
                                            enabled: !Vm.busy && snapName.text !== ""
                                            onClicked: { Vm.snapCreate(vm.selected, snapName.text, ""); snapName.text = ""; }
                                        }
                                    }

                                    Text {
                                        Layout.fillWidth: true
                                        visible: Vm.snapshots.length === 0
                                        text: I18n.t("No snapshots")
                                        color: Theme.overlay2
                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                    }

                                    Repeater {
                                        model: Vm.snapshots
                                        //  Árbol: cada instantánea sangrada bajo su padre
                                        //  (orden topológico de libvirt), y la actual
                                        //  —desde la que sigue la VM— con su marca.
                                        delegate: Rectangle {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            Layout.leftMargin: Math.min(modelData.depth, 8) * 24
                                            implicitHeight: snapCol.implicitHeight + 16
                                            radius: Theme.radius
                                            color: Theme.surface0
                                            border.width: 1; border.color: modelData.current ? Theme.accent : Theme.overlay0
                                            ColumnLayout {
                                                id: snapCol
                                                anchors.left: parent.left; anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                anchors.leftMargin: 12; anchors.rightMargin: 12
                                                spacing: 6
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 8
                                                    Text {
                                                        visible: modelData.depth > 0
                                                        text: "└"; color: Theme.overlay2
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: modelData.name; color: Theme.text
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                        font.bold: true; elide: Text.ElideRight
                                                    }
                                                    Text {
                                                        visible: modelData.current
                                                        text: I18n.t("Current state comes from here"); color: Theme.accent
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                }
                                                Text {
                                                    Layout.fillWidth: true
                                                    visible: modelData.created !== ""
                                                    text: modelData.created; color: Theme.subtext0
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    elide: Text.ElideRight
                                                }
                                                Flow {
                                                    Layout.fillWidth: true
                                                    spacing: 6
                                                    ActBtn {
                                                        glyph: Icons.back; label: I18n.t("Restore")
                                                        tint: Theme.blue
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Restore this snapshot?"),
                                                            I18n.t("The VM goes back to the state saved in this snapshot. Everything changed since then is lost."),
                                                            I18n.t("Restore"), true,
                                                            function() { Vm.snapRevert(vm.selected, modelData.name); })
                                                    }
                                                    ActBtn {
                                                        glyph: Icons.trash; label: I18n.t("Delete")
                                                        danger: true; tint: Theme.red
                                                        enabled: !Vm.busy
                                                        onClicked: vm.ask(I18n.t("Delete this snapshot?"),
                                                            I18n.t("The snapshot is removed permanently. The VM itself is not touched."),
                                                            I18n.t("Delete"), true,
                                                            function() { Vm.snapDelete(vm.selected, modelData.name); })
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // ======== redes ========
                                ColumnLayout {
                                    Layout.fillWidth: true
                                    visible: vm.tab === "networks"
                                    spacing: 8
                                    Text {
                                        Layout.fillWidth: true
                                        text: I18n.t("libvirt networks on this host. `default` is the NAT network new VMs use. A VM can sit on several at once — add one adapter per network in the Network tab.")
                                        color: Theme.subtext0; wrapMode: Text.Wrap
                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                    }
                                    //  Quitar un adaptador NUNCA toca una red: Vm.removeNic hace
                                    //  `detach-device` con el <interface> exacto de ESA VM. Se dice
                                    //  aquí porque es justo lo que se sospechó que había borrado
                                    //  `default`, y no fue eso (`net-list --all` la seguía
                                    //  listando activa después de quitar el adaptador).
                                    Note {
                                        text: I18n.t("Removing an adapter in a VM's Network tab only detaches that VM's interface — it never deletes the network itself, so the network stays here for every other VM.")
                                    }
                                    //  Red de rescate: si `default` falta (borrada desde fuera del
                                    //  shell, con virsh o con virt-manager) las VMs se quedan sin
                                    //  ninguna salida a internet y no había forma de recuperarla
                                    //  desde aquí. Solo aparece cuando de verdad falta.
                                    Note {
                                        visible: !vm.hasDefaultNet
                                        tone: "warn"
                                        text: I18n.t("The `default` NAT network is missing from this host. Without it VMs have no route to the internet — host-only and internal networks are local-only. It can be recreated with libvirt's original definition (192.168.122.0/24 with DHCP).")
                                    }
                                    ActBtn {
                                        visible: !vm.hasDefaultNet
                                        glyph: Icons.plus; label: I18n.t("Restore the default network")
                                        tint: Theme.teal
                                        enabled: !Vm.busy
                                        onClicked: Vm.netRestoreDefault()
                                    }
                                    Flow {
                                        Layout.fillWidth: true
                                        spacing: 6
                                        ActBtn {
                                            glyph: Icons.plus; label: I18n.t("New network")
                                            tint: Theme.accent
                                            enabled: !Vm.busy
                                            onClicked: vm.ask2(I18n.t("Create a virtual network"),
                                                I18n.t("A new libvirt network. VMs join it by adding an adapter on it, and a VM can be on several networks at once."),
                                                [ { key: "name", label: I18n.t("Name"), value: "" },
                                                  { key: "mode", label: I18n.t("What this network can reach"), value: "nat",
                                                    choices: [
                                                      { key: "nat", label: I18n.t("NAT (out to the internet)"),
                                                        note: I18n.t("VMs reach the outside world through this computer, and each other. Same idea as `default`.") },
                                                      { key: "hostonly", label: I18n.t("Host-only"),
                                                        note: I18n.t("VMs reach each other and this computer, but have no route out. By default the host takes the LAST address, so .1 stays free for a router VM.") },
                                                      { key: "internal", label: I18n.t("Internal"),
                                                        note: I18n.t("VMs reach only each other. Not even this computer is on the network, so there is no address range and no DHCP.") } ] },
                                                  //  Red y dirección del anfitrión, por separado (ver
                                                  //  Vm.netPlan). En Internal no hay ni una ni otra.
                                                  { key: "subnet", label: I18n.t("Network (address/prefix)"), value: "192.168.100.0/24",
                                                    placeholder: "192.168.100.0/24",
                                                    showIf: function(v) { return v.mode !== "internal"; } },
                                                  { key: "host", label: I18n.t("Host address on this network (empty = automatic)"), value: "",
                                                    placeholder: I18n.t("automatic"),
                                                    showIf: function(v) { return v.mode !== "internal"; } },
                                                  { key: "dhcp", label: I18n.t("Hand out addresses (DHCP)"), value: "yes",
                                                    showIf: function(v) { return v.mode !== "internal"; },
                                                    choices: [
                                                      { key: "yes", label: I18n.t("Yes"),
                                                        note: I18n.t("libvirt hands out addresses on this network.") },
                                                      { key: "no", label: I18n.t("No"),
                                                        note: I18n.t("You set the addresses inside each guest yourself.") } ] } ],
                                                I18n.t("Create"),
                                                function(v) {
                                                    Vm.createNetwork({ name: v.name, mode: v.mode, subnet: v.subnet,
                                                                       hostIp: v.host, dhcp: v.dhcp === "yes", autostart: true });
                                                },
                                                vm.netPreview)
                                        }
                                        //  Diagnóstico SOLO a petición: una pasada de lectura
                                        //  y se acaba (ver Vm.diagnoseNetworks). Sin sondeo.
                                        ActBtn {
                                            glyph: Icons.search; label: I18n.t("Diagnose networks")
                                            enabled: !Vm.busy && !Vm.netDiagBusy
                                            onClicked: Vm.diagnoseNetworks()
                                        }
                                    }
                                    ColumnLayout {
                                        Layout.fillWidth: true
                                        visible: Vm.netDiagRan || Vm.netDiagBusy
                                        spacing: 6
                                        Note {
                                            visible: Vm.netDiagBusy
                                            text: I18n.t("Checking the networks…")
                                        }
                                        Note {
                                            visible: !Vm.netDiagBusy && Vm.netDiag.filter(function(d) { return d.level !== "info"; }).length === 0
                                            text: I18n.t("No problems found: every running VM adapter is on its network's bridge, no address conflicts, nothing in the firewall known to cut VM traffic.")
                                        }
                                        Repeater {
                                            model: Vm.netDiagBusy ? [] : Vm.netDiag
                                            delegate: Rectangle {
                                                required property var modelData
                                                Layout.fillWidth: true
                                                implicitHeight: dgCol.implicitHeight + 14
                                                radius: Theme.radius
                                                color: Theme.surface0
                                                border.width: 1
                                                border.color: modelData.level === "bad" ? Theme.red
                                                            : modelData.level === "warn" ? Theme.yellow : Theme.overlay0
                                                ColumnLayout {
                                                    id: dgCol
                                                    anchors.left: parent.left; anchors.right: parent.right
                                                    anchors.verticalCenter: parent.verticalCenter
                                                    anchors.leftMargin: 12; anchors.rightMargin: 12
                                                    spacing: 4
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: modelData.title
                                                        color: modelData.level === "bad" ? Theme.red
                                                             : modelData.level === "warn" ? Theme.yellow : Theme.text
                                                        wrapMode: Text.Wrap; font.bold: true
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        visible: text !== ""
                                                        text: modelData.detail
                                                        color: Theme.subtext1; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        visible: text !== ""
                                                        text: modelData.fix
                                                        color: Theme.subtext0; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        visible: modelData.cmd !== ""
                                                        text: modelData.cmd
                                                        color: Theme.text; wrapMode: Text.WrapAnywhere
                                                        font.family: "monospace"; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                    Flow {
                                                        Layout.fillWidth: true
                                                        visible: modelData.net !== "" || modelData.settings
                                                        spacing: 6
                                                        ActBtn {
                                                            visible: modelData.net !== ""
                                                            glyph: Icons.refresh; label: I18n.t("Reconnect")
                                                            tint: Theme.green
                                                            enabled: !Vm.busy
                                                            onClicked: Vm.netReconnect(modelData.net)
                                                        }
                                                        ActBtn {
                                                            visible: modelData.settings
                                                            glyph: Icons.gear; label: I18n.t("Open Settings → Virtualization")
                                                            onClicked: { Panels.close("vmManager"); Panels.openSettingsAt("virtualization"); }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    Repeater {
                                        model: Vm.networks
                                        delegate: Rectangle {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            implicitHeight: netCol.implicitHeight + 16
                                            radius: Theme.radius
                                            color: Theme.surface0
                                            border.width: 1; border.color: Theme.overlay0
                                            ColumnLayout {
                                                id: netCol
                                                anchors.left: parent.left; anchors.right: parent.right
                                                anchors.verticalCenter: parent.verticalCenter
                                                anchors.leftMargin: 12; anchors.rightMargin: 12
                                                spacing: 6
                                                RowLayout {
                                                    Layout.fillWidth: true
                                                    spacing: 8
                                                    Rectangle {
                                                        width: 9; height: 9; radius: 4.5
                                                        color: modelData.state === "active" ? Theme.green : Theme.overlay2
                                                    }
                                                    Text {
                                                        Layout.fillWidth: true
                                                        text: modelData.name; color: Theme.text
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                                        font.bold: true; elide: Text.ElideRight
                                                    }
                                                    Text {
                                                        text: modelData.state === "active" ? I18n.t("Active") : I18n.t("Inactive")
                                                        color: Theme.subtext0
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                }
                                                //  Qué es cada red de un vistazo: sin esto,
                                                //  con varias redes propias la lista solo
                                                //  decía nombres y no distinguía nada.
                                                Text {
                                                    Layout.fillWidth: true
                                                    text: vm.netModeLabel(modelData.mode)
                                                          + (modelData.ip !== "" ? "  ·  " + modelData.ip + "/" + Vm.maskBits(modelData.netmask) : "")
                                                          + "  ·  " + (modelData.dhcp ? I18n.t("DHCP on") : I18n.t("DHCP off"))
                                                          //  el puente del anfitrión (virbrN): lo que sale en
                                                          //  `ip link` y en el diagnóstico
                                                          + (modelData.bridge !== "" ? "  ·  " + modelData.bridge : "")
                                                    color: Theme.subtext0; wrapMode: Text.Wrap
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                }
                                                //  Qué VMs ENCENDIDAS cuelgan de ella ahora mismo: es
                                                //  lo que se pierde al pararla o borrarla.
                                                Text {
                                                    Layout.fillWidth: true
                                                    readonly property var users: Vm.vmsOnNet(modelData.name)
                                                    visible: users.length > 0
                                                    text: I18n.t("In use by running VMs:") + " " + users.join(", ")
                                                    color: Theme.subtext1; wrapMode: Text.Wrap
                                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                }
                                                Flow {
                                                    Layout.fillWidth: true
                                                    spacing: 6
                                                    ActBtn {
                                                        glyph: Icons.play; label: I18n.t("Start")
                                                        tint: Theme.green
                                                        enabled: !Vm.busy && modelData.state !== "active"
                                                        onClicked: Vm.netStart(modelData.name)
                                                    }
                                                    //  Con VMs encendidas dentro se pregunta antes y se
                                                    //  dice cuáles: se quedan sin red hasta que vuelva a
                                                    //  arrancar (y Arrancar las reengancha).
                                                    ActBtn {
                                                        glyph: Icons.power; label: I18n.t("Stop")
                                                        tint: Theme.peach
                                                        enabled: !Vm.busy && modelData.state === "active"
                                                        onClicked: {
                                                            var n = modelData.name, u = Vm.vmsOnNet(n);
                                                            if (u.length === 0) { Vm.netStop(n); return; }
                                                            vm.ask(I18n.t("Stop this network?"),
                                                                I18n.t("These running VMs lose this connection until the network is started again — starting it from here plugs them back in:") + " " + u.join(", "),
                                                                I18n.t("Stop"), true,
                                                                function() { Vm.netStop(n); });
                                                        }
                                                    }
                                                    ActBtn {
                                                        glyph: modelData.autostart ? Icons.check : Icons.close
                                                        label: I18n.t("Autostart")
                                                        tint: modelData.autostart ? Theme.green : Theme.overlay2
                                                        enabled: !Vm.busy
                                                        onClicked: Vm.netAutostart(modelData.name, !modelData.autostart)
                                                    }
                                                    //  ⚠️ `default` NO se borra. Es la única red que
                                                    //  sale a internet sin configurar nada, la usan
                                                    //  todas las VMs nuevas, y las redes propias del
                                                    //  shell (host-only, interna, NAT nueva) NO la
                                                    //  sustituyen: quedan aisladas. Perderla se nota
                                                    //  en TODAS las VMs a la vez y desde aquí no
                                                    //  había forma de deshacerlo. Vm.netDelete lo
                                                    //  rechaza también por su cuenta.
                                                    ActBtn {
                                                        glyph: Icons.trash; label: I18n.t("Delete")
                                                        danger: true; tint: Theme.red
                                                        enabled: !Vm.busy && modelData.name !== Vm.protectedNet
                                                        onClicked: {
                                                            var n = modelData.name, u = Vm.vmsOnNet(n);
                                                            vm.ask(I18n.t("Delete this network?"),
                                                                I18n.t("The network is stopped and its definition removed. Any VM with an adapter on it loses that connection until you point the adapter somewhere else.")
                                                                + (u.length === 0 ? ""
                                                                   : "\n\n" + I18n.t("These running VMs keep their adapter (same MAC), but it will be connected to nothing until you change its network or create a network with this name again:") + " " + u.join(", ")),
                                                                I18n.t("Delete"), true,
                                                                function() { Vm.netDelete(n); });
                                                        }
                                                    }
                                                    Text {
                                                        visible: modelData.name === Vm.protectedNet
                                                        text: I18n.t("Built in — cannot be deleted")
                                                        color: Theme.subtext0
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                    Text {
                                                        visible: modelData.name === Vm.lanNet
                                                        Layout.fillWidth: true
                                                        text: I18n.t("Made by Vexyon for Bridged adapters (macvtap on the wired card). If you delete it, it is made again when a bridged VM starts.")
                                                        color: Theme.subtext0; wrapMode: Text.Wrap
                                                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // ==================== diálogo: crear VM ====================
        Rectangle {
            anchors.fill: parent
            visible: vm.creating
            onVisibleChanged: if (visible) Vm.loadHostIfaces()
            color: "#000000aa"
            MouseArea { anchors.fill: parent; onClicked: vm.creating = false }

            Card {
                anchors.centerIn: parent
                // Responsive en LOS DOS ejes: nunca más grande que la ventana.
                width: Math.min(parent.width - 28, 560)
                height: Math.min(parent.height - 28, createCol.implicitHeight + 28)
                MouseArea { anchors.fill: parent }   // no cerrar al pinchar dentro

                Flickable {
                    anchors.fill: parent
                    anchors.margins: 14
                    contentHeight: createCol.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds

                    ColumnLayout {
                        id: createCol
                        width: parent.width
                        spacing: 10

                        Text {
                            Layout.fillWidth: true
                            text: I18n.t("New virtual machine"); color: Theme.text
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 2
                            font.bold: true
                        }

                        Field {
                            id: cName
                            label: I18n.t("Name")
                            placeholder: "debian-13"
                            valid: cName.text === "" || (Vm.validName(cName.text) && !Vm.nameTaken(cName.text))
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: cName.text !== "" && !cName.valid
                            text: Vm.nameTaken(cName.text)
                                  ? I18n.t("A VM with that name already exists.")
                                  : I18n.t("Letters, digits, dot, dash and underscore only.")
                            color: Theme.red; wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                        }

                        //  ⚠️ ESTE SELECTOR NO ES UNA ETIQUETA. De él salen la
                        //  controladora del disco, el modelo de la tarjeta de
                        //  red y si hay TPM — las tres cosas que hacían que una
                        //  VM de Windows creada aquí no viera su disco, no
                        //  tuviera red y no pasara de la pantalla de requisitos.
                        //  Ver Vm.osDiskBus / osNicModel / osNeedsTpm. Se rellena
                        //  solo con el nombre de la ISO (`touched` deja de
                        //  seguirlo en cuanto el usuario elige a mano).
                        Text {
                            Layout.fillWidth: true
                            text: I18n.t("Guest operating system"); color: Theme.subtext0
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        }
                        Segmented {
                            id: cOs
                            property bool touched: false
                            Layout.fillWidth: true
                            value: "linux"
                            options: [ { key: "linux",   label: I18n.t("Linux") },
                                       { key: "windows", label: I18n.t("Windows 10 / Server") },
                                       { key: "win11",   label: I18n.t("Windows 11") } ]
                            onPicked: function(k) { cOs.touched = true; cOs.value = k; }
                            Connections {
                                target: cIso
                                function onTextChanged() {
                                    if (!cOs.touched) cOs.value = Vm.guessOsType(cIso.text);
                                    Vm.inspectIso(cIso.text.trim());
                                }
                            }
                            //  Lo que dice el propio disco manda sobre su nombre, y
                            //  propone un tamaño con el que ese sistema va bien
                            //  (si nadie ha escrito otro).
                            Connections {
                                target: Vm
                                function onIsoInfoChanged() {
                                    var i = Vm.isoInfo;
                                    if (!vm.creating || i.os === "") return;
                                    if (!cOs.touched) cOs.value = i.os;
                                    cEdition.value = "" + i.edition;
                                    cDesk.value = i.family === "kali" ? "xfce" : i.family === "arch" ? "kde" : "gnome";
                                    if (cMem.text === "2048") cMem.text = "4096";
                                    if (cCpu.text === "2") cCpu.text = "4";
                                    if (["20", "40", "64"].indexOf(cDisk.text) !== -1) cDisk.text = i.os === "linux" ? "40" : "64";
                                }
                            }
                        }
                        Field { id: cIso; label: I18n.t("Installation ISO (optional)"); pick: "file"; pickKind: "iso"
                                placeholder: Quickshell.env("HOME") + "/…/linux.iso" }

                        // ---- instalación automática ----
                        //  Solo si el disco es uno que se sabe responder
                        //  (vexyon-vm-install inspect). Lo demás, como siempre.
                        ColumnLayout {
                            id: cAutoBox
                            readonly property bool can: Vm.isoInfo.auto && Vm.isoInfo.path === Vm.expandPath(cIso.text.trim()) && cIso.text.trim() !== ""
                            readonly property bool on: can && cAuto.checked
                            Layout.fillWidth: true
                            visible: can
                            spacing: 8
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10
                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("Install by itself") + " · " + Vm.isoInfo.name
                                    color: Theme.text; wrapMode: Text.Wrap
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                                }
                                Toggle { id: cAuto; checked: true; onToggled: function(v) { cAuto.checked = v; } }
                            }
                            Note {
                                text: cAutoBox.on
                                      ? I18n.t("Nothing to answer: the system is installed, with this user, its drivers and the guest tools. The whole virtual disk is used. It takes from 5 to 30 minutes; Linux needs a network, except on complete discs.")
                                      : I18n.t("The installer will ask its questions in the VM's window.")
                            }
                            GridLayout {
                                Layout.fillWidth: true
                                visible: cAutoBox.on
                                columns: createCol.width < 380 ? 1 : 2
                                columnSpacing: 8
                                rowSpacing: 8
                                Field { id: cUser; label: I18n.t("User"); placeholder: Quickshell.env("USER") || "user"
                                        text: (Quickshell.env("USER") || "").toLowerCase()
                                        valid: text === "" || /^[a-z][a-z0-9_-]{0,19}$/.test(text) }
                                Field { id: cPass; label: I18n.t("Password"); secret: true }
                            }
                            Text {
                                visible: cAutoBox.on && Vm.isoInfo.editions.length > 1
                                text: I18n.t("Edition"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cEdition
                                Layout.fillWidth: true
                                visible: cAutoBox.on && options.length > 1
                                value: ""
                                options: Vm.isoInfo.editions.map(function(e) {
                                    return { key: "" + e.index, label: e.name.replace(/^Windows (Server )?/, "") + (e.core && !/core/i.test(e.name) ? " (" + I18n.t("no desktop") + ")" : "") }; })
                                onPicked: function(k) { cEdition.value = k; }
                            }
                            Text {
                                visible: cDesk.visible
                                text: I18n.t("Desktop"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cDesk
                                Layout.fillWidth: true
                                visible: cAutoBox.on && Vm.isoInfo.desktops
                                value: "gnome"
                                options: [ { key: "gnome", label: "GNOME" }, { key: "kde", label: "KDE Plasma" },
                                           { key: "xfce", label: "Xfce" }, { key: "none", label: I18n.t("None (text only)") } ]
                                onPicked: function(k) { cDesk.value = k; }
                            }
                        }

                        // En estrecho se apilan; en ancho van en fila.
                        GridLayout {
                            Layout.fillWidth: true
                            columns: createCol.width < 380 ? 1 : 3
                            columnSpacing: 8
                            rowSpacing: 8
                            Field { id: cMem;  label: I18n.t("Memory (MiB)"); numeric: true; text: "2048" }
                            Field { id: cCpu;  label: I18n.t("vCPUs");        numeric: true; text: "2" }
                            Field { id: cDisk; label: I18n.t("Disk (GiB)");   numeric: true; text: "20" }
                        }

                        Text {
                            Layout.fillWidth: true
                            text: I18n.t("Network"); color: Theme.subtext0
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        }
                        Segmented {
                            id: cNet
                            Layout.fillWidth: true
                            value: "nat"
                            options: vm.nicModeOptions.slice(0, 3).concat([ { key: "none", label: I18n.t("No network") } ])
                            onPicked: function(k) { cNet.value = k; }
                        }
                        Note {
                            visible: cNet.value === "bridged" && Vm.hostIfacesRead && Vm.lanState !== "ok"
                            tone: "warn"
                            text: vm.lanWhyNot
                        }
                        Note {
                            visible: cOs.value !== "linux"
                            text: Vm.virtioIso !== "" && cIso.text.trim() !== "" && cChip.value === "q35"
                                  ? I18n.t("Windows: disk and network card are virtio, the fast ones. Their drivers go on a small disc that Windows' setup reads by itself.")
                                      + (cOs.value === "win11" ? " " + I18n.t("It also gets a 2.0 TPM and UEFI, which Windows 11 refuses to install without.") : "")
                                  : cOs.value === "win11"
                                  ? I18n.t("Windows 11: the disk goes on SATA and the network card is e1000e (Windows has no built-in virtio driver for either), plus a 2.0 TPM and UEFI, which its setup refuses to continue without.")
                                  : I18n.t("Windows: the disk goes on SATA and the network card is e1000e. Windows has no built-in virtio driver for either, so with virtio the installer shows no disk and the guest gets no network.")
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: (cOs.value === "win11" || cTpm.checked) && Vm.detected && !Vm.has.swtpm
                            text: I18n.t("swtpm is missing on this computer, so the TPM cannot be emulated and the VM will fail to start. Settings → Virtualization says how to put it back.")
                            color: Theme.red; wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                        }

                        // ---- avanzado ----
                        Fold {
                            title: I18n.t("Advanced")
                            Text {
                                text: I18n.t("Firmware"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cFw
                                Layout.fillWidth: true
                                //  Windows 11 NO admite BIOS: exige UEFI con arranque
                                //  seguro además del TPM. Vm.domainXml lo impone igual.
                                value: cOs.value === "win11" ? "uefi" : "bios"
                                options: [ { key: "bios", label: "BIOS" }, { key: "uefi", label: "UEFI" } ]
                                onPicked: function(k) { if (cOs.value !== "win11") cFw.value = k; }
                            }
                            Note {
                                visible: cOs.value === "win11"
                                text: I18n.t("Windows 11 requires UEFI, so the firmware is fixed here.")
                            }
                            Note {
                                visible: cFw.value === "uefi" && Vm.detected && !Vm.has.uefi
                                tone: "warn"
                                text: I18n.t("This host does not report UEFI firmware support; the VM may fail to start.")
                            }
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 10
                                Text {
                                    Layout.fillWidth: true
                                    text: I18n.t("TPM 2.0 (emulated)"); color: Theme.subtext0
                                    font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                                }
                                Toggle {
                                    id: cTpm
                                    checked: cOs.value === "win11"
                                    onToggled: function(v) { if (cOs.value !== "win11") cTpm.checked = v; }
                                }
                            }
                            Text {
                                text: I18n.t("Chipset"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cChip
                                Layout.fillWidth: true
                                value: "q35"
                                options: [ { key: "q35", label: I18n.t("Q35 (modern, PCI Express)") },
                                           { key: "pc", label: I18n.t("i440FX (old guests)") } ]
                                onPicked: function(k) { cChip.value = k; }
                            }
                            Text {
                                text: I18n.t("Disk bus"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cBus
                                Layout.fillWidth: true
                                value: "auto"
                                options: [ { key: "auto", label: I18n.t("Automatic") }, { key: "virtio", label: "virtio" },
                                           { key: "sata", label: "SATA" }, { key: "scsi", label: "virtio-SCSI" }, { key: "ide", label: "IDE" } ]
                                onPicked: function(k) { cBus.value = k; }
                            }
                            Text {
                                text: I18n.t("Network card model"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cNicModel
                                Layout.fillWidth: true
                                value: "auto"
                                options: [ { key: "auto", label: I18n.t("Automatic") }, { key: "virtio", label: "virtio-net" },
                                           { key: "e1000e", label: "e1000e" }, { key: "rtl8139", label: "rtl8139" } ]
                                onPicked: function(k) { cNicModel.value = k; }
                            }
                            Text {
                                visible: cNetOther.options.length > 0
                                text: I18n.t("Or another libvirt network"); color: Theme.subtext0
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Segmented {
                                id: cNetOther
                                Layout.fillWidth: true
                                visible: options.length > 0
                                value: cNet.value.indexOf("net:") === 0 ? cNet.value.slice(4) : ""
                                options: Vm.networks.filter(function(n) { return n.name !== "default" && n.name !== Vm.lanNet; })
                                             .map(function(n) { return { key: n.name, label: n.name }; })
                                onPicked: function(k) { cNet.value = "net:" + k; }
                            }
                        }

                        Flow {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            spacing: 6
                            layoutDirection: Qt.RightToLeft
                            ActBtn {
                                glyph: Icons.check; label: I18n.t("Create")
                                tint: Theme.accent
                                enabled: !Vm.busy && cName.text !== "" && cName.valid
                                         && cMem.text !== "" && cCpu.text !== "" && cDisk.text !== ""
                                         && (cNet.value !== "bridged" || Vm.lanState === "ok")
                                         && (!cAutoBox.on || (cUser.text !== "" && cUser.valid && cPass.text !== ""))
                                onClicked: {
                                    vm.newName = cName.text;
                                    var nm = cNet.value;
                                    Vm.createVm({
                                        name: cName.text,
                                        memMib: parseInt(cMem.text, 10),
                                        vcpus: parseInt(cCpu.text, 10),
                                        diskGb: parseInt(cDisk.text, 10),
                                        iso: cIso.text.trim(),
                                        firmware: cFw.value,
                                        osType: cOs.value,
                                        netMode: nm.indexOf("net:") === 0 ? "network" : nm,
                                        network: nm.indexOf("net:") === 0 ? nm.slice(4) : (nm === "none" ? "none" : "default"),
                                        machine: cChip.value,
                                        bus: cBus.value === "auto" ? "" : cBus.value,
                                        nicModel: cNicModel.value === "auto" ? "" : cNicModel.value,
                                        tpm: cTpm.checked,
                                        auto: cAutoBox.on ? { user: cUser.text, password: cPass.text,
                                                              edition: parseInt(cEdition.value, 10) || 0,
                                                              desktop: Vm.isoInfo.desktops ? cDesk.value : "" } : null
                                    });
                                    cPass.text = "";
                                }
                            }
                            ActBtn { label: I18n.t("Cancel"); onClicked: vm.creating = false }
                        }
                    }
                }
            }
        }

        // ==================== menú de la lista (carpetas) ====================
        MouseArea {
            anchors.fill: parent
            visible: vm.ctx !== null
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onPressed: vm.ctx = null
        }
        Card {
            visible: vm.ctx !== null
            x: vm.ctx ? Math.max(8, Math.min(vm.ctx.x, vmBody.width - width - 8)) : 0
            y: vm.ctx ? Math.max(8, Math.min(vm.ctx.y, vmBody.height - height - 8)) : 0
            width: Math.max(210, ctxCol.implicitWidth + 8)
            implicitHeight: ctxCol.implicitHeight + 8
            color: Theme.surface1
            radius: Theme.radius
            z: 100
            ColumnLayout {
                id: ctxCol
                anchors.fill: parent
                anchors.margins: 4
                spacing: 0
                Repeater {
                    model: vm.ctxItems
                    delegate: Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 32
                        implicitWidth: ctxLabel.implicitWidth + 28
                        radius: Theme.radius - 2
                        color: ctxMa.containsMouse ? Theme.surface2 : "transparent"
                        Text {
                            id: ctxLabel
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            verticalAlignment: Text.AlignVCenter
                            text: modelData.label
                            color: modelData.danger ? Theme.red : Theme.text
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                        }
                        MouseArea {
                            id: ctxMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: vm.ctxPicked(modelData.act, modelData.arg)
                        }
                    }
                }
            }
        }
        //  Lo que se arrastra, justo debajo del puntero (sin tapar la fila
        //  sobre la que se va a soltar).
        Rectangle {
            visible: vm.dragging !== null
            z: 90
            readonly property point at: vm.dragging ? vmList.mapToItem(vmBody, 40, vm.dragY) : Qt.point(0, 0)
            x: at.x; y: at.y + 14
            width: Math.min(vmList.width - 24, dragTxt.implicitWidth + 24); height: 30
            radius: Theme.radius
            color: Theme.surface2
            border.width: 1; border.color: Theme.accent
            Text {
                id: dragTxt
                anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 12
                verticalAlignment: Text.AlignVCenter
                text: vm.dragging ? (vm.dragging.folder ? Icons.folder + "  " : "") + vm.dragging.name : ""
                color: Theme.text; elide: Text.ElideRight
                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
            }
        }

        // ==================== diálogo genérico de campos ====================
        //  Uno solo para "disco nuevo", "renombrar", "clonar", "carpeta
        //  compartida", "insertar ISO"… en vez de cinco tarjetas casi iguales.
        //  Responsive en los dos ejes, igual que el de crear VM.
        Rectangle {
            anchors.fill: parent
            visible: vm.prompt !== null
            color: "#000000aa"
            MouseArea { anchors.fill: parent; onClicked: vm.prompt = null }

            Card {
                anchors.centerIn: parent
                width: Math.min(parent.width - 28, 520)
                height: Math.min(parent.height - 28, promptCol.implicitHeight + 28)
                MouseArea { anchors.fill: parent }

                Flickable {
                    anchors.fill: parent
                    anchors.margins: 14
                    contentHeight: promptCol.implicitHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds

                    ColumnLayout {
                        id: promptCol
                        width: parent.width
                        spacing: 10

                        Text {
                            Layout.fillWidth: true
                            text: vm.prompt ? vm.prompt.title : ""
                            color: Theme.text; wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 2
                            font.bold: true
                        }
                        Text {
                            Layout.fillWidth: true
                            visible: vm.prompt && vm.prompt.note !== ""
                            text: vm.prompt ? vm.prompt.note : ""
                            color: Theme.subtext0; wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                        }

                        //  Un campo con `choices` sale como botonera en vez de
                        //  como caja de texto. Es lo MENOS que hacía falta para
                        //  poder pedir el modo de una red y el sí/no del DHCP
                        //  sin inventarse un diálogo aparte para cada cosa: la
                        //  botonera ya existe (Segmented) y el valor se lee por
                        //  el mismo sitio (`.text`) que el de los campos.
                        Repeater {
                            id: promptFields
                            model: vm.prompt ? vm.prompt.fields : []
                            delegate: Loader {
                                id: pfLoader
                                required property var modelData
                                required property int index
                                property string text: ""        // lo que lee Aceptar
                                Layout.fillWidth: true
                                visible: {
                                    vm.promptRev;
                                    return !pfLoader.modelData.showIf || pfLoader.modelData.showIf(vm.promptVals());
                                }
                                onTextChanged: vm.promptRev++
                                sourceComponent: (modelData.choices !== undefined
                                                  && modelData.choices !== null) ? choiceField : textField

                                Component {
                                    id: textField
                                    Field {
                                        label: pfLoader.modelData.label
                                        numeric: pfLoader.modelData.numeric === true
                                        pick: pfLoader.modelData.pick || ""
                                        pickKind: pfLoader.modelData.pickKind || ""
                                        placeholder: pfLoader.modelData.placeholder || ""
                                        Component.onCompleted: {
                                            text = pfLoader.modelData.value || "";
                                            //  el primer campo de texto, ya con el cursor
                                            if (pfLoader.index === vm.firstTextField()) focusInput();
                                        }
                                        onTextChanged: pfLoader.text = text
                                        onAccepted: if (promptOk.enabled) promptOk.clicked()
                                        onEscaped: vm.prompt = null
                                    }
                                }
                                Component {
                                    id: choiceField
                                    ColumnLayout {
                                        spacing: 4
                                        Text {
                                            text: pfLoader.modelData.label; color: Theme.subtext0
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                        }
                                        Segmented {
                                            Layout.fillWidth: true
                                            options: pfLoader.modelData.choices
                                            value: pfLoader.text
                                            onPicked: function(k) { pfLoader.text = k; }
                                        }
                                        Text {
                                            Layout.fillWidth: true
                                            visible: text !== ""
                                            text: {
                                                var c = pfLoader.modelData.choices;
                                                for (var i = 0; i < c.length; i++)
                                                    if (c[i].key === pfLoader.text) return c[i].note || "";
                                                return "";
                                            }
                                            color: Theme.subtext0; wrapMode: Text.Wrap
                                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                                        }
                                        Component.onCompleted: pfLoader.text = pfLoader.modelData.value || ""
                                    }
                                }
                            }
                        }

                        //  Vista previa opcional (ver ask2): lo que va a pasar con
                        //  los valores de AHORA, p. ej. la dirección efectiva del
                        //  anfitrión de una red nueva antes de crearla.
                        ColumnLayout {
                            id: promptPreview
                            readonly property var r: {
                                vm.promptRev;
                                return (vm.prompt && vm.prompt.preview) ? vm.prompt.preview(vm.promptVals()) : null;
                            }
                            Layout.fillWidth: true
                            visible: r !== null
                            spacing: 4
                            Text {
                                Layout.fillWidth: true
                                visible: text !== ""
                                text: promptPreview.r ? (promptPreview.r.text || "") : ""
                                color: Theme.subtext1; wrapMode: Text.Wrap
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: text !== ""
                                text: promptPreview.r ? (promptPreview.r.warn || "") : ""
                                color: Theme.yellow; wrapMode: Text.Wrap
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: text !== ""
                                text: promptPreview.r ? (promptPreview.r.error || "") : ""
                                color: Theme.red; wrapMode: Text.Wrap
                                font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 3
                            }
                        }

                        Flow {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            spacing: 6
                            layoutDirection: Qt.RightToLeft
                            ActBtn {
                                id: promptOk
                                glyph: Icons.check
                                label: vm.prompt ? vm.prompt.label : ""
                                tint: Theme.accent
                                enabled: !Vm.busy && !(promptPreview.r && promptPreview.r.error)
                                onClicked: {
                                    var vals = {}, f = vm.prompt ? vm.prompt.fields : [];
                                    for (var i = 0; i < f.length; i++) {
                                        var it = promptFields.itemAt(i);
                                        vals[f[i].key] = it && it.visible ? String(it.text).trim() : "";
                                    }
                                    var a = vm.prompt ? vm.prompt.act : null;
                                    vm.prompt = null;
                                    if (a) a(vals);
                                }
                            }
                            ActBtn { label: I18n.t("Cancel"); onClicked: vm.prompt = null }
                        }
                    }
                }
            }
        }

        // ==================== diálogo: confirmación ====================
        //  Toda acción irreversible pasa por aquí. El botón peligroso NO es el
        //  que tiene el foco por defecto y va marcado en rojo.
        Rectangle {
            anchors.fill: parent
            visible: vm.confirm !== null
            color: "#000000aa"
            MouseArea { anchors.fill: parent; onClicked: vm.confirm = null }

            Card {
                anchors.centerIn: parent
                width: Math.min(parent.width - 28, 420)
                height: Math.min(parent.height - 28, confCol.implicitHeight + 32)
                MouseArea { anchors.fill: parent }

                ColumnLayout {
                    id: confCol
                    anchors.left: parent.left; anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 16
                    spacing: 10

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10
                        Text {
                            text: Icons.info
                            color: (vm.confirm && vm.confirm.danger) ? Theme.red : Theme.yellow
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 6
                        }
                        Text {
                            Layout.fillWidth: true
                            text: vm.confirm ? vm.confirm.title : ""
                            color: Theme.text; wrapMode: Text.Wrap
                            font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize + 1
                            font.bold: true
                        }
                    }
                    Text {
                        Layout.fillWidth: true
                        text: vm.confirm ? vm.confirm.body : ""
                        color: Theme.subtext0; wrapMode: Text.Wrap
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 1
                    }
                    Text {
                        Layout.fillWidth: true
                        visible: vm.selected !== ""
                        text: vm.selected
                        color: Theme.overlay2; elide: Text.ElideRight
                        font.family: Theme.fontFamily; font.pixelSize: Theme.fontSize - 2
                    }
                    Flow {
                        Layout.fillWidth: true
                        Layout.topMargin: 4
                        spacing: 6
                        layoutDirection: Qt.RightToLeft
                        ActBtn {
                            label: vm.confirm ? vm.confirm.label : ""
                            danger: vm.confirm ? vm.confirm.danger === true : false
                            tint: Theme.red
                            onClicked: {
                                var a = vm.confirm ? vm.confirm.act : null;
                                vm.confirm = null;
                                if (a) a();
                            }
                        }
                        ActBtn { label: I18n.t("Cancel"); onClicked: vm.confirm = null }
                    }
                }
            }
        }
    }
}
