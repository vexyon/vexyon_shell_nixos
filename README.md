<div align="center">

# Vexyon Shell — NixOS

**A from-scratch Wayland desktop shell for Hyprland — lightweight, fully themeable, and 100% configurable from the UI. No dotfiles required.**

[![Version](https://img.shields.io/badge/version-3.0-8a2be2)](CHANGELOG.md)
[![NixOS](https://img.shields.io/badge/NixOS-26.05-5277C3?logo=nixos&logoColor=white)](https://nixos.org)
[![Flake](https://img.shields.io/badge/Nix-flake-7EBAE4?logo=nixos&logoColor=white)](https://nixos.wiki/wiki/Flakes)
[![Hyprland](https://img.shields.io/badge/Hyprland-58E1FF?logo=hyprland&logoColor=black)](https://hypr.land)
[![Quickshell](https://img.shields.io/badge/built%20with-Quickshell-41cd52?logo=qt&logoColor=white)](https://quickshell.org)
[![Wayland](https://img.shields.io/badge/Wayland-FFBC00?logo=wayland&logoColor=black)](https://wayland.freedesktop.org)

<br>

![Vexyon Shell — app launcher](assets/screenshots/launcher.webp)

</div>

Vexyon is a complete desktop shell built from scratch in QML on [Quickshell](https://quickshell.org): bar, launcher, panels, settings, lock screen, OSD and even the login greeter are one cohesive, themed system — not a collection of separate tools. Everything is configured from the built-in Settings app; you never have to touch a config file.

> **This is the NixOS track.** It ships a flake and a NixOS module instead of the `install.sh` + `pacman` installer used by the [Arch/CachyOS version](https://github.com/vexyon/vexyon_shell). The shell itself is the same code (the QML is byte-identical in both repos); only the install and system-integration layer differs. [`PROJECT_STATE.md`](PROJECT_STATE.md) records the design and what has been verified.

---

## ✨ Showcase

<div align="center">
<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/dashboard.webp" alt="Clock, calendar and weather dashboard"><br>
      <sub><b>Dashboard</b> — clock, calendar and weather with hourly forecast</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/settings.webp" alt="Settings — bar widget editor"><br>
      <sub><b>Settings</b> — add, remove and reorder bar widgets from the UI</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/wallpaper-picker.webp" alt="Wallpaper picker carousel"><br>
      <sub><b>Wallpaper picker</b> — browse and search your wallpapers</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/lockscreen.webp" alt="Lock screen over blurred wallpaper"><br>
      <sub><b>Lock screen</b> — blurred wallpaper, themed clock and status pills</sub>
    </td>
  </tr>
</table>
</div>

---

## Features

- **100% configurable from the UI** — the Settings app covers wallpaper, themes, typography & motion, bar layout, keybinds, audio, network, displays and behavior. Changes apply live: a small bridge regenerates the Hyprland config and reloads it for you. No dotfile editing, ever.
- **HDR per monitor** — Settings → Displays has a real HDR switch per monitor (Hyprland `cm = "hdr"` with 10 bits, plus SDR brightness and saturation inside HDR); monitors whose EDID declares no HDR say so. With it on, the whole desktop is in HDR, HDR videos show in HDR in any program that supports it (Chromium-based browsers included) and nothing changes mode on going fullscreen. With HDR off on every monitor, fullscreen HDR games and videos still switch to HDR on their own (Hyprland AutoHDR), except in Chromium-based browsers (Brave, Brave Origin, Vivaldi, Chrome, Chromium, Edge, Opera, Helium… and their web apps), which are excluded on Hyprland 0.56 or newer because that switch blanked the screen on NVIDIA.
- **Fully themeable** — 26 bundled themes (among them Catppuccin, Tokyo Night, Gruvbox, Rosé Pine, Kanagawa, Solarized, AMOLED, Crimson Voltage and the rest of Omarchy's set: Ethereal, Flexoki Light, Hackerman, Last Horizon, Lumon, Lupine, Matte Black, Miasma, Osaka Jade, Retro 82, Ristretto, Solitude, Vantablack, White) plus a theme store (which also has Nord and Everforest). The active theme drives the whole desktop: bar, panels, OSD, lock screen, greeter and even Hyprland window borders recolor instantly on switch.
- **Modular bar** — add, remove and reorder widgets per section: workspaces, clock, weather, media controls, focused window, system tray, CPU/RAM/temperature, battery, notifications and more.
- **Custom greetd greeter** — the login screen is part of the shell and stays in sync with your theme, language and keyboard layout.
- **Multimedia keys + themed OSD** — volume, brightness, mic mute and media keys work out of the box, with a clean bottom-center OSD that follows your theme. Event-driven (MPRIS and PipeWire handled in-process — no `playerctl`/`wpctl` spawning).
- **Dynamic iGPU pinning for hybrid laptops** — on iGPU + NVIDIA machines the session runs pinned to the iGPU; a udev hotplug handler re-decides on display hotplug, so plugging an external monitor wired to the dGPU works without reboot or re-login. No daemons, no polling.
- **Built-in everything** — app launcher, file manager, clipboard history, screenshot tool with region crop, notification center, quick settings, media / volume / network / battery / system-monitor panels, power menu and a keybind editor.
- **File manager (Super+E)** — copy, cut and paste go through the system clipboard, so they work between file manager windows and with other apps and file managers; your Desktop, Documents, Downloads, Pictures, Music and Videos folders, found by their real name in your home in the shell's language (Escritorio, Documentos, Descargas… in Spanish) and shown as they are named on disk; **sorting** by name (natural: `photo2` before `photo10`), size, date modified or type, ascending or descending, with folders first or mixed (the sort button in the toolbar or right-click → *Sort by…*; remembered), and the list view shows each file's size and date; sidebar bookmarks you add with right-click → *Add to Sidebar* or by dragging a folder into the sidebar (the same bookmarks GTK file dialogs use); folder icons — a symbol on each user folder and a library of 260 symbols, or your own SVG/PNG, for any folder (right-click → *Customize Folder Icon*). It is also **the file chooser of every app**: a browser's *Upload*, *Save as*, GTK and portal apps, and the shell's own pickers (the VM manager's *Browse*, the profile photo), open it instead of the GTK dialog.
- **A wallpaper for every theme.** Vexyon ships one image per theme and copies them once into your wallpapers folder as ordinary files (`vexyon-<theme>.jpg`). While one of them is your wallpaper it changes with the theme; an image of your own is never changed. Delete any of them and it does not come back — not on an update, a rebuild or a reinstall. A theme installed from the store brings its own.
- **Lock screen with PAM auth** — blurred wallpaper backdrop, themed clock, avatar and status pills (keyboard layout, battery, weather).
- **i18n** — English and Spanish, switchable live from Settings (dates, weather and all UI strings included).
- **Virtual machines** — a built-in VM manager (Super+V) on libvirt/QEMU, laid out like VirtualBox: the VM list on the left, which you can arrange in folders like VirtualBox's groups (drag a VM onto a folder, drag VMs and folders to reorder them, click a folder to fold it; a folded folder shows how many of its VMs are running; folders only arrange the list, the VMs are not changed), and, on the right, a clean summary (state, OS, RAM, CPU, disk, network) with Start, Pause, Shut down and the display; settings in General, System, Display, Storage, Network, Ports and USB, Shared folders and Snapshots, each with its basics first and an "Advanced options" fold; an **Expert mode** that opens them all and shows the libvirt XML (editable) and the QEMU command line; a short creation wizard with an "Advanced" fold (firmware, TPM, chipset, disk bus, network card). Create, start, stop, snapshots, shared folders, TPM for Windows 11, OVA import/export, NAT/host-only/internal networks and a graphical display window. Each network adapter is **NAT** (the default), **Bridged** (on your local network with its own address; Vexyon makes the bridge itself with macvtap on your wired card, so your own connection is never touched — this computer cannot reach its own bridged VMs, a macvtap limit; over Wi-Fi a bridge cannot work and the VM manager says so) or **Private NAT with port forwarding** (like VirtualBox's NAT, through passt). It all works next to Docker and a closed firewall: Bridged and Private NAT need no firewall rule, and NAT networks are set up as described below. Card model, MAC address and IP addresses are in each adapter's advanced options. **VMs that install themselves:** the wizard reads the ISO and, if it is Windows (10, 11, Server 2019, 2022 or 2025), Ubuntu, Debian, Kali, Fedora (Everything), RHEL and its family, or Arch, it asks for a user and a password — and the edition or the desktop — and the VM ends installed, with its drivers and the guest tools; the disc with the password is deleted. Other systems are installed as always, by hand. **Optimize** (System) gives an existing Windows VM what a new one has, except the bus of its disk and its network card; it must be off, and its previous definition is saved in `~/.local/share/vexyon/vm-backup`. The display of a VM follows its window, on Windows and on Linux. **Vexyon Guest Tools:** a disc for Windows and Linux guests that installs the virtio drivers, the SPICE and QEMU agents, shared folders and Vexyon's own agent. VMs that install by themselves get it on the way; if a VM starts without the tools, the disc is put into its CD drive by itself and you are told (once, and it can be silenced per VM); a button does it too. In Windows, open the disc and run `vexyon-guest`; in Linux, `sudo mount /dev/disk/by-label/VEXYON_TOOLS /mnt && sudo sh /mnt/install.sh` (apt, dnf, pacman, zypper and apk; on NixOS it shows what to add to the configuration). The **shared clipboard** carries text, images and **files and folders: Ctrl+C on one side, Ctrl+V on the other, both ways**, with the progress bar of whichever file manager pastes. Nothing crosses before it is pasted, only what was copied can be read, and it is turned off per VM. **Drag and drop:** drop files and folders on the VM's window (they go to its desktop on Windows, to Downloads on Linux), or drag them out of it from Windows and from X11 desktops; under Wayland inside the VM, drop them on its “Host computer” icon, which sends them to your Downloads. **Shared folders** (virtiofs) work on Linux and on Windows, where they show up as a drive. **3D acceleration** is on in new Linux VMs: they draw with this computer's GPU, which goes on using it (virtio-gpu with virgl, OpenGL); if a start with 3D fails, the VM starts without it and says so. **Start with 3D acceleration** does it for one start on the dedicated GPU of a hybrid laptop. Vulkan (Venus) only works if libvirt's seccomp was turned off for all VMs, which Vexyon does not do; the native context for Intel and AMD is there as an experimental option. Windows guests have no 3D: the drivers that exist need a patched QEMU or that same protection off, and Windows in test mode. **GPU passthrough (VFIO):** with two or more GPUs and the IOMMU on, a GPU that does not drive this computer's display and has its own IOMMU group can be given to a VM (Vexyon checks that nothing here is using it before each start); with a single GPU it is not offered, and the Display section says why. **Video memory** is adjustable for QXL (up to 64 MiB, two 4K screens), VGA, VMware SVGA and Bochs displays; virtio-gpu has none to set. **Snapshots** show as a tree, marking the one the current state comes from. **Linked clones** take seconds and almost no space: the disk becomes a frozen base and each VM writes to its own difference disk. **Disk tools:** enlarge (also while the VM runs), compact, convert between qcow2 and raw, and export a copy as VDI (VirtualBox), VMDK (VMware), qcow2 or raw. USB devices passed to a VM act as filters (vendor and product, any port; a missing one does not stop the VM from starting). **Record the VM window** with the screen recorder. Settings → Virtualization lists what VMs cannot do here (seamless mode, 3D in Windows guests, bridging over Wi-Fi…).
- **Screen recording (Super+R)** — record a whole screen (whatever workspace it shows), one window or a region; with system sound, the microphone, or both in one track; at native size or scaled to 1440p/1080p/720p, at the screen's rate or a fixed 60/30 fps.
- **Calculator (Super+Shift+C)** — a quick calculator on the focused screen; nothing runs while it is closed.
- **Optional modules, switched from Settings** — virtual machines, Bluetooth and screen recording are installed and on by default; turn off what you don't use in **Settings → Modules** and its background services stop starting, with no rebuild. [More below](#optional-modules).
- **Lightweight by design** — event-driven services, timers that only run when their widget is on screen, minimal external dependencies.

## Requirements

- **NixOS** with flakes enabled
- A system that can run Hyprland on Wayland

Tested against **NixOS 26.05**, with **Hyprland 0.55.4** and **Quickshell 0.3.0** as packaged in `nixpkgs` 26.05. The flake pins `nixpkgs` to `nixos-26.05` itself, so those are the versions you get unless you override the input.

You do **not** need to enable Hyprland, PipeWire, polkit, portals, fonts, libvirt, Bluetooth or anything else yourself — `services.vexyon.enable` plus your username is the whole setup. The module turns on everything every feature needs and pulls in its own runtime dependencies (Quickshell, greetd, ghostty, fish, `awww`, `hyprsunset`, `cliphist`, `grim`, `brightnessctl`, `udisks2`, `wf-recorder`, `hyprpicker`, …). Details in [What the module sets up](#what-the-module-sets-up).

For virtual machines the CPU's hardware virtualization (Intel VT-x or AMD-V/SVM) has to be turned on in the firmware (BIOS/UEFI) settings. That is the one thing no module can do; Settings → Virtualization tells you if it is off.

If flakes are not on yet:

```nix
nix.settings.experimental-features = [ "nix-command" "flakes" ];
```

## Installation

Add the flake as an input and import the module in your system flake. On a default NixOS install that file is **`/etc/nixos/flake.nix`** — the directory that already holds the `configuration.nix` referenced below:

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    vexyon.url = "github:vexyon/vexyon_shell_nixos";
  };

  outputs = { nixpkgs, vexyon, ... }: {
    # ⚠ REPLACE `myhost` with your own machine's hostname (an identifier — run
    #   `hostname` in a terminal if you are not sure what yours is).
    #   `myhost` appears TWICE: here, and in the `nixos-rebuild switch
    #   --flake .#myhost` command further down. The two MUST match exactly, or
    #   the rebuild will not find this configuration.
    nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        vexyon.nixosModules.vexyon
        {
          services.vexyon = {
            enable = true;
            # ⚠ REQUIRED — replace `yourname` with your actual Linux username.
            #   `yourname` appears TWICE in this example: here, and in the
            #   `users.users.yourname` line below. Change BOTH, to the same
            #   username.
            user = "yourname";
          };

          # The power menu's polkit rule grants the login1 actions to `wheel`,
          # so the user must be in it or suspend/reboot/shutdown will ask for a
          # password the shell cannot prompt for.
          #
          # ⚠ SECOND occurrence of `yourname` — replace it here too, with the
          #   same username you used above.
          users.users.yourname.extraGroups = [ "wheel" ];
        }
      ];
    };
  };
}
```

Then rebuild and reboot. `--flake .` resolves the flake in the *current* directory, so you have to be standing in the one holding the `flake.nix` you just edited:

```bash
cd /etc/nixos                               # the directory containing your flake.nix
sudo nixos-rebuild switch --flake .#myhost  # ⚠ `myhost` must match nixosConfigurations.myhost above
sudo reboot
```

After the reboot the Vexyon greeter is your login screen — pick the **Vexyon** session and you're in. On first login the shell seeds your personal config into `~/.config/vexyon/shell.json`, `~/.config/hypr/` and `~/.local/share/vexyon/`; from then on those files are yours and the Settings app writes them.

To update later, update the flake input and rebuild (`nix flake update vexyon`, then the same `nixos-rebuild switch`). Your settings and module choices are kept.

### What the module sets up

The optional pieces (libvirt, Bluetooth, NetworkManager, PipeWire, the power services) are set with `lib.mkDefault`, so a value you declare yourself wins:

- **The desktop:** Hyprland, the greetd greeter, portals, polkit (with pkexec's setuid wrapper — see [Notes](#notes-specific-to-nixos)), PipeWire (with its PulseAudio server), NetworkManager, UPower, power-profiles-daemon (unless TLP or auto-cpufreq is active), udisks2 (it brings its own tools to format exFAT, FAT32, NTFS and ext4 — the file manager's *Format drive…*), PAM for the lock screen, fonts and cursors.
- **Virtual machines:** `virtualisation.libvirtd` with `qemu_kvm`, swtpm (TPM for Windows 11) and virtiofsd (shared folders), `virt-viewer`, the discs for the VMs: Vexyon Guest Tools and the Windows drivers (`services.vexyon.vm.guestTools`), your user in the `libvirtd` group, and narrow firewall exceptions for libvirt's bridges (`virbr*`) in whichever firewall you use (iptables or nftables) so VMs get DHCP, DNS and NAT. The rest of your firewall is untouched. Bridged adapters (macvtap) and Private NAT adapters (passt, already on libvirtd's PATH in nixpkgs) need nothing more. With the NVIDIA driver (`services.xserver.videoDrivers = [ "nvidia" ]`), `virtualisation.libvirtd.qemu.verbatimConfig` also lets QEMU open the NVIDIA device nodes (`cgroup_device_acl`), which 3D-accelerated VMs need; it is a `mkDefault`, so a `verbatimConfig` of your own wins.
- **Bluetooth:** `hardware.bluetooth` (bluetoothd only runs when an adapter is present).
- **Screen recording and the rest:** `wf-recorder`, `hyprpicker`, `pactl` (from `pulseaudio`, no daemon), `fuser` (`psmisc`) and `xdg-user-dirs` (the file manager's user folders).
- **Vexyon's helpers:** small Rust programs (`rust/`, packaged in `nix/tools.nix`), built with the shell package on the first rebuild and after an update that changes them — about a minute. Vexyon itself no longer uses Python.
- **File chooser and portals:** the shell package as a portal backend (`xdg.portal.extraPortals`: `vexyon.portal` and its D-Bus service) and `xdg.portal.config.hyprland` putting it first for file choosers, `xdg-desktop-portal-gtk` as the fallback (both `mkDefault`, so your own choice wins). `systemd.user.targets.vexyon-session`, which the shell starts at login to bring up `graphical-session.target` — `xdg-desktop-portal` 1.21 and later refuses to start without it, which broke every file chooser and screen share with *"startup job failed"*. See [File manager](#file-manager).
- **Settings → Modules:** a boot unit (`vexyon-modules.service`), a start condition on every service of a module, and a polkit action for the one privileged operation the shell can ask for — see [Optional modules](#optional-modules).

If your configuration already sets one of these itself (for example `virtualisation.libvirtd.enable = true` from Vexyon 2.x's old setup instructions), nothing breaks: your value is used. You can delete those old lines now; the module covers them.

### Module options

That's the whole option surface — everything else is configured at runtime from the Settings app.

| Option | Type | Default | What it does |
|---|---|---|---|
| `services.vexyon.enable` | bool | `false` | Turn the shell on. |
| `services.vexyon.user` | string | *(required)* | The user Vexyon belongs to. The greeter mirrors this user's theme, language and keyboard layout, and owns the mutable greeter state in `/var/lib/vexyon-greeter`. Also added to the `video` and `input` groups, and to `libvirtd` (VMs without a password). |
| `services.vexyon.greeter.enable` | bool | `true` | greetd + the Vexyon greeter as the login screen. Set to `false` to leave login to whatever else you have enabled (the equivalent of the Arch installer's `VEXYON_GREETER=0`). |
| `services.vexyon.vm.guestTools` | bool | `true` | Ship the discs the VM manager puts into the VMs, at `/run/current-system/sw/share/vexyon-vm`: Vexyon Guest Tools (Windows and Linux guests) and virtio-win (about 880 MB, from nixpkgs), whose drivers let Windows be installed on virtio disks and network cards. Without them Windows VMs use slower, emulated devices. Only with the Virtual machines module's libvirt enabled. |
| `services.vexyon.gpu.pin` | bool | `true` | Install the udev rules that pin the session to the integrated GPU on hybrid machines and react to display hotplug. Harmless on single-GPU systems — nothing is elected and no symlink is created. |
| `services.vexyon.package` | package | the flake's `vexyon-shell` | Escape hatch to substitute your own build. |

### Building without the module

To just build the package (for hacking on it, or to inspect the closure):

```bash
nix build github:vexyon/vexyon_shell_nixos#vexyon-shell
```

Or from a local checkout:

```bash
nix build .#vexyon-shell     # result/ symlink
nix flake check              # evaluate + build the package
nix develop                  # dev shell with quickshell, hyprland, jq, the Rust toolchain
nix build .#tests.x86_64-linux.modules-gating   # VM test of Settings → Modules (needs KVM)
```

> The package has no single entry-point binary, so there is no `nix run` target — it ships the QML tree plus a set of helpers (`vexyon-start`, `vexyon-bridge`, `vexyon-seed`, `vexyon-gpu-detect`, `vexyon-modules`, …). Use the module to actually run the shell.

### Notes specific to NixOS

- **Your login shell is not changed.** The module enables `programs.fish` because the shell themes it, but it does not set your shell. If you want fish as your login shell: `users.users.yourname.shell = pkgs.fish;`
- **Code lives in the Nix store, state lives in your home.** Unlike the Arch version — where `~/.config/vexyon` holds both the QML and your settings — here only mutable state is in `$HOME`. The QML, helpers and bridge come from the store, so a `nixos-rebuild` updates the shell without touching your config.
- **Greeter state is in `/var/lib/vexyon-greeter`**, not `/etc`. It has to be writable: the bridge rewrites the greeter's theme snapshot on every theme change, and the GPU hotplug handler rewrites the pin there. It is owned by `services.vexyon.user` so none of that needs privilege escalation.
- **pkexec keeps its setuid wrapper.** Recent nixpkgs made `/run/wrappers/bin/pkexec` opt-in (`security.polkit.enablePkexecWrapper`, off by default); without it pkexec cannot become root ("pkexec must be setuid root") and **Settings → Modules** fails. The module turns it on with `mkDefault` (only on a nixpkgs that has the option; older ones always install it). Setting it to `false` yourself turns that page's switches off.
- **Module choices live in `/var/lib/vexyon/modules`**, root-owned, written only by the `vexyon-modules` helper through polkit. They survive rebuilds, updates and generation switches; a file there means "off from the next boot".
- **The Arch/CachyOS installer (`install.sh`) lives in the [vexyon_shell](https://github.com/vexyon/vexyon_shell) repository** and is not used here.

## File manager

- **Clipboard.** Files you copy or cut are served by `wl-copy` (from `wl-clipboard`), so they stay on the clipboard after the file manager window closes and across a shell restart, until something else is copied. Like any Wayland clipboard, it ends with the session unless a clipboard manager keeps it. Pasting never overwrites: a name that already exists is skipped and the card offers **Keep both**; pasting into the same folder makes a copy named "name (copy)".
- **File chooser for every app.** When an app asks for a file or a folder through the desktop portal — a browser's *Upload*, *Save as*, GTK apps, Flatpaks — a Vexyon file manager window opens in pick mode: Open / Save / Select, the app's file-type filters, a name field when saving (replacing a file asks first), Esc or closing the window cancels. Behind it are `vexyon-portal`, an `xdg-desktop-portal` FileChooser backend started over D-Bus only when an app asks (it exits 30 s later), and `vexyon-pick`, which asks your running shell; the portal configuration puts it first for file choosers with `xdg-desktop-portal-gtk` as the fallback, used automatically when the shell is not running. The session exports `GTK_USE_PORTAL=1` so GTK 3 apps and Firefox go through the portal (Chromium-based browsers already do).
- **New folder, new file.** Right-click on the background → *New folder* / *New file*, the **+** button or Ctrl+Shift+N ask for the name first (a free one such as "New folder 2" is suggested and selected), say so if it already exists or is not valid, then create it and select it in the list.
- **Trash on every drive.** Deleting on another internal drive goes to that drive's own trash folder (`.Trash-1000`, the freedesktop rule: moving to your home would copy the whole file), and **Trash** in the sidebar shows them all together: restore puts a file back where it was on its drive, *Empty trash* empties every one. On an **external drive** (a USB stick or disk) nothing goes to a trash folder: the file manager says the file will be deleted permanently and asks first. Shift+Delete deletes permanently anywhere, after asking.
- **Formatting a USB drive.** Right-click a USB stick or disk under *Devices* → **Format drive…** (a drive Linux cannot read is listed there too, as *Not readable*; clicking it offers the same). Pick a name and a format — **exFAT** (the default: Windows, macOS and Linux), **FAT32** (older devices; files up to 4 GB), **NTFS** (Windows) or **ext4** (Linux) — and press *Erase and format* twice. It leaves one partition with that file system and opens it. Only USB and removable drives can be formatted, never one holding a system folder or swap. It goes through udisks2 (`vexyon-format`) like GNOME Disks, without a password from your own session; what is mounted or unlocked on the drive is unmounted and locked first.
- **User folders.** Created once, in the shell's language, when you close the welcome screen (where the language is picked): `Desktop`, `Documents`, `Downloads`… in English, `Escritorio`, `Documentos`, `Descargas`… in Spanish, plus the folders for wallpapers, screenshots and screen recordings inside them. Never created again by Vexyon — not on an update, a rebuild or a reinstall. **They stay in the shell's language:** `~/.config/user-dirs.dirs` (where apps look for Documents, Downloads, the Desktop…) is kept on the shell's names at every shell start, language change and file manager window, and right after you delete, rename or create a folder in your home from the file manager. So an app that saves there (a browser, Wine, Proton or Steam, which make the Desktop, Documents, Downloads… all at once) makes `Documents` under an English shell, never `Documentos`. An EMPTY default folder in the other language is renamed to the shell's name (or removed, when that one already exists); one with anything inside is yours and is never touched, and neither are symlinks, bookmarked folders or paths you chose. The same goes for the screenshot, recording and wallpaper folders. A folder made with the shell's name is back in the sidebar with its symbol. A `~/.config/user-dirs.conf` with `enabled=False` (written by the shell if you have none) stops `xdg-user-dirs-update`, which runs at every login before the shell, from creating folders in the system's language; delete it if you want that tool back.
- **Where things are kept.** Bookmarks: `~/.config/gtk-3.0/bookmarks` (shared with GTK file dialogs, Nautilus and Thunar; lines Vexyon cannot show, like `sftp://`, are kept). Folder icons: `~/.local/share/vexyon/folder-icons.json` and, for your own images, a sanitised copy in `~/.local/share/vexyon/folder-icons/`. Nothing is written inside your folders.

## Optional modules

**Settings → Modules** lists the parts of Vexyon you can turn off. All of them are installed and **on** by default. Switching them needs **no rebuild** and no edit to your configuration: the module ships every unit already, and a boot unit decides at each boot which ones may start.

| Module | When it is off | Applies |
|---|---|---|
| **Virtual machines** | The VM manager and its bar widget are gone, and libvirt's services (`libvirtd`, `libvirtd-config`, `virtlogd`, `virtlockd`, `libvirt-guests` and their sockets) no longer start. | at the next restart |
| **Bluetooth** | The Bluetooth controls are gone and `bluetooth.service` no longer starts, so Bluetooth devices do not connect. | at the next restart |
| **Screen recording** | The recorder, its launcher entry and bar indicator are gone. It has no background service. | immediately |

- **Turning a module off never removes anything.** Packages stay in your system; VMs, disks, networks, snapshots and Bluetooth pairings are kept. Turning it back on needs no rebuild and no command — just the restart.
- **Nothing is stopped mid-session.** A module with services changes at the next boot, so a running VM or a connected headset is never pulled away. A `nixos-rebuild switch` does not apply pending choices either; only a boot does.
- **System changes need your password once.** The switch asks through the normal polkit dialog; the only thing it can do is record that module choice.
- **Shared services are respected.** If other software you installed uses the same service — virt-manager or cockpit-machines for libvirt, GNOME, Plasma or Blueman for Bluetooth — that service keeps starting even with the module off; only Vexyon's part is hidden. The card names the software.
- **Always on:** the bar, launcher, panels, notifications, lock and login screens, wallpaper, clipboard history, night light, audio, networking and power. Tools like the calculator, screenshots, the color picker and the file manager run only while you use them.
- **Upgrading from 2.x:** if the old Settings → Virtualization switch was off, the Virtual machines module starts off too (turn it on in Settings → Modules). Everything else starts on.

---

<div align="center">

## Support & Socials

Follow the project, or help keep development going — every bit of support is genuinely appreciated 💚

<br>

[![TikTok](https://img.shields.io/badge/TikTok-@vexyon.dev-000000?style=for-the-badge&logo=tiktok&logoColor=white)](https://www.tiktok.com/@vexyon.dev?is_from_webapp=1&sender_device=pc)
[![Instagram](https://img.shields.io/badge/Instagram-@vexyon.dev-E4405F?style=for-the-badge&logo=instagram&logoColor=white)](https://www.instagram.com/vexyon.dev/)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20the%20project-FF5E5B?style=for-the-badge&logo=kofi&logoColor=white)](https://ko-fi.com/vexyon)

<sub>If Vexyon makes your desktop nicer, a coffee on Ko-fi is an optional but lovely way to support its development ☕</sub>

</div>
