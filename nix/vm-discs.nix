# Los discos que el gestor de VMs mete en las máquinas virtuales:
#   virtio-win.iso    el de Fedora TAL CUAL (el `src` de pkgs.virtio-win): de él
#                     salen los drivers que Windows necesita para instalarse.
#   vexyon-tools.iso  «Vexyon Guest Tools»: vexyon-guest para Windows y Linux
#                     (share/vexyon/guest, hechos con nix/guest.nix), más lo
#                     oficial que instala en Windows: virtio-win-guest-tools.exe
#                     (drivers, agente SPICE, qemu-guest-agent), el
#                     servicio que cambia la resolución y WinFsp (sin él
#                     no hay carpetas compartidas virtiofs en Windows).
{
  runCommand,
  fetchurl,
  virtio-win,
  tools,
}:

let
  winfsp = fetchurl {
    url = "https://github.com/winfsp/winfsp/releases/download/v2.2/winfsp-2.2.26323.msi";
    sha256 = "36ce01f9eedbbe6842b7fb4bedc79d7d4f71983e8aceb6877b46a07b331c7e19";
  };
  guest = ../share/vexyon/guest;
in
runCommand "vexyon-vm-discs" { } ''
  d=$out/share/vexyon-vm
  mkdir -p $d
  ln -s ${virtio-win.src} $d/virtio-win.iso
  ${tools}/bin/vexyon-tools vexyon-vm-install tools $d/vexyon-tools.iso \
    vexyon-guest.exe=${guest}/vexyon-guest.exe \
    vexyon-guest=${guest}/vexyon-guest \
    install.sh=${guest}/install.sh \
    autorun.inf=${guest}/autorun.inf \
    winfsp.msi=${winfsp} \
    virtio-win-guest-tools.exe=${virtio-win.src}::virtio-win-guest-tools.exe \
    viogpudo/w10/vgpusrv.exe=${virtio-win.src}::viogpudo/w10/amd64/vgpusrv.exe \
    viogpudo/w10/viogpuap.exe=${virtio-win.src}::viogpudo/w10/amd64/viogpuap.exe \
    viogpudo/w11/vgpusrv.exe=${virtio-win.src}::viogpudo/w11/amd64/vgpusrv.exe \
    viogpudo/w11/viogpuap.exe=${virtio-win.src}::viogpudo/w11/amd64/viogpuap.exe
''
