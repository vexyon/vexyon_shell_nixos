{
  lib,
  stdenvNoCC,
  callPackage,
  makeWrapper,
  bash,
  coreutils,
  findutils,
  gnugrep,
  gnused,
  util-linux,
  procps,
  jq,
  grim,
  wl-clipboard,
  xdg-user-dirs,
  libnotify,
  xdg-utils,
  glib,
  hyprland,
  quickshell,
  systemd,
}:

let
  # Los ayudantes, en Rust (rust/). Solo vexyon-start sigue siendo bash.
  tools = callPackage ./tools.nix { };

  # PATH horneado en los wrappers. Los helpers los invocan Hyprland (binds),
  # udev (hotplug) y Quickshell (Process), entornos donde el PATH del usuario
  # no está garantizado — en Arch eso lo tapa `vexyon-start`, aquí se resuelve
  # de raíz.
  runtimeBin = lib.makeBinPath [
    bash
    coreutils
    findutils
    gnugrep
    gnused
    util-linux # flock, en el handler de hotplug
    procps # pgrep, idem
    jq
    grim
    wl-clipboard # también el portapapeles del gestor de ficheros (vexyon-fm-helper)
    xdg-user-dirs # xdg-user-dir: dónde están Documentos, Descargas… (user-dirs.dirs)
    libnotify
    xdg-utils
    glib # gsettings, para el color-scheme del portal
    hyprland # hyprctl / start-hyprland
    quickshell # qs
  ];

  # Dónde vive el estado MUTABLE del greeter. /etc no sirve en NixOS: lo
  # gestiona Nix y son symlinks de solo lectura, pero el bridge reescribe el
  # tema ahí en cada cambio y vexyon-gpu-hotplug el pin de GPU. Constante a
  # propósito, no una opción del módulo: nadie necesita moverlo.
  greeterStateDir = "/var/lib/vexyon-greeter";
