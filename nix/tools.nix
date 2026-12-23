# Los ayudantes de Vexyon (rust/, idéntico en los dos repos): vexyon-tools (hace
# de todos los que llama el shell, según el nombre con el que se le invoca:
# `vexyon-tools --list`), vexyon-modules (el único que corre como root) y
# vexyon-portal (el único que enlaza libdbus).
{
  lib,
  rustPlatform,
  pkg-config,
  dbus,
  libvirt,
}:

rustPlatform.buildRustPackage {
  pname = "vexyon-tools";
  version = "3.0.0";

  src = lib.cleanSourceWith {
    src = ../rust;
    filter = path: _type: baseNameOf path != "target";
  };
  cargoLock.lockFile = ../rust/Cargo.lock;

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [ dbus ];

  # También rust/viewer, la biblioteca que carga virt-viewer (lib/).
  cargoBuildFlags = [ "--workspace" ];
  cargoTestFlags = [ "--workspace" ];

  # Las pocas diferencias de plataforma (rutas del greeter, del portal…).
  env.VEXYON_PLATFORM = "nixos";
  # vexyon-vm-link carga libvirt al abrir la ventana de una VM (dlopen, no la
  # enlaza): aquí no hay /usr/lib donde buscarla.
  env.VEXYON_LIBVIRT = "${libvirt}/lib/libvirt.so.0";

  meta = {
    description = "Vexyon's helper programs";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
    mainProgram = "vexyon-tools";
  };
}