in
stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "vexyon-shell";
  version = "3.0.0";

  src = lib.cleanSourceWith {
    src = ../.;
    filter =
      path: type:
      let
        rel = lib.removePrefix (toString ../. + "/") (toString path);
        top = lib.head (lib.splitString "/" rel);
      in
      !(lib.elem top [
        ".git"
        ".nixos-vm"
        "assets"
        "docs"
        "rust" # va aparte: nix/tools.nix
      ]);
  };

  nativeBuildInputs = [ makeWrapper ];

  dontConfigure = true;
  dontBuild = true;

  installPhase = ''
    runHook preInstall

    share=$out/share/vexyon

    # --- código QML del shell -------------------------------------------
    # Va al store, NO a ~/.config: en Arch conviven porque ahí el árbol
    # desplegado es a la vez código y config; aquí solo shell.json es del
    # usuario y el resto es inmutable.
    install -d $share/qml
    cp -r config/vexyon/shell.qml config/vexyon/components \
          config/vexyon/modules config/vexyon/services $share/qml/

    # --- greeter ---------------------------------------------------------
    install -d $share/greeter
    install -Dm644 config/greeter/shell.qml $share/greeter/shell.qml
    # El kiosco apunta al QML del store y al estado mutable de /var/lib. Las
    # dos constantes son las dos primeras líneas `local ... = "..."`.
    substitute config/greeter/hyprland-greeter.lua $share/greeter/hyprland.lua \
      --replace-fail 'local QML   = "/etc/greetd/vexyon-greeter"' \
                     "local QML   = \"$share/greeter\"" \
      --replace-fail 'local STATE = "/etc/greetd/vexyon-greeter"' \
                     'local STATE = "${greeterStateDir}"'
    # Paleta de arranque del greeter: si /var/lib aún no tiene snapshot, el
    # módulo copia esta.
    install -Dm644 config/greeter/theme.json $share/greeter/theme.json

    # --- raíces Lua de Hyprland -------------------------------------------
    # Se SIEMBRAN en ~/.config/hypr (no se enlazan): hyprland.lua hace
    # require() de los fragmentos que el bridge regenera, y esos son del
    # usuario. Van TODOS los .lua del repo, no solo los estáticos: hyprland.lua
    # los require() incondicionalmente, así que si vexyon-keybinds.lua o
    # vexyon-settings.lua faltan en el primer arranque, la config Lua aborta a
    # medias — Hyprland levanta, pero hyprland.start no llega a dispararse y la
    # sesión se queda sin shell. Los del repo son la semilla; el bridge los
    # reescribe en cuanto corre.
    install -d $share/hypr
    for f in config/hypr/*.lua; do
      install -Dm644 "$f" "$share/hypr/$(basename "$f")"
    done

    # --- datos de siembra -------------------------------------------------
    install -d $share/seed
    install -Dm644 config/vexyon/shell.json $share/seed/shell.json
    cp -r share/vexyon/themes share/vexyon/store share/vexyon/defaults $share/seed/
    # Un fondo por tema. No se siembran aquí: vexyon-wallpapers copia cada uno
    # UNA vez a la carpeta de fondos del usuario.
    cp -r share/vexyon/wallpapers $share/wallpapers

    # --- PAM y polkit (el módulo los consume; no se instalan desde aquí) ---
    install -Dm644 config/pam/vexyon $share/pam/vexyon
    install -Dm644 config/polkit/49-vexyon-power.rules \
      $share/polkit/49-vexyon-power.rules

    # --- módulos (3.0): la ÚNICA operación privilegiada del shell ------------
    # Copia de root del ayudante, la que ejecuta pkexec. Va en libexec y con
    # un PATH FIJO (--set, no --prefix): pkexec limpia el entorno y deja un
    # PATH de /usr/bin que en NixOS no existe, y como root no debe heredar
    # nada del usuario. systemd por `systemctl is-system-running` (boot-apply).
    install -Dm755 ${tools}/bin/vexyon-modules $out/libexec/vexyon/vexyon-modules
    wrapProgram $out/libexec/vexyon/vexyon-modules \
      --set PATH "${lib.makeBinPath [ coreutils gnugrep gnused systemd ]}"
    # La acción de polkit tiene que nombrar EXACTAMENTE la ruta que ejecuta
    # pkexec (la compara tras realpath): aquí, la de esta copia en el store.
    # Llega a /run/current-system/sw/share/polkit-1/actions por systemPackages.
    install -d $out/share/polkit-1/actions
    substitute config/polkit/org.vexyon.modules.policy \
      $out/share/polkit-1/actions/org.vexyon.modules.policy \
      --replace-fail '/usr/local/lib/vexyon/vexyon-modules' \
                     "$out/libexec/vexyon/vexyon-modules"

    # --- helpers ----------------------------------------------------------
    install -d $out/bin
    install -Dm755 config/vexyon/bin/vexyon-start $out/bin/vexyon-start
    patchShebangs $out/bin
    # Cada nombre es un enlace al mismo programa; el wrapper conserva argv[0],
    # que es como sabe cuál tiene que ser.
    for f in $(${tools}/bin/vexyon-tools --list); do
      ln -s ${tools}/bin/vexyon-tools "$out/bin/$f"
    done
    ln -s ${tools}/bin/vexyon-tools ${tools}/bin/vexyon-modules ${tools}/bin/vexyon-portal $out/bin/

    for f in $out/bin/*; do
      wrapProgram "$f" \
        --prefix PATH : "${runtimeBin}" \
        --set-default VEXYON_SHARE "$share" \
        --set-default VEXYON_BIN_DIR "$out/bin" \
        --set-default VEXYON_QML_ROOT "$share/qml" \
        --set-default VEXYON_GREETER_STATE_DIR "${greeterStateDir}" \
        --set VEXYON_MODULES_HELPER "$out/libexec/vexyon/vexyon-modules"
    done

    # --- el gestor de ficheros como selector del sistema (portal) ----------
    # xdg-desktop-portal arranca vexyon-portal por D-Bus cuando una app pide
    # un fichero; el módulo lo pone en xdg.portal.extraPortals y en
    # xdg.portal.config (FileChooser = vexyon, gtk de reserva).
    install -Dm644 share/vexyon/portal/vexyon.portal \
      $out/share/xdg-desktop-portal/portals/vexyon.portal
    install -d $out/share/dbus-1/services
    printf '[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.vexyon\nExec=%s\n' \
      "$out/bin/vexyon-portal" > $out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.vexyon.service

    runHook postInstall
  '';

  passthru = {
    inherit greeterStateDir tools;
  };

  meta = {
    description = "Vexyon desktop shell for Hyprland, built on Quickshell";
    homepage = "https://github.com/vexyon/vexyon-shell";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
  };
})
