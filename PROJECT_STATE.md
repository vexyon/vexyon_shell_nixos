# PROJECT_STATE

> **Merge note:** there was no `PROJECT_STATE.md` in the uploaded repo when
> these sessions started, so this file holds only their entries (newest
> first). If you keep a local `PROJECT_STATE.md`, paste these sections into it
> instead of replacing it. The same entries are in both trees (`vexyon_shell`
> for Arch/CachyOS and `vexyon_shell_nixos` for NixOS).

## Permanent policies (read before any change)

These are design and acceptance rules for every task, on both repositories.
`AGENTS.md` (imported by `CLAUDE.md`) carries them with the practical
checklists.

### VEXYON OUT-OF-THE-BOX POLICY

VEXYON OUT-OF-THE-BOX POLICY Every Vexyon feature must ship together with all required dependencies and system integration. A successful Vexyon installation must produce a fully functional shell without manual package installation, systemd commands or hand-editing system configuration. Optional features must be controllable through Vexyon Settings. Disabling them must prevent unnecessary exclusive runtime services from starting at the next boot while keeping the feature ready to be enabled again without reinstalling dependencies. This is a permanent design and acceptance requirement for every future Vexyon feature on both NixOS and Arch/CachyOS.

### README policy

PERMANENT POLICY: If Vexyon's installation changes, its GitHub README.md MUST be updated in the same development task. No exceptions.

## Session (VMs, phase 5): 3D for Windows — stopped at a decision of the owner

- vgpu3d, the only driver that runs on an unmodified QEMU (checked again in its
  repository, December 2026), draws with Venus. Phase 4 showed why it asks for
  `seccomp_sandbox = 0`: QEMU may not create the render server. That setting is
  for ALL the VMs of the computer. The owner said to ask before touching it, so
  nothing was installed or tried, and no switch was added for something that
  has not been seen working.
- viogpu3d (virtio-win PR #943, still open) and Triton need QEMU and
  virglrenderer patched.
- What was done: the Display section and Settings say this as it is.
- To go on: the owner's yes to `seccomp_sandbox = 0` for a trial, then vgpu3d on a
  temporary Windows 11 in test mode, without Secure Boot, and measuring.

## Session (VMs, phase 4): 3D by default in Linux VMs

### Measured (RTX 5080, Arch and Kali inside, virt-viewer on a 60 Hz headless output)

| | glmark2 | animation, window commits per second | CPU of QEMU / viewer (% of a core) |
|---|---|---|---|
| virgl, frames copied, 1600x900 | 7791 | 64 | 27 / 4 |
| same, 2560x1440 | | 64 | 33 / 8 |
| same, 3840x2160 | | not counted (72 drawn inside) | 48 / 12 |
| virgl, SPICE GL (frames shared), 1600x900 | 132 | 61 | 12 / 11 |
| same, 3840x2160 | | 60 | 13 / 29 |
| Kali Xfce 1920x1033, 3D by default | | 66 | 51 / 14 |
| Kali Xfce 1920x1033, no 3D | | 63 | 162 / 6 |

- The plan expected SPICE GL to be the way. It does work with NVIDIA, and saves
  processor at 4K, but QEMU stops the guest's GPU until the viewer has shown
  each frame: 3D that runs free falls from thousands of frames to about twice
  the screen's rate. Copying is the default; sharing is an option per VM.
- **Venus does not start under libvirt's seccomp**: virglrenderer draws Vulkan in
  a process of its own and QEMU is started with `spawn=deny`. The guest's driver
  gives up and there is no display. The option that was already in Vexyon
  could only leave a VM without a picture. It is now off, with the reason,
  unless `seccomp_sandbox = 0` is set, and a VM that has it uses virgl.
- The native context (Intel, AMD) can be chosen, marked as not tested. On NVIDIA
  the guest's screen stays black (seen in Kali): not offered there.

### What changed

- `accel='on'` in the VM's metadata: a plain Start does what the 3D button does,
  on the GPU that draws this session (`session=` in `vexyon-gpu-detect offload`:
  on a laptop the dedicated one stays asleep). If that start fails, the VM
  starts without 3D and an amber notice says why. New Linux VMs have it if the
  computer can. The saved definition never carries 3D.
- The button **Start with 3D acceleration** stays.
- The GPU detection was called through `bash`; being a native program now, on
  Arch it always failed and the button never showed up.

### Verified

- Start with 3D, and the fallback: with a render node that does not exist the
  VM started without 3D and the notice appeared.
- A live snapshot with 3D is refused by QEMU, and one of a running UEFI VM by
  libvirt (that was so before; its variables are kept in raw). Both now say
  what to do instead of the raw error. With the VM off they work.
- The package and the owner's whole NixOS configuration build with this tree.

### NOT verified

- Intel and AMD GPUs, hybrid laptops, a real 240 Hz screen.

## Session (VMs, phase 3): files between this computer and a VM — Ctrl+C / Ctrl+V, dragging, shared folders in Windows

### How it works

- **`rust/link`**, the same code at both ends, over a virtio-serial port of the
  VM (`org.vexyon.guest.0`). Chosen over vsock: signed driver in every Windows,
  driver in every Linux, and libvirt opens it (`virDomainOpenChannel`) for
  whoever may manage the VM, without root. libvirt is loaded with dlopen.
- An end OFFERS what its user copied; the other may list and read that, and
  nothing else. Links are named, never followed; the last four offers can be
  read. No order writes anything on the other side.
- **Nothing crosses until it is pasted.** On Linux, the other side's files are a
  read-only FUSE folder (here `$XDG_RUNTIME_DIR/vexyon-vm/<VM>`); in Windows,
  virtual files (FileGroupDescriptorW + FileContents). So the file manager that
  pastes shows its own progress and can cancel.
- **`vexyon-vm-link VM virt-viewer …`** opens the window and lives as long as it
  does. No daemon, no polling. `VEXYON_DEBUG=1` traces it.
- **`rust/viewer`**, a GTK 3 module that virt-viewer loads (`GTK_MODULES`), its
  program untouched: what is dropped on the display goes through the link
  (SPICE takes no folders), and a drag that leaves the window goes on here as a
  drag of this desktop. The guest is asked what it carries by a momentary target
  under the pointer that accepts nothing (OLE, XDND).
- SPICE's agent sees the same copies and puts the NAMES of the files on the
  other clipboard as text; text that names the offered files is replaced by
  them again.
- Windows: only SYSTEM may open the port. The service `VexyonGuest` opens it
  and hands the handle to the agent of the active session; no data goes
  through it. It also starts VirtioFsSvc the first time there is a shared
  folder: Windows sets its driver up too late for it.
- Per VM: Display → Advanced → *Copy and paste files* adds or removes the port.

### Verified (a random 1 GiB file and a folder with accents, an empty folder and an empty file; SHA-256 of everything)

| | here → VM | VM → here |
|---|---|---|
| Windows 11, Explorer | Ctrl+V, dropped: identical | Ctrl+C, dragged out, "Host computer": identical |
| Server 2022, Explorer | Ctrl+V: identical | — |
| Arch (Plasma, Wayland), Dolphin | Ctrl+V: identical | Ctrl+C: identical |
| Fedora, Ubuntu, Debian (GNOME, Wayland), Files | Ctrl+V: identical | Ctrl+C: identical |
| Kali (Xfce, X11), Thunar | Ctrl+V, dropped: identical | Ctrl+C: identical; dragged out: the folder is received, contents not compared |

- 1 GiB from a Linux guest in 0.6-0.9 s; into Windows, under 13 s.
- The binaries of this commit are the reproducible build (`nix/guest.nix`), and
  were run again on Windows 11 (here → VM) and Kali (both ways).
- Real input: keys through QEMU, a virtual mouse in a headless compositor.
- Shared folder in Windows 11 and, for the first time ever in that VM, Server
  2022: `Z:` appears by itself, reads and writes.
- `cargo test`: both ways at once, paths outside the offer, through links, a
  lost greeting, a new agent, the mount.

### NOT verified

- The owner's Hyprland session with the file manager of Vexyon as source and
  target (the headless compositor was sway, with `wl-copy` and `cp`).
- Dragging out of a guest under Wayland cannot be done; the "Host computer"
  icon was only tried in Windows.

## Session (VMs, phase 2): Linux that installs itself; Vexyon Guest Tools for Linux; the disc put in by itself

### What changed

- **Unattended Linux** (`vexyon-vm-install`): Ubuntu (autoinstall), Debian and
  Kali (preseed), Fedora Everything and RHEL's family (kickstart), Arch (the
  steps of its guide, run by the live system's cloud-init). The VM starts the
  installer's kernel directly, once, with `virsh create`: the saved definition
  never has it. It ends by turning off (`Stopped Shutdown`), and the shell then
  takes the discs out and starts the installed system. Forced off halfway, it
  goes back to "to be installed".
- Debian's installer looks for packages in EVERY CD drive and stops at one
  that has none: that family gets no extra disc. Answers and guest tools travel
  in the initrd.
- Kali's own profiles (`simple-cdd`) are used: the disc answers for its own
  packages. The complete disc is installed from itself; its network repository
  that day contradicted it.
- **vexyon-guest for Linux**, one static program: `install` uses the package
  manager there is (apt, dnf, pacman, zypper, apk); on NixOS it prints what to
  add. The agent runs as the session's user; a udev rule (`uaccess`) opens the
  port to whoever is at the screen. No root service.
- **The size of the display** on desktops that do not follow it: X11 with
  RandR, wlroots' compositors with wlr-output-management. It acts only when the
  mode the virtual GPU prefers CHANGES, and only if the desktop has not done
  it by then, so a resolution chosen by hand stays.
- **Missing tools**: two minutes after a VM starts (one shot, on the `Started`
  event), if no agent is connected, the disc goes into an empty CD drive and a
  notice says so. "Do not tell me again" is kept in the VM (`tools='off'`).
  Buttons next to Eject, in the manager and in the panel.

### Verified

- Reaching the login screen by themselves on the tower: Arch (Plasma; GNOME),
  Fedora 45 Workstation, Ubuntu 26.04.1, Debian 13 (GNOME; Xfce), Kali 2026.4
  (Xfce). BIOS and UEFI. In Spanish, with its keyboard and time zone. Debian
  and Kali needed corrections found by installing; the final code was then run
  from scratch on Kali (14 min), Arch (GNOME) and Debian (Xfce, UEFI; under
  6.5 min), with nobody touching them.
- The display took the exact size of the window on Arch (Plasma; GNOME by
  eye), Fedora, Ubuntu, Debian (GNOME; 2-4 s late) and Kali. Kali's Xfce: with our agent stopped it stays as it was; with it, it
  follows.
- `install.sh`, whole, in an Arch container, twice (the second over the first):
  ends well, makes the tools disc, no library missing. There `udevadm` was a
  stub and systemd was not running.
- The disc put in by itself, and the command shown to the user, on an Arch
  without tools.

### NOT verified

- `install.sh` on a real Arch: services, polkit, KVM, the login screen.
- RHEL, Rocky, Alma, openSUSE, Alpine; Hyprland or sway as the guest's desktop;
  keyboards with a variant.

## Session (VMs, phases 0 and 1): measured; Windows that installs itself, fast, and follows the window

### Why

`docs/VM_ANALISI.md`: a VM manager like VMware Workstation Pro. The owner asked
for all its phases in one local session, on the tower.

### Phase 0: the tower, and how things were

i9-14900K (32 threads), 31 GiB, RTX 5080 (driver 620.85.02, no IOMMU, a single
GPU: passthrough is out), three monitors (2560x1440@240, two 1920x1080@180),
images on ext4 (NVMe). QEMU 11.1.2, libvirt 12.8.0, virglrenderer 1.3.0, Mesa
26.3.2 (libgbm 26.1.3 in QEMU), virt-viewer 11.0, spice-gtk 0.43, kernel 6.18.

Windows 11 Enterprise (evaluation), 4 vCPU, 4 GiB. The computer was busy with
other VMs all the time (I/O pressure 40-60 %): the numbers are for comparing.

| | definition of before | Optimize on that VM | new VM (virtio) |
|---|---|---|---|
| unattended installation | 24 min | — | 15 min |
| start until the agent answers | 11-14 s | 10 s | — |
| idle, % of one host core | 28-30 % | 4-6 % | 10-13 % (just installed) |
| display follows the window | no | with the tools | yes |

SATA against virtio, two disks of the same VM, random data, served from this
computer's memory (`diskspd`, 4 s each, two rounds; `winsat` refuses to run in a
VM):

| | SATA | virtio |
|---|---|---|
| read, 1 MiB, queue 8 | 4.0-4.3 GiB/s | 33-34 GiB/s |
| read, 4 KiB, queue 32 | 35-38k IOPS | 146k IOPS |
| write, 4 KiB, queue 32 | 9-10k IOPS | 28-81k IOPS |

### What changed

- **`rust/src/iso.rs`**: reads ISO 9660 (Rock Ridge) and UDF, writes small ISO
  9660 discs. So no `xorriso` dependency, which the plan foresaw. The volume
  carries a SHA-256 of its contents: Windows told two of our discs apart only
  by that sector and went on showing the files of the first.
- **`vexyon-vm-install`** (`rust/src/vm_install.rs`): `inspect` says what a disc
  installs (Windows: editions and language, from the WIM's own XML; Linux:
  family); `make` writes the answers; `tools` makes the guest tools disc.
  The password arrives by stdin, never in a command line; Linux discs carry
  only its SHA-512 hash, Windows' only knows its base64.
- **Windows' setup** finds the virtio drivers by itself in `$WinPEDriver$` of
  our small disc, also when it is not unattended: disk and network are virtio
  in both cases. "Press any key to boot from CD" is answered with
  `virsh send-key` until the disc is seen being read.
- **The end of an installation** is an event, not a poll: vexyon-guest ejects
  the disc with the answers (`tray-change`). `vexyon:vm install='…'` in the
  metadata says where an installation is; it is marked as started BEFORE
  starting, because the installer empties the disk.
- **`vexyon-vm-xml tune windows|linux`**: the definition a VM should have; new
  VMs and Optimize use the same. It also turns S3/S4 off (`<pm>`): Windows
  went to sleep by itself and did not wake up again.
- **`rust/guest`**: vexyon-guest, for Windows and (static) Linux. Built apart
  with the official Rust and a pinned nixpkgs (`nix/guest.nix`), because neither
  distribution has Rust's library for Windows; the two programs are committed in
  `share/vexyon/guest`.
- What the plan marked "web" about `vgpusrv.exe` holds, with a detail: virtio-win
  0.1.302 can register it, but its installer leaves it out by default, and it
  needs `viogpuap.exe` beside it. Both go on our disc and are registered by
  vexyon-guest.
- The virtio-win installer undoes everything if one package fails, and at the
  first logon of Windows 11 one did: it is tried again, up to four times.
- NixOS: `environment.pathsToLink` lacked the disc's folder; now
  `/share/vexyon-vm` (`nix/vm-discs.nix`). Arch: virtio-win 0.1.302, WinFsp.

### Verified

- On the tower, VMs made by the real `Vm.qml` in a second Quickshell with its own
  HOME: Windows 11 25H2 twice and Server 2022 (Desktop Experience) reach the
  desktop with nobody touching anything; tools, agents and services running; the
  discs out and the folder with the answers gone; a user with administrator
  rights; Spanish keyboard and time zone.
- With virt-viewer in a headless compositor, the guest took 1600x853, 1234x730,
  1920x1033 (Server 2022), 1500x803 and 840x893 (Windows 11): the exact area.
- The wizard and its Spanish strings, in a headless compositor.
- Optimize on a VM with TPM and Secure Boot: it starts, and the copy is there.

### NOT verified

- Windows 10, Server 2019 and 2025, Server Core, and discs that are not
  evaluation ones (they need Microsoft's setup key for the edition).
- BIOS installations of Windows. Two monitors and fractional scale.

## Session: black screen with Brave Origin in fullscreen; HDR that stays on

### Why

The owner's tower (NixOS, Hyprland 0.57.2, RTX 5080, three HDR monitors run
in SDR) went black on putting Brave Origin in fullscreen. A local session
found that `vexyon-chromium-no-auto-hdr` does not match its class,
`brave-origin`. The owner wants it to work in every Chromium-based browser,
and to use HDR.

### Root causes (Hyprland 0.57.2's source)

- The class list only had `brave-browser`. The other Chromium brands and the
  Flatpak ids were missing too.
- A second one, on monitors SET to HDR: `handleFullscreenSettings()` takes
  `wantHDR = cm_auto_hdr && surfaceIsHDR` for a fullscreen window with an image
  description, whatever the monitor is set to. An SDR one makes it send
  `NO_HDR_METADATA`, and HDR again on leaving: the same infoframe change.
- On a monitor set to HDR every surface already gets the monitor's (HDR)
  description as preferred, so Chromium can show HDR there, in a window too.

### What changed

- Bridge: `CHROMIUM_CLASS_RE` with more brands, channels, Flatpak ids, and web
  apps with any prefix. With an enabled monitor of the active profile in
  HDR, `vexyon-settings.lua` sets `render.cm_auto_hdr = 0`.
- Settings → Displays says what HDR does now, and what happens to the monitors
  left in SDR meanwhile (`Displays.anyHdr()`). Spanish strings.
- HDR is NOT turned on for anybody: it is the switch per monitor.

### Verified

- `Hyprland --verify-config` 0.57.2 and 0.55.4 with the bridge's output, HDR off
  and on: "config ok"; the option misspelled on purpose is rejected.
- The pattern in RE2, full match, as Hyprland does: 39 browser classes match, 14
  others do not.
- `cargo test` (one new), `clippy`. In a headless compositor with a fake
  `hyprctl`: the switch saves `hdr`, asks for `cm = "hdr"`, and the bridge then
  writes the option.
- `brave-origin` as the class: seen by the owner's session on the real window.

### NOT verified

- The black screen itself, and HDR on a real panel: no NVIDIA GPU or monitor
  here.
- The Flatpak and less common names are not from running browsers: some are
  each project's id on Flathub, the rest are the usual package names.
- Why the owner sees two monitors go black: the kernel log names only one.

## Session: the target for the virtual machines (document only)

### Why

The owner stated the goal: a VM manager as complete as VMware Workstation Pro
— guest tools by themselves, files dragged and copied both ways, a display
that follows the window, and the most 3D possible without taking the GPU from
this computer — for Windows 10/11, Server 2019 and later, and Linux.

### What changed

- `docs/VM_ANALISI.md` rewritten as goal, causes, solutions, phases with an
  acceptance test each, and the text for the local session. No code changed.
- It corrects two things said before: files CAN be copied with Ctrl+C/Ctrl+V
  over SPICE from this computer to a Linux guest (spice-gtk 0.42 and
  spice-vdagent 0.23, over the WebDAV channel; the UI and the README still say
  no, to be changed once tested), and Windows 11 now has experimental 3D
  drivers that share the GPU (vgpu3d runs on an unmodified QEMU).

### Verified

- Read in source: file copying in spice-gtk and spice-vdagent; the native
  context option in QEMU's tags (absent in 10.2.0, present in 11.0.0).

### NOT verified

- Nothing was run: no KVM or GPU here. What the document marks as "web" is what
  each project says about itself.

## Session: one wallpaper image per theme; the helpers in Rust; analysis of the VMs

### Why

The owner: no more generated wallpapers — one per theme, saved as normal
images in the wallpapers folder, changing with the theme, and once deleted
never shown again. All other scripting (Python etc.) in Rust as far as
possible. And an analysis of the virtual machines to decide the improvements
in a local session.

### What changed

- **Wallpapers.** `share/vexyon/wallpapers/vexyon-<theme>.jpg`, 33 images
  (26 bundled themes + 7 of the store), 12 MB in total. The program that drew
  them is not part of Vexyon. `vexyon-wallpapers give DIR` copies those of the
  installed themes into the wallpapers folder and writes each theme in
  `~/.local/share/vexyon/wallpapers-given`; a theme in that list is never
  copied again. Called by `Wallpaper.give()` after `user-dirs-init` /
  `user-dirs-sync` and after a store theme is installed.
- `services/Wallpaper.qml`: `behavior.wallpaper` is always a file path (seed:
  `""`; the old `vexyon:default` counts as not chosen and moves to the theme's
  image). On a theme change, `vexyon-<old>.jpg` → `vexyon-<new>.jpg` in the
  same folder if it exists; otherwise nothing changes. A missing file is not an
  error: plain theme color. Before the welcome screen is closed the packaged
  image is shown and nothing is saved. Both QML files are now identical in
  both repos. `vexyon-wallpaper-gen` is gone, and so is its cache.
- `user-dirs-sync` moves the wallpapers folder on a language change when it
  holds only Vexyon's own images; otherwise they would have kept
  `~/Pictures` alive under a Spanish shell.
- **`rust/`** (identical in both repos): `vexyon-tools` (16 helpers, picks the
  one it is called as), `vexyon-modules` (root), `vexyon-portal` (libdbus).
  `config/vexyon/bin` keeps only `vexyon-start`; `config/vexyon/bridge` is gone.
- `install.sh`: builds with cargo before touching the deployed shell, installs
  to `~/.config/vexyon/bin` by rename (safe while in use), removes the old
  Python files. Packages: `rust` (only without cargo), `gcc`, `pkgconf`,
  `dbus` instead of `python`, `python-pillow`, `python-gobject`.
- NixOS: `nix/tools.nix`; `python3` out of the package, the module and the dev
  shell. A `hyprland.lua` seeded earlier keeps working (`vexyon-bridge` is on
  PATH).
- `docs/VM_ANALISI.md`: analysis, decisions and the text for the local
  session. No VM behaviour changed.

### Deliberate differences from the Python/bash versions

`usbredir` is limited to 16 channels; copied folders keep dates and
permissions; the text of some error and log messages; the order of symlinked
folders in the transfer report. Bash embedded in QML (`virsh` pipelines and
the like) stays: it is one-shot glue, not a helper.

### Verified

- Old and new helpers side by side on the same input: VM XML (615 cases),
  bridge output on both platforms (78), GPU detection (528), file manager
  helper (49 steps), transfers (17), OVA export/inspect/import, session,
  browser, screenshot, NixOS seed, installer keybinds, greeter sync. Only the
  differences above.
- Clipboard helpers, old and new reading each other's copies and cuts, with
  `wl-copy` in a headless compositor.
- Portal and picker on a private D-Bus: open, save, several files, folder,
  cancel, Close, fallback to GTK, exit when idle. Bridge as a daemon: edits,
  a broken file, the folder replaced under it.
- `cargo test`, `cargo clippy`; `bash -n`, `shellcheck`.
- `install.sh`'s build, deploy, link and keybind functions in a sandbox home,
  over a deployment of the previous version, and again with the bridge running.
- `nix build` of the package.
- The NixOS VM test (`modules-gating`, no KVM, four boots) passes, with new
  checks: seeding, the bridge, wallpapers given once and not again after
  deleting one. Its package had the final Rust programs; a later edit of
  `Wallpaper.qml` was only checked in the compositor and in the package build.
- In a headless compositor with a fake `swww`: first run, theme change during
  the welcome screen, following the theme, deleted image, store theme, two
  quick changes, language change, own image, missing file, upgrade from
  `vexyon:default`, everything deleted. The whole shell loads without QML errors.

### NOT verified

- The whole `install.sh` on a real Arch/CachyOS (no pacman here). The package
  names `rust` (it brings cargo), `gcc`, `pkgconf` and `dbus` were checked in
  Arch's archived package repository on GitHub, not in today's.
- A real Hyprland session with the real `swww`/`awww`; formatting a real USB
  drive with the new `vexyon-format`; the GPU hotplug handler on real
  hardware.
- Every measure proposed in `docs/VM_ANALISI.md`.

## Session: user folders stay in the shell's language; file manager sorting; Tab and Enter in forms

### Why

The owner, on the laptop and the tower: with the shell in English,
`Documentos`, `Descargas`, `Escritorio`… keep appearing by themselves, also
after updating the shell ("molesta moltíssim"). The file manager should sort
like Dolphin/Nautilus (name, number, date, ascending/descending). In the SFTP
form Enter does nothing and Tab does not move to the next field, "anywhere
in the shell".

### Root causes (folders)

- `user-dirs-sync` (previous session) only repointed an entry of
  `~/.config/user-dirs.dirs` when the other language's folder was MISSING at
  shell start. Apps that save to an XDG folder create it; Wine/Proton/Steam
  create Desktop, Documents, Downloads, Pictures, Music and Videos at once.
  Once one recreated `~/Documentos` (empty), the entry stayed Spanish for
  good and every app kept using/recreating the Spanish folders.
- The shell's own folders (`behavior.screenshotDir`, `recording.dir`,
  `behavior.wallpaperDir`) were stored with the language of the first run
  (`~/Imágenes/Capturas de pantalla`); `vexyon-screenshot` does `mkdir -p`
  on it at every capture.
- Arch installer: `user-dirs.conf` (`enabled=False`) was only written when
  `user-dirs.dirs` did not exist yet. Read in xdg-user-dirs 0.20's source:
  its user unit runs at every login (`WantedBy=graphical-session-pre.target`,
  before the shell), and with `enabled=True` it creates, in the system's
  language, every default missing from user-dirs.dirs (0.20 added
  PROJECTS → `~/Proyectos` under es_ES) and resets removed ones to $HOME. The
  per-user conf is loaded last, so `enabled=False` there does turn it off
  (`load_all_configs` reads the list in reverse).

### What changed

- `bin/vexyon-fm-helper user-dirs-sync LANG [wallpapers|screenshots|recordings VALUE]…`:
  an entry naming the other language's default → the shell language's
  folder when it exists or the other one is missing; an EMPTY other-language
  folder is renamed to the shell's name (removed if that already exists).
  Folders with anything inside (hidden files too: `os.rmdir`/`listdir`),
  symlinks, mount points, bookmarked folders and custom paths are never
  touched. Empty leftovers with the other language's names are renamed or
  removed. Names a language shares ("Videos" is English and a Spanish
  spelling) are never treated as the other language's. The shell's own
  folders at the other language's default move when their folder is missing
  or empty (keeping a parent of this language: `~/Videos/Recordings` under
  Spanish → `~/Videos/Grabaciones de pantalla`). Returns
  `{changed, renamed, removed, shellDirs}`.
- `services/Places.qml`: `syncUserDirs()` passes the three config values,
  applies `shellDirs`, refreshes the sidebar on changes; one run at a time
  (a request during a run runs once more after it). Called at start (as
  before), on a language change, when a File Manager window opens, and from
  the File Manager right after something directly in $HOME is trashed,
  deleted, renamed/moved or a folder is created there. Events only, no timer.
- `install.sh`: writes `~/.config/user-dirs.conf` (`enabled=False`) whenever
  the user has none. NixOS: comments in `nix/module.nix`/`nix/package.nix`
  corrected (nothing there runs xdg-user-dirs-update; the shell writes the
  conf).
- File manager sorting (`modules/FileManager.qml`): the listing's `find`
  now prints size and mtime; sorted in JS (no re-listing when the order
  changes). Name = natural order (digit runs compared as numbers), case- and
  accent-insensitive; size (a folder counts as the smallest); date
  modified; type (extension, then name). Ascending/descending, folders first
  or mixed. Sort button in the toolbar (new `Icons.sort`) and right-click on
  the background → *Sort by…*; the menu stays open to change field and
  direction; Esc closes it. Saved in `shell.json` (`fileManager.sortKey`,
  `sortAsc`, `foldersFirst`). The list view shows size and date (hidden on
  narrow windows).
- Tab/Enter: `activeFocusOnTab` on the SFTP form fields, the VM manager's
  `Field` (dialogs and creation wizard), Settings' text fields and the
  keybind editor's inputs. SFTP form: focus on the first field (password for
  a saved connection), Enter connects from any field, Esc closes. VM manager
  dialogs: focus on the first text field, Enter accepts (when the button is
  enabled), Esc cancels.
- 11 Spanish strings. README (both), CHANGELOG.

### Verified

- Helper, against fake homes: English shell with a Spanish user-dirs.dirs
  (empty `Documentos`, `Plantillas`, `Proyectos`; `Descargas` with a file;
  bookmarked empty `Música`; `Público` with only a hidden folder; `Vídeos` a
  symlink; `Imágenes/Capturas de pantalla` empty) → Documentos/Plantillas
  renamed to Documents/Templates, Desktop entry repointed, Imágenes and its
  empty Capturas removed (Pictures existed), Proyectos removed; Descargas,
  Música, Público, Vídeos untouched; screenshots → `~/Pictures/Screenshots`.
  Switching to Spanish renamed the empty English ones back; a second run
  changed nothing. `~/Videos` under both languages untouched. No
  user-dirs.dirs at all: only the conf written, an empty `Descargas`
  removed.
- Lab: headless sway + Quickshell 0.3.0 with the real File Manager,
  `LANG=es_ES`, English shell, and wlr virtual pointer/keyboard clients
  (real input). Sync through the shell renamed the empty Spanish folders and
  updated `behavior.screenshotDir`; the sidebar showed Desktop, Documents,
  Pictures. Sort menu opened from the toolbar with a real click; Date
  modified + Newest first applied and was saved; every key/direction/
  folders-first combination checked by listing order. List view shows size
  and date. SFTP form: typed into Name, Tab to Host, Tab Tab to User, Tab to
  Password — all four landed in the right fields; Enter ran the connection
  (here: "sshfs: command not found", shown in the form); Esc closed it. VM
  manager dialog: first field focused, Tab to the second, Enter accepted
  with both values.
- `bash -n install.sh`, `py_compile` of the helper, i18n check (0 missing),
  shared files byte-identical.

### Not verified

- On the owner's laptop and tower. Which app recreated the folders there
  is inferred (any app saving to an XDG folder recreates it; Wine/Steam make
  all of them), not observed. The installer change and the NixOS comments
  were not run on a real install.

## Session: folders in the VM manager's list

### Why

The owner: the VM manager should have folders like VirtualBox, where you
arrange your VMs yourself and fold and unfold each folder.

### What changed

- `modules/VmManager.qml` only. The list is built from `vm.tree` in
  `shell.json`: an ordered list whose items are a VM name or a folder
  `{ folder, open, vms: [names] }`. One level of folders, no nesting.
  VMs not in the tree (new, imported, defined with virsh) appear at the end,
  outside any folder; names that no longer exist are not drawn and are
  dropped at the next edit.
- Folder rows: chevron, name, VM count, and a green dot with
  "running/total" when any of its VMs runs (visible while folded). Click
  folds/unfolds. VM rows inside a folder are indented.
- Arranging: drag a VM onto a folder (into), between rows (before/after,
  inside the folder of the target row), or into the empty space below the
  list (end, outside any folder); drag a folder to reorder folders. A ghost
  label follows the pointer and an accent line or highlight shows where it
  lands. Right-click or the ⋮ button on hover: Move to "folder", Move to a
  new folder…, Take out of the folder, Move up/down; on a folder: Rename,
  Move up/down, New folder…, Delete folder (keeps its VMs); on the empty
  list: New folder…. A folder button in the header creates one.
- Rename keeps the VM's place, a clone goes right after the original (same
  folder), and a deleted VM is removed from the tree, so a new VM with that
  name does not land back in its old folder. Applied when the action ends
  successfully (`Vm.actionDone`), on the stored tree as is.
- The VM chosen by itself on opening is the first one in the user's order.
- 12 Spanish strings in `I18n.qml`. README (VM manager paragraph) and
  CHANGELOG updated. No new process, timer or service; nothing in libvirt
  changes.

### Verified

- Lab: headless sway + Quickshell 0.3.0 with the real `VmManager.qml`,
  a root libvirtd 12.2 with six test VMs (TCG, no KVM), and a small
  wlr-virtual-pointer client for real pointer input. Checked with real
  clicks and drags: right-click menu and its actions; dragging a VM onto a
  folder, a folder above another, a VM to the empty space below (leaves the
  folder); clicking a folder folds it; the folded folder showed "2/3" with
  two VMs running; the folder button opens the name dialog. Through the
  service: renaming a VM kept it in its folder, deleting one removed it from
  the tree, and redefining a VM with the deleted name put it at the end,
  outside the folder. The order survived a restart of the shell.
- Found and fixed in the lab: a menu action created its deferred call
  inside the menu's delegate and died with it ("vm is not defined").
- `i18n_check`: 0 missing keys. Shared files byte-identical in both repos.

### Not verified

- On the owner's machine and with a real mouse or touchpad; typing a
  folder name (the lab had no keyboard device); cloning (needs a disk; it
  uses the same path as rename).

## Session: the shell's own file pickers are the file manager; default folders follow the shell's language

### Why

The owner: the VM manager's ISO *Browse* opened a "cutre" default file
dialog although Vexyon has its own file manager; and on the laptop, with the
shell in English, `~/Documentos` kept appearing by itself after being
deleted. Wanted: deleted default folders stay deleted; one recreated with
the shell's name shows in the sidebar with its (changeable) symbol.

### Root causes

- `VmManager.qml` (Browse) and `Settings.qml` (profile photo) used
  QtQuick.Dialogs `FileDialog`/`FolderDialog`, Qt's own dialog.
- `~/.config/user-dirs.dirs` keeps the names of the language it was written
  in. Under an English shell it still said `"$HOME/Documentos"`; apps that
  save to the XDG documents folder create it, and `xdg-user-dirs-update`
  (Arch runs it at every login) creates missing folders in the system's
  language when `user-dirs.conf` is missing (checked in its 0.20 source:
  `enabled=False` returns before anything). The sidebar itself already lists
  the default folders by name in the shell's language, with their symbol.

### What changed

- `services/FilePicker.qml`: `ask(opts, cb)` — signal `requested(id,
  options)`, which `shell.qml` answers with a file manager window in pick
  mode, and `reply()` calls the callback for those ids instead of writing a
  FIFO; `filtersFrom()` turns Qt name filters into the window's filters.
- `VmManager.qml`: Browse uses it (start folder from the field, file filters
  by field kind, save name kept); QtQuick.Dialogs gone. `Settings.qml`: the
  profile photo too.
- `bin/vexyon-fm-helper`: `user-dirs-sync en|es` — an entry naming the other
  language's default folder whose folder is gone names this language's one;
  existing folders and custom paths untouched; nothing created; the stale
  header line "Vexyon never rewrites it." replaced; `user-dirs.conf`
  (`enabled=False`) written if missing (`ensure_user_dirs_conf`, shared with
  `user-dirs-init`). `Places.syncUserDirs()` runs it once per start
  (`shell.qml`) and on a language change.
- READMEs (file chooser and user folders), CHANGELOG.

### Verified

- `user-dirs-sync en` on a home with a Spanish file (`Escritorio` and
  `Imágenes` present, `Documentos`/`Descargas`/`Plantillas` gone, `MUSIC` at
  `$HOME/Work`): DOCUMENTS, DOWNLOAD, TEMPLATES → English, the others kept,
  no folder created, conf written, second run changes nothing; `es` the
  other way (`Videos` → `Vídeos` when absent).
- Lab (headless sway, Quickshell 0.3.0, this tree): the shell loads with no
  QML errors; with `user-dirs.dirs` at `Documentos` and an English shell it
  became `Documents`, nothing created. `FilePicker.ask` as the VM manager
  asks for an ISO: the file manager opened in pick mode in `~/ISO`, "Choose
  a file", filter "Disk images" (a `.txt` hidden), Open/Cancel; the reply
  reached the callback with the ISO path.
- I18n 0 missing; shared files byte-identical.

### Not verified

- What exactly created `~/Documentos` on the owner's laptop (no access to
  it): the two routes above are closed; a program that writes its own name
  would not be.
- The VM manager's and Settings' buttons were not clicked in the lab (the
  same `FilePicker.ask` call was made over IPC).

## Session (VM manager): deleting a VM frees its name

### Why

The owner deleted a VM ("Kali-2026.3_full") and could not create another
with the same name: "A VM with that name already exists."

### Root cause

`Vm.remove()` ended with `virsh undefine <name> --nvram`. libvirt refuses
that for a VM with checkpoints ("cannot delete inactive domain with 1
checkpoints", reproduced on libvirt 12.2), the error left the VM defined,
and `nameTaken()` reads `virsh list --all`. Disks were deleted only by
basename in pool `default`.

### What changed (`services/Vm.qml`, shared)

- `remove()`: `undefine --managed-save --snapshots-metadata
  --checkpoints-metadata --nvram --tpm`, falling back to fewer options for
  an older libvirt, then `dominfo`: if the VM is still there,
  `@@STILLDEFINED` → "The VM could not be deleted: libvirt still has it, so
  its name stays taken." plus virsh's own error. Disks: `pool-refresh
  default`, then `vol-delete <path>` (any pool), except a disk another VM
  uses or that is the base of a linked clone (`_usedElsewhereSh`, the old
  `_usedElsewhere` now built on it) — kept, with a note.
- `createVm()`: the disk volume is `<name>.qcow2`, or `<name>-2.qcow2`… when
  that name is taken by a leftover volume (left untouched); its real path
  (`vol-path`) goes into the XML through a placeholder.
- Spanish for the three new messages.

### Verified (container: libvirtd 12.2 from nixpkgs as root, QEMU without
KVM; this tree's Vm.qml under Quickshell 0.3.0 offscreen with an IPC
harness; lab copy only: `enabled: true` and `type='qemu'`)

- Old behaviour reproduced: a VM with a checkpoint → `undefine --nvram`
  fails, VM stays.
- New `remove()` on that VM: gone, disk deleted, `nameTaken` false; a new
  VM with the same name created fine.
- Leftover `Orphan.qcow2` (with data) + create "Orphan": disk
  `Orphan-2.qcow2`, the leftover untouched.
- "Base" whose disk backs a linked clone volume: VM deleted, `Base.qcow2`
  kept, note "Kept a disk another VM uses: …".
- A failed define (no KVM) still deletes the volume it had just created.
- I18n 0 missing; shared files byte-identical.

### Not verified

- On the owner's machine. Their "Kali-2026.3_full" may still be defined:
  deleting it again with this version removes it (or says exactly why
  not).
- UEFI + TPM VMs in the container (no firmware descriptors / swtpm set
  up); `--nvram --tpm` are standard virsh options on libvirt 12.

## Session: AirDrop removed — nothing of it left, no port open to the outside

### Why

The owner asked to remove AirDrop entirely ("que no quedi ni rastre") and
to have the firewall closed to the outside; the VMs' exceptions stay. With
an Intel card AirDrop only worked in exclusive mode (Wi-Fi off while
visible), and TCP 8771 on `awdl0` was the only port Vexyon opened.

### What changed

- **Shell (both repos, byte-identical).** Deleted `bin/vexyon-airdrop`,
  `bin/vexyon-omdrop-compat`, `modules/AirDropPanel.qml`,
  `services/AirDrop.qml`. Out of Settings (menu, title, page), the bar
  (WidgetView, WidgetRegistry catalog, default layout, `barSection`),
  Panels, `shell.qml`, Modules (catalog entry, `airdropOn`, the bar-button
  seed), Icons (`airdrop`, `users`, `send`), the `shell.json` seed. 66
  translations used only by AirDrop removed (each checked absent from every
  other file). Comments that named AirDrop or omdrop (file chooser,
  notification center) reworded. `tools/update-airdrop-pins` deleted.
- **One-time cleanup in the shell** (`Modules._removeAirdrop`, flag
  `state.airdropRemoved`, already true in the seed): removes `airdrop`
  widgets from `bar.widgets` (also inside groups), the `airdrop` section and
  `state.airdropWidget`, and, through one detached `bash`, what omdrop set
  up in the home folder: disables `airdrop-receiver.service` (user), removes
  `~/.config/airdrop`, `~/.config/omdrop`, the unit and its drop-ins,
  `~/.omdrop` (the AirDrop identity), the `~/.local/bin/omdrop` link (only if
  it points at an omdrop), `netmojo.omdrop-links.desktop`, the
  `netmojo.omdrop-webloc.xml` MIME type and its `mimeapps.list` entries
  (other associations on the same line kept), `~/.cache/omdrop` and the
  Arch build checkouts. Received files are kept.
- **Arch `install.sh`.** No AirDrop packages (`git base-devel hostapd
  libheif python-libarchive-c keyutils` no longer requested; already
  installed ones are left: other software may use them). The AirDrop section
  is now a removal, run only when something is left: stops a radio still
  up, `pacman -Rns omdrop-owl` only if this installer built it (commit
  marker), removes the plugin, `/usr/local/bin/omdrop` (only our link), the
  compat helper, `/etc/omdrop`, the ufw rule or the firewalld rich rule
  (TCP 8771, link-local). `deploy_trees` deletes the old AirDrop files from
  `~/.config/vexyon` and their `~/.local/bin` links (`cp -r` never deletes).
  Header and summary lines updated.
- **NixOS.** `flake.nix` loses the `omdrop-owl` input and the `omdrop`
  package; `nix/omdrop.nix` deleted; `nix/module.nix` takes `{ self }`, no
  longer imports omdrop-owl's module, installs omdrop or sets
  `services.omdrop-owl.enable`. The setuid pkexec wrapper stays (Settings →
  Modules uses it). `modules-gating` now asserts nothing of AirDrop is left
  (no command, polkit action, NetworkManager `awdl` rule, port 8771 in the
  firewall script).
- READMEs (both: features, installer/module lists, module table, NixOS
  options and notes), AGENTS.md (module list, `Modules.*On`), CHANGELOG
  (AirDrop's Unreleased entries out — it was never in a release — and one
  Removed entry).

### Verified

- NixOS package built from the flake with only `nixpkgs` as input (26.05
  channel 15079.0dc498bfe49b; GitHub's API is closed to this session, so the
  input was overridden with the channel tarball): no AirDrop file in it.
- Full NixOS evaluation with the module and the firewall on:
  `allowedTCPPorts = []`, `allowedUDPPorts = []`, no per-interface ports,
  NetworkManager `unmanaged = []`, no omdrop/owl package; `toplevel`
  evaluates.
- `install.sh`: `bash -n`; shellcheck (warning level) only the existing
  SC2154 note, as before. The removal ran in this container against the
  files and ufw rule the old installer left (fake `pacman`/`ufw`): package
  removed, rule deleted, files and link gone, `/usr/local/lib/vexyon/plugins`
  removed; a second check finds nothing, so the step is skipped.
- Lab (headless sway, Quickshell 0.3.0 from nixpkgs, this tree's QML) with a
  `shell.json` and home folder as AirDrop left them: the shell loads with no
  QML errors; the cleanup removed every omdrop path, kept
  `Descargas/IMG_0001.HEIC`, another `~/.local/bin` link and another
  `.desktop`; `mimeapps.list` lost only omdrop's entries; `shell.json` lost
  the two `airdrop` widgets (one inside a group), the `airdrop` section and
  `state.airdropWidget`, and got `state.airdropRemoved`. (The first run
  showed the `sed` failing on `[^[=]`, an equivalence class; fixed to
  `[^=[]` and run again.) Settings shows no AirDrop section.
- I18n checker: 0 missing; shared files byte-identical except the allowed
  platform files.
- `modules-gating` (NixOS VM, no KVM): passed, 490 s, with the new checks
  that no omdrop command, polkit action, NetworkManager `awdl` rule or
  port 8771 is left. A first run died on the fourth boot inside QEMU
  (`iotlb_to_section` assertion while the kernel probed PCI, an emulator
  fault under TCG); the AirDrop checks and three boots had passed. Re-run
  once: passed.

### Not verified

- On the owner's machines: neither `install.sh` on Arch nor the rebuild on
  NixOS ran there. `systemctl --user disable` of the receiver could not run
  in the lab (no user manager); only the files were checked.
- A radio still visible at the moment of updating on NixOS: the rebuild
  removes omdrop-owl but does not stop a running helper; it goes at the next
  reboot.

## Session (VM manager, phase 4, first part): snapshot tree, linked clones, disk tools, USB filters, recording, the limits said in Settings

### Why

Phase 4 of the owner's VM-manager request: snapshot tree, linked clones,
VM groups, serial ports, recording, USB passthrough with filters, disk
management (resize, convert qcow2/raw/vdi, compact), and saying in Settings
what cannot be done (seamless mode with SPICE). This commit is the first
part; groups, serial ports and USB hot-plug auto-redirection are left for
the next one (see "Not done yet").

### What changed (`services/Vm.qml`, `modules/VmManager.qml`, `modules/Settings.qml`, `bin/vexyon-vm-xml`, `services/I18n.qml`, shared)

- **Snapshot tree**: `snapshot-list --parent --topological` (+
  `snapshot-current --name`), depth computed in one pass; children
  indented under their parent, the current one outlined and marked "Current
  state comes from here".
- **Linked clone** (General → Linked clone): the VM's disk is frozen as a
  base and two qcow2 difference disks are created on it with
  `vol-create-as --backing-vol` (one for the clone, one the original
  switches to with the new `vexyon-vm-xml disk-repath`), then the clone is
  defined (`clone`: new UUID, MAC, UEFI vars). Writing to a base would
  corrupt its clones, which is why the original gets its own difference
  disk too. Refused, with the reason, when the VM is on, has more than one
  disk, has snapshots (they live inside the base) or its disk is outside
  /var/lib/libvirt/images. Every failure step removes what it created.
- **Disk tools** (Storage, a fold per disk in Vexyon's pool), all through
  libvirt (the images are root:root; no `qemu-img` from the shell):
  - Enlarge: `blockresize` running, `vol-resize` off; never shrinks (no
    `--shrink`); refused with snapshots (qcow2 cannot resize then). The
    dialog says how to grow the partition inside Windows/Linux.
  - Compact / Convert qcow2 ↔ raw: `vol-create-from` (a new copy; compacting
    drops unused clusters, a linked clone's disk becomes independent), the
    VM switched to it, and only then the old file deleted — and not at all
    if another VM uses it or any volume has it as its BASE (checked in the
    backing chains: `domblklist` does not show bases). VM off, no
    snapshots (a copy does not carry internal snapshots).
  - Export a copy as VDI, VMDK, qcow2 or raw: `vol-create-from` into a
    temporary volume, `vol-download --sparse` into the user's file (never
    over an existing one), the temporary volume deleted. The VM does not
    change.
- **USB filters**: `usb-add` now writes `<source startupPolicy='optional'>`:
  matched by vendor and product on any port, taken at each start if
  present, and the VM starts without it if not. The Ports and USB section
  says so, and that a device plugged in while running must be attached
  again (no watcher daemon).
- **Record the VM window**: a button (only with the recorder module on and
  virt-viewer present) that opens the shell's screen recorder picker,
  whose Window step records the VM's window. No new recording code.
- **Settings → Virtualization → What VMs cannot do here**: seamless mode
  (SPICE has none), Ctrl+C/Ctrl+V of files, virtio-gpu 3D in Windows,
  single-GPU passthrough, Wi-Fi bridging and host → own bridged VM, USB
  hot-plug auto-attach.
- **Bug fixed** (from the UI step): with the Snapshots tab open, picking
  another VM loaded only its snapshots, so the summary card lost OS, disk
  and network. The detail is always loaded now.
- I18n: 35 new Spanish strings.

### Verified (lab: real libvirtd 12.2 + QEMU 10.2.4 TCG, headless sway + Quickshell 0.3.2, throwaway `vxt-*` VMs)

- Tree: s1 → s2, revert to s1 → s3: s1 at the root, s2 and s3 indented,
  s3 marked current; the summary card full on that tab after the fix.
- Linked clone from the UI: refused on a VM with snapshots (message,
  nothing created); on the Windows 11 test VM → two difference disks over
  `vxt-win.qcow2`, original switched to its own, clone with a new UUID,
  MAC and UEFI vars; BOTH started at the same time (CPU model switched to
  qemu64 by hand for TCG — lab only).
- Compact from the UI on that VM's difference disk → a standalone file (no
  backing), the VM on it, the old difference disk deleted, the base kept
  (the clone still uses it). The "used elsewhere" check, run on its own:
  base → in use (backing of the clone), each VM's disk → in use for anyone
  else and free only for its owner.
- Export VDI from the UI → `qemu-img info`: vdi, 20 GiB virtual, sparse;
  no temporary volume left. Enlarge 20 → 30 GiB from the UI → 30 GiB.
  Convert to raw from the UI → `<driver type='raw'>` on a new `.raw`, old
  qcow2 deleted, the VM starts.
- `startupPolicy='optional'` accepted by libvirt 12.2.
- Spanish strings checked (0 missing); shared files byte-identical; no
  QML warnings from the VM manager.

### Not verified

- A USB filter's VM actually starting without its device: this container
  has no `/sys/bus/usb`, so libvirt cannot even enumerate USB here.
- "Record the VM window": the recorder's Window step needs Hyprland (the
  lab runs sway); the button only opens that picker.
- Real guests: growing the partition inside Windows/Linux after Enlarge,
  and performance of raw vs qcow2.

### Not done yet (next part of phase 4, in this order)

1. VM groups in the list (VirtualBox-style), stored per VM.
2. Serial ports: list/add (pty, TCP, log file) beyond the text console.
3. USB hot-plug filters through the display window
   (`remote-viewer --spice-usbredir-auto-redirect-filter`), no daemon.
4. From phase 2: unattended installation (Windows `autounattend.xml`,
   cloud-init) — needs real ISOs and KVM to test.

## Session (VM manager, phase 3): graphics — virgl/Venus settings, VRAM, GPU passthrough, Windows 3D said as it is

### Why

The owner asked for: Linux 3D with virtio-gpu (virgl, and Venus if
possible, with configurable hostmem/blob); keep QXL/VGA for Windows with
adjustable VRAM; investigate the Windows 3D driver (viogpu3d/Triton) and
offer it only if it can be integrated, off by default and with a warning;
VFIO passthrough with IOMMU and GPU-count detection, never offered with a
single GPU; VRAM where the model allows it and a clear statement where it
does not.

### What changed (`bin/vexyon-vm-xml`, `services/Vm.qml`, `modules/VmManager.qml`, `services/I18n.qml`, shared)

- **3D settings per VM**, stored in the VM's metadata
  (`<vexyon:vm gl="virgl|venus" hostmem="MiB" blob="on|off"/>`, new
  `vexyon-vm-xml gl3d`) because the 3D start stays transient: `gpu3d` reads
  them and builds the one-off domain with `<model type='virtio'
  blob='on'>` (libvirt 12.2 has the attribute) + shared memfd memory, and
  `hostmem`/`venus` as properties of QEMU's `video0` device through
  `<qemu:override>` (libvirt 12.2 has no attribute for them). Venus forces
  blob and a 4 GiB window. UI: Display → 3D acceleration (OpenGL (virgl) /
  OpenGL + Vulkan (Venus), advanced: blob toggle, host memory window none /
  1 / 2 / 4 / 8 GiB), with the experimental warning for Venus and a note
  when the computer has no dedicated GPU (the 3D start is not offered then,
  as before).
- **Windows 3D: not offered, and said.** viogpu3d is still an open,
  unmerged pull request in virtio-win (#943); it needs a patched
  virglrenderer on the host (the author's `viogpu_win` branch, loaded with
  `LD_LIBRARY_PATH`), a Mesa built inside the guest and a test-signed
  driver, and the thread reports black screens, crashes and a BSOD; Triton
  is a fork of it. None of that can ship "out of the box" without replacing
  a system library, so the Display section says so and points to
  passthrough. The virtio-win 0.1.285 ISO only has `viogpudo` (2D).
- **VRAM** (`vexyon-vm-xml vram`): QXL 16 / 32 / 64 MiB of framebuffer
  (`vgamem`; `ram` = twice that, at least 64 MiB; `vram` ≥ 64 MiB) with the
  resolutions each allows; VGA, VMware SVGA and Bochs 16–256 MiB (`vram`).
  virtio-gpu: "no fixed video memory, it draws in the guest's RAM". New
  display choices in a fold: VMware SVGA and Bochs. `info` reports
  `vgamem`.
- **GPU passthrough (VFIO)**: on opening Display, one read of
  `/sys/bus/pci/devices` (no polling): each GPU's address, vendor, driver,
  `boot_vga`, render nodes, IOMMU group, the functions of its own slot in
  that group, and any other non-bridge device in the group. Offered only
  when there are 2+ GPUs, the IOMMU is on, the GPU is not the firmware's
  boot GPU nor the session's GPU (`dgpu.state` main), and its group holds
  nothing else; otherwise the reason is shown. "Pass to this VM" (asks
  first, with what it means) adds every function of the slot as
  `<hostdev type='pci' managed='yes'>` (`pci-add`; `pci-del` removes).
  **Pre-start check**: for a VM with PCI hostdevs, if a process of this
  session holds the GPU's card/render node (or `/dev/nvidia*` when it is the
  only NVIDIA GPU), the start is refused naming the programs — with the
  NVIDIA driver an unbind of a GPU in use hangs. libvirt/QEMU VFIO errors
  get a readable hint.
- Start errors mentioning Venus get a hint to go back to OpenGL.
- I18n: 30 new Spanish strings.

### Verified (lab: real libvirtd 12.2 + QEMU 10.2.4 TCG, headless sway + Quickshell 0.3.2, throwaway VMs)

- `gl3d venus` → `gpu3d /dev/dri/renderD128` → `virsh domxml-to-native`:
  QEMU gets `virtio-vga-gl` with `"blob":true,"hostmem":4294967296,
  "venus":true`, `memory-backend-memfd … "share":true` and
  `egl-headless,rendernode=…`. This QEMU lists `blob`, `hostmem`, `venus` for
  `virtio-vga-gl`. nixpkgs' virglrenderer 1.3.0 is built with
  `-Dvenus=true`.
- VRAM: a throwaway VM defined AND started with qxl 16 and 64 MiB, vga
  256 MiB, vmvga 32 MiB, bochs 64 MiB; virtio refused with the message.
  From the UI: QXL 64 MiB on the Windows 11 VM → `ram='131072'
  vram='65536' vgamem='65536'`.
- Passthrough with a fake sysfs tree (`VEXYON_PCI_SYS`, iGPU + NVIDIA with
  HDMI audio and a PCIe bridge in its group + AMD sharing its group with an
  NVMe): iGPU "display, not offered", NVIDIA offered, AMD refused naming
  the NVMe; "Pass to this VM" → two hostdevs (functions .0 and .1); Remove
  → none. The pre-start guard (same script, fake tree): with a process
  holding the GPU's render node the start is refused naming it; with the
  process gone it goes ahead.
- Venus from the UI → metadata `gl="venus" hostmem="4096" blob="on"`, blob
  forced on and "no window" greyed out. Windows VM → the Windows 3D note.
- Spanish strings checked (0 missing); shared files byte-identical;
  `nix build .#vexyon-shell` OK. The NixOS module did not change in this
  phase (no new package: QEMU's virglrenderer already has Venus on NixOS).

### Not verified

- Any real 3D: no GPU in this lab (no render node). virgl/Venus rendering,
  blob and hostmem with a real guest, and Venus with the NVIDIA driver, need
  the owner's tower or laptop.
- Real VFIO passthrough (detach, guest driver, reattach) and the IOMMU
  groups of the owner's machines; the guard only sees this user's
  processes (a root service holding the GPU is reported by libvirt's own
  error).
- Whether Arch's virglrenderer is built with Venus (Arch's servers were not
  reachable from here); if not, a Venus start fails with the hint to go
  back to OpenGL.

## Session (VM manager, phase 2): guest tools without manual steps; clipboard and files said as they are

### Why

The owner wants VirtualBox-style "Guest Additions" with no manual steps:
the virtio-win drivers and SPICE tools for Windows, spice-vdagent and
qemu-guest-agent for Linux, a shared clipboard with text and images, and an
honest answer for files (SPICE cannot copy files with Ctrl+C/Ctrl+V, so do
not hide it: offer dragging onto the window, virtiofs and WebDAV, and say
which is which). On Arch virtio-win is only in the AUR, so the installer has
to fetch it with a checksum.

### What changed

- **The guest tools disc ships with Vexyon** (the virtio-win ISO, 0.1.285-1,
  ~750 MB). Its `virtio-win-guest-tools.exe` bundles — read from the bundle
  manifest inside this ISO, not assumed — the virtio drivers, the QXL display
  driver (spice-driver 0.21.2), the SPICE guest agent 0.10.5 and qemu-ga
  110.0.2: one installer for everything Windows needs.
  - NixOS (`nix/module.nix`): new option `services.vexyon.vm.guestTools`
    (default `true`, only with libvirt on) puts `pkgs.virtio-win.src` — the
    official Fedora download with nixpkgs' hash — at
    `/run/current-system/sw/share/vexyon/virtio-win.iso`. Only the ISO, not
    the unpacked `virtio-win` package. It is substituted from
    cache.nixos.org (checked with `nix path-info --store
    https://cache.nixos.org`).
  - Arch (`install.sh`): downloads the same file from fedorapeople.org,
    checks the SHA-256 nixpkgs pins (`e14cf2b9…6331`), installs it as
    `/usr/local/share/vexyon/virtio-win.iso` (root, 0644; not
    `/usr/share/virtio-win`, which an AUR package would own). Skipped when
    the right file is already there; downloaded to `/var/tmp` (not the
    tmpfs `/tmp`); a failed download or checksum installs nothing and the VM
    manager says the disc is missing and to re-run the installer.
  - The VM manager also finds `/usr/share/virtio-win/virtio-win.iso` (AUR
    and other distributions' packages).
- **New VMs** get, besides the SPICE agent channel they already had, the
  QEMU guest agent channel (`org.qemu.guest_agent.0`: IP addresses of
  bridged/Private NAT VMs through `domifaddr --source agent`, clean
  shutdown) and the SPICE WebDAV channel (`org.spice-space.webdav.0`).
  Windows VMs are born with the guest tools disc in a second SATA CD drive.
- **Display → Guest tools**: what to run in Windows, an "Insert the guest
  tools disc" button (fills an empty CD drive, otherwise adds a SATA one;
  greyed out with "already in this VM's CD drive" when it is), a warning
  when the disc is missing on the host, and the two Linux packages with the
  command for Debian/Ubuntu, Arch and Fedora. Advanced: switches for the
  SPICE agent channel, the QEMU guest agent channel and file dropping
  (`<filetransfer enable>`), so VMs made elsewhere can get them.
- **Clipboard** says "text and images" (what the SPICE agent carries).
- **Shared folders → Files between this computer and the VM**: a warning
  that Ctrl+C/Ctrl+V of files is impossible with SPICE (a SPICE limit, not a
  switch), then what does work: dragging files onto the display window,
  virtiofs shared folders (Linux; Windows needs WinFsp and virtio-win's
  viofs service), and sharing a folder from the display window over WebDAV
  (switch for the channel + where to click + spice-webdavd inside).
- `bin/vexyon-vm-xml`: `guest-agent`, `webdav`, `filetransfer` commands;
  `info` reports file transfer.
- **Bug fixed** (pre-existing): when libvirt refused a new VM's XML (e.g. no
  UEFI firmware), the disk volume created a moment before stayed, and
  retrying with the same name failed with "storage volume already exists".
  Now that volume is deleted — only that one: `vol-create-as` fails on an
  existing volume, so the delete is never reached for a disk that was there
  before.
- I18n: 18 Spanish strings added or reworded; the ones they replace removed.

### Not done in this phase (and why)

- **Unattended installation** (Windows `autounattend.xml`, Linux
  cloud-init). Viable — `virt-install --unattended` / a generated answer
  disc — but not implemented: it needs a user name and password in the
  wizard, per-OS answer files and a test with real Windows and Linux ISOs on
  KVM, none of which this lab has (no KVM, no Windows ISO). Left for a
  later step rather than shipped untested.

### Verified (lab: headless sway, Quickshell 0.3.2, real libvirtd 12.2, throwaway VMs)

- Wizard → "vxt-win", Windows 11: defined with `<metadata … os="win11">`,
  `firmware='efi'` (the secure EDK2 build, SMM on), TPM 2.0 CRB emulator,
  SATA system disk `sda`, the guest tools ISO as a SATA CD-ROM `sdc`, an
  e1000e card, QXL, and the three channels (SPICE agent, QEMU guest agent,
  WebDAV). (Lab-only: `type='qemu'`, EDK2 descriptors and swtpm linked by
  hand; the warnings the wizard showed before that — no swtpm, no UEFI —
  were correct.)
- The volume clean-up: with no UEFI firmware the define failed and no
  `vxt-win.qcow2` was left; the next attempt went through.
- "Insert the guest tools disc" on a running VM: saved to the definition
  (libvirt cannot hot-add a SATA drive; the note says it applies at the next
  start), the ISO in a SATA CD drive; then the button greyed out with the
  "already in" note.
- `install.sh` download step with the real URL: right checksum installs,
  wrong checksum installs nothing. `bash -n`; `shellcheck` — only the
  pre-existing SC2154 at the `trap` line.
- `vexyon-vm-xml` py_compile; Spanish strings checked (0 missing); shared
  files byte-identical (only the allowed platform files differ).
- NixOS VM test `modules-gating` (driver built with these pins, run without
  KVM; its system now includes the guest tools ISO): passed, "test script
  finished in 492.35s", exit 0. Full NixOS evaluation of the test machine
  with `services.vexyon.enable` (the ISO derivation in its closure) and
  `nix build .#vexyon-shell`: OK. `nix-instantiate --parse nix/module.nix`:
  OK.

### Not verified

- Anything inside a real guest: running `virtio-win-guest-tools.exe` in
  Windows, the clipboard with images, dragging files onto the window, the
  WebDAV share, qemu-guest-agent IPs. Needs a real Windows/Linux VM on KVM
  (the owner's tower or laptop).
- The Arch installer end to end on an Arch/CachyOS machine (the download
  step was run on its own here).

## Session (VM manager, UI): reorganized like VirtualBox, with an expert mode — no capability removed

### Why

The owner: too much information at once. Wanted: the VM list on the left,
a clean summary on the right (state, OS, RAM, CPU, disk, network) with the
main buttons (start, pause, shut down, console); a simple creation wizard
with an "Advanced" button; per-VM settings in VirtualBox-like sections
(General, System, Display, Storage, Network, Ports/USB, Shared folders,
Snapshots), basics first and a fold "Advanced options"; the technical bits
(IP, MAC, adapter model, disk format/bus/cache, libvirt XML, QEMU command
line) in an expert mode, without leaving for a terminal. Before/after
screenshots from the lab.

### What changed (`modules/VmManager.qml`, `services/Vm.qml`, `bin/vexyon-vm-xml`, shared)

- **Summary card** at the top of a VM: name, state chip, and chips for OS
  (new: `<metadata><vexyon:vm os="…"/>` written at creation, libosinfo's id
  read for VMs made by virt-manager/virt-install; `vexyon-vm-xml info` emits
  `@@OS`), RAM, CPU, disk (sum of disk capacities), network (first adapter's
  mode + IP).
- **Main buttons**: Start/Resume, Pause, Shut down, Open display (or the text
  console without virt-viewer). A quieter second row: Start with 3D, Text
  console, Force off, Hard reset (still confirmed).
- **Sections**: General (old Overview), System, Display, Storage, Network,
  Ports and USB, Shared folders, Snapshots. The old "Devices" tab was split
  (Display + clipboard/auto-resize → Display; audio + USB → Ports and USB;
  shared folders → Shared folders; TPM → System's advanced fold). "Host
  networks" is a header button with "Back to the VM" (it is not per VM).
- **Folds**: new `Fold` component. System: CPU topology, firmware, boot order
  and TPM; Storage: controllers; Network: card model, MAC, IPs, other
  network/host bridge (phase 1). Closed by default, open in expert mode.
- **Expert mode** (header switch, `shell.json vm.expert`): every fold open,
  and General shows the saved libvirt XML in an editable box (Apply asks
  first; the shell refuses an XML whose `<name>` or `<uuid>` differs from the
  VM's — a `define` with another name would create a second VM; libvirt
  validates the rest and its error is shown) and the QEMU command line
  (`virsh domxml-to-native qemu-argv`, loaded separately with a 30 s limit
  because libvirt can take long preparing the domain's networks — the XML
  shows at once). Copy buttons. The XML travels base64-encoded by an own
  UTF-8 encoder: `Qt.btoa(string)` is deprecated in Qt 6 and its output is
  not the web's base64 (the first test got a corrupted XML).
- **Creation wizard**: name, OS, ISO, RAM, CPU, disk, network (NAT by
  default; Bridged; Private NAT; No network). "Advanced": firmware, TPM 2.0
  toggle (forced on for Windows 11), chipset Q35/i440FX, disk bus
  (automatic/virtio/SATA/virtio-SCSI/IDE), card model (automatic/
  virtio-net/e1000e/rtl8139), other libvirt networks. `domainXml` honours
  them (passt `<interface type='user'>` for Private NAT, `vexyon-lan` for
  Bridged, made at first start).
- **Bug fixed** (pre-existing): after creating a VM the window selected it
  without loading its detail, so the tabs showed the previously selected
  VM's hardware. Now `pick()`.
- `vexyon-lan` in Host networks says Vexyon makes it and remakes it.
- I18n: 30 new Spanish strings; 2 dead keys removed.

### Verified (lab: headless sway, Quickshell 0.3.2, real libvirtd 12.2 with throwaway VMs)

- Screenshots before (`/tmp/claude-0/shots/before/`: overview, system,
  network, host networks) and after (`…/after/`: summary, system with the
  fold open, display, storage, ports, shared folders, creation wizard,
  host networks, Spanish). No QML warnings.
- Wizard → a VM defined with the vexyon:vm metadata, i440FX, virtio disk and
  a passt adapter; then selected with its summary (OS Linux · 2 GiB ·
  2 vCPU · 20 GiB · NAT). (Lab-only patch: `type='qemu'`, no KVM here.)
- Expert: XML shown at once; Apply with a memory change → the domain's
  memory changed; Apply with another `<name>` → refused with the message,
  no second VM; the same check refuses another `<uuid>` (run in bash).
- Every section opened; expert switch persisted in shell.json.

### Not verified

- The narrow (< 760 px) layout of the new header and summary.
- Real Windows/Linux guests; disk format/bus/cache editing is not new in
  this step (the storage section kept what it had; more in phase 4).

## Session (VM manager, phase 1): networking — Bridged without setup, Private NAT with port forwarding, Docker and a closed firewall together

### Why

The owner wants the VM manager at VirtualBox/VMware level and ready out of
the box. Phase 1 = networking: VMs born in NAT, switchable to a bridged
mode with nothing to configure, port forwarding, Wi-Fi detected and said,
an expert view (IP, MAC, model, several cards), and everything working
TOGETHER with Docker, NetworkManager and a closed firewall — without the
user touching firewall, sysctl, networks or services, and without ever
cutting the host's own connection. (UI reorganization and phases 2–4 are
separate commits.)

### Design chosen, and why (measured, not assumed)

A lab with the real binaries (nixos-26.05: libvirtd 12.2.0, QEMU 10.2.4
TCG, dockerd 29.9.2, passt 2025_09_19, dnsmasq 2.93) in three network
namespaces: a "LAN" bridge with DHCP and a peer machine, and a "host" with
a wired NIC (veth) running libvirtd and dockerd. Throwaway busybox guests
(`vxt-*`), never the owner's VMs.

- **Bridged = macvtap**, a libvirt network `vexyon-lan`
  (`<forward mode='bridge'><interface dev='WIRED'/></forward>`), not a
  NetworkManager bridge br0 and not qemu-bridge-helper:
  - a br0 moves the host's IP onto a new device: a reconnect (DHCP again),
    firewall zones/rules bound to the old interface name stop matching, and
    with Docker's br_netfilter + FORWARD DROP the bridged frames go through
    iptables and are dropped — the exact known failure;
  - macvtap leaves the host's NIC and IP untouched (creating it never cuts
    the connection), and its frames never go through the host's forwarding
    path, so Docker's FORWARD DROP, br_netfilter and any host firewall do not
    see them;
  - cost: the host cannot talk to its own macvtap guests (the LAN and other
    VMs can). Said in the adapter card and in Settings.
  Measured: bridged VM gets DHCP from the LAN, LAN↔VM and VM↔VM PASS, host
  stays online, host→bridged VM FAIL (expected).
- **Private NAT + port forwarding = passt** (`<interface type='user'>
  <backend type='passt'/><portForward…>`), VirtualBox's NAT: user-mode, so no
  bridge, tap or kernel forwarding — immune to Docker and the firewall.
  Measured in qemu:///system: forwards from the host and from the LAN work,
  outbound works.
- **NAT (default) stays libvirt's `default` network** (virbr0): VMs see
  each other and the host reaches them by IP.
- **Docker coexistence for NAT** — reproduced: Docker started first (Arch
  order: it turns forwarding on and sets FORWARD DROP) + libvirt's nftables
  backend → NAT VM→LAN FAIL. With libvirt's iptables backend → PASS,
  also with a ufw-like INPUT DROP, and after Docker restarts later (its
  chains go back to the top: still PASS). libvirt's rules live in its own
  LIBVIRT_* chains; Docker's rules and order are untouched. An accept in an
  own nftables table cannot undo a drop in another table's base chain, so
  "our own table" cannot fix this case — libvirt's own backend can.
  Bridged and Private NAT need no rule at all.

### What changed

- `bin/vexyon-vm-xml` (shared): `nic-user` (adapter → passt, same MAC/model/
  slot), `pf-set` (replace forwards; validates ports, duplicates, address
  127.0.0.1/0.0.0.0/::1/::), `nic-mac` (unicast only, no duplicates);
  `nic-network`/`nic-bridge` drop passt parts; `info` emits backend +
  forwards.
- `services/Vm.qml` (shared): `vexyon-lan` managed by the shell —
  `_lanDetect` (wired NIC with carrier, default route first; physical =
  `/sys/class/net/X/device`, Wi-Fi = `wireless`/`phy80211`), `_lanEnsure`
  (define/autostart/start; re-point only if no VM uses it, else warn);
  `_netsUp` ensures it when a VM that uses it STARTS (first use, laptop on
  another card); `setNicMode` (nat/bridged/private/other network),
  `setPortForwards`, `setNicMac`, `addNicMode`; host NIC probe
  (`hostIfaces`, `lanIface`, `lanState` ok/wifi/nocable/none), read when the
  Network tab or the Settings page opens (no watcher); per-NIC IPs from
  `domifaddr` (lease, agent, arp) in the detail read.
- `modules/VmManager.qml` (shared): Network tab rebuilt — per adapter a mode
  selector (Bridged dimmed when unavailable, with the reason), the mode's
  meaning, the Wi-Fi/no-cable/no-card warning, port-forward editor (TCP/UDP,
  host/guest port, "only from this computer"), cable connect/disconnect,
  Remove, and a fold "Advanced options" (card model, MAC with Random/Apply,
  IPs, type/source/backend, other network or host bridge). New `Fold`
  component and `expert` flag (shell.json `vm.expert`) used by the coming UI
  reorganization; `Segmented` options can be shown disabled. The bridge
  recipes ("create one with networking.bridges / nmcli") are removed.
- `modules/Settings.qml` (shared): Virtualization → VM networking says the
  bridged-mode state of this computer and what each mode is; the
  hand-written-firewall case now offers Private NAT as the no-rule way out.
- I18n: 47 new Spanish strings, 10 obsolete keys removed.
- `install.sh` (Arch): `passt`; `iptables` only if no `iptables` command
  (replaces the old `nftables` fallback); libvirt's iptables backend ALWAYS
  when no `firewall_backend` is set (before: only if Docker/ufw were already
  installed). NixOS: nothing — the module already adds the `virbr*`
  firewall exceptions, its libvirtd backend defaults to iptables, and
  nixpkgs' libvirtd wrapper already has passt on its PATH (read from the
  wrapper).
- READMEs (both), CHANGELOG.

### Verified

- Final matrix, all at once in the lab: Docker active (FORWARD DROP,
  br-nf-call-iptables=1, docker0 172.17.0.1/16) + INPUT DROP (closed
  firewall) + libvirt iptables backend + three VMs STARTED FROM THE UI:
  NAT VM DHCP, NAT VM→LAN, host→NAT VM, bridged VM DHCP from the LAN,
  bridged VM→LAN, LAN→bridged VM, host:18081→private-NAT VM:80,
  private-NAT VM→LAN, host→LAN: all PASS. LAN→host:18081 blocked by the
  closed firewall (expected). Docker: 15 DOCKER rule lines and FORWARD DROP
  unchanged.
- Through the real UI (headless sway, Quickshell 0.3.2, this tree's QML,
  real libvirtd): NAT→Private NAT on a running VM (saved, "applies after
  restart"), adding a forward rule, restart → forward works; Private
  NAT→Bridged with `vexyon-lan` absent → created on `enp1s0`; starting a
  bridged VM with `vexyon-lan` absent → created at start, LAN IP; MAC
  Random+Apply on a stopped VM; Wi-Fi-only host (lab patch marking the NIC
  as Wi-Fi) → Bridged dimmed + the Wi-Fi sentence. No QML warnings.
- `vexyon-vm-xml` commands on real domain XML, including refusals
  (duplicate host port, multicast MAC). `py_compile`; `bash -n install.sh`;
  shellcheck: the same single pre-existing warning as before. I18n checker 0
  missing; shared files byte-identical except the allowed platform files.

### Not verified

- A real bridge on a physical wired NIC, a real router's DHCP, a real
  Wi-Fi card (the lab NIC is a veth; Wi-Fi was simulated by a lab-only
  patch; physical = `/sys/.../device` was not exercised with real hardware).
- Arch itself: the installer changes were not run on Arch (no Arch here).
  `passt` and `iptables` are Arch package names from memory of the official
  repositories, not checked against a mirror in this session.
- IPv6, a KVM guest, Windows guests, NetworkManager reacting to macvtap
  devices (it ignores externally created links by default), and the
  owner's tower and laptop.
- The NixOS VM test was not re-run for this phase: nothing in the module or
  in any unit changed.

## Session (block 3): AirDrop — newest compatible upstream releases, and a way to keep them current

### Why

The owner wants AirDrop always on the newest upstream versions, without
breaking NixOS reproducibility, and a mechanism to keep the pins current.

### What upstream did, and the compromise chosen

- omdrop (netmojo-systems/omdrop-plugin): 0.16.4 → **0.18.12** (newest
  release). 0.18 adds an optional Rust "omdrop-core"; without it (Vexyon
  installs none) the bash + Python implementation runs as before. It needs
  a radio helper contract ≥ 0.7.0; omdrop-owl 0.3.0 reports 0.8.1.
- omdrop-owl (t4t5/omdrop-owl): 1183205 (v0.2.0+9) → **v0.3.0**, the newest
  release of its line (6 commits: hostapd log, iwlwifi channel 6, radiotap
  flags patch). From **v0.4.0 it is "Owly"**: a Rust rewrite with a system
  daemon (`owlyd`, D-Bus activated), NixOS option `services.owly` instead of
  `services.omdrop-owl`, renamed interfaces (owlymon0…), new polkit/D-Bus
  names. That is a migration of Vexyon's AirDrop integration (module, gating
  rules, vexyon-airdrop, install.sh, the "no service" classification), not
  a pin bump, and it cannot be tested here without AWDL hardware. So the
  pin stops at v0.3.0 and the update script says when Owly releases exist.
- Compromise: pins stay pins (commit + hash) so a given Vexyon commit always
  builds the same thing (NixOS without flake.lock; Arch checks out commits
  that git verifies); "always newest" comes from `tools/update-airdrop-pins`
  (one per repository): it finds the newest compatible release, checks that
  every anchor Vexyon patches still exists, rewrites the pins (NixOS: also
  computes fetchFromGitHub's hash from `git archive`), and on NixOS builds
  `omdrop` and evaluates the VM test. A maintainer runs it, reads it and
  commits; users get it with `nix flake update vexyon` / re-running the
  installer. Nothing updates itself on a user's machine (that would break
  reproducibility and could pull an untested Owly).

### What changed

- NixOS: `flake.nix` omdrop-owl input → 8213aee (v0.3.0);
  `nix/omdrop.nix` → 0.18.12, rev ee475b2, new hash. 0.18 dropped the
  `[[ -e /usr/lib/libkeyutils.so.1 ]]` line the package patched (the
  build would have failed) and checks the receiver's libraries with
  `${OMDROP_RECEIVER_PYTHON:-/usr/bin/python3}`: the PATH block now exports
  `OMDROP_RECEIVER_PYTHON` (the packaged Python) and the
  `ctypes.CDLL("libkeyutils.so.1")` in bin/omdrop gets the store path.
- Arch: `install.sh` OWL_COMMIT/OMDROP_COMMIT, the step's version text, and
  `python-libarchive-c keyutils` in MOD_PKGS — omdrop's own RECEIVER_PKGS,
  which before were only offered by omdrop's "install" button (against the
  out-of-the-box policy).
- `tools/update-airdrop-pins` in both repositories (platform-specific,
  outside config/ and share/). READMEs, CHANGELOG.

### Verified

- `git archive` + `nix hash path` reproduces the hash already pinned for
  0.16.4 (control), then gives 0.18.12's. `nix build .#omdrop` (nixos-26.05)
  OK; `omdrop version` → "omdrop 0.18.12"; the receiver's library check
  (`from libarchive import stream_reader; ctypes.CDLL(<store libkeyutils>)`)
  passes with the packaged Python.
- NixOS update script run end to end from the OLD pins in a scratch
  worktree: same omdrop.nix as the manual update, owl input moved, build and
  evaluation OK. Arch script run from the old pins: same three lines as the
  manual edit. `--check` on the new pins: "Up to date." and the Owly note.
  shellcheck clean on both scripts; `bash -n install.sh`.
- install.sh's sed patch applied to 0.18.12's bin/omdrop: the PATH line is
  inserted and `bash -n` passes.
- omdrop-owl 0.3.0's sources (omdrop-awdl 534f91a, OWL 832d70f with
  submodules) fetched with git because this sandbox gets 403 from GitHub
  archive downloads; their NAR hashes equal the ones upstream pins.
- NixOS VM test `modules-gating` (driver built with these pins, run without
  KVM): passed, "test script finished in 506.74s", exit 0. Its AirDrop part:
  `omdrop awdl-discoverable send-to-peer vexyon-airdrop` installed, the
  omdrop-owl polkit action present, the radio probe says `{"backend":
  "owl", "version": "0.3.0", "contract": "0.8.1", …}` (no Wi-Fi in the
  VM), `vexyon-airdrop info` → `"installed":true,"version":"0.18.12"` with
  only the hardware item missing (no "library" item: the receiver check
  passed), and no owl / airdrop-serve.py process running.

### Not verified

- AirDrop itself with an iPhone (no AWDL-capable card here).
- Building omdrop-owl 0.3.0 with makepkg on Arch, and the Arch install of
  omdrop 0.18.12 (no Arch machine here).
- Owly (≥ 0.4.0): not integrated, on purpose.

## Session (block 6): theme switcher lag on held keys; bar widgets that did not work

### Why

The owner: in the theme manager opened with Super+Alt+(key) — it is
Super+Alt+T (`vexyon-keybinds.lua`: `quickshell:themeswitcher` →
`ThemeQuickPanel`) — holding a key lags and responds badly. And some bar
widgets do not work: review them all.

### Theme switcher: causes and fix

- Measured in the lab (the key handler driven at 33 ms, a typical key
  repeat, pointer resting on the list): with the old code the list's
  `contentY` advanced ~26 px per step against 52 px rows (ListView's
  default follow animation for `currentIndex`), so after 18 steps the
  selection was far below the visible area and the view kept animating after
  the "key" stopped. Rows also had a 100 ms ColorAnimation, longer than the
  repeat interval. With the fix: `contentY` = row × 52 at every step, the
  list ends on the last theme.
- Also fixed by reading the code (not reproducible here: sway gives no
  keyboard focus to that layer surface, and Qt sends no hover for content
  scrolled under a still pointer in this lab): `onEntered` on every row set
  the selection to the row passing under the pointer — under Hyprland that
  fights the keyboard. Hover now selects only when the pointer really moved.
- `modules/ThemeQuickPanel.qml`: `select()`, `positionViewAtIndex(…,
  Contain)` on every change (`highlightFollowsCurrentItem: false`), no colour
  animation, held ↑/↓ stop at the ends (single presses still wrap),
  Home/End.

### Widgets: all 37 catalog types reviewed

Read every type's component and click action in `WidgetView.qml` and the
service behind it. Broken and fixed:

- **sysupdate** — on NixOS ran `sudo pacman -Syu` and polled `checkupdates`
  (absent): now `/etc/NIXOS` (one FileView read) switches it to `nix flake
  update` + `nixos-rebuild switch --flake /etc/nixos` when
  `/etc/nixos/flake.nix` exists, else `nixos-rebuild switch --upgrade`, and
  says when there is no configuration in /etc/nixos; no counter and no
  30-minute timer on NixOS.
- **gputemp** — read only amdgpu/i915 hwmon; the NVIDIA proprietary driver
  has none, so on an NVIDIA-only desktop (the owner's tower) it was always
  hidden. Now, with no integrated sensor, `nvidia-smi` every 10 s while
  shown, ONLY if the card's `power/runtime_status` is `active` (or absent):
  a suspended dGPU on a hybrid laptop is never woken. Scan once per 0→1
  watcher (it ran once per temperature widget).
- **vpn** — "quick connect" opened Quick Settings (no VPN there). Click now
  runs `nmcli connection down|up id <name>` (active one, else the first
  NetworkManager VPN/WireGuard), errors via `notify-send`; names with ":"
  handled.
- **notes** — `${EDITOR:-nano}`; Arch's installer does not install nano, so
  the terminal opened and closed. Now `$EDITOR`, else nano, micro, nvim,
  vim, vi, else `xdg-open`; the file is created if missing.
- **colorpicker** — copied silently; now a notification with the colour.

Reviewed and left as they are (no defect found in the code): applauncher,
workspaces, clock, focusedwindow, volume, brightness, battery, network,
bluetooth, microphone, power, controlcenter, weather, notifications,
idleinhibitor, media, clipboard, cpu, memory, disk, cputemp, netspeed,
systemtray, privacy, capslock, keyboardlayout (`switchxkblayout current
next` checked in Hyprland 0.57's Commands.cpp), appsdock, vm, recorder,
airdrop, spacer, separator.

### Verified

- Lab (headless sway, Quickshell 0.3.2, Mesa llvmpipe, this tree's QML;
  fake `nvidia-smi`, `nmcli`, `ghostty`, `hyprpicker`, `notify-send` that
  log their arguments; a fake NVIDIA PCI directory):
  - gputemp: card active → `nvidia-smi --query-gpu=temperature.gpu …`,
    pill "54°"; `runtime_status` = suspended → no nvidia-smi call in 12 s
    and the pill hidden.
  - sysupdate: Arch → `ghostty -e bash -c 'sudo pacman -Syu; …'`; with a
    temporary `/etc/NIXOS` (removed afterwards) → the NixOS script;
    `bash -n` and shellcheck of that script clean.
  - notes → `ghostty -e nano ~/notes.md` (file created); colorpicker →
    `notify-send -a Vexyon "Color copied" "#a1b2c3"`.
  - vpn: click → `nmcli connection up id My:Office VPN` (escaped name),
    again → `down`.
  - Theme switcher A/B as above. No QML warnings from the changed files.
- I18n checker 0 missing; byte-identity OK.

### Not verified

- Holding a key in the theme switcher on real Hyprland (the lab could not
  give that layer surface keyboard focus; the cause was measured by
  driving the same handler).
- nvidia-smi on the owner's RTX 5080; a real NetworkManager VPN (secrets
  agent prompts); a real NixOS update from the widget.
- Widgets that depend on hardware/services absent here (battery,
  brightness, bluetooth, media players, tray apps, weather network).

## Session (block 5): file manager — bookmarks, Places by real folder name, lost operations

### Why

The owner: bookmarks could sometimes be added by dragging, now never (not
by dragging, not with right-click); with the shell in English, "Downloads"
in Places opened `~/Descargas`. New rule from the owner: Places shows and
opens the standard folders by their REAL name on disk, in the shell's
language; changing the language renames/moves nothing — the other
language's entries just disappear until such a folder exists.

### Root causes

- `vexyon-fm-helper`: commit 7aef209 changed `user_dirs()` from returning
  `(dirs, created)` to `dirs`, but `bm_add()` and `bm_move()` still did
  `dirs, _ = user_dirs()`. With 9 XDG entries → ValueError; with 2 → the
  keys, then `AttributeError: 'str' object has no attribute 'values'`
  (reproduced). The helper printed no JSON, `Places.add` called back with
  nothing added and nothing rejected, and the window said nothing. That is
  the whole "now never": both the menu and the drop go through `bm-add`.
  ("Sometimes it worked" = before 7aef209, or a `user-dirs.dirs` that
  happened to unpack.)
- Drag to the sidebar: with bookmarks present only the outer 25 % of each
  row and ±2 px below the list meant "add"; just below the last bookmark
  nothing happened, and the middle of a row moved the folder INTO it.
- Places took paths from `user-dirs.dirs` and labelled them by role
  (`Places.builtin` from the previous session): the owner's file said
  `XDG_DOWNLOAD_DIR="$HOME/Descargas"` while the folder they use is
  `~/Downloads`, so the row said "Downloads" and opened Descargas.
- `runOp()` and the directory `lister` were one Process each; a second
  start while running was dropped (an operation lost; a listing of the
  previous folder applied under the new path).

### Conflict with the previous entry and how it is resolved

The previous session made Places label user folders BY ROLE in the shell's
language while keeping the configured paths. The owner's new rule replaces
that: the label is the folder's real name and the folder is found by that
name, not by `user-dirs.dirs`. Kept from before: `user-dirs-init` still
creates the folders ONCE in the language picked at first start, and never
renames anything; `user-dirs.dirs` still gives folders their default
emblem (`Places.byPath`) and stays untouched on disk.

### What changed

- `bin/vexyon-fm-helper` (shared): `--lang en|es` before any command;
  `std_dirs()` lists, in Nautilus' order, the folders of that language that
  exist as directories in `$HOME` (NFC-normalised names, Spanish also
  accepts "Videos"); `places` returns them as `std`; `builtin_paths()` is
  home + those (so `~/Descargas` can be a bookmark in an English shell);
  the tuple unpacking in `bm_add`/`bm_move` removed.
- `services/Places.qml`: `std`, `builtin` from it with the real name,
  `stdPath()`, every helper call passes `I18n.lang`, a `Connections` on
  `I18n.langChanged` re-reads once (only if the sidebar was loaded — no
  watcher, no timer); `add()` reports `ok` = the helper answered.
- `modules/FileManager.qml`: notice "The sidebar could not be updated."
  when the helper fails; the "Drop a folder here" slot also shows during
  any folder drag; `runOp()` queues; `relist()` serialises listings and
  drops a result for another folder; the folder-icon image picker opens
  `Places.stdPath("PICTURES")`.
- I18n (es), README (both), CHANGELOG.

### Verified

- Helper, run directly with a temporary `$HOME`: English → std =
  Downloads, Pictures (with `user-dirs.dirs` pointing Downloads at
  Descargas); Spanish → Descargas, Música (an NFD "Música" on disk),
  Vídeos; `bm-add Projects Downloads Descargas nope` → added Projects and
  Descargas, Downloads rejected `builtin`, nope `notdir`; `bm-move` reorders;
  the original code died with the traceback above. `py_compile` OK.
- Lab (headless sway, Quickshell 0.3.2, Mesa llvmpipe EGL so shadows and
  menus render, this tree's QML via a test-only IPC to open a window, a
  virtual-pointer client for real clicks and drags):
  - English sidebar: Home, Documents, Downloads, Pictures (not
    Descargas). Right-click Projects → *Add to Sidebar* → bookmark line
    written, row shown. Dragging Descargas to the new slot under the
    bookmarks → added (slot visible mid-drag, labelled "Add to Sidebar").
  - Language switched live to Spanish: Inicio, Descargas, Música; Downloads
    gone; the Descargas bookmark hidden as a built-in; `ls ~` unchanged.
  - Right-click a bookmark → *Quitar de la barra lateral*: line removed,
    folder kept. Double-click into folders, Back; drag f1.txt onto sub2 →
    moved.
- I18n checker 0 missing; byte-identity OK.

### Not verified

- On the owner's machine (their real `user-dirs.dirs`, their folders).
- Drops coming from other applications (Nautilus, a browser) onto the
  sidebar — same `bm-add` path, not exercised here.
- Queued operations under real load (two trash operations in a row): the
  lab has no `gio`.

## Session (block 1+2): black screen on fullscreen video in Chromium browsers; HDR that never turned on

### Why

The owner's tower (RTX 5080, NVIDIA 615.78.08, three monitors DP-1/2/3 at
XBGR2101010 reporting HDR, Hyprland 0.57.2) and laptop go black when a
video goes fullscreen in Brave or Vivaldi; never in Firefox, nor in Vivaldi
started with `--disable-features=WaylandWpColorManagerV1`. Each blackout
matches `[nvidia-drm] Infoframe changed on CRTC 0 (hdr=1 …)` and a
"Modesetting DP-1" in Hyprland's log. Separately, the "HDR" setting in
Settings → Displays changed nothing.

### Root causes (from Hyprland's source, not guessed)

- Hyprland 0.57 `Monitor.cpp getAutoHDRImageDescription()` +
  `Compositor.cpp`: with `render:cm_auto_hdr` (default 1) the fullscreen
  window's surface is OFFERED an HDR preferred image description through
  the Wayland color-management protocol. Chromium (WaylandWpColorManagerV1)
  takes it and submits HDR; `Renderer.cpp handleFullscreenSettings()` then
  sees an HDR surface, `applyCMType(CM_HDR)`, new HDR metadata → infoframe
  change → the NVIDIA driver does a full modeset. Firefox never declares
  HDR. The offer exists since 0.57.0 (absent in 0.56.x), `no_auto_hdr`
  since 0.56.0; both read with `curl` of the tagged sources.
- `no_auto_hdr` (dynamic window-rule effect) cuts both halves: no HDR offer
  to that window, and `wantHDR` stays what the monitor is configured with.
- Settings → Displays had no HDR switch at all: only "Color depth" with
  "10 bits (HDR/WCG)", which writes `bitdepth = 10` and leaves the monitor
  in `cm = "srgb"`. HDR in Hyprland is `cm = "hdr"` (wiki
  configuring/core/monitors/colors.md; `LuaBindingsConfigRules.cpp`).
- `hl.monitor()` MERGES into the output's existing rule (0.55.4 and 0.57.2,
  `LuaBindingsConfigRules.cpp`: `parser.rule() = *existing`). Displays only
  emitted `bitdepth = 10`, so choosing 8 bits again did nothing live until
  a reload re-read the generated file.
- `Displays.monCfg()`/`createProfile()` derived `bitdepth: 8` from a live
  monitor that was in fact at 10 bits.

### What changed

- Bridge (both repos, `build_settings_lua` → `vexyon-settings.lua`, which
  the bridge rewrites; `vexyon-rules.lua` is seed-once and untouched):
  `hl.window_rule({ name = "vexyon-chromium-no-auto-hdr", match = { class
  = CHROMIUM_CLASS_RE }, no_auto_hdr = true })`, wrapped in a
  `hl.version() >= 0.56` guard so Hyprland 0.55.4 (nixos-26.05) does not
  report an unknown field. Classes: Chromium sets its Wayland app_id to its
  `.desktop` base name (`shell_integration_linux.cc`
  GetProgramClassClass/GetDesktopBaseName, fetched from chromium/main):
  brave-browser(-beta|-nightly), vivaldi(-stable|-snapshot),
  google-chrome(-beta|-unstable|-canary), chromium(-browser on NixOS),
  microsoft-edge(-beta|-dev), web apps `<prefix>-<32 a-p>-<profile>`, plus
  the " (<dir>)" suffix `--user-data-dir` adds; `(?i)` for XWayland's
  capitalised class. RE2 FullMatch, as Hyprland's RegexMatchEngine.
- Plan B (`--disable-features=WaylandWpColorManagerV1`) NOT implemented:
  the shell neither installs browsers nor launches them except through
  `vexyon-open-browser` (Super+B only), so a flag there would not cover the
  launcher or `.desktop` starts. The rule covers every start.
- Displays (`services/Displays.qml`, shared): per-monitor `hdr`,
  `sdrBrightness`, `sdrSaturation`; live `hdrCapable` (hardwareDetails.hdr
  && bt2020, Hyprland's supportsHDR(); `null` when Hyprland < 0.57 has no
  hardwareDetails), `cmPreset`, `tenBit` (currentFormat). `monCall()` and
  the bridge's `lua_monitor_call()` always write `bitdepth` (10 whenever HDR
  is on) and, once HDR was chosen, `cm = "hdr"|"srgb"`, `sdrbrightness`,
  `sdrsaturation`. A profile without `hdr` emits no `cm` (unchanged
  behaviour). A new profile copies HDR from a monitor already in HDR.
- Settings → Displays: HDR switch per monitor with a status line (what it
  does + what Hyprland reports now); disabled with "This monitor does not
  report HDR support (EDID)." when the EDID says no; SDR brightness and
  saturation presets (1.0–2.0, 0.9–1.1) while on; colour depth shows 10
  and is locked while HDR is on; labels "8 bits"/"10 bits". Changes go
  through the existing 10-second revert dialog. Spanish strings added.
- README (feature line), CHANGELOG.

### Verified

- Real Hyprland binaries from nixpkgs, `Hyprland --verify-config` on the
  seeded `hyprland.lua` with the bridge's generated files (both repos'
  bridges): 0.57.2 → "config ok"; 0.55.4 → "config ok". Control runs: the
  same file with the field misspelled → 0.57.2 reports
  `unknown field 'no_auto_hdrX'` (the guarded branch runs), 0.55.4 does
  not (skipped). Before the guard, 0.55.4 rejected `no_auto_hdr`.
  Monitor lines with `cm = "hdr"`, `sdrbrightness`, `bitdepth = 8|10`:
  "config ok" on both versions. (One early 0.57.2 run exited 139 without
  output; three reruns of the same file exited 0.)
- The class regex compiled and matched with real RE2 (`google-re2`):
  brave-browser, Brave-browser, vivaldi-stable, google-chrome,
  chromium-browser, `brave-browser (/tmp/p)`, a Chrome web-app id → match;
  firefox, mpv, org.quickshell, steam_app_123 → no match.
- `luac -p` of every generated/seeded Lua file; `py_compile` of both
  bridges.
- Lab (headless sway, nixpkgs Quickshell 0.3.2, this tree's QML, a fake
  `hyprctl` with three monitors: DP-1 HDR-capable in SDR at 10 bits, DP-2
  already in HDR, DP-3 without HDR / without hardwareDetails):
  DP-1 HDR on → `hl.monitor({ … bitdepth = 10, cm = "hdr", sdrbrightness
  = 1, sdrsaturation = 1 })` and `"hdr": true` in shell.json; DP-2 shown
  on ("The whole desktop in HDR. (now: HDR · 10 bits)"), off →
  `cm = "srgb"`; DP-3 with `hdr:false` in its EDID → switch disabled and
  the EDID sentence; DP-3 with no hardwareDetails → switch usable, no
  browser claim. No QML warnings from the changed files.
- NixOS package builds (`nix build .#vexyon-shell`, nixpkgs nixos-26.05
  from channels.nixos.org). I18n checker: 0 missing. Shared files
  byte-identical except the allowed platform files.

### Not verified

- The black screen itself: no NVIDIA GPU, monitor or Brave/Vivaldi here.
  That the rule stops it rests on Hyprland's source; the owner has to run
  a fullscreen video with `journalctl -kf | grep -i infoframe` open.
- The browsers' real app_id on the owner's machines (derived from
  Chromium's source; `hyprctl clients` shows it). A browser installed
  under another `.desktop` name (Flatpak `com.brave.Browser`, Helium,
  Thorium, Opera…) is NOT covered.
- On Hyprland 0.55 (NixOS 26.05) the rule is skipped: an HDR video in a
  Chromium browser can still trigger AutoHDR there; nothing per-window
  exists in that version.
- Real HDR output (`cm = "hdr"` on a real panel), SDR brightness look, and
  that `hardwareDetails.hdr` matches each panel.

## Session: a monitor turned off could not come back; English shell showing Spanish

### Why

The owner (three monitors, DP-1/DP-2/DP-3) turned DP-1 off in Settings →
Displays: it disappeared from the page, the profile stopped matching, and
DP-1 lit up only at the login screen, going dark once logged in, with no
way to turn it back on. Also: with the shell in English, the file manager's
sidebar showed the user folders in Spanish.

### Root causes

- `services/Displays.qml` listed monitors with `hyprctl monitors -j`, which
  iterates only enabled monitors (`m_monitors`); `hyprctl monitors all`
  iterates `m_realMonitors` (checked in Hyprland's `HyprCtl.cpp`). A monitor
  turned off left the list (no card, no switch), the fingerprint became
  DP-2|DP-3 against the profile's DP-1|DP-2|DP-3, and the bridge kept
  writing `disabled = true` for DP-1 into `vexyon-monitors.lua`, so it went
  off after each login (the greeter does not use the profile).
- `applyProfile()` called `applyLive()` once per monitor on ONE Process:
  every call after the first found it running and was lost, so applying a
  profile — and the 10 s revert — applied only one monitor.
- `Places.builtin` labelled the XDG folders with the folder's basename
  (`~/Escritorio` → "Escritorio") whatever the shell language.
- `MonitorRevertDialog.qml` glued an English key to a hard-coded Spanish
  tail ("… s si no confirmas.").

### What changed

- Displays: `hyprctl monitors all -j`, skipping Hyprland's `FALLBACK`
  output. Arrangement draws only monitors that are on; a card for one that
  is off says "Off". Turning one on with no usable saved mode (0x0, never
  set this session) picks its largest mode at its highest refresh and
  places it right of the monitors that are on (rotation and scale taken
  into account). `canDisable()`: the last monitor that is on cannot be
  turned off (the switch stays on, the card says why). Live calls go
  through `_eval()`: several monitors in one `hyprctl eval`, later calls
  queued while one runs. `monCall()` and the bridge's `lua_monitor_call()`
  (both repos) ask for `preferred` when the saved mode is not WxH@R.
- Places: user folders named by role through `I18n.t` (Desktop, Documents,
  Downloads, Pictures, Music, Videos); the folders on disk are untouched.
  New Spanish keys "Desktop", "Videos".
- Revert dialog: one sentence per language with `%1`.

### Verified

- Lab (headless sway, real Quickshell 0.3.0, this tree's QML) with a
  stateful fake `hyprctl` modelled on Hyprland's output: three monitors,
  DP-1 off since login (0x0), DP-2 rotated, plus a disabled `FALLBACK`;
  the owner's situation as profile (DP-1 saved off).
  - Before any click: DP-1 listed with its switch off and "Off", "Matches
    profile: Default", the profile applied in ONE eval with all three.
  - DP-1 on → `hl.monitor({ output = "DP-1", mode = "1920x1080@180",
    position = "0x0", … })`; the revert dialog in English; letting it run
    out re-applied all three monitors in one call (DP-1 off again).
  - Profile without DP-1 saved: turning it on → `1920x1080@180` at
    `5560x0` (right of DP-2 at 4480, 1080 wide rotated).
  - DP-1 and DP-3 off, then DP-2 (last on): refused, switch stays on,
    "At least one monitor has to stay on."; no `hyprctl` call sent.
  - File manager sidebar over `~/Escritorio`, `~/Vídeos`…: English shell →
    Desktop … Videos; switched live to Spanish → Escritorio … Vídeos.
  - No QML warnings from the changed files.
- Bridge `lua_monitor_call()` (both repos): a valid mode, a 0x0 one
  (→ `preferred`), a disabled one — expected Lua. `py_compile` OK.
- I18n checker 0 missing; shared files byte-identical except the allowed
  platform files; NixOS package builds.

### Not verified

- On real Hyprland and the owner's monitors: only the fake `hyprctl`. That
  Hyprland reports a monitor off since login as 0x0 comes from its source
  (`m_pixelSize` never set), not from a run.
- The folders on disk keep their names (an English shell over
  `~/Escritorio` still shows that folder name in Home and the path bar);
  renaming them is not done automatically.

## Session: file manager — name when creating, one Trash for every drive, formatting USB drives

### Why

The owner asked for three things in the built-in file manager:

1. Creating a folder or a file made "New folder" / a default name straight
   away and left them to find it and rename it. It must ask for the name.
2. Deleting on another drive (internal or external) left the file in that
   drive's `.Trash-1000`, not in "my Trash". It must show in the Trash, or —
   on an external drive — be deleted for good.
3. A USB stick or disk (USB-A or USB-C) must be formattable from the shell.

### What changed

- **Name first** (`modules/FileManager.qml`). *New folder*, *New file* (new
  in the background menu), the toolbar **+** and Ctrl+Shift+N open the
  rename dialog in "create" mode with a free name suggested and selected
  ("New folder 2", "New document.txt" without the extension selected). It
  refuses an empty name, `/`, `.` and `..`, and a name already in the folder
  (checked against every entry, hidden and filtered ones too), then runs
  `mkdir --` or `set -C; : >` (never overwrites) and selects the new item and
  scrolls to it. A failure is shown as a notice with the reason.
- **One Trash** (`modules/FileManager.qml`, `services/Drives.qml`). The
  Trash view lists the home trash and every mounted drive's `.Trash-UID/files`
  and `.Trash/UID/files` (from `/proc/self/mounts`, pseudo file systems
  skipped, `\040` decoded), read when the view is opened — nothing watches.
  Restore resolves a drive trash's relative `Path=` against that drive's top
  directory (the freedesktop rule); *Delete permanently* and *Empty trash*
  work per trash. Deleting on an **external** drive (`Drives.deviceFor`: a
  removable/USB device udisks mounted) no longer calls `gio trash`: a dialog
  says the file will be deleted permanently and asks. A local `gio trash`
  that fails (no usable trash on that drive) asks the same instead of just
  failing. Shift+Delete asks and deletes permanently. Internal drives keep
  their own trash folder on purpose: moving a file home would copy it
  across file systems.
- **Formatting** (new `bin/vexyon-format`, new `modules/DriveFormatDialog.qml`,
  `services/Drives.qml`, `modules/FileManager.qml`).
  - `Drives` now also lists whole USB/removable drives (`drives`, with
    `readable` false when nothing on them can be mounted) and gives each
    device its whole-disk object (`disk`) and its file-system label
    (`fsLabel`). Still one `GetManagedObjects` per udisks event while a file
    manager window is open; nothing new runs.
  - Sidebar: right-click on a device → Open / Unmount / **Format drive…**; a
    drive with nothing readable is listed as "Not readable" and a click opens
    the format dialog.
  - Dialog: drive name, size and device; "Everything on this drive will be
    erased."; name (length limit per format: exFAT 15, FAT32 11 bytes, NTFS
    32, ext4 16 bytes; FAT32 names upper-cased and stripped of the
    characters FAT refuses); exFAT (default) / FAT32 / NTFS / ext4 with one
    line each; formats udisks cannot make here are shown as unavailable with
    the missing tool and "re-run the installer / rebuild" (`vexyon-format
    --can`, asked once per dialog). *Erase and format* must be pressed twice
    within 4 s (a one-shot Timer, not a poll). While it runs the dialog
    cannot be closed. On success: notice, mount, open. The window leaves the
    drive first if it is inside it.
  - `vexyon-format BLOCK TYPE LABEL` (udisks2 over `busctl`, same file in
    both repos): refuses a malformed object path, a partition, a drive that
    is neither removable nor USB, `HintSystem`, active swap, or a mount of
    `/`, `/boot*`, `/efi`, `/home*`, `/nix*`, `/usr*`, `/var*`, `/etc`,
    `/opt`, `/srv`, `/root`. Unmounts every mounted file system on the drive
    (also inside unlocked LUKS) and locks the LUKS containers, then
    `Block.Format` (MBR ≤ 2 TiB, GPT above) and
    `PartitionTable.CreatePartitionAndFormat` (ext4 with `take-ownership`).
    It prints the new partition's device and object.
  - **Why not udisks' `tear-down`:** the first VM run showed that
    `Format(…, tear-down=true)` makes udisks ask polkit for
    `org.freedesktop.udisks2.modify-system-configuration` (auth_admin_keep —
    the admin password) even with nothing in fstab/crypttab. Without it,
    formatting asks only `modify-device`, which is `allow_active=yes`.
- **Packages.** Arch `install.sh`: `exfatprogs`, `dosfstools`, and
  `ntfsprogs` (Arch moved `mkfs.ntfs` out of `ntfs-3g` into `ntfsprogs` in
  May 2026; `ntfs-3g` on a mirror without `ntfsprogs`), each only if its
  `mkfs` is missing: `exfat-utils` and a pre-split `ntfs-3g` own the same
  files and `pacman --noconfirm` would refuse the replacement, failing the
  whole transaction. NixOS: nothing to add — nixpkgs' udisks runs with a
  fixed PATH that already has `dosfstools`, `exfat`, `ntfs3g`, `e2fsprogs`.
- I18n: every new string in Spanish, including the helper's reasons.
- READMEs (both): the three features; Arch: the new packages. CHANGELOG.

### Verified

- **NixOS VM test with emulated USB mass storage** (ad-hoc
  `runNixOSTest`, our 26.05 nixpkgs snapshot, the shell package and module
  from this tree, stock udisks 2.11.2; a 1 GiB removable USB stick, a 3 TiB
  sparse USB disk and an internal virtio disk; `vexyon-format` run as the
  user through `systemd-run --user`; a polkit rule stands in for the active
  seat and logs every udisks action asked):
  - `--can`: all four formats available with nixpkgs' udisks (its own
    `exfat`, `dosfstools`, `ntfs3g`, `e2fsprogs`).
  - exFAT, FAT32, NTFS, ext4 in turn on the stick: exit 0, the new
    partition's device printed, `TYPE=`/`LABEL=` as asked, mounted by the
    user with `udisksctl`, a file written, owner the user (ext4 through
    `take-ownership`).
  - Formatting while the stick was mounted (FAT32 step): unmounted first.
  - A stick with a mounted FAT partition and an unlocked LUKS partition with
    a mounted ext4 inside: both unmounted, LUKS locked, then formatted
    (ext4) — udisks logged "Locked device /dev/sdb2".
  - Refusals, each exit 1 with its message and the disk untouched: the
    internal virtio disk ("Only external drives…"), the root disk, a
    partition path, a FAT32 name over 11 bytes, a malformed object path.
  - The 3 TiB disk: GPT and an exFAT partition of 3 T.
  - Polkit actions asked: only `modify-device` and `filesystem-mount`
    (their `-other-seat` variants, no seat in a VM) — no
    `modify-system-configuration`. The first run, with udisks'
    `tear-down`, was refused exactly there; that is why the helper now
    unmounts and locks by itself.
  The final run asserts all of the above (types via `blkid` after `udevadm
  settle`, writes, refusals, GPT): passed, exit 0 (592 s, TCG, no KVM).
- **Lab** (headless sway, the real Quickshell 0.3.0 and this tree's QML, a
  stub `vexyon-format` and injected `Drives` data): right-click on an
  unmounted device → Open / Format drive…; on a mounted one → Open /
  Unmount / Format drive…; the dialog (drive line, warning, name with the
  label preset, four formats with NTFS shown unavailable when `--can` says
  so); FAT32 + "mi pendrive" → the helper got `vfat MI PENDRIVE`; first
  press arms ("Press again to erase it"), second runs ("Formatting… Do not
  unplug the drive.", no close button), success → notice "“MI PENDRIVE” is
  formatted and ready."; Enter twice works the same; a failing run shows
  "A program is still using the drive. Close it and try again."; a window
  inside the stick goes home before erasing; a drive with nothing readable
  shows "28.7 GB · Not readable" and opens the dialog; Spanish
  (Formatear unidad, Borrar y formatear, No legible…). No QML warnings.
- Name dialog and Trash (lab, earlier in this task): new folder/new file
  dialogs, "already exists" error, Ctrl+Shift+N, creation + selection; the
  Trash view with a home item and a drive's `.Trash-0` item together,
  restore to the drive's relative path, *Empty trash* on both; external
  delete dialog, "no trash" dialog (fake `gio`), Shift+Delete dialog.
- `bash -n` + shellcheck: `vexyon-format` clean; `install.sh` only the
  existing SC2154 note. The helper's jq selection also checked offline
  against a fake object tree (mounted partition + unlocked LUKS → what to
  unmount and lock; system disk flagged).
- I18n checker: 0 missing keys. Shared files byte-identical across the two
  repos except the allowed platform files.

### Not verified

- On real hardware: no physical USB stick was formatted (the VM uses QEMU's
  emulated USB mass storage), and nothing ran on the owner's machine.
- That the polkit action on a real seat is the plain `modify-device`
  (`allow_active=yes`, no password): in the VM the user has no seat, so
  udisks asked the `-other-seat` variant, which the test's rule allowed. A
  USB port and a greetd session on seat0 are the same seat, which is what
  udisks checks, but this was not run on a desktop.
- Arch: `install.sh` only through `bash -n` / shellcheck; the package
  names come from archlinux.org (`exfatprogs` in extra, the
  `ntfs-3g`/`ntfsprogs` split todo); `mkfs.ntfs` being in `ntfsprogs`
  follows from that split and the ArchWiki, not from a file list I could
  open (the Arch sites were not reachable from this session).
- The Trash and name-dialog changes were tested in the lab (headless sway,
  real Quickshell, a fake `gio` for the "no trash" case and fake devices),
  not with a real second drive.

## Session: NixOS without the setuid pkexec (owner's screenshot)

### Why

After the previous update, Settings → AirDrop on the owner's NixOS showed
"Administrator access for the radio (pkexec) ✗ —
/run/current-system/sw/bin/pkexec is not setuid root". The owner asked
whether their motherboard (ASUS ROG Strix Z790-A Gaming WiFi II) or its
antenna was to blame. It is not: the Wi-Fi row (wlo1, iwlwifi) is green.

### Root cause

`admin_check` picks the first pkexec that exists; it fell through to the
system profile's copy, so **`/run/wrappers/bin/pkexec` does not exist** on
the owner's system. Current nixpkgs (`nixos/modules/security/polkit.nix`)
has `security.polkit.enablePkexecWrapper = mkEnableOption "the setuid pkexec
wrapper"` — **off by default** — and `security.wrappers.pkexec.enable =
cfg.enablePkexecWrapper`. The nixpkgs our builds and VM tests use (26.05
snapshot) still installs the wrapper unconditionally, which is why nothing
showed here. Without it, AirDrop's radio (omdrop → `pkexec
omdrop-discoverable`) and Settings → Modules (`pkexec vexyon-modules set`)
both fail with "pkexec must be setuid root". This was also the cause behind
the earlier pkexec report, not no_new_privs.

### What changed

- `nix/module.nix`: a small module in `imports` sets
  `security.polkit.enablePkexecWrapper = lib.mkDefault true` when
  `services.vexyon.enable`, and only when `options.security.polkit` has that
  option (older nixpkgs: no option, wrapper always installed). A separate
  module because a definition of a non-existent option is an error even
  under `mkIf false`; wrapping the main `config` in `mkMerge` would have
  re-indented 450 lines.
- `bin/vexyon-airdrop`: new reason `nowrapper` (NixOS: `/run/wrappers/bin`
  exists, no pkexec in it, the one found is not setuid) with a plain message:
  update the Vexyon flake input and rebuild, unless the configuration sets
  the option to false. Settings → AirDrop and `say()` show it in Spanish
  too; "reinstall polkit" stays for the real not-setuid case.
- `services/Modules.qml`: a pkexec that prints "must be setuid root" (exit
  127) is no longer reported as "Not authorized"; it gets its own message.
- NixOS README: the module's list and a note on the wrapper; CHANGELOG.

### Verified

- `nix-instantiate --eval` of a full NixOS configuration with the module,
  against **nixpkgs master** (c5b2566, 2026-10-16, 26.11pre) and against our
  26.05 snapshot: master + Vexyon → option `true`, wrapper enabled; master
  without Vexyon → off; master with `enablePkexecWrapper = false` set by the
  user → off (the user wins); 26.05 → no option, wrapper on as before.
  The whole system (`system.build.toplevel.drvPath`, greeter on) evaluates
  on master with no warnings.
- Ad-hoc NixOS VM test `vexyon-pkexec-nowrapper` (26.05 snapshot,
  `security.wrappers.pkexec.enable = false` to recreate the owner's state):
  `command -v pkexec` → `/run/current-system/sw/bin/pkexec`, which prints
  "pkexec must be setuid root" (the owner's error, reproduced);
  `vexyon-airdrop info` → `"reason":"nowrapper"`; `vexyon-airdrop off`
  stops with the new message, exit 1, omdrop not run. Passed.
- `modules-gating` (the flake's test) with the changed module: passed (548 s).
- shellcheck of vexyon-airdrop clean; I18n checker 0 missing; byte-identity
  check: only the platform files differ.

### Not verified

- No VM built from nixpkgs master (its closure is not in this container's
  store); the wrapper on master is shown by evaluation only.
- Not run on the owner's machine: after updating the flake input and
  rebuilding, `/run/wrappers/bin/pkexec` should exist and the AirDrop row
  turn green; whether the iPhone then sees the computer depends on the radio,
  not tested here.

## Session: file chooser, portal start, AirDrop pkexec, headset (owner's report)

### Why (owner's report, in Catalan, after testing on NixOS)

1. The headset (Corsair HS80 MAX, 2.4 GHz USB dongle) still sounds mostly on
   the right after boot until the volume is moved; and new "noise" in music.
2. AirDrop: changing the received-files folder always fails with "No file
   chooser is available: GDBus.Error:…NameHasNoOwner: Could not activate
   remote peer 'org.freedesktop.portal.Desktop': startup job failed".
3. The Vexyon file manager must be as good as Nautilus/Thunar: whenever a
   website or app asks for a file or folder, it should open instead of the
   GTK dialog.
4. AirDrop: "pkexec must be setuid root" on *Find devices* and on the
   *Visible as <host>* switch; the iPhone 13 Pro then finds nothing.
5. Why is there contacts stuff without a Mac with contacts?

### Root causes found

- **Portal (2, and 3's precondition).** xdg-desktop-portal 1.21.0 (upstream
  commit 4d284de, "Launch service after graphical session") made its unit
  `Requisite=graphical-session.target` + `After=graphical-session.target`.
  Hyprland 0.55 imports its environment into systemd/D-Bus but never starts
  `graphical-session.target` (checked in its source and binary), and neither
  greetd nor `vexyon-start` does, so the portal job fails as a dependency:
  "startup job failed". The nixpkgs used for our builds still has 1.20.4
  (no Requisite), which is why the earlier VM test showed the portal
  working; the owner's system evidently has ≥ 1.21.
- **pkexec (4).** Not reproduced. "must be setuid root" means pkexec ran
  with euid ≠ 0: no setuid wrapper, a `nosuid` mount, or `no_new_privs` in
  the process tree. omdrop already puts `/run/wrappers/bin` first in its
  PATH; Hyprland (`prctl` only for ambient CAP_SYS_NICE and PDEATHSIG),
  Quickshell (no `prctl`) and NixOS's greetd unit set no `no_new_privs`.
  The cause on the owner's machine stays unknown, so the shell now detects
  all three and works around the only one that can be worked around.
- **Headset (1).** The 3.0 fix writes the mixer once per output at login.
  The volume keys fix it although Quickshell's `volume` setter keeps the
  channel ratio, so PipeWire's channel volumes were never uneven: the
  dongle had not applied (or lost) the hardware mixer. The noise is most
  likely 2.4 GHz interference (dongle in a USB 3 port, Wi-Fi on 2.4 GHz);
  nothing in Vexyon touches the audio stream.
- **Contacts (5).** omdrop's Contacts Only is AirDrop's mode that accepts
  only a list of Apple IDs (email / phone) kept in Settings. No Mac needed.

### What changed

- **`vexyon-session.target`** (Arch: `/etc/systemd/user`, written by
  install.sh; NixOS: `systemd.user.targets.vexyon-session`):
  `BindsTo=graphical-session.target`, `Wants=`/`After=graphical-session-pre`,
  like sway-session.target. **`bin/vexyon-session start`** (shared) imports
  WAYLAND_DISPLAY/DISPLAY/XDG_CURRENT_DESKTOP/XDG_SESSION_*/
  HYPRLAND_INSTANCE_SIGNATURE into systemd and dbus-daemon and starts the
  target unless `graphical-session.target` is already active (uwsm…). The
  shell runs it from `shell.qml` `Component.onCompleted` (the shell is the
  one part that is always current: hyprland.lua is seeded once and never
  updated on NixOS). `vexyon-start` (both, platform files) and
  `vexyon-session stop` stop `graphical-session.target` itself on exit (EXIT
  trap) and before a GPU in-place restart — only when
  `vexyon-session.target` is active, i.e. this session started it.
  Stopping only our target is not enough (found in the VM test): with
  xdg-desktop-portal's `Requisite=` on it, `StopWhenUnneeded=` keeps
  `graphical-session.target` up while the portal runs, bound to a dead
  display. `vexyon-start` also exports `GTK_USE_PORTAL=1`.
- **File manager as the system file chooser.**
  - `modules/FileManager.qml` pick mode: `pickMode` file | files | folder |
    save, title (translated when it is a known key), start folder, save
    name, glob filters (chip cycles them; "All files"), banner with Cancel /
    Open|Select|Save, overwrite needs a second Save, Esc / closing the
    window = cancel, a folder pick shows only folders.
  - `services/FilePicker.qml` (new singleton): validates ids, turns the IPC
    JSON into window properties, writes the answer `{"ok":true,"paths":[…]}`
    / `{"ok":false}` to the requester's FIFO with a bounded write
    (`timeout 10`), and `withdrawn(id)` closes a window whose requester went
    away.
  - `shell.qml` IPC: `pick(id, json)`, `unpick(id)`.
  - `bin/vexyon-pick` (new, shared): `folder|file|files|save DIR [TITLE]
    [NAME]` (omdrop's pick.py contract: a path line, or NUL-separated paths
    for files) or `--json OPTIONS` (raw answer). FIFO under
    `$XDG_RUNTIME_DIR/vexyon-pick/` (0700/0600); waits in the background so
    TERM is handled at once (`ipc unpick` + exit 1). Exit 0 chosen, 1
    cancelled, 2 no shell.
  - `bin/vexyon-portal` (new, shared, Python + PyGObject):
    `org.freedesktop.impl.portal.FileChooser` (OpenFile, SaveFile,
    SaveFiles) on `org.freedesktop.impl.portal.desktop.vexyon`; one
    `vexyon-pick --json` per request, Request.Close answered at once with
    response 2 and the window withdrawn; vexyon-pick exit 2 (no shell) →
    the same call forwarded to xdg-desktop-portal-gtk; exits after 30 s
    idle.
  - Registration: `share/vexyon/portal/vexyon.portal` (shared;
    `UseIn=Hyprland` as the legacy fallback), D-Bus service file per
    platform, and the portals config FileChooser=vexyon;gtk (NixOS:
    `xdg.portal.config.hyprland`, `mkDefault`; Arch:
    `/etc/xdg/xdg-desktop-portal/hyprland-portals.conf` from
    `share/vexyon/portal/hyprland-portals.conf`, only when absent or ours —
    marker `# Vexyon:`). NixOS: the shell package is in
    `xdg.portal.extraPortals`; `pythonEnv` gains `pygobject3`; vexyon-portal
    wrapped with `GI_TYPELIB_PATH`; every wrapper gets
    `--set-default VEXYON_QML_ROOT`. Arch: `python-gobject` in PKGS;
    vexyon-portal + vexyon-pick in `/usr/local/lib/vexyon`; D-Bus service in
    `/usr/share/dbus-1/services`; `vexyon.portal` in
    `/usr/share/xdg-desktop-portal/portals`.
- **AirDrop.**
  - `bin/vexyon-airdrop` exports `OMDROP_PICKER` = vexyon-pick, so omdrop's
    folder/file choosers are the Vexyon file manager, no portal involved.
  - `admin_check`: pkexec path (`/run/wrappers/bin`, `/usr/bin`, PATH),
    `missing` / `notsetuid` / `nosuid` (findmnt) / `nnp`
    (`/proc/self/status`). `info` JSON gains
    `admin: {pkexec, reason, escape}`. `on`, `off`, `peers`, `send` stop with
    a plain reason for the first three; under `nnp` they re-exec themselves
    with `systemd-run --user --pipe --wait --collect` (only variables that
    are set are passed; `VEXYON_AIRDROP_ESCAPED` prevents a loop).
  - Settings → AirDrop: new row "Administrator access for the radio
    (pkexec)" and `ready` requires it; AirDrop.qml `say()` translates
    "pkexec must be setuid root" and the new messages.
  - Panel: the Everyone / Contacts Only chips are gone (one line while
    Contacts Only is on); "Send to a nearby device" wraps (Spanish was cut
    by the button). Settings rewords the explanation (Everyone is the
    normal choice; Contacts Only is an optional Apple-ID list, no Mac).
- **Audio** (`services/Audio.qml`): `PwNodeLinkTracker` on the default sink
  plus a `PwObjectTracker` binding its link groups (their `state` is -1
  until bound — found in the lab); `playing` = a link group Active; on
  false→true `_settle(true)` re-makes the login write, at most every 20 s.
  The login settle no longer arms the 20 s guard, so the first playback
  right after login is nudged too.
- I18n: all new strings in Spanish (checker: 0 missing); the old Contacts
  Only explanation key replaced.

### Verified (in this container: no KVM, no Hyprland, no Wi-Fi, no headset)

- **Portal backend over D-Bus** (`dbus-run-session` + `gdbus`): OpenFile
  single (filters and `current_filter` mapped), multiple, directory;
  SaveFile with `current_file`; SaveFiles (names joined into the chosen
  folder); `Request.Close` while open → the pending call answers response 2
  at once and the picker gets TERM; idle exit after 30 s; no shell →
  forwarded to a stand-in `org.freedesktop.impl.portal.desktop.gtk` (its
  answer returned) or FAILED when there is none.
- **End to end through the real xdg-desktop-portal 1.20.4** (private bus,
  `XDG_DESKTOP_PORTAL_DIR` with `vexyon.portal` + our
  `hyprland-portals.conf`, `XDG_CURRENT_DESKTOP=Hyprland`): its log says
  "Using vexyon.portal for org.freedesktop.impl.portal.FileChooser
  (config)"; a client's OpenFile opened a Vexyon file manager window in
  the headless sway lab (real Quickshell 0.3.0), a double-click returned
  `file://…/dog.jpg` in the Response signal; SaveFile returned
  `…/new%20photo.png`; a client that went away closed the window and left
  no FIFO behind. Without the config the legacy `UseIn=Hyprland` also
  picks it. After vexyon-portal's 30 s idle exit, the next request
  re-activates it through D-Bus and is answered.
- **Pick window in the lab** (`vexyon-pick`): file (filter "Images" hides
  notes.txt), save (existing name → warning, second Save replaces; a file
  hidden by the filter is still detected), folder (only folders shown;
  Select returns the selected folder), files (NUL-terminated output),
  Cancel → exit 1, TERM → window closes, exit 1, FIFO removed.
- **AirDrop *Change* folder** with a fake omdrop that calls
  `$OMDROP_PICKER folder …` like the real one: Settings → AirDrop → Change
  opened the pick window titled "Guardar los archivos recibidos en", the
  chosen folder was written to config.toml and shown. The Settings page
  shows the new pkexec row (here "pkexec was not found": the container
  has none) and the new Contacts Only text; the panel has no chips and the
  Spanish "Enviar a un dispositivo cercano" wraps.
- **Audio nudge** in the lab (PipeWire 1.6.6, WirePlumber 0.5.14): link
  group state is -1 until bound (hence the PwObjectTracker); with it, the
  first playback → `_settle(true)` with the volumes unchanged (60/40 kept)
  and two `change` events on the sink (the two-phase write); a second
  playback within 20 s → nothing; one 26 s later → nudge again.
- **NixOS**: `nix-instantiate --parse` of module.nix and package.nix;
  `nix build .#vexyon-shell` (local nixpkgs 26.05 snapshot, omdrop-owl
  pinned): `share/xdg-desktop-portal/portals/vexyon.portal`, the D-Bus
  service with the store `Exec=`, vexyon-portal wrapped with
  `GI_TYPELIB_PATH`; the built wrapper imports PyGObject and answers over
  D-Bus. Full system evaluation and build of an ad-hoc VM test with the
  module (`scratchpad sess/test.nix`).
- **Arch**: `bash -n` + shellcheck (only the pre-existing SC2154 left);
  the new install.sh section run against a fake root: fresh (all six files,
  service `Exec=` absolute, target unit), a user's own
  `hyprland-portals.conf` kept with the warning, an old Vexyon one
  refreshed. `systemd-analyze --user verify` of the target: no errors.
  `vexyon-session` against a fake systemctl: imports only the set
  variables, starts the target only when `graphical-session.target` is not
  already active; `stop` stops graphical-session.target only when
  vexyon-session.target is active.
- shellcheck clean: vexyon-pick, vexyon-airdrop, vexyon-session;
  vexyon-start has only its pre-existing SC2155. I18n checker: 0 missing.
- Byte-identity check between the repos: only the platform files differ.
- **NixOS VM tests** (no KVM, `nixos-test-driver`):
  - ad-hoc `vexyon-session-portal-nnp` (the module + the built package,
    xdg-desktop-portal 1.20.4 with 1.21's `Requisite=`/`After=` added by a
    drop-in), passed: hyprland-portals.conf has FileChooser=vexyon;gtk and
    `vexyon.portal` is linked; **before**, the portal call fails with
    "Could not activate remote peer 'org.freedesktop.portal.Desktop':
    startup job failed" — the owner's error, reproduced; after
    `vexyon-session start` both targets are active and the portal answers;
    an app-style FileChooser.OpenFile through the frontend D-Bus-activates
    vexyon-portal (its log: "vexyon-pick: the Vexyon shell is not running",
    no gtk fallback chosen for FileChooser), and a direct call answers
    `ua{sv} 2 0`; `vexyon-session stop` leaves vexyon-session.target,
    graphical-session.target and the portal inactive; under
    `setpriv --no-new-privs` a direct pkexec prints "pkexec must be setuid
    root", `vexyon-airdrop info` reports `"reason":"nnp","escape":true`,
    and `vexyon-airdrop off` (fake omdrop) runs with `NoNewPrivs: 0` and no
    setuid error; without setpriv the reason is empty.
  - `modules-gating` (the flake's test), passed (748 s).

### Not verified

- Nothing on the owner's hardware or a real Hyprland session: no Wi-Fi
  card / AWDL here, no iPhone, no HS80 MAX, no NVIDIA. Whether the playback
  nudge cures that dongle is a hypothesis built on its behaviour (the
  volume keys fix it) — not measured.
- The pkexec cause on the owner's machine is still unknown: none of the
  three detectable causes was reproduced on a real session (the VM shows
  the no_new_privs case and the escape working). If it persists, Settings →
  AirDrop now names the cause.
- xdg-desktop-portal 1.21+ itself was not run (our nixpkgs has 1.20.4); its
  `Requisite=`/`After=` lines were added by hand in the VM to reproduce the
  failure. A real browser/GTK app talking to the portal was not run (no
  graphical session in the container); the portal path was driven with
  busctl/gdbus/PyGObject clients instead.
- Arch: the installer section was run against a fake root, not on an Arch
  machine; `python-gobject` was not installed here.
- Seen once in the VM with two TCG VMs running at once: xdg-desktop-portal
  starts every backend it is configured for when it starts (25 s timeout)
  and vexyon-portal (Python) missed it, so that frontend instance had no
  FileChooser at all. Its interpreter + PyGObject start takes ~0.15 s warm
  in this container; not measured on the owner's machine.
- 2.4 GHz noise: advice only, nothing in Vexyon changes it.

## Session: AirDrop (new optional module "airdrop")

### Why (owner's request)

AirDrop with Apple devices in the shell, using
[omdrop-owl](https://github.com/t4t5/omdrop-owl); the name Apple devices show
is the host name; a module like VMs / recording that can be switched on and
off; a bar widget that is there by default with the module on, goes with the
module off, and can be moved or removed from the widget settings with the
module on; everything packaged with the shell on both platforms.

### What omdrop-owl is (read before touching this)

omdrop-owl is only the **radio half** of omdrop: AWDL in userspace through
OWL (C, built from jedbillyb/owl at a pinned commit + 10 patches) plus a root
helper, `omdrop-discoverable` (`start N | stop | status | peers | probe`),
reached through pkexec (polkit action `io.github.t4t5.omdrop-owl.discover`,
`allow_active=yes`). Its README requires the **omdrop plugin**
(netmojo-systems/omdrop-plugin, an Omarchy plugin): the `omdrop` CLI, the
receiver `airdrop-serve.py` (a systemd **user** unit started only for a
window) and identity handling. Nothing of either is resident: `omdrop on`
starts the receiver and the radio (OWL + a supervisor loop that re-announces
`_airdrop._tcp` every 3 s) for the window; omdrop's own transient timer runs
`omdrop off` at its end. Per Wi-Fi driver, `owl-profiles` decides the mode:
*shared* (Wi-Fi stays up; the AP must be on channel 6, 44 or 149) or
*exclusive* / *active-monitor* (Wi-Fi is down while visible — Intel iwlwifi
cards are all exclusive).

### Design

- **Session module** (like `recorder`), not a system one: there is no service
  to gate at boot. Off = no bar button, no panel, no Settings page and, if the
  computer is visible at that moment, `omdrop off --force` (radio and
  receiver stop). Stored in shell.json `airdrop.enabled` (default true),
  window length in `airdrop.minutes` (default 10; 0 = until turned off).
- **One entry point, `bin/vexyon-airdrop`** (shared). Before `on` it makes
  sure of three things the person never has to do: omdrop's setup (user unit,
  certificate; re-run when an update moved the plugin), the name = **short
  host name** (`/proc/sys/kernel/hostname`; set with `omdrop name` when it
  differs), and the folder = `xdg-user-dir DOWNLOAD` (~/Descargas in Spanish)
  when none was chosen — omdrop's default ~/Downloads may not exist and its
  hardened receiver unit fails on a missing ReadWritePaths. `info` = JSON for
  Settings: installed, version, host, helper, Wi-Fi interface/driver, its
  owl-profiles line (status, mode), allow-untested, and `omdrop doctor --json`.
  Everything else is handed to `omdrop`.
- **`bin/vexyon-omdrop-compat`** (shared): the Omarchy commands omdrop calls
  — `omarchy-notification-send` (notify-send; with `--exec` it waits up to 15
  min in a `systemd-run --user` unit for a click on the notification),
  `omarchy-launch-browser`, `omarchy-default-terminal` — and pacman's
  `vercmp` (NixOS only). Stand-ins named like that live ONLY in the plugin's
  own `vexyon/` directory, prepended to its PATH by one line patched into
  `bin/omdrop` (it re-runs itself from systemd units, so the PATH must live in
  the script). Nothing named `omarchy-*` reaches the user's PATH.
- **QML**: `services/AirDrop.qml` (lazy singleton; state from
  `omdrop status --json`, read when the pill is created, when the panel or
  Settings opens, after each action, and once at the window's end by a
  one-shot timer from `remaining`; device lookup `peers --json -n --stream`
  only while the panel's list is open, re-asked 3 s after each lookup ends,
  stopped when the panel closes; `send --pick --to MAC` with omdrop's
  progress sentences), `modules/AirDropPanel.qml` (LazyLoader: exists only
  while open), Settings → AirDrop page, pill `airdrop` in WidgetView
  (overlay2 = not visible, accent2Fg = visible, yellow = receiver up but radio
  not announcing; right click toggles), WidgetRegistry (catalog/barSection
  hide it with the module off; default layout and shell.json seed have it
  between memory and notifications), Modules (catalog, `airdropOn`, set();
  one-time `state.airdropWidget` migration adding the pill to existing
  layouts — a pill removed later stays removed). The most common radio
  sentences (no Wi-Fi card, Wi-Fi not connected, wrong channel, untested
  card) are translated (`AirDrop.say`); anything else shows upstream's
  English.
- **Notification center**: a row whose notification has a `default` action
  now invokes it on click (AirDrop: open the received file). Before, rows had
  no click at all and the server advertised actions it never ran.
- **Arch (`install.sh`, section "AirDrop")**: omdrop-owl cloned at commit
  `1183205` and built with **makepkg -sif** from its own PKGBUILD (pacman owns
  /usr/lib/omdrop, the polkit action, the NM unmanaged rule and the awdl0
  .link; the package's post_install reloads NM's conf); rebuilt only when the
  pinned commit changes (stamp `/usr/local/lib/vexyon/plugins/.omdrop-owl-commit`);
  skipped when `brcmfmac-awdl-dkms` (the Apple Silicon backend) is installed.
  omdrop cloned at `95ee625` (release 0.16.4) into
  `/usr/local/lib/vexyon/plugins/omdrop` (root-owned, swapped in whole),
  `/usr/local/bin/omdrop`, the compat helper as
  `/usr/local/lib/vexyon/vexyon-omdrop-compat`. git checks content against the
  commit ids (the pins). MOD_PKGS += `git base-devel hostapd libheif`; the
  rest of omdrop-owl's dependencies come through `makepkg -s`. ufw active →
  omdrop's own rule (TCP 8771 in on awdl0, fe80::/10 both ends); firewalld
  active → the same as a rich rule (permanent + runtime).
- **NixOS**: flake input `omdrop-owl` pinned to the same commit with
  `inputs.nixpkgs.follows = "nixpkgs"` (the repo keeps no flake.lock, so the
  URL carries the commit); its `nixosModules.default` imported by
  `nix/module.nix` (now `{ self, omdrop-owl }:`) and
  `services.omdrop-owl.enable = lib.mkDefault true` (helper, polkit, NM
  unmanaged, 8771 on awdl0 only, awdl0 .link, the udev rule that stops
  wpa_supplicant restarts). `nix/omdrop.nix` packages omdrop 0.16.4
  (`fetchFromGitHub`, hash computed from `git archive` of the pinned commit)
  as `$out/plugins/omdrop` with the PATH line (its tools, `/run/wrappers/bin`
  for the setuid pkexec, the stand-ins — plus `heif-convert` → libheif's
  `heif-dec`), the receiver unit's python and PATH, and libkeyutils by store
  path. `packages.omdrop` exported.

### Verified

- `bash -n` + shellcheck: vexyon-airdrop, vexyon-omdrop-compat (clean);
  install.sh (only the pre-existing SC2154).
- NixOS: `nix-instantiate --parse`; `nix build .#omdrop` (nixpkgs 26.05);
  full NixOS evaluation of the real module with the real omdrop-owl module
  (systemPackages carry omdrop-owl 0.2.0 and omdrop 0.16.4; NM unmanaged
  awdl0/mon0/awdlibss0/awdlap0; firewall 8771 on awdl0; the .link; polkit;
  bluetooth unchanged); **omdrop-owl built** with nixpkgs 26.05 (OWL + all
  10 patches compile). The owl and omdrop-awdl source hashes recomputed from
  git clones match upstream's package.nix exactly — the same method gave the
  plugin's hash.
- The CLI end to end against the built radio in the container (no Wi-Fi):
  `probe --json` → hardware false; `omdrop doctor --json` → "no Wi-Fi
  interface"; `vexyon-airdrop info` → installed, helper, doctor; as a
  non-root user, `vexyon-airdrop on 1` ran setup, set the name to the host
  name and the folder to ~/Descargas (from user-dirs.dirs), created the
  self-signed certificate and stopped exactly where the container has no
  user systemd / pkexec.
- Arch: the installer's pinned-checkout + plugin staging run for real (sudo
  stubbed, targets under a temp dir): patched PATH line in place, stand-ins,
  modes kept, idempotent second run, `omdrop version` = 0.16.4.
- QML in the lab (headless sway, Quickshell 0.3.0) with a fake `omdrop`:
  pill in the bar between memory and notifications; panel (doctor notice,
  toggle → `name`, `dir`, `on 10`, "Visible until HH:MM"); device lookup
  streaming names; send with progress, cancel button and "Sent …"; closing
  the panel stops the lookup (no process left); right click turns it off;
  Settings → AirDrop in Spanish; module off → pill gone and page collapsed,
  on → pill back in place; an old shell.json without AirDrop gets the pill
  once (before notifications, `state.airdropWidget` set); no QML warnings.
- **Resource cost** (lab, idle, shell RSS / PSS, two runs each): module on
  229.6 / 232.4 MB RSS, module off 228.7 / 230.9 MB — ≈ +1.5 MB, within
  run-to-run noise. Processes spawned in 30 s of idle: 0 with the module on,
  0 off; one `omdrop status` at startup with it on. While visible (not
  measurable here, no Wi-Fi radio): OWL and the helper's supervisor (root;
  the supervisor re-runs a python announcer every 3 s), the receiver (python,
  user unit) and omdrop's journal watcher — all only for the window.
- **NixOS VM test** (`modules-gating`, extended, run without KVM): **ALL
  GATING CHECKS PASSED** across its four boots. New at boot 1, with only
  `services.vexyon = { enable; user; }`: `omdrop`, `awdl-discoverable`,
  `send-to-peer`, `vexyon-airdrop` on PATH; omdrop-owl's polkit action
  installed; NetworkManager has `interface-name:awdl0` unmanaged; the
  firewall's start script opens 8771 on awdl0; `awdl-discoverable probe`
  says hardware false (the VM has no Wi-Fi); `vexyon-airdrop info` as alice
  = installed, helper, the "no Wi-Fi interface" item; `status --json` = not
  receiving; no OWL and no receiver process.

### Not verified

- **No real AirDrop transfer**: this environment has no Wi-Fi radio and no
  Apple device. Whether the owner's card works depends on omdrop-owl's
  table (Intel cards: exclusive mode, Wi-Fi off while visible; MediaTek
  MT7921/22 opt-in; Qualcomm failing).
- Arch: `makepkg` of omdrop-owl (no Arch mirrors here) — upstream builds the
  same PKGBUILD in `archlinux:base-devel` in CI; the ufw/firewalld rules; the
  receiver's hardened user unit and pkexec on a real session.
- The notification click → open path (the lab has no session D-Bus).
- The GitHub tarball hash of omdrop 0.16.4 against GitHub itself (tarballs
  are blocked here; computed from `git archive`, a method that reproduced
  upstream's two hashes exactly).

## Session: clean screenshots (no handles, border or tint in the saved image)

### Why (owner's report)

After dragging a region and pressing Space, the saved screenshot showed the
four corner handles, a bit of the border and the accent-coloured wash of the
selection. The look while dragging is wanted; the saved image must be the
bare region.

### Cause

`ScreenshotOverlay.capture()` unmapped the overlay (`Panels.close`) and ran
`vexyon-screenshot grab`, which slept 0.06 s and ran grim. Hyprland animates
layer surfaces (`hl.animation({ leaf = "layers", ..., style = "fade" })` in
the hyprland seed), so an unmapped layer keeps being drawn while it fades —
grim copied the fading frame, tint, border and handles included.

### What changed (shared files, byte-identical in both repos)

- `modules/ScreenshotOverlay.qml`: new `capturing` state. Space/Enter hides
  every visual (dim, frame, handles, tint, size pill, hint bar) while the
  surface stays mapped and fully transparent; a one-shot 120 ms `settle`
  Timer lets that empty frame reach the screen; then `vexyon-screenshot grab`
  runs as a `Process` and the overlay closes only when it exits (so the fade
  that follows animates an empty surface). A one-shot 5 s guard closes it if
  the grab hangs, so an invisible overlay can never keep the keyboard.
  Input, Esc and a second Space are ignored while capturing. Record mode
  (region recording) does the same: hide, settle, then `regionPicked` and
  close, so the first frames of the recording are clean too. The selection
  look while dragging is unchanged.
- `bin/vexyon-screenshot`: `grab` no longer sleeps (the overlay already
  waited and is transparent); comment updated.
- No Hyprland rule, no new package, no installation change (README not
  affected). Both timers are one-shot and only run after Space/Enter; nothing
  resident.

### Verified

- `bash -n` and `shellcheck` on `vexyon-screenshot`.
- Lab (headless sway, pixman, Quickshell 0.3.0, grey background): overlay
  opened on a preselected 400×250 box (tint, border, handles, size pill and
  hints visible as before), Space pressed with wtype. The saved PNG is
  pixel-identical to a grim of the same region without the overlay (no
  accent pixel at all); a full-screen grab 60 ms after Space (overlay still
  mapped) shows nothing of it; after the grab the overlay is closed. Ran
  twice in a row: the second open shows the selector normally again.
- Sync check: the only DIFF lines are the platform-specific files.

### Not verified

- On Hyprland itself (the lab compositor has no layer fade, so the old bug
  does not reproduce there; the new flow keeps the overlay mapped and
  transparent during grim, which is what the lab measured).
- Region recording through the new path (code path reviewed, not run).

## Session: VM 3D on the GPU, one-sided sound at login, user folders in the shell's language, recorder (system + mic, window, size, fps), Super+R

### Why (owner's report, NixOS on a Lenovo Legion: Intel iGPU + RTX 5070, supergfxctl Hybrid and dGPU-only)

1. "The dedicated-GPU button in the VMs does not work" (Hybrid and dGPU-only).
2. User folders: created at install in the wrong language. Wanted: in the
   shell's language, once, after the language is picked, never again (not on
   a rebuild/switch, not on a reinstall).
3. At login, sound came from one side only until the volume was moved.
4. Super+R must open the recorder (when its module is on), Super+Shift+C the
   calculator — as defaults.
5. The recorder could not record system sound and the microphone together;
   add resolution, frame rate, and recording a workspace / the whole screen /
   one app window.

### 1. VMs: Start with 3D acceleration

**Root cause.** The button only put the *viewer window* (virt-viewer) on the
dGPU. The VMs the manager creates use SPICE without GL, so spice-gtk paints on
the CPU: nothing used the GPU (this was measured and written in the session
that added the button). In dGPU-only mode `vexyon-gpu-detect offload` said
`none` (static-nvidia), so there was not even a button.

**What it does now.** "Start with 3D acceleration" (hybrid: "Start with 3D
(dedicated GPU)") starts the VM ONCE with:

- `<video><model type='virtio' heads='1' primary='yes'><acceleration accel3d='yes'/>`
  → QEMU `virtio-vga-gl` (virgl);
- `<graphics type='egl-headless'><gl rendernode='/dev/dri/renderDN'/>` on
  the chosen GPU → QEMU renders the guest's OpenGL there;
- the existing SPICE display kept, without GL: QEMU copies finished frames to
  it, so virt-viewer needs no GPU and no cross-GPU buffer import (the thing
  that breaks SPICE GL between an iGPU compositor and a dGPU).

Transient, by design: `virsh dumpxml --inactive NAME | vexyon-vm-xml gpu3d
NODE | virsh create /dev/stdin`. With the same name and UUID libvirt starts
the defined domain with that XML for this run only. Measured (libvirt 12.2):
live config virtio, saved definition qxl before and after (byte-identical
`dumpxml --inactive`), next plain Start qxl. A VM with a managed-save state is
refused with a message (create would ignore the saved state).

| file | change |
|---|---|
| `bin/vexyon-gpu-detect` (both repos, same `offload` block) | new `render=` (the GPU's render node) and state `main`: the dGPU already is the main GPU (static-nvidia, static-none, a lone NVIDIA). `env`/`lua`/`is-igpu` untouched |
| `bin/vexyon-vm-xml` | new `gpu3d <render node>` filter |
| `services/Vm.qml` | `start(name, true)` = transient 3D start; `openViewer(name)` no longer takes the dGPU env (nothing to offload); `dgpu.render`, `dgpu.gl3d` (libvirt `domcapabilities` lists `egl-headless`, asked only when there is a GPU to offer); errors explained (`humanizeError`) |
| `modules/VmManager.qml` | one button (the two old ones removed), explanation line, greyed with the reason when not possible |
| `nix/module.nix` (NixOS) | with `services.xserver.videoDrivers` containing `"nvidia"`: `virtualisation.libvirtd.qemu.verbatimConfig = mkDefault` NixOS's own `namespaces = []` + `cgroup_device_acl` = libvirt 12's built-in list + `/dev/nvidiactl`, `/dev/nvidia0`, `/dev/nvidia1`, `/dev/nvidia-modeset`, `/dev/nvidia-uvm`, `/dev/nvidia-uvm-tools` |
| `install.sh` (Arch) | same list appended to `/etc/libvirt/qemu.conf` when the NVIDIA driver is present (`/proc/driver/nvidia` or `nvidia-utils`) and no `cgroup_device_acl` line exists |

Why the device list: the proprietary NVIDIA EGL (used by QEMU through GBM on
the render node) also opens `/dev/nvidiactl` and `/dev/nvidiaN`; libvirt's
device cgroup for QEMU only allows its built-in list (null, full, zero,
random, urandom, ptmx, userfaultfd — read from the libvirt 12.2 binary) plus
the render node. libvirt ignores entries that do not exist ("Ignoring
non-existent device"; a VM started fine in the lab with the NVIDIA entries
and no NVIDIA). NixOS's QEMU (`qemu_kvm`) has `virtio-vga-gl` and
`egl-headless`, links virglrenderer 1.3.0, mesa libgbm (backends from
`/run/opengl-driver/lib/gbm`, where the NVIDIA module puts its GBM backend)
and loads EGL through libglvnd.

Also fixed in passing (pre-existing): the Start command waited for the
display after `;`, so a failed `virsh start` waited 10 s and exited 0 — the
error was shown but the action counted as done and the viewer opened on a
stopped VM. Now `&&`: a failure ends at once.

### 2. User folders: once, in the shell's language

- `vexyon-fm-helper user-dirs-init en|es` (new): only if
  `~/.config/user-dirs.dirs` does not exist, creates Desktop/Downloads/
  Templates/Public/Documents/Music/Pictures/Videos/Projects (xdg-user-dirs
  0.20's set; Spanish = xdg-user-dirs' own es translation, read from its
  `.mo`: Escritorio, Descargas, Plantillas, Público, Documentos, Música,
  Imágenes, Vídeos, Proyectos), writes `user-dirs.dirs` and
  `user-dirs.locale`, and the shell's own folders inside them
  (Wallpapers/Screenshots/Recordings, or Fondos de pantalla/Capturas de
  pantalla/Grabaciones de pantalla). Always writes `user-dirs.conf`
  `enabled=False` unless the user has one.
- `places` (file manager) no longer runs `xdg-user-dirs-update`: listing
  never creates anything.
- `Places.initUserDirs()` + `shell.qml`: runs when `state.firstRun` becomes
  false (the welcome screen closed, so the language just picked there) or,
  on an install already past it, at the first start of this version. Mark
  `state.userDirsInit` in shell.json, set only after the helper answered. The
  shell's folder settings (`behavior.wallpaperDir`, `behavior.screenshotDir`,
  `recording.dir`) follow the new folders only if still at the seed values.
- Installers: no more `mkdir ~/Pictures/Wallpapers ~/Pictures/Screenshots`
  (Arch install.sh; NixOS vexyon-seed did it at EVERY login). Both write
  `user-dirs.conf` `enabled=False` while the user has no folders yet, so
  `xdg-user-dirs-update` (run at login by Arch's xdg-user-dirs package, or by
  anything that processes XDG autostart) cannot create them in the system
  language before the welcome screen.
- Measured with the real `xdg-user-dirs-update` 0.20: with `enabled=False`
  nothing is created or reassigned; without it, a deleted folder is
  "reassigned to homedir" and `Projects` appears.

### 3. Sound from one side only after login

Not reproducible here (no Legion, no hardware mixer). What a volume change
does, which fixed it for the owner: PipeWire rewrites the device route for
every channel. `Audio.qml` now does that write itself, once per default output
per session, when the channel volumes are known: a channel at < 1% while
another is > 5% → every channel to the playing one's level; otherwise the
same per-channel values −0.01 and back. Two findings while building it:

- Quickshell's `volume` setter scales the channels to a new AVERAGE keeping
  their ratio: on [0.50, 0.00] it gave [1.00, 0.00] — louder and still
  one-sided. Only `volumes` (per channel) is used.
- Written back to back, the second write was dropped (it matched the value
  Quickshell still held) and nothing reached PipeWire. Phase 2 now runs when
  PipeWire reports phase 1 (or after 1 s). Measured with real PipeWire 1.6.6:
  [50%, 0%] → [50%, 50%]; [60%, 40%] and [35%, 35%] → unchanged after the
  round trip, phase 1 confirmed by PipeWire in both. Muted or at 0 → left
  alone. The OSD ignores it (`Audio.settling`).

### 4. Shortcuts

- Seeds (`shell.json`, `share/vexyon/defaults/keybinds.json`): recorder on
  Super+R. Super+Shift+C → calculator was already the default.
- Migration `recorder-super-r` (Arch `install.sh`, NixOS `vexyon-seed` — the
  same Python): moved once from Super+Shift+V or Super+Shift+R, only if
  Super+R is free. Tested on six configurations with both scripts.
- `config/hypr/vexyon-keybinds.lua` (seed, both repos) regenerated with the
  bridge's own `build_keybinds_lua`: it lacked 11 binds.
- With the Screen recording module off, Super+R opens Settings → Screen
  recording (unchanged behaviour of the recorder shortcut).

### 5. Recorder

| file | change |
|---|---|
| `services/Recorder.qml` | `audio` adds `both`; `resolution` (native/1440/1080/720), `fps` (auto/60/30); `startWindow()`, `windowRect()` (Hyprland IPC geometry, clipped to the window's monitor in logical coordinates, rotation handled), `recordableWindows()` (windows on a workspace that is showing); wrapper loads/unloads the mix |
| `modules/RecorderPanel.qml` | screen tiles name their workspace; Window tile → window list step; Quality chips; W key |
| `modules/Settings.qml` | Sound gains System + microphone; Size; Frame rate |
| `services/Audio.qml` | `vexyon_rec_*` nodes hidden from the volume panel |

- System + microphone: null sink `vexyon_rec_mix` + loopback of system sound
  (`stream.capture.sink=true`, follows the default output) + loopback of the
  default source, loaded by the wrapper only while recording, unloaded when
  wf-recorder ends and by the stop watcher if the shell dies (tested:
  wrapper killed mid-recording → valid 2.7 s file, 0 modules left). If the
  mix cannot be set up, the recording does not start and says why.
- Size: `-F scale=-2:'min(ih,H)'` (only down, even width). Fixed fps:
  `-r N -D`. Without `-D` a still screen gave the fps filter no frames and
  at stop the MP4 stayed unfinished (262 bytes, measured); with `-D` a still
  screen recorded 119 frames in 4 s at 30 fps and stopped in 0.1 s.
- Window: wf-recorder captures outputs, not windows, so a window is its area
  at the start (the UI says so). Workspace: a screen tile records the screen
  showing it.

### How it was verified (lab: cloud container, headless sway, Mesa llvmpipe, real PipeWire/WirePlumber/pipewire-pulse, real libvirt 12.2 + QEMU 10.2.4 TCG)

- Recorder, through the real shell UI (keys sent with wtype, settings over
  IPC): panel with the new options, Window step (empty list here: sway is not
  Hyprland), recording of the screen at 720p/30 fps with System + microphone
  → 1152×720, 219 frames in 7.3 s, AAC with the microphone tone (440 Hz)
  −12.6 dBFS and the system tone (880 Hz) −10.8 dBFS, control −72 dBFS; 3
  modules and wf-recorder during, none after. `windowRect()` unit-tested on
  nine window/monitor cases (inside, clipped, scaled 1.6, rotated, hidden,
  tiny).
- Audio settle: real Audio.qml against real PipeWire, three channel layouts
  (above).
- User folders: real shell, three cases — new install in Spanish (nothing
  while the welcome screen is open; Spanish folders + subfolders after; config
  updated), new install in English, existing install (created once at
  start). Second start with two folders deleted: not recreated.
- Shortcuts: migration on six configurations, NixOS and Arch versions.
- VMs: `vexyon-gpu-detect offload` on six fake layouts in both repos
  (hybrid → on/renderD129; MUX both GPUs → main; MUX NVIDIA only → main;
  NVIDIA tower → main; Intel only → none; Intel + supergfxctl Integrated →
  off). Through the real shell: detection `on`, `gl3d=1`; "Start with 3D" on
  a lab domain → QEMU started with egl-headless and `virtio-vga-gl` and failed
  as expected here ("egl: no drm render node available": the container has no
  GPU), the explained error shown, the action not left busy, the definition
  unchanged; a plain Start afterwards ran normally. The VM manager shows the
  new button and line. libvirt's generated QEMU command line:
  `-display egl-headless,rendernode=… -device virtio-vga-gl -spice …`.
- NixOS: `nix build` of the package (all QML byte-identical to the repo);
  full system evaluation with and without `videoDrivers = [ "nvidia" ]` and
  with a user `verbatimConfig` (the user's wins).
- Static: pyflakes (helpers, bridge), `bash -n`, shellcheck (same counts as
  before), i18n check 0 missing, parity loop (only the allowed files differ).

### Not verified

- **No real GPU here**: 3D rendering on the RTX 5070 (virgl through the
  NVIDIA EGL/GBM driver inside QEMU) was not run — only up to QEMU asking for
  the render node. Whether the NVIDIA proprietary driver needs more than the
  device list (it may, e.g. a newer nvidia-egl-gbm) is unknown until tested
  on the Legion. Intel/AMD (Mesa) render nodes need no extra device.
- The one-sided sound: the fix repeats what the owner's volume change did;
  the actual cause on the Legion (WirePlumber state vs amplifier) was not
  observed. If it persists, `wpctl inspect @DEFAULT_AUDIO_SINK@` right after
  login will tell.
- Window recording and the workspace label need Hyprland (lab: sway).
- Arch: not run (repositories blocked from this container); `qemu-desktop`
  is assumed to include the GL display modules.
- NixOS boot VM test (`modules-gating`): still running (software emulation, no KVM, ~10 min) when this was committed; its result is added below in a follow-up commit.
  - Result (follow-up): **passed** — `nix build .#tests.x86_64-linux.modules-gating.driver` with this tree, run without KVM: four boots, test script finished in 640 s, exit 0. The VM has no NVIDIA, so it checks that the module and its gating are unchanged, not the new `cgroup_device_acl`.

## Session: resource audit — RAM, CPU, disk; dead code (both repositories)

### Why

The owner asked for an audit of the whole shell on both repositories: use as
little RAM, CPU and disk as possible and remove code that does nothing,
without losing any feature ("si algo funciona tiene que seguir funcionando").

### Method

Lab: Quickshell 0.3.0 under headless sway (Mesa llvmpipe), a fresh `$HOME`
with the default `shell.json` (onboarding off). After 25 s of settling,
120 s idle: CPU ticks of the shell process, PSS/RSS from `smaps_rollup`, and
every `execve` of the shell and its children (`strace -f`). Then the same with
every monitor pill on the bar and fake sysfs/tools (backlight, hwmon, Caps
Lock LED, `brightnessctl`, `nmcli`) to exercise each changed path.

Static audit of every `Timer`, every `Process` with `running: true`, every
resident process (the bridge), every singleton created at startup and every
eager window. The baseline showed all 720 process starts in 120 s came from
`SystemStats` (a bash pipeline every 2 s: cat ×5, tail, grep, dirname, df
per tick).

### What changed

| file | change |
|---|---|
| `services/SystemStats.qml` | CPU, memory and network from `/proc/stat`, `/proc/meminfo`, `/proc/net/dev` read with `FileView` inside the shell (no process). Disk (`df -P /`) and temperatures only while something shows them: new refcounts `diskWatchers` / `tempWatchers` beside `watchers`. hwmon sensors are listed once when the first temperature consumer appears, then read in-process; same name classification (coretemp/k10temp/zenpower/cpu, amdgpu/i915/intel, nvidia). Same 2 s cadence, same deltas. |
| `modules/WidgetView.qml` | `MonPill.needs` ("disk"/"temp") registers the extra refcounts; the network pill registers `Network.watchers`; the VPN pill does one `nmcli -t -f TYPE,ACTIVE connection show` + `ip -brief link show type wireguard` pass (3 processes per 6 s tick instead of up to 7), same up/down/none result. |
| `modules/SystemMonitorPanel.qml` | registers all three `SystemStats` refcounts while open; process list runs `ps` directly (1 process per 2.5 s tick instead of 3), first 12 rows cut in JS. |
| `services/Brightness.qml` | `brightnessctl -m` once (device, class, max); the level is then read from `/sys/class/<class>/<device>/brightness` every 3 s in-process. Was bash + brightnessctl + awk + tr every 3 s (~80 processes/min) on every laptop, since `Osd.qml` creates the singleton at startup. Writes still go through `brightnessctl`. |
| `services/Network.qml` | the 5 s `nmcli` poll runs only while `watchers > 0` (network pill, Quick Settings, network panel, Settings network page all register). Before it was `running: true`: one open of the network panel kept it alive all session. |
| `services/KeyboardState.qml` | layout: no 4 s poll; refresh on Hyprland `activelayout` / `configreloaded` events and when a consumer appears. Caps Lock: the LED file is found once per consumer and read in-process every 500 ms; if it vanishes (keyboard unplugged, new `inputN` on replug) it is looked up again every ~10 s, as the old glob did on each tick. |
| `modules/Settings.qml` | the page `Loader` is `active: win.everShown`: no page is built at login; after the first open it stays alive while closed, exactly as before (destroying it on close would kill its running processes — tested: destroying a `Process` kills its child, e.g. a Wi-Fi `nmcli … connect`). |
| `modules/QuickSettingsPanel.qml`, `modules/NetworkPanel.qml` | register `Network.watchers` while open. |
| `modules/CalendarPanel.qml` | removed a looping "drift" animation that never had an effect: its `Translate { y: parent.drift }` reads `parent`, which a `Translate` does not have (runtime warning "Unable to assign [undefined] to double"); it ran every frame while the panel was open. The horizontal parallax `Translate` stays; the panel looks exactly as before. |
| `bridge/vexyon-bridge.py` (both repos, same edit; the files differ elsewhere for platform reasons) | waits on inotify (libc via ctypes, stdlib only; no `ctypes.util`, which spawns processes) on `~/.config/vexyon` for `IN_CLOSE_WRITE`/`IN_MOVED_TO`/`IN_CREATE`, instead of `stat` every 0.5 s (~170 000 wake-ups a day). The directory is watched, not the file, so atomic writes (tmp + rename) are seen. Other files in the directory are filtered by the existing mtime/content check. If the directory is moved or deleted (`IN_MOVE_SELF`/`IN_IGNORED`), or inotify is unavailable, it falls back to the old 0.5 s poll. |
| `services/I18n.qml` | removed 12 keys no code uses (stale VM sentences, "Rebuild", "Networks", "Network link", "Videos"); added the 3 that were missing (`Bridged`, `Yes`, `No`). |
| `services/Audio.qml`, `services/Vm.qml` | removed unused `nodeVolume`, `reboot_`, `setUsbRedir`. |
| `config/vexyon/bridge/__pycache__/*.pyc` | were committed by mistake: removed; new `.gitignore` (`__pycache__/`, `*.pyc`). |
| `assets/screenshots/*.png` → `*.webp`, `README.md` | README screenshots 19 MB → 1.3 MB (WebP q92, same 2561×1441; mean per-channel difference ~1/255, not visible). Not installed by either installer (`nix/package.nix` already filtered `assets`), but a NixOS flake input is the whole source tree, downloaded and kept in the store on every update. Git history keeps the old PNGs (history is never rewritten). |

All shared files are byte-identical in both repositories (AGENTS.md loop:
only the allowed platform files differ).

### Measured (lab)

| | before | after |
|---|---|---|
| default bar, 120 s idle: processes started | 720 | **0** |
| default bar, 120 s idle: shell CPU time | 6.12 s (612 ticks) | **0.31 s** (31 ticks) |
| default bar: PSS | 219 MB | 222 MB (no change; noise between runs is ±40 MB under llvmpipe) |
| all monitor pills + network/VPN/Caps/brightness, 30 s steady state: processes | 537 (cat 184, bash 102, head 66, grep 45, …) | **54** (nmcli 17, df 15, bash 6, awk 6, sh 5, cat 5) |
| bridge idle | `stat` every 0.5 s | blocked in `read()`, 0 wake-ups |

RAM: the windows built at startup (Launcher, Settings, wallpaper picker, power
menu, tray menu, screenshot overlay, monitor-revert dialog) were measured one
by one (shell.qml line removed) three times each: no difference above the
run-to-run noise (153–234 MB for the same tree). Hidden layer-shell windows
have no surface or buffers; only their QML objects exist. They were left
eager, because building them on first open would add latency to the first
Super+Space, power menu, screenshot, etc. Only the Settings page (26 theme
cards) was deferred, since it costs nothing to open later.

### How it was verified

- Lab functional run with fake sysfs and tools, values checked with probes
  added only to the lab copy: CPU/RAM pills update every 2 s; disk 76 %;
  CPU/GPU temperature 45/52 °C and 61 °C after changing the sensor;
  brightness 50 % → 80 % after writing the sysfs file (OSD path); Caps Lock
  on/off, then LED moved to another `inputN` (replug) and found again; VPN
  pill grey → green; system monitor (cells + process list), Quick Settings,
  network panel, Settings (first open, reopen, opened directly at Network and
  at Modules), launcher, calendar and the other panels, lock/unlock. No QML
  warnings other than the lab's missing Hyprland/swww/D-Bus.
- Bridge: in-place write, atomic write, unrelated file, `touch` with same
  content (no regeneration), directory moved away and recreated (falls back
  to polling and still regenerates); `strace` shows no syscalls while idle.
  The packaged NixOS bridge (`nix build`) also starts in inotify mode and
  regenerates on an atomic write.
- `nix build .#packages.x86_64-linux.default` (nixpkgs nixos-26.05) and a full
  NixOS evaluation of `nix/module.nix` (toplevel drvPath). pyflakes and
  `py_compile` on both bridges.
- `nmcli -t -f TYPE,ACTIVE connection show` field names checked against the
  nmcli binary; the parser tested on no-VPN, VPN down, WireGuard up, and no
  NetworkManager (wg-quick only) outputs.

### Not verified

- Real hardware: no real backlight, hwmon, Caps Lock LED, AMD dGPU runtime
  power state or NetworkManager VPN in the lab (all faked); not run under
  Hyprland (the layout-event path needs Hyprland: `activelayout` and
  `configreloaded` are standard Hyprland socket2 events, but not observed
  here).
- Not run on Arch/CachyOS (no installer change; the bridge uses only glibc's
  `inotify_init1`/`inotify_add_watch`).
- GitHub rendering of the WebP screenshots (GitHub supports WebP in README
  images; not checked after the push).

## Session: File Manager — system clipboard between windows, XDG user folders, folder icons, sidebar bookmarks

### Why

Four requests for the File Manager (Super+E), one of them a bug:

1. **Copy/paste between two File Manager windows did not work.** Root cause:
   `FileManager.qml` kept copied files in two properties of the window itself
   (`clipPaths` / `clipMode`). Every Super+E creates a new `FloatingWindow`
   instance, each with its own empty copy of those properties, and nothing was
   ever written to the Wayland clipboard — so another window, another process
   or another file manager had nothing to paste.
2. The sidebar's places were hard-coded English paths (`~/Documents`,
   `~/Pictures`…), wrong on any translated system (`~/Documentos`).
3. Folder icons: a symbol on the user folders and a way to choose one for any
   folder.
4. Sidebar bookmarks: add (right-click, drag), reorder, remove.

### What changed

| file | change |
|---|---|
| `config/vexyon/bin/vexyon-fm-helper` (new, Python, on demand) | system clipboard (`clip-set` / `clip-get` / `clip-done`), XDG user folders + bookmarks (`places`, `bm-add`, `bm-remove`, `bm-move`, `bm-moved`), folder icons (`icons`, `icon-set`, `icon-image`, `icon-reset`, `icon-moved`, `icon-adopt`). One call, one line of JSON, exit. |
| `config/vexyon/bin/vexyon-fm-xfer` | `--keep-both` (new name instead of skipping), `--copy-word` (translated "copy"), pasting into the source folder duplicates as "name (copy).ext" / "(copy 2)" (`.tar.gz` kept whole), a folder is never copied/moved into itself (`@@ERR … @self`), top-level conflicts reported as `@@CONFLICT <source>`; move counters fixed so a conflict elsewhere does not keep a cross-filesystem move's sources. |
| `config/vexyon/services/FmHelper.qml` (new) | runs the helper: one short-lived `Process` per call (two windows never share one), callback with parsed JSON; a binary that cannot start still answers (127). |
| `config/vexyon/services/FileClipboard.qml` (new) | the clipboard state every window shares (mode, paths, cut set) — refreshed on request only. |
| `config/vexyon/services/Places.qml` (new) | XDG user folders (built-in sidebar rows) + bookmarks; XDG key → default symbol. |
| `config/vexyon/services/FolderIcons.qml` (new) | the 260-symbol library (19 categories), the per-folder choices, default symbols, inode index for renames done elsewhere, theme-aware ink colour. |
| `config/vexyon/components/FolderGlyph.qml` (new) | the item glyph + the symbol composited on the folder body (measured from the real font, so it lands right at every size/zoom). |
| `config/vexyon/modules/FolderIconPicker.qml` (new) | the "Customize Folder Icon" dialog. |
| `config/vexyon/modules/FileManager.qml` | system clipboard; XDG places; bookmarks section (scrollable sidebar, Trash pinned at the bottom), drop between rows = bookmark, drag rows to reorder, sidebar context menu; context-menu entries (Paste into Folder, Add to / Remove from Sidebar, Customize Folder Icon…); Ctrl+D; image-pick mode for custom icons; notices and "Keep both" on the transfer cards; `find` also prints `%D:%i` of each folder; listing at `/` no longer builds `//name` paths; renames/moves made in Vexyon carry icon and bookmark along; a transfer whose helper cannot start now says so instead of "working out how much there is…" forever. |
| `config/vexyon/services/I18n.qml` | Spanish for every new string, the 19 categories, the 256 symbol names and the helper's error messages. |
| `install.sh` (Arch) / `nix/module.nix` + `nix/package.nix` (NixOS) | `xdg-user-dirs` (package + helper wrapper PATH on NixOS). |
| `README.md` (both), `CHANGELOG.md` | features, dependency, a "File manager" section (clipboard lifetime, where data is kept). |

All files under `config/vexyon/` are byte-identical in both repositories
(checked with the AGENTS.md loop: only the allowed platform files differ).

### How it works

**Clipboard (item 8).** Ctrl+C / Ctrl+X / menu → `clip-set`: the selection as
`text/uri-list` (RFC 2483, CRLF, every path percent-encoded from its bytes, so
spaces, `#`, `%` and Unicode survive) served by `wl-copy --foreground` started
in its own session — it outlives the window and a shell restart and exits by
itself when anything else is copied (wl-copy also offers the same text as
`text/plain`, so pasting into a terminal still gives the URIs). Ctrl+V →
`clip-get` reads the clipboard as it is now: `x-special/gnome-copied-files`
(Nautilus/Thunar/Nemo copy or cut), `text/uri-list` (+ Dolphin's
`application/x-kde-cutselection`), or `text/plain` made only of `file://`
lines (a file list picked again from the clipboard history). A Vexyon cut is
recorded in `$XDG_RUNTIME_DIR/vexyon/fm-clipboard.json` with the PID of the
wl-copy that serves it; it is a cut only while that wl-copy is alive and the
clipboard holds exactly those URIs (NixOS's wrapped `.wl-copy-wrapped` is
recognised). Anything else is a copy, which can never lose data. After a cut
is pasted, `clip-done` clears the clipboard only if it still holds that cut.
The transfer itself is the existing `vexyon-fm-xfer` (progress, no
overwrite, source deleted only after a complete move). No polling: the shared
state is refreshed when a window opens, when a context menu opens, on our own
copy/cut and on paste.

**XDG folders (items 2, 7).** `places` parses `user-dirs.dirs` (`$HOME/…` and
absolute values, shell escapes, `=$HOME` meaning "disabled"); if the file does
not exist it runs `xdg-user-dirs-update` once — the standard tool, which only
creates what is missing. The sidebar shows Home + Desktop, Documents,
Downloads, Pictures, Music, Videos that exist, labelled with the real folder
name. Read when a window opens, so a folder created later appears then.

**Folder icons (items 1, 3, 4).** Symbols are Material Design glyphs of the
Nerd Font the shell already installs (U+F0001–U+F1AF0, verified present in
JetBrainsMono Nerd Font 3.4.0): no icon pack. Drawn with the proportional
build ("JetBrainsMono Nerd Font Propo") so they centre exactly, on the
folder's front panel, sized from the folder glyph's measured ink. Colour:
`onAccent`, or whichever of `base` / `text` contrasts more when `onAccent` is
under 3:1 against the folder colour (WCAG) — computed from theme tokens, so it
re-tints live. A custom image sits on a small disc of the theme's `base`.
Defaults: Desktop monitor, Documents document, Downloads arrow, Pictures
image, Music note, Videos play, Templates pencil-ruler, Public share,
Projects (xdg-user-dirs ≥ 0.19) braces, Home house in the grid (the sidebar
keeps its usual house). Choices live in
`~/.local/share/vexyon/folder-icons.json` keyed by path **with device+inode**:
a rename/move made by Vexyon updates the key (`icon-moved`, also across file
systems); a rename made by another program on the same file system is found
at the next listing (`icon-adopt`: same inode, old path gone). Custom SVGs are
untrusted input: DTD/entities rejected, parsed and rebuilt from an allowlist
(no script, style, foreignObject, image, a, animation, event attributes,
external `href`/`url()`); PNGs checked (signature, ≤ 4 MiB, ≤ 4096×4096);
only the sanitised copy in `~/.local/share/vexyon/folder-icons/` is loaded,
and unused copies are deleted. Nothing is written inside the folders; no root.

**Bookmarks (items 5, 6).** The GTK bookmarks file
(`~/.config/gtk-3.0/bookmarks`), the one GTK file choosers, Nautilus, Thunar
and Nemo share — there was no Vexyon mechanism to reuse, and this one makes
Vexyon's bookmarks show up in every GTK file dialog. Every change re-reads the
file under a lock and rewrites it atomically; lines Vexyon cannot show
(`sftp://`, `smb://`) and custom labels are kept; duplicates and the built-in
places are refused. Dropping folders **between** sidebar rows (or on the
"Drop a folder here" slot) adds bookmarks at that position — never a move or
copy; dropping **on** a row still moves into it, as before. Works from the
same window (internal gesture) and from another window/app (Wayland drop on
the sidebar). Reorder by dragging a bookmark; the sidebar's context menu has
Open, Customize Folder Icon…, Move up/down, Remove from Sidebar (removes the
line only). A bookmark whose folder disappeared stays, dimmed, until removed.

**No bloat (item 9).** Classified **on demand** (like file transfers): no
module, no daemon, no watcher, no timer. The helper runs only when asked and
exits; the only process left behind is the `wl-copy` that serves a file list
while it is on the clipboard — the same thing any `wl-copy` or Wayland app
does, gone as soon as something else is copied. The file manager's own
singletons live in the shell process only after the first Super+E.

### Verification (what was actually run)

Lab: headless sway 1.12 + Quickshell 0.3.0 (Mesa llvmpipe), wl-clipboard
2.3.0 and xdg-user-dirs 0.20 from nixpkgs, a lab-only virtual pointer
(zwlr_virtual_pointer) and `wtype` for real input; a test `$HOME` with
**Spanish** user folders (`Escritorio`, `Documentos`, `Descargas`, `Imágenes`,
`Vídeos`…) plus an English `Documents` that must NOT get a symbol. Two (or
three) File Manager windows of the same shell.

Clipboard — all with two windows on different folders:
1. Copy (multi-selection: a file with a space, a folder with a subfolder, a
   symlink to `/etc`) in window A → paste in B: copied recursively, the
   symlink recreated as a link (not followed), sources intact. Clipboard
   offers `text/uri-list` + text types, CRLF, percent-encoded.
2. Cut (file `mover ñ.txt` + folder) in A → paste in B: moved, sources gone,
   clipboard empty afterwards, A shows cut items dimmed before the paste.
3. Same with **real keys** (Ctrl+C in A, Ctrl+V in B; Ctrl+X in A, Ctrl+V in
   B; Ctrl+A) — pass.
4. Paste into the same folder twice: `keep (copy).txt`, `keep (copy 2).txt`.
5. Paste where the name exists: skipped, card "already existed" with **Keep
   both** → clicked with the real pointer → `keep (copy).txt`, original
   untouched.
6. Folder into itself: refused, red notice; nothing copied.
7. Another program's copy (`wl-copy -t text/uri-list`) → pasted.
8. Another program reads ours (`wl-paste`) → correct uri-list.
9. GNOME-style cut (`x-special/gnome-copied-files` "cut") → moved, clipboard
   cleared.
10. Copy in A, **close A**, open a new window, paste → works; and after a
    **full shell restart** the new process still sees and pastes it.
Also: source deleted before pasting → "No such file or directory" card;
read-only destination (ro bind mount) → "Read-only file system" card;
`sftp://` mixed with `file://` → local part pasted, the rest reported;
`text/plain` made of file URIs → pasted. Helper unit tests: cut marker
invalidated when anything else is copied, PID check with NixOS's wrapper.

XDG: localized folders resolved; English `Documents` not treated as one;
`Música` created while the shell ran → appears in the sidebar and gets its
symbol at the next window; no `user-dirs.dirs` → `xdg-user-dirs-update` ran
once, second call does nothing; escaped quotes, absolute path, `=$HOME/` and a
relative (invalid) value handled.

Icons: defaults in grid and list; picker (search "game" → 15 results, select,
preview, Apply with real clicks) → persisted; overriding an XDG default and
Reset; rename in Vexyon, move in Vexyon (cut/paste), rename outside Vexyon
(`mv`), move to another file system (tmpfs) and back — the icon followed every
time; custom PNG via the image-pick mode (double-click) → shown on its disc;
hostile SVG → scripts/styles/foreignObject/images/handlers/external URLs
stripped; entity bomb, oversized PNG, fake PNG rejected with a message;
change in one window shows in the other at once; persisted across shell
restart. Themes: crimson-voltage, White, Catppuccin Latte and a test theme with
a very pale accent — symbol readable in all; computed contrast ≥ 3.68:1 for
all 26 bundled themes.

Bookmarks: pre-existing GTK file with an `sftp://` line, a built-in path and a
labelled bookmark → shown correctly, all lines kept through every change; Add
to Sidebar from the context menu (real right-click/click) for `Ñandú #1 100%`
(stored percent-encoded); duplicate and file refused with a notice; drag from
the grid between two bookmarks → insertion line + "Add to Sidebar" ghost →
bookmark at that position, folder not moved; drag onto a bookmark → moved into
it (old behaviour); drag-reorder; Remove from Sidebar (real clicks) → line
gone, folder intact; drag from window A onto window B's sidebar (Wayland
drop) → bookmark; rename of a bookmarked folder in Vexyon → bookmark and icon
follow; folder deleted outside → bookmark shown dimmed; second window updated
at once.

Performance: a folder with 6000 entries (3000 folders) listed and shown in
≈ 140 ms in the lab; shell RSS +10 MB; no helper process left running after
any test.

Static/build: `py_compile` + `pyflakes` clean on both helpers; `bash -n` and
shellcheck on `install.sh` (same single pre-existing warning as before);
`nix-instantiate --parse` of both Nix files; `nix build` of the package (the
helper's wrapper carries wl-clipboard 2.3.0 and xdg-user-dirs 0.20, and the
store-built helper ran with `PATH=/usr/bin:/bin`); a full NixOS evaluation with
the module (toplevel derivation produced, `xdg-user-dirs` in systemPackages);
I18n check: every new key translated.

### NOT verified

- **Hyprland itself and real hardware.** All runtime tests ran on headless
  sway; Super+E, Hyprland's DnD handling and HiDPI scale > 1 were not run.
- **Arch / CachyOS** only statically: `install.sh` syntax/shellcheck. The
  package name `xdg-user-dirs` could not be checked against the live Arch
  repositories from this machine (archlinux.org is blocked here); if it were
  missing, the sidebar simply shows Home only until user-dirs exist.
- **Real Nautilus / Thunar / Dolphin.** Their clipboard formats were simulated
  with `wl-copy`; Dolphin's `application/x-kde-cutselection` path could not be
  produced (wl-copy offers one type) and was only reviewed. Because a Wayland
  clipboard written by wl-copy carries one type, a Vexyon **cut pasted in
  another file manager is a copy** there (never a loss of data).
- **Permission errors as a normal user**: the lab runs as root; an EROFS
  destination was used to exercise the same error path.
- Clipboard keepers (wl-clip-persist): handled in code, not run. The
  clipboard does not survive the end of the session (normal Wayland
  behaviour; documented in the README).
- Clipboard state shown in the status bar is refreshed on window open, menu
  open and paste, not on window focus (Quickshell exposes no focus signal for
  the window): text copied elsewhere shows up at the next of those moments.
- The NixOS VM test (`modules-gating`) was not re-run: no module or boot unit
  changed.

## Session: Vexyon 3.0 — optional modules (Settings → Modules) and out-of-the-box installation

Version **3.0** (About page), **3.0.0** where semver is used (NixOS package).
Also applies last session's pending request: the recorder's default shortcut
is now **Super+Shift+V**.

### Files changed

Byte-identical in both trees unless the table says otherwise.

| file | what |
|---|---|
| `config/vexyon/bin/vexyon-modules` | **new**. The module helper: `status` (any user), `set <id> on\|off` (root; as a user it re-runs the root-owned copy through pkexec), `boot-apply` (root, once per boot) |
| `config/polkit/org.vexyon.modules.policy` | **new**. polkit action `org.vexyon.modules.set`: admin password (`auth_admin_keep`), active local sessions only, matched by exec path + `argv1 = set` |
| `config/vexyon/services/Modules.qml` | **new**. The only place the shell asks whether an optional part is on: catalog, `vmOn` / `bluetoothOn` / `recorderOn`, active vs desired vs pending, `set()` with error mapping |
| `config/vexyon/modules/Settings.qml` | **System → Modules** page; `ModuleCard` component (also at the top of Virtualization and Screen recording); setup recipes replaced by recovery help; About says 3.0 |
| `config/vexyon/services/Vm.qml` | switch = `Modules.vmOn`; `kvm` group no longer required, `/dev/kvm` must exist; `start()` brings up the VM's stopped networks first; `setAutostart(on)` also autostarts its networks |
| `config/vexyon/services/Bluetooth.qml` | BlueZ is not touched while the module is off this boot (`moduleOn` / `moduleOff`) |
| `config/vexyon/services/Recorder.qml` | switch = `Modules.recorderOn` (still `recording.enabled` in shell.json, default now on) |
| `shell.qml`, `Launcher.qml`, `WidgetRegistry.qml`, `WidgetView.qml` | every switch read goes through `Modules` |
| `QuickSettingsPanel.qml` | Bluetooth tile says "Module off" and opens Settings → Modules |
| `VmManager.qml` | virtiofsd / swtpm / "libvirt not ready" hints point to recovery, not install commands |
| `RecorderPanel.qml` | comment only (shortcut) |
| `services/I18n.qml` | 59 new Spanish strings; 64 strings of the removed setup recipes deleted |
| `services/Icons.qml` | `puzzle` (fa-puzzle-piece) for the Modules page |
| `config/vexyon/shell.json` | seed: `recording.enabled: true`, `virtualization: {}`, recorder bind `V` |
| `share/vexyon/defaults/keybinds.json` | recorder bind `V` |
| `install.sh` (Arch only) | packages, module system part, VM/Bluetooth/NetworkManager setup, migrations, 3.0 banner |
| `config/vexyon/bin/vexyon-seed` (NixOS only) | one-time recorder shortcut migration |
| `nix/module.nix` (NixOS only) | libvirt, Bluetooth, packages, firewall exceptions, boot unit, gating, migration |
| `nix/package.nix` (NixOS only) | 3.0.0; root helper copy in `libexec/vexyon`; polkit action with the store path |
| `nix/tests/modules-gating.nix`, `flake.nix` (NixOS only) | **new** VM test of the module gating across four boots; flake output `tests.<system>.modules-gating` (not in `checks`: it needs KVM) |
| `README.md` (both, different) | install contract, what gets set up, Optional modules, version badge; NixOS README stale references fixed |
| `CHANGELOG.md`, `AGENTS.md`, `CLAUDE.md` | **new**, identical in both repos |

### Classification

| kind | features |
|---|---|
| **Core** — always on | bar, launcher, panels, notifications, OSD, lock screen, greeter, wallpaper (awww daemon), clipboard history (`wl-paste --watch cliphist store`), night light (`hyprsunset`), the bridge, polkit agent, portals; system: PipeWire/WirePlumber/pipewire-pulse, NetworkManager, UPower, power-profiles-daemon, udisks2 (D-Bus activated), PAM, GPU pin udev rules |
| **Optional module, system scope** (restart) | `vm` — libvirt/QEMU and the VM manager; `bluetooth` — BlueZ and the Bluetooth controls |
| **Optional module, session scope** (instant) | `recorder` — screen recording UI; no service |
| **On demand** — nothing resident | calculator, screenshots, color picker (hyprpicker), file manager transfers, sshfs mounts, OVA import/export, weather fetch, update count, wallpaper generator, `wf-recorder` while recording, `vexyon-modules` itself, libvirtd after boot (socket-activated, exits after 120 s idle) |

Considered and **not** made modules: clipboard history and night light. Both
are one small resident process started by `hyprland.lua`; making them modules
would need the shell to own those processes and a refresh of every installed
`hyprland.lua` (on NixOS `vexyon-seed` never overwrites it). Left as core and
listed under "Resource consumers" below.

### How a system module works

```
Settings switch ── Modules.set() ── vexyon-modules set vm off   (user)
                                      └─ pkexec <root copy> set vm off
                                           polkit org.vexyon.modules.set (admin password)
                                           └─ /var/lib/vexyon/modules/vm.disabled   (desired)

next boot: vexyon-modules.service (Before=sysinit.target) ── boot-apply
             /run/vexyon/modules/vm.disabled   applied: off this boot
             /run/vexyon/modules/vm.gated      services may not start
               (or vm.shared if other software uses libvirt: not gated)

every libvirt unit:  ConditionPathExists=!/run/vexyon/modules/vm.gated
                     Wants= + After=vexyon-modules.service
```

- **Desired state:** `/var/lib/vexyon/modules/<id>.disabled`; no file = on.
  Directory root:root 0755, files 0644, written atomically (temp file in the
  same directory, `sync`, `mv`) and only by the root helper. Unknown files
  there are left alone. Survives logouts, reboots, updates and (NixOS)
  generation switches. Fresh installs have no file: everything on.
- **Applied state:** `/run/vexyon/modules/` (tmpfs, so per boot), plus
  `boot_id`. The shell's UI follows the applied state, so the VM manager stays
  usable until the restart after turning it off; the card shows
  "On until the next restart" and Settings → Modules a banner with a
  "Restart…" button that opens the normal power menu.
- **Only at boot:** `boot-apply` checks `systemctl is-system-running` and acts
  only while it is `initializing` (before `basic.target`). Started later — a
  `nixos-rebuild switch` starting the new unit, an installer re-run — it
  applies nothing. So no socket that is already listening ever gets gated
  under a running daemon, and a choice never takes effect mid-session.
- **Gating** uses a start condition, so a gated unit does not start by any
  route: boot target, socket activation (the sockets themselves are gated),
  D-Bus activation (`dbus-org.bluez.service` is the same unit), or a
  dependency. A unit that is already running is never stopped.
- **Fail-open:** no snapshot (boot unit missing, helper broken, first boot
  after installing) → nothing gated → everything starts as before 3.0. If the
  helper is missing, the cards say so and the switches are disabled.
- **Least privilege:** the QML gets exactly one privileged operation,
  `set <vm|bluetooth> <on|off>`, validated by the root copy (whitelist, refuses
  non-root-owned or symlinked state directories, fixed paths, no environment
  used as root). pkexec clears the environment; the NixOS copy sets its own
  fixed `PATH`. No daemon, no setuid binary of ours, nothing writable by the
  user that root later executes (the Arch root copy is
  `/usr/local/lib/vexyon/vexyon-modules`, never the one in `~/.config`).
- **Shared services** (`module_consumers` in the helper, checked at each
  boot, existence tests only — nothing found is executed as root):
  `vm` is shared when virt-manager, cockpit-machines or minikube's kvm2
  driver is installed (they use the system libvirtd; GNOME Boxes and plain
  virt-install use the per-user `qemu:///session` and do not count).
  `bluetooth` is shared when Blueman, Blueberry, Overskride or another
  desktop (GNOME Shell, Plasma, COSMIC, Cinnamon, Budgie) is installed. A
  shared module that is off only hides Vexyon's part; the card names the
  software.
- **Never gated** (shared with the rest of the system): polkit, D-Bus,
  NetworkManager, PipeWire, systemd-machined, the firewall (iptables /
  nftables / firewalld), `dnsmasq.service` (libvirt runs its own dnsmasq
  instances, which are not a unit).

### Session module (screen recording)

`recording.enabled` in shell.json, as before 3.0, read through
`Modules.recorderOn`; applies at once. It never had a resident process: the
singleton is not even created while it is off.

### NixOS

`services.vexyon = { enable = true; user = "…"; };` is the whole setup:

- `virtualisation.libvirtd.enable = mkDefault true` with `qemu.package =
  mkDefault pkgs.qemu_kvm`, `swtpm.enable`, `vhostUserPackages = [ virtiofsd ]`;
  `virt-viewer`; the user in `libvirtd`.
- `hardware.bluetooth.enable = mkDefault true`.
- `wf-recorder`, `hyprpicker`, `pulseaudio` (only `pactl`), `psmisc` (`fuser`).
- Firewall: the `virbr*` exceptions that Settings used to ask users to paste
  (iptables: rpfilter RETURN; nftables: rpfilter accept, DHCP/DNS input,
  forward when `filterForward`), only for the flavour in use.
- `systemd.services.vexyon-modules` (`DefaultDependencies = false`,
  `WantedBy = sysinit.target`, `restartIfChanged = false`) and `moduleGate`
  on `libvirtd`, `libvirtd-config`, `libvirt-guests`, `virtlogd`, `virtlockd`,
  `virt-secret-init-encryption` (services) and `libvirtd`, `libvirtd-ro`,
  `libvirtd-admin`, `virtlogd`, `virtlogd-admin`, `virtlockd`,
  `virtlockd-admin` (sockets), plus `bluetooth`. The conditions are added only
  when those services exist (no stub units if the user turns libvirt or
  Bluetooth off in their own configuration).
- `ConditionPathExists` is given as a list so it merges with any other
  condition instead of conflicting.
- **Toggling never needs a rebuild:** the units are always in the system;
  the boot unit decides.
- Migration (`system.activationScripts.vexyonModules`): once, if the user's
  shell.json says `virtualization.enabled == false` (the 2.x switch), the VM
  module is set off. Marked done only when the home directory was readable.
  A symlinked or broken shell.json is ignored.

### Arch / CachyOS (install.sh)

- Core packages added: `hyprpicker pacman-contrib libpulse psmisc`.
- Module packages, own transaction (a conflict there does not stop the rest of
  the install): `wf-recorder bluez libvirt dnsmasq virt-viewer swtpm virtiofsd
  edk2-ovmf`, `qemu-desktop` only if no QEMU is installed (`qemu-full` /
  `qemu-base` conflict with it and `pacman --noconfirm` would abort), `nftables`
  only if neither `nft` nor `iptables` exists. Names are the ones the project
  already used in Settings and from knowledge of the Arch repos; this session
  could not query archlinux.org (blocked by the container's network policy),
  so they are **not verified against the live repositories**.
- System part of modules: helper at `/usr/local/lib/vexyon/vexyon-modules`
  (root 0755), the polkit action in `/usr/share/polkit-1/actions/`,
  `/etc/systemd/system/vexyon-modules.service` (enabled), and
  `/etc/systemd/system/<unit>.d/50-vexyon-modules.conf` for `libvirtd`
  (+ `.socket`, `-ro`, `-admin`, `-tcp`, `-tls`), `virtlogd` / `virtlockd`
  (+ sockets, admin sockets), `libvirt-guests`, `virt-secret-init-encryption`
  and `bluetooth.service`. `daemon-reload` only; nothing restarted.
- VMs: `systemctl enable libvirtd.service` (daemon at boot for autostart VMs,
  sockets via `Also=`), sockets started now if the module is on, user added to
  `libvirt`, libvirt's default network defined if missing (not started), and
  `firewall_backend = "iptables"` appended to `/etc/libvirt/network.conf`
  when Docker or ufw is installed and no backend was set. Left alone: a masked
  `libvirtd`, an existing modular-daemon setup (`virtqemud`), a backend line
  someone wrote.
- Bluetooth: `bluetooth.service` enabled (and started if the module is on);
  masked stays masked.
- NetworkManager: enabled (from the next boot, not started) only if no other
  manager is enabled or active (`systemd-networkd`, `connman`, `dhcpcd`, `iwd`,
  `netctl`, `wicd`). Before 3.0 it was installed but never enabled.
- Migration: same rule as NixOS, marker `/var/lib/vexyon/modules/.migrated-3.0`.
- `libvirt-guests` is **not** enabled on Arch (it is on NixOS by the
  libvirtd module): enabling it would change what happens to running VMs at
  shutdown (managed save instead of being stopped), which is a behaviour
  change outside this task. Its unit is still gated if someone enables it.

### Resource consumers

| what | when the module is on | when it is off |
|---|---|---|
| libvirtd | at boot (starts autostart VMs), exits after 120 s idle (`--timeout 120`), socket-activated afterwards | no process, no listening socket |
| virtlogd / virtlockd | socket-activated, run while VMs run | no process, no socket |
| dnsmasq (per active libvirt network) | 2 processes, 3.7 MiB measured last session, while the network is active; networks now start with the VM that needs them unless marked autostart | none (libvirtd never starts) |
| libvirt-guests (NixOS) | oneshot at boot/shutdown | skipped |
| bluetoothd | only with an adapter (its own condition) | no process, D-Bus activation refused |
| Vm / Recorder singletons, VM manager, VM panel | created when used | never created |
| `vexyon-modules status` | one short run at shell start, then only after a change or when Settings → Modules opens | same |
| clipboard watcher, hyprsunset (core) | one small process each, always | — |

Not measured this session: bluetoothd's RSS (no adapter in any lab), and the
shell's own RAM difference with modules on/off.

### VM manager changes (behaviour kept, two fixes)

Creation, start/stop, progress, monitor/workspace placement, the windowed
viewer, the dGPU viewer, existing networks and storage are unchanged. Two
changes, both measured against real libvirt 12.2 in the lab:

- `start()` first starts the VM's networks that are stopped. Before: with the
  `default` network stopped, Start failed with
  `network 'default' is not active` (NixOS defines `default` without
  autostart; OVA imports hit it too). After: both networks come up and the VM
  starts.
- `setAutostart(on)` also marks the VM's networks autostart (a VM started by
  libvirt at boot has nobody to start its networks). Turning autostart off does
  not touch networks (another VM may need them). A failing `virsh autostart`
  is still reported (exit 1).

### Super+Shift+V for the recorder

Seeds use `V`. Existing installs: moved once (marker
`state.migrations: ["recorder-super-shift-v"]` in shell.json), only if the
recorder is still on the old default Super+Shift+R and Super+Shift+V is free.
Arch: `seed_media_keybinds` in install.sh; NixOS: `seed_late_keybinds` in
vexyon-seed. A user who later picks R again keeps it.

### Verified (cloud container — NOT the owner's machines)

- **NixOS package:** `nix build` of `vexyon-shell-3.0.0` against nixos-26.05.
  The polkit action names the store path of the root copy
  (`…/libexec/vexyon/vexyon-modules`, `argv1 = set`); that copy's wrapper sets
  a fixed `PATH`; the `bin/` wrapper exports `VEXYON_MODULES_HELPER`. The
  policy file is well-formed XML.
- **NixOS module, evaluated as full systems** (only `services.vexyon = {
  enable; user; }` plus a user): toplevel evaluates with the iptables firewall
  and with nftables + `filterForward`; libvirtd on with `qemu_kvm`, swtpm,
  virtiofsd; Bluetooth on; the user in `libvirtd`; `wf-recorder`,
  `hyprpicker`, `pulseaudio`, `psmisc`, `virt-viewer` installed; the firewall
  lines land only in the flavour in use; every gated unit carries
  `ConditionPathExists=!/run/vexyon/modules/<id>.gated` + `Wants`/`After`;
  `/share/polkit-1` is linked into the system profile. With the user's own
  `virtualisation.libvirtd.enable = false` and `hardware.bluetooth.enable =
  false`: no stub units, no `libvirtd` group, no `virt-viewer`, no firewall
  line.
- **NixOS boot test** (`nix/tests/modules-gating.nix`, a real NixOS VM
  under QEMU — software emulation here, no KVM — with only
  `services.vexyon = { enable; user; }`; passed, four boots, ~10 min):
  - boot 1: `vexyon-modules.service` ran before sysinit; status all on;
    libvirt sockets listening, `virsh` answers; bluetoothd starts; the user is
    in `libvirtd`; restarting the boot unit mid-session logged "nothing
    applied now".
  - turning VM off as the unprivileged user through the real path
    (`vexyon-modules` → pkexec → polkit action → root store copy) and
    Bluetooth off as root: root 0644 files in a root 0755 directory; the user
    cannot write there; unknown module ids and values are refused; everything
    keeps running this boot ("desired=off applied=on").
  - boot 2: `libvirtd.service`, `libvirtd.socket`, `-ro`, `-admin`,
    `virtlogd.socket`, `virtlockd.socket`, `libvirt-guests`,
    `libvirtd-config` all inactive with `ConditionResult=no`; no libvirt
    socket file; no libvirtd, virtlogd, dnsmasq or bluetoothd process; a
    direct `systemctl start libvirtd`, a `virsh` connection and a D-Bus
    `StartServiceByName org.bluez` all leave them stopped; polkit and
    NetworkManager still active; the VM disk and definition still there;
    virsh, virt-viewer, wf-recorder still installed.
  - boot 3 (VM still off, a `virt-manager` present, Bluetooth back on): VM
    reported `shared=1 consumers=virt-manager`, not gated, libvirt answers;
    Bluetooth starts again.
  - boot 4 (VM back on): libvirt answers and the test VM is listed with its
    data, nothing reinstalled.
  - Test-only adjustments, not part of what is tested: fonts removed from the
    VM, the bluetooth kernel module loaded (there is no adapter), a polkit rule
    standing in for the password dialog, longer device timeouts for emulation.
- **NixOS migration** (the real activation script, run as root against a fake
  home): 2.x switch off → `vm.disabled`; switch on, no shell.json, broken JSON
  or a symlinked shell.json → module stays on; turned on later and rebuilt →
  stays on (one-time marker); home directory missing (e.g. not mounted yet) →
  nothing marked, retried at the next activation.
- **Recorder shortcut migration** (the real Python from `install.sh` and from
  `vexyon-seed`): old default with V free → moved; V taken → kept on R; custom
  bind → untouched; R chosen after the migration → untouched; no recorder bind
  → seeded on V. A second run changes nothing.
- **Arch static checks:** `bash -n install.sh`; `shellcheck -S warning` on
  `install.sh` and `vexyon-modules` (only the pre-existing SC2154 on the ERR
  trap); the installer's real `install_modules_system` / `write_gate` code run
  into a scratch root (with `systemctl` stubbed) produces the helper, the
  polkit action, the boot unit and 15 drop-ins, and `systemd-analyze verify`
  accepts the boot unit and the drop-ins on top of the unit they extend.
- **Helper:** `status` with no state (all on, `boot=0`); `set` as root writes
  root 0644 files atomically; a run outside boot (`systemctl
  is-system-running` = offline/running) applies nothing; `boot-apply --force`
  snapshots and gates; a second run in the same boot changes nothing; as a
  normal user without the system part, `set` exits 3 with "not installed",
  `boot-apply` refuses.
- **QML lab** (Quickshell 0.3.0 under headless sway, Mesa llvmpipe, the real
  shell tree in the Arch layout, the real helper; a lab-only IPC hook opened
  pages): Settings → Modules in every state — not installed, on, "On until the
  next restart" (after switching VM off from the UI: the root file appeared),
  off after a simulated boot (VM manager not loaded, Virtualization page shows
  only the card), "Off until the next restart"; a dismissed password dialog
  (pkexec exit 126, from a stand-in) → "Cancelled — nothing was changed." and
  the switch back where it was; screen recording off/on applies at once and is
  written to shell.json; Bluetooth tile "Module off"; Screen recording page
  shows Super+Shift+V; About shows 3.0. No new QML warning in the log.
  qmllint, old vs new: no new warning categories; it found one duplicated id
  in Settings.qml (introduced here), fixed.
- **VM manager vs real libvirt 12.2** (lab daemon in its own network
  namespace, temporary test VM and network, both deleted afterwards): the old
  Start fails with `network 'default' is not active`; the new one starts both
  of the VM's networks and the VM. Autostart on marks the VM's networks
  autostart; off leaves networks alone; a failing `virsh autostart` still
  exits 1.
- **Shared files:** every changed file under `config/`, `share/` and the new
  root files are `cmp`-identical in both repos; the only differences left are
  the platform-specific files listed in `AGENTS.md`.

### Not verified (and why)

- **No Arch/CachyOS system here** and archlinux.org is blocked: the installer
  never ran end to end; the Arch package names were not checked against the
  live repositories; Arch's real libvirt unit list is assumed to be upstream's
  (a drop-in for a unit that does not exist is inert).
- **The polkit password dialog with a person:** the NixOS boot test replaces
  the dialog with a test-only polkit rule; the rest of that path (pkexec, the
  action match on path + `set`, the root copy) is real. The lab shell ran as
  root, so it took the direct path.
- **Hyprland itself:** the QML ran under sway.
- **Real hardware:** KVM acceleration, Bluetooth adapters, hybrid GPUs, a
  CachyOS install with ufw enabled — none available.
- **bluetoothd's memory**, and the shell's RAM with modules on vs off: not
  measured.

### To check by hand on the tower

1. Arch: `git pull && ./install.sh`, reboot. Settings → Modules: three cards,
   all "On". `systemctl status vexyon-modules` ran at boot.
2. NixOS: update the input, rebuild, reboot. Same check. If your
   configuration still has the 2.x lines (`virtualisation.libvirtd…`,
   `virt-viewer`, firewall lines), the build must still succeed; they can be
   removed afterwards.
3. Turn Virtual machines off: the password dialog appears once; the card says
   "On until the next restart"; a VM that is running keeps running.
4. Reboot: `systemctl status libvirtd.socket libvirtd.service` → "skipped,
   unmet condition"; `pgrep -a libvirtd dnsmasq` → nothing; Super+V opens
   Settings → Virtualization. `ls /var/lib/libvirt/images` unchanged.
5. Turn it back on, reboot: the VM manager lists your VMs (Ryoku2 included)
   exactly as before.
6. Same for Bluetooth with a headset.
7. Recorder: Super+Shift+V opens it (if the old default R was still in place).

## Session: audio silent below ~8% volume, profile photo shows only the initial

### Files changed

| file | what |
|---|---|
| `config/vexyon/services/Audio.qml` | the shell's volume scale: `toNode()` / `fromNode()` / `nodePercent()` / `setNodeVolume()`; `volume`, `percent`, `setVolume()` and `step()` go through them |
| `config/vexyon/modules/VolumePanel.qml` | output and stream rows read and write through `Audio.nodePercent()` / `Audio.setNodeVolume()`; the Inputs tab is unchanged |
| `config/vexyon/services/Profile.qml` | `toPath()` decodes the file dialog's URL; copy first, then delete the older `avatar-*` copies (the glob now expands); copy errors go to the log; `clearAvatar()` glob fixed |
| `config/vexyon/components/Avatar.qml` | `autoTransform: true` (EXIF orientation) |
| `install.sh` (Arch only) | adds `qt6-imageformats` |
| `nix/module.nix` (NixOS only) | the session script exports `QT_PLUGIN_PATH` with `qt6.qtimageformats` |

- **Byte-identical across trees:** the four QML files are `cmp`-identical in
  `vexyon_shell` and `vexyon_shell_nixos`, and in the built NixOS package.
- **The platform part is one line each:** the WebP image plugin is a package
  on Arch and a session variable on NixOS.
- No daemon, no Timer, no polling and no new subsystem. No new UI strings.

### Issue 1: audio silent below ~8%: what was measured

The "~8%" was treated as an observation, not a threshold. It was measured
before changing anything.

**Lab (cloud container, NOT the user's machine):**
- PipeWire 1.6.6, WirePlumber 0.5.14, pipewire-pulse and Quickshell 0.3.0, all
  from nixos-26.05.
- Three `pipe-tunnel` sinks write exactly what PipeWire hands to the
  "hardware", after the sink volume, into FIFOs:
  - `S16LE`: the HDMI / Bluetooth encoder / USB DAC class;
  - `S32LE`: onboard analog;
  - `F32LE`: float, no quantisation.
- A reader computed peak level and the share of non-zero samples per 100 ms.
- The shell's **real `services/Audio.qml`** set every volume, through its own
  `setVolume()` / `step()` / `setSink()`, from an offscreen Quickshell over
  IPC. `pactl` and `wpctl` read back the same sink.
- Signals:
  - a −1 dBFS tone (the loudest possible content);
  - pink noise peaking near −20 dBFS (a quiet passage or speech, roughly
    10 dB under mastered music).

**Path traced:** slider / keys / scroll → `Audio.setVolume()` →
`sink.audio.volume`.
- Quickshell 0.3.0 cubes the value: node gain = v³.
  - Node-volume sinks: `SPA_PROP_channelVolumes` on the node.
  - Hardware devices: the device route (`SPA_PARAM_Route`).
- PipeWire then applies that gain:
  - in software (audioconvert); or
  - in the ALSA mixer plus a software remainder (ACP); or
  - as the AVRCP volume of a Bluetooth headset.

**Measured, old code** (shell % = pavucontrol % = wpctl, all equal):

| shell % | gain | −1 dBFS tone, S16 out | pink noise, S16 out | pink noise, S32 out |
|---|---|---|---|---|
| 20 | −41.9 dB | −42.9 dBFS | | |
| 10 | −60 dB | −61 dBFS | 46% non-zero samples, ±2 LSB | −82 dBFS |
| 8 | −65.8 dB | −66.8 dBFS | 14% non-zero, ±1 LSB | −89 dBFS |
| 7 | −69.3 dB | | 2% non-zero | −94 dBFS |
| 6 / 5 | −73 / −78 dB | 5%: 88% non-zero, ±4 LSB | **all samples zero** | −95 / −101 dBFS |
| 3 | −91 dB | 54% non-zero, ±1 LSB | all zero | −115 dBFS |
| 2 / 1 | −102 / −120 dB | **all zero** | all zero | −124 / −144 dBFS |
| 0 | silence | zero | zero | zero |

**What this rules out:**
- The shell sends exactly what it shows: no rounding to 0, no minimum clamp,
  no threshold.
- Mute was `false` at every level. The only mute writes are the explicit
  toggles, plus "un-mute when you raise from 0".
- PipeWire/WirePlumber add no threshold. audioconvert's `channelmix.min-volume`
  defaults to 0.0, and dithering is off by default.
- pipewire-pulse shows the same percent: it is the same cubic scale.
- The bug is in the real system volume, not just the shell UI.

### Root cause (confirmed)

**The volume scale, not a threshold:**
- The shell's 0–100% was PipeWire's cubic scale (the pavucontrol/wpctl %):
  gain = (p/100)³.
- That puts the bottom 8% of the slider at −66 dB…−∞. That is below what you
  can hear at normal amplifier gain, on every output.
- On 16-bit outputs, and with no dither, quiet content is also rounded to
  **literal digital silence** at ≤6% (≤2% even for a full-scale tone).
- The shell's own key/scroll step is 5%, so the only stop between 0 and 10% is
  5% = −78 dB. "Silent below ~8%" is that stop.
- Above ~10% (−60 dB) sound comes back. That matches the report.

### Fix (exact)

`Audio.qml` now has one volume scale. Every output volume the shell shows or
sets uses it: bar widget, keys, scroll, OSD, control center, Settings, the
battery panel slider, the volume panel hero, and its output and stream rows.

- `u` = the shell's value (0..1).
- `c` = PipeWire's node volume (the pavucontrol/wpctl number); gain = c³.
- `knee` = e/10 = 0.2718.

| range | mapping |
|---|---|
| `u ≥ knee` | `c = u` (the old scale, unchanged) |
| `0.005 ≤ u < knee` | `c = 0.1 · e^(u/knee)`: linear in dB from −60 dB up to −33.9 dB at the knee, where its slope equals the cubic's (no kink) |
| `u < 0.005` | `c = 0`: silence. This is what shows as 0%, and it absorbs float residue so 5% − 5% lands on 0, not on −60 dB |

`fromNode()` is the inverse. Node volumes below −60 dB (set from outside) read
as 0 on the slider. `percent` is 0 only when the node is exactly 0; anything
else shows at least 1%.

| shell % | 1 | 5 | 8 | 10 | 15 | 20 | ≥27.2 |
|---|---|---|---|---|---|---|---|
| node (wpctl) | 0.10 | 0.12 | 0.13 | 0.14 | 0.17 | 0.21 | = shell % |
| gain now | −59 dB | −55 dB | −52 dB | −50 dB | −46 dB | −41 dB | unchanged |
| gain before | −120 dB | −78 dB | −66 dB | −60 dB | −49 dB | −42 dB | |

Why −60 dB:
- In the report, ~10% (= −60 dB) was audible and ≤8% (≤ −66 dB) was not.
- So the quietest non-zero step now sits where sound was last audible.
- Android's default media volume curve also starts at about −58 dB.
- `Mic` (inputs) keeps PipeWire's scale; this was an output bug.

**Measured, new code** (same lab, pink noise):

| shell % | S16 out | S32 out |
|---|---|---|
| 1 | 50% non-zero samples (was 0%) | −81 dBFS (was −144) |
| 5 | 71% non-zero (was 0%) | −79 dBFS (was −101) |
| 8 | 77% non-zero (was 14%) | −75 dBFS (was −89) |
| 10 | 81% non-zero (was 46%) | −74 dBFS (was −82) |
| 27, 30, 50, 100 | identical to before; wpctl 0.27 / 0.30 / 0.50 / 1.00 | identical |
| 0 | zero | zero |

**Also checked:**
- `Audio.step(±5)`: 0 → 5 → 10 … 35 → 30 … 5 → **0**, each step audible.
- External `wpctl set-volume`: 0.50 → 50%, 0.27 → 27%, 0.20 → 19%,
  0.15 → 11%, 0.12 → 5%, 0.05 → 1%, 0 → 0%.
- From an external 0.05: +5 → 5%, then −5 → 0.
- Mute is independent of volume (0.40 → 0.40 [MUTED] → 0.40).
- `Audio.setNodeVolume()` (what a volume panel row calls) on a non-default
  sink and on an app stream: the same scale, and the default sink is untouched.
- The real volume panel and control center (Arch layout, headless sway, Mesa
  GL) with the default sink at 5% and other sinks at node 0.30 / 0.12:
  - the hero shows 5%;
  - the rows show 30% / 5%;
  - the control center audio tile shows 5%.

### Affected backends and devices

The change is applied in the shell, before Quickshell. It works the same for
every output PipeWire exposes:
- ALSA cards (speakers, headphones, HDMI/DisplayPort, USB);
- Bluetooth;
- virtual sinks;
- app streams.

What each device class then does with the gain:
- **ALSA (ACP):** hardware mixer plus a software remainder, so the dB value
  reaches the output either way. ACP always reports a volume step
  (1/65537 for dB mixers).
- **Bluetooth with AVRCP absolute volume:**
  - PipeWire sends round(c × 127) to the headset.
  - The old 1/5/8% sent 1/6/10. The new 1/5/10% sends 13/15/18 out of 127.
  - Quickshell skips changes smaller than one AVRCP step, measured from the
    last value the device confirmed. Repeated presses add up, so the 5% key
    step still gets through.
- **HDMI, and BT without hardware volume:** software volume, as measured
  above.
- **pavucontrol / wpctl** keep their own scale. They read the same as the shell
  from 27.2% up, and higher below it (shell 5% = wpctl 0.12).

### Issue 2: profile photo shows only the initial: audit

- **Where it's stored:** `shell.json` → `profile.avatar`. This is an absolute
  path to a copy, `~/.config/vexyon/avatar-<epoch>`, which has no extension.
  - `Profile.setAvatar()` writes it and mirrors it to `~/.face`. The shell
    never reads `~/.face`.
  - There is no second copy of this state anywhere.
- **Who reads it:** only `components/Avatar.qml`, through `Profile.url`.
  - It's used in exactly three places: the Settings profile card ("General
    Settings"), the **Super+C control center** header (`QuickSettingsPanel`),
    and the lock screen.
  - It shows the photo when `Profile.hasAvatar && status === Image.Ready`;
    otherwise the initial.
  - The greeter only ever draws the initial: it runs before login and can't
    read `$HOME`. Unchanged.
- **Ruled out by test:**
  - `Config.get` reactivity: a changed path updates all three live.
  - Extension-less copies: PNG/JPEG are detected by content.
  - Lost files: on NixOS `~/.config/vexyon` is a real, writable dir, and
    install.sh's `cp -r` keeps the avatar files.

### Root causes (confirmed by reproducing each one)

1. **WebP never decodes, on both platforms.**
   - Quickshell's Qt only has the PNG/JPEG/GIF/BMP/ICO (+SVG) readers, but the
     picker offers `*.webp`.
   - Measured: `Error decoding: …/avatar-…: Unsupported image format`, and the
     initial in Settings and in Super+C.
   - Arch: `install.sh` had no `qt6-imageformats`.
   - NixOS: Quickshell's Qt wrapper doesn't include qtimageformats. The system
     plugin dir only reaches `QT_PLUGIN_PATH` with `qt.enable`, which the
     module deliberately doesn't set.
2. **Paths with `#`, `%` or `?` were never saved.**
   - `setAvatar()` stripped `file://` from `String(selectedFile)`. QML leaves
     `%23`/`%25`/`%3F` encoded there (accents and spaces are decoded).
   - So `cp` looked for `…/mi foto %231.png`, `set -e` stopped, and
     `profile.avatar` was never written.
   - The only trace was an empty `[Profile] copy failed:` in the log, and the
     UI kept the initial.
3. **Old copies were never deleted (found on the way).**
   - The `rm` glob was inside single quotes, so it never matched. Every pick
     left a file behind, and `clearAvatar()` left them all.
   - Just un-quoting it would have deleted the source when you re-pick the
     current copy, so the new order is: copy first, then delete the others.
4. **Sideways phone photos (found on the way).**
   - `Image` ignores EXIF orientation by default. Fixed with `autoTransform`.

### Fix

- `Profile.toPath()` decodes the URL. It's the same idiom as
  `VmManager.urlToPath()`, plus a try/catch.
- The copy runs before the cleanup, and copy errors now reach the log.
- **Arch:** `install.sh` installs `qt6-imageformats`.
- **NixOS:** the module's session script (next to `XCURSOR_PATH`) exports
  `QT_PLUGIN_PATH=<qt6.qtimageformats>/lib/qt-6/plugins:$QT_PLUGIN_PATH`. It
  comes from the same nixpkgs Qt (6.11.2) as Quickshell 0.3.0.
- With no photo configured, or one that can't load, the initial is shown, as
  before.

**After updating:**
- If an earlier pick failed (cause 2), nothing was saved: pick the photo once
  more.
- A WebP that was already saved shows up once the plugin is there:
  - Arch: re-run install.sh, or `sudo pacman -S qt6-imageformats`, then
    restart the shell.
  - NixOS: `nixos-rebuild`, then log out and back in (it's a session
    variable).

### What was tested, NixOS vs Arch

**NixOS:**
- The flake package was built with nixpkgs pinned to the nixos-26.05 channel
  tarball (`nixos-26.05.11576.7c8764b7c7b0`), because GitHub's API is blocked
  in this container.
- The **real `nix/module.nix`** was evaluated in a minimal NixOS system. Its
  generated `vexyon-session` contains the export above.
- The shell ran **from the package's read-only store QML**, with `$HOME`
  seeded by the package's `vexyon-seed` and the environment of that exact
  session script.
- The four QML files in the store are `cmp`-identical to the repo.
- Avatar results:
  - WebP and PNG show the photo in Settings, Super+C and the lock screen.
  - No photo shows "V".
  - Control: the same package without the export logs `Unsupported image
    format` and shows "V".

**Arch:**
- No pacman or Arch userland here.
- The tree was deployed the way install.sh does it: `cp -r` into
  `~/.config/vexyon`, keeping `shell.json`.
- `qt6-imageformats` was stood in for by putting Qt 6.11.2's imageformats
  plugins on `QT_PLUGIN_PATH`. Arch's package installs the same plugin into
  Qt's default plugin dir.
- Results:
  - Before: PNG/JPEG shown; WebP → "V"; no photo → "V".
  - After: WebP shown in Settings and Super+C.
  - EXIF test JPEG: the yellow-pixel centroid sits at (0.49, 0.63), upright.
    Without `autoTransform` it sits at (0.62, 0.51), sideways.
- `setAvatar()` (real `Profile.qml`, dialog-style URLs) saves:
  - plain path;
  - `~/Imágenes/mi foto #1.png` (failed before);
  - `50% off?.webp`;
  - re-picking the current copy.
  Exactly one `avatar-*` is left each time, and `~/.face` is identical.
  `clearAvatar()` removes the path, the copies and `~/.face`.
- `bash -n install.sh` passes.

**Both:**
- Audio was measured once, through the shared `Audio.qml`. It's the same
  bytes in both trees and in the NixOS package.
- qmllint (Qt 6.11.2), old vs new: no new warning type. VolumePanel has 5 more
  "unqualified" notes, from the new `delegateRoot`/`body` references; the file
  already uses that pattern everywhere.

### Environment limits (honest)

- **No audio hardware in the container:** no `/dev/snd`, no Bluetooth, no HDMI.
  - The ALSA/ACP and Bluetooth paths were read in source (PipeWire 1.6.6
    `acp.c`, `alsa-acp-device.c`, `bluez5-device.c`; Quickshell 0.3.0
    `node.cpp`, `device.cpp`), not measured.
  - The lab sinks stand in for the 16-bit (HDMI / BT encoder / USB) and
    32-bit (analog) output classes.
  - "Audible" in this entry means a measured level in dBFS, not a listening
    test.
- **No Hyprland** (headless sway, Mesa llvmpipe):
  - The XF86 volume keys weren't pressed; their body is `Audio.step(±0.05)`,
    which was tested.
  - Real pointer clicks weren't available (the headless seat has no pointer),
    so the volume panel row was tested by calling the function its drag
    handler calls.
- Versions are nixos-26.05's: Quickshell 0.3.0, Qt 6.11.2, PipeWire 1.6.6,
  WirePlumber 0.5.14. CachyOS may ship newer ones.

### Found, not fixed (not this bug)

- **Quickshell 0.3.0 `PwNodeBoundAudio::setVolumes`** sends nothing for a
  device-backed node whose route has no `volumeStep`.
  - PipeWire's bluez5 only reports one with hardware volume.
  - So on a Bluetooth headset **without** absolute volume, no volume change
    from the shell (or any Quickshell UI) reaches the device, at any level.
  - Read in source only. The report says Bluetooth works above 8%, so the
    user's headset has absolute volume.

### To check by hand on the tower (both systems)

1. On speakers, headphones, a BT headset and HDMI, play music and go down with
   the volume key: 15 → 10 → 5 → 0.
   - Every step should be quieter but audible, and 0 silent.
   - `wpctl get-volume @DEFAULT_AUDIO_SINK@` should read about 0.17 / 0.14 /
     0.12 / 0.
2. Drag the Super+C slider to 1%: very quiet, not silent.
3. At 30–100%, loudness and the pavucontrol percentage should be exactly as
   before.
4. Settings → click the avatar → pick a `.webp` from `~/Imágenes`, then a
   `.png` with `#` in its name. Both should show in the Settings card, in
   Super+C and on the lock screen (Super+L).
   - `ls ~/.config/vexyon/avatar-*` should show exactly one file.
5. Right-click the avatar: the initial is back in all three places.

---

## Session: VM networking audit and fixes (firewall, host-only addressing, running VMs, NIC network change, diagnostics)

### Files changed

| file | what |
|---|---|
| `config/vexyon/services/Vm.qml` | `netPlan()` (subnet and host address are separate); `createNetwork()` takes `hostIp`; `_netReconnect()` / `netReconnect()`; `netStart()` and `netRestoreDefault()` reconnect running VMs; safer `netDelete()`; `setNicSource()` replaces the unused `setNicBridge` / `setNicNetwork`; `liveNics`, `vmsOnNet()`, `userBridges`; bridge name per network; on-demand `diagnoseNetworks()`; amber notes translated line by line (`noteText`) |
| `config/vexyon/bin/vexyon-vm-xml` | new `iface-retarget`; `nic-network` / `nic-bridge` also drop `portid` and fail on an unknown MAC |
| `config/vexyon/modules/VmManager.qml` | per-adapter **Change network**; create-network dialog with a host-address field and a live preview; Stop/Delete warn about running VMs; bridge name and running users on each network; **Diagnose networks** panel with Reconnect / Open Settings |
| `config/vexyon/modules/Settings.qml` | Virtualization page: optional **FIREWALL** part, one for NixOS and one for Arch |
| `config/vexyon/services/I18n.qml` | ES strings (89 new); two keys that are no longer used were removed |

**Byte-identical across trees:** `Vm.qml`, `VmManager.qml`, `Settings.qml`,
`I18n.qml`, `VmPanel.qml` and `vexyon-vm-xml` are `cmp`-identical in
`vexyon_shell` and `vexyon_shell_nixos`, as they already were.
- Platform differences live only in the text shown: the Settings sections are
  chosen by `Vm.platform`, and the diagnosis picks its NixOS or other-distro
  checks the same way.
- No daemon, no Timer and no polling. The diagnosis is one read-only bash pass,
  run only when the button is clicked.
- `install.sh`, the Nix module and the bridge are untouched. No new
  dependency: everything uses `virsh`, `ip`, `systemctl`, `/sys` and the
  python3 stdlib.

### How it was verified (a lab, not the user's machine)

- **No report was attached** to the request, so its seven points were treated
  as hypotheses. Each one was reproduced or refuted before changing code.
- **Throwaway VMs only.** `vxt-*` guests ran a NixOS 6.18 kernel with a busybox
  initramfs, direct kernel boot, QEMU 10.2.4 under TCG. Ryoku2 and the user's
  machines were never touched.
- **Isolated network namespace** (`vxlab`):
  - real libvirtd 12.2.0;
  - a fake "internet" namespace with a host at 198.51.100.10 (ping + TCP 80);
  - the real NixOS firewall, generated by nixpkgs 26.05 (`firewall-start` for
    iptables, the `nftables-rules` file for nftables), both with and without
    the snippets below;
  - real **dockerd 29.8.1** (the NixOS 26.05 package);
  - per-netns `bridge-nf-call-iptables` to switch br_netfilter on and off.
- **The shell's own code drove every network action.** The real `Vm.qml` ran
  in an offscreen Quickshell, called over IPC.
- **The UI was checked by rendering it.** The real `VmManager` and `Settings`
  windows ran under headless sway, with screenshots. The real button handlers
  were invoked: Reconnect, New network → Create, Change network → Change, and
  Delete → confirm.

### Root causes — confirmed

1. **NixOS reverse-path filter + br_netfilter cuts traffic between VMs.**
   - Once br_netfilter is loaded, bridged frames go through the IP firewall.
     Docker, Incus, Kubernetes and flannel load it on NixOS.
   - NixOS's strict rpfilter (`nixos-fw-rpfilter`, or `chain rpfilter` with
     nftables) then sees VM→VM frames arriving on `virbrN`. It drops them when
     the host has no route for their source via that bridge.
   - Measured breakage:
     - Internal networks (no host IP, so no route): VM↔VM ping/TCP **FAIL**.
     - A router VM's LAN on an internal network: **FAIL**.
     - A router VM's clients on a host-only LAN: the LAN works, but the
       internet replies (source = internet IP) are dropped, so internet is
       **FAIL** — the "some routed/NAT traffic" of the report.
   - Unaffected: host-only VM↔VM, VM↔host, host NAT.
   - Without br_netfilter everything passes, so the default NixOS firewall
     alone is not the problem.
2. **NixOS nftables firewall (`networking.nftables.enable`) drops VM DHCP/DNS.**
   - libvirt then uses its nftables backend. Its accept rules live in their own
     table, and an accept in one table cannot undo a drop in another.
   - The NixOS `input` chain drops udp 67/53 from `virbr*`, so no VM gets an
     address on any libvirt network, `default` included. This happens even
     without Docker.
   - With `networking.firewall.filterForward = true`, NAT and bridged VM↔VM
     traffic are dropped too.
   - The iptables firewall does not have this problem: libvirt's iptables rules
     live in the same INPUT/FORWARD chains.
3. **Docker's `FORWARD DROP`.** Docker sets it only when it is the one that
   turns IP forwarding on.
   - On NixOS the docker module enables forwarding by sysctl at boot, so the
     policy stays ACCEPT. Measured both ways with the real dockerd.
   - On Arch with a socket-activated libvirtd, Docker usually starts first and
     sets DROP. libvirt's default **nftables** backend then cannot override it:
     every forwarded VM packet is dropped (NAT, and VM↔VM once br_netfilter is
     on). ufw's INPUT/FORWARD DROP does the same, plus DHCP.
4. **Host-only stole `.1`.** `cidrInfo()` always gave the host `net+1`, so a
   router/gateway VM wanting `.1` collided with the host. Internal networks
   already generated no `<ip>`; that is unchanged and correct.
5. **Running VMs are orphaned when their network restarts or is recreated.**
   - libvirt 12.2 does not re-plug running VMs' taps when a network is stopped
     and started, or deleted and created again with the same name.
   - The new bridge is born without ports (`NO-CARRIER`, DOWN). The `vnetN`
     have no `master`, while the guest still believes it has a link.
   - The old `netDelete` gave no warning at all.
   - `update-device` with the same XML does not help: libvirt only moves a tap
     when the bridge **name** changes, and a restarted network keeps its
     `virbrN`.
   - Only a libvirtd restart re-plugs them (measured), and that needs root.
6. **No way to change an adapter's network.**
   - `setNicNetwork` / `setNicBridge` existed but nothing called them. They
     only redefined the persistent config: no live change, and `portid` was
     left in place.
   - The only path in the UI was Remove + Add, which creates a different
     adapter: new random MAC, a new PCI slot, and a new NIC inside the guest.
7. **Deletion.**
   - `net-destroy || :; net-undefine` could undefine a network whose destroy
     had failed, leaving it running, transient, with its bridge.
   - In the normal case libvirt does remove the bridge (verified). Orphan
     bridges come from networks that were not shut down cleanly.

### Fixes

**Host-only addressing** (`Vm.netPlan`, shared by the preview and the XML, so
what is shown is what gets created):
- The network (`address/prefix`) and the host address are separate fields.
- An empty host address means automatic: **NAT → `.1`** (the host is the
  gateway, as in `default`); **host-only → last usable address** (`.254` in a
  /24), leaving `.1` free for a router VM.
- DHCP hands out `.2` … last usable, minus the host address. It is split into
  two `<range>`s when the host is in the middle. `.1` is never handed out.
- Internal generates no `<ip>` and no DHCP. Its fields are hidden in the dialog.
- The dialog shows the effective host address, the subnet and the DHCP ranges
  before creating. Problems are reported as:

  | situation | result |
  |---|---|
  | invalid host address, outside the subnet, or network/broadcast address | **error**, Create disabled |
  | overlap with a **running** libvirt network | **error** |
  | overlap with a **stopped** one | warning |
  | host on `.1` in host-only | warning (router conflict) |
  | subnet too small for DHCP | warning |

- If `net-start` fails (for example the subnet is already used by a host
  interface), the define is undone and libvirt's error is shown.

**Running VMs and network stop/start/delete/recreate:**
- **Stop** and **Delete** list the running VMs on that network and ask first,
  using a live per-refresh list (`liveNics`).
- **Start**, **create with the same name** and **Restore default** reconnect
  running VMs automatically (`_netReconnect`):
  - each adapter whose `vnetN` is not on the network's bridge is parked on a
    transient, isolated, IP-less network and moved back, with two
    `update-device --live` calls using its own live `<interface>`
    (`iface-retarget`);
  - libvirt detaches and re-attaches the tap on the host, and the guest sees
    nothing: same MAC, model, PCI address, `vnetN` and alias;
  - the parking network is destroyed afterwards;
  - every `vnetN` is then checked in `/sys/class/net/<tap>/master`, and any
    failure is reported in amber with VM and MAC — never silently.
- **Delete** stops the network only if it is active, and aborts if that fails.
  It undefines only if the network still exists (a transient one vanishes on
  stop). It then checks that the bridge is gone, and lists the running VMs
  whose adapter is now unconnected.

**Change network of an adapter (keeps identity):** `Vm.setNicSource(vm, mac,
"network"|"bridge", target)`.
- **Persistent:** the existing `nic-network` / `nic-bridge` change only
  `type` and `<source>`.
- **Live** (running or paused VM): `update-device --live` with the live
  interface retargeted.
- **Verified in the lab**, network↔network, network→host bridge→network on a
  running VM:
  - MAC, model, PCI address (`bus 0x01 slot 0x00`), `vnetN` and alias are
    unchanged, live and in the config;
  - the tap moves to the new bridge, and the guest re-leases on the new
    network.
- A live failure keeps the existing "saved, applies after restart" note.
- **UI wording:**
  - adapter card: **Change network** (same adapter, same MAC) vs **Remove**;
  - "Add an adapter" now says an added adapter is an extra card with a new MAC.
- The host-bridge choices (`Vm.userBridges`) leave out libvirt's own `virbrN`
  and Docker's bridges. Plugging straight into a `virbrN` bypasses the network
  and breaks on restart.

**Bridge naming:**
- Evaluated and **kept libvirt's `virbrN`**, now shown on each network card
  and in the diagnosis.
- Explicit names (`vx-<name>`) would not fix the restart problem, because a
  restarted network keeps its name either way. They would need truncation to
  15 characters, and the firewall exceptions below would need a second pattern.
- The diagnosis still treats `vx-*` bridges as libvirt-style when looking for
  orphans.

**Diagnose networks** (Host networks tab, on demand, read-only). It reports:
- running VMs' adapters not on their network's bridge, grouped per network and
  with the bridge's carrier state, plus a **Reconnect** button;
- adapters on a stopped or missing network;
- bridged adapters off their host bridge;
- a network's host address also present on another interface;
- subnets overlapping host interfaces or other libvirt networks;
- br_netfilter state;
- firewall problems, which open Settings → Virtualization:
  - **NixOS:** the rpfilter / input / filterForward exceptions. It reads the
    world-readable firewall scripts from the store, found through
    `systemctl show`, so no root is needed;
  - **other distros:** Docker/ufw active together with libvirt's nftables
    backend, read from `/etc/libvirt/network.conf`;
- an `nftables.service` without `virbr*` rules, and `flush ruleset`;
- firewalld (info only);
- orphan `virbrN` / `vx-*` bridges, with the removal command.

The fact extraction was checked against the real nixpkgs-generated rule files,
with and without each snippet. The decision logic was checked with synthetic
facts for every case.

### Firewall: what the user adds (shown in Settings → Virtualization → FIREWALL)

**NixOS, iptables firewall (default)** — only matters once br_netfilter is
loaded:
```nix
networking.firewall.extraCommands = ''
  ip46tables -t mangle -I nixos-fw-rpfilter -i virbr+ -m addrtype ! --dst-type LOCAL -j RETURN
'';
```
**NixOS, nftables firewall:**
```nix
networking.firewall.extraReversePathFilterRules = ''
  iifname "virbr*" fib daddr type != local accept
'';
networking.firewall.extraInputRules = ''
  iifname "virbr*" udp dport { 53, 67 } accept
  iifname "virbr*" tcp dport 53 accept
'';
# only with networking.firewall.filterForward = true:
networking.firewall.extraForwardRules = ''
  iifname "virbr*" accept
'';
```
**What these open, and what they keep:**
- Only frames that come in through a libvirt bridge **and are not addressed to
  this host** skip the reverse-path check.
- **Spoofing is still blocked, measured.** A VM spoofing a source address
  towards the host was still dropped by rpfilter. The same spoofed address
  forwarded out was still rejected by libvirt's own per-network source rule.
- DHCP/DNS from `virbr*` reaches libvirt's dnsmasq: the same two ports libvirt
  opens itself with the iptables backend.
- Nothing global changed: no firewall disable, no
  `bridge-nf-call-iptables = 0`, no `checkReversePath = "loose"`.
- All snippets went through the real NixOS module evaluation. nixpkgs'
  build-time `nft -c` accepted the nftables ones.

**NixOS stays declarative:** the shell only shows the snippets and never
changes the system. A matching NixOS fix for "Docker set DROP" would be
`virtualisation.libvirtd.firewallBackend = "iptables"`. It is not shown,
because on NixOS forwarding is already on before Docker starts (measured).

**Arch/CachyOS.** This is not the NixOS firewall, so the NixOS rules do not
apply:
- There is no netfilter rpfilter by default. systemd sets the kernel
  `rp_filter=2`, which does not look at bridged frames.
- What breaks VMs is Docker's or ufw's DROP policy against libvirt's default
  nftables backend, or a restrictive `nftables.service`.
- No new privileged helper was added. The repo's existing way to change the
  system on Arch is to show the commands to run, as for the libvirt setup
  itself.
```sh
sudo sed -i '/^[[:space:]]*firewall_backend[[:space:]]*=/d' /etc/libvirt/network.conf
echo 'firewall_backend = "iptables"' | sudo tee -a /etc/libvirt/network.conf
sudo systemctl restart libvirtd
```
- **Backend switch:** libvirt moves the rules of running networks to the new
  backend on restart (measured). Networks and VMs keep running, and the restart
  also re-plugs orphaned taps.
- **`nftables.service` with a drop-by-default `/etc/nftables.conf`:**
  - add, inside its input chain: `iifname "virbr*" udp dport { 53, 67 } accept`
    and `iifname "virbr*" tcp dport 53 accept`;
  - add, inside its forward chain: `iifname "virbr*" accept` and
    `oifname "virbr*" ct state established,related accept`.
- **firewalld:** nothing needed. libvirt's `libvirt` zone allows DHCP, DNS and
  forwarding.

### Lab results (final code, networks created by the shell)

| profile | internal VM↔VM | host-only (host `.254`) VM↔VM / ↔host | new NAT → internet | router VM on internal LAN → internet | router VM on host-only LAN (host `.254`, router `.1`) → internet |
|---|---|---|---|---|---|
| F0 no firewall, br_netfilter off | PASS | PASS | PASS | PASS | PASS |
| F1 NixOS iptables fw, Docker, br_netfilter, **no snippet** | FAIL | PASS | PASS | FAIL | FAIL (LAN itself PASS) |
| F2 same **+ extraCommands snippet** | PASS | PASS | PASS | PASS | PASS |
| P3/P4 NixOS nftables fw, **no snippets** (with or without Docker) | FAIL* | FAIL (no DHCP) | FAIL (no DHCP) | FAIL | — |
| F3 NixOS nftables fw + libvirt nftables + Docker + br_netfilter **+ snippets** | PASS | PASS | PASS | PASS | PASS |
| P3b/P3c nftables `filterForward = true`, without / with snippets | FAIL / PASS | VM↔VM FAIL, ↔host PASS / PASS | FAIL / PASS | FAIL / PASS | — |
| F4a Arch-like: Docker FORWARD DROP + libvirt nftables | FAIL | VM↔VM FAIL, ↔host PASS | FAIL | FAIL | FAIL |
| F4b same, libvirtd restarted with `firewall_backend = "iptables"` | PASS | PASS | PASS | PASS | PASS |
| F5a/F5b ufw-like INPUT+FORWARD DROP, libvirt nftables / iptables | FAIL / PASS | FAIL / PASS | FAIL / PASS | FAIL / PASS | FAIL / PASS |
| F6a/F6b restrictive `nftables.service` (reconstructed), without / with the 4 lines | FAIL / PASS | FAIL / PASS | FAIL / PASS | FAIL / PASS | FAIL / PASS |

\* with br_netfilter on; without it, internal works, but DHCP is still dropped.

**Also verified in the lab, through the shell's own code:**
- **Stop/start** of a network with two running VMs: both re-plugged, same
  MAC/PCI/`vnetN`, VM↔VM traffic back. No parking network left behind.
- **Delete + recreate** (internal → host-only, automatic `.254`) with two
  running VMs:
  - delete warned with VM and MAC, and the bridge was verified gone;
  - the diagnosis flagged the orphans;
  - the recreate re-plugged them; the client reached the router at `.1` and
    the host at `.254`.
- **Network restarted outside the shell:** the diagnosis showed it grouped,
  "no carrier", and the **Reconnect** button (real handler) fixed it.
- **Changing a running VM's NIC network** keeps its identity: network →
  network, network → host bridge → network.
- **Orphan bridge** (`virbr9` with no network): flagged, with `sudo ip link
  delete virbr9`.
- **Restore default network**, after `default` was deleted outside the shell
  with two VMs running on it:
  - both taps were re-plugged into the new `virbr0`;
  - the guests reached the internet again once they re-resolved the gateway's
    new MAC. A recreated bridge gets a new MAC, so this took about 40 s of ARP
    retries in the busybox guest, with no action needed.
- **No regressions** in add adapter (network), remove adapter, link
  down/up, restore `default`, or NAT `default`.

### Limits (honest)

- **No real NixOS or Arch machine was booted.** The NixOS firewall, Docker and
  libvirt are the real binaries and generated rules, but they ran inside a
  network namespace of an Ubuntu-based container kernel (6.18).
- **Arch was not run.** archlinux.org and its mirrors are blocked here, so:
  - no `pacman` and no Arch packages;
  - the Arch analysis is static, plus lab emulation: real Docker DROP, a
    ufw-like policy set, and an `nftables.conf` **reconstructed** from the
    Arch wiki description (not the verbatim file);
  - the CachyOS ufw default could not be confirmed (forum reports conflict),
    so the guidance says "only if you use ufw".
- **IPv6 could not be tested.**
  - The lab kernel boots with `ipv6.disable=1`, and br_netfilter then drops
    every bridged IPv6 frame ("Module ipv6 is disabled, so call_ip6tables is
    not supported").
  - The `ip46tables` and `inet` snippets cover IPv6 by construction, but that
    part is **unverified at runtime**.
- **libvirt's nftables backend needed one test-only shim.** Its DHCP-checksum
  `tc … action csum` needs `act_csum`, which this container kernel lacks.
  Real distro kernels ship it.
- **No KVM** (TCG only), **no real Windows guest**, **no physical NIC**: bridged
  mode used a host bridge with an address but no enslaved NIC.
  `direct`/macvtap adapters are not created by the shell. Changing one goes
  through the same live update, which libvirt refuses for macvtap, and then
  falls back to "saved, applies after restart".
- **Hot-plug limits in the minimal lab guests**, not caused by this session:
  live attach of a second extra adapter found no free PCIe root port, and live
  NIC unplug was not acknowledged by the busybox guest. Both are existing
  code paths, and both reported honestly.

## Session: VM manager — open a VM's display on the dedicated GPU (hybrid laptops)

### Files changed

| file | what |
|---|---|
| `config/vexyon/bin/vexyon-gpu-detect` | new `offload` subcommand (same block in both trees) |
| `config/vexyon/services/Vm.qml` | `dgpu` + `detectGpu()`; `start(name, onDgpu)`, `openViewer(name, onDgpu)` |
| `config/vexyon/modules/VmManager.qml` | two buttons + the explanation line; probe once when the manager opens |
| `config/vexyon/services/I18n.qml` | ES strings (11) |

**Byte-identical across trees:**
- `Vm.qml`, `VmManager.qml` and `I18n.qml` are `cmp`-identical, as before.
- `vexyon-gpu-detect` gets the same `offload` block in both trees. The two
  files still differ only where they already did: the NixOS-only `is-igpu`
  subcommand, its header lines, and the usage line.

**Not touched:** the bar panel (`VmPanel.qml`), whose "Display" button keeps
the normal launch; the bridge; `install.sh`; the Nix module.

### Read this first: what the button does, and what it does not

- **It only chooses which host GPU the viewer window (`virt-viewer`) may use.**
  The VM gets no GPU. That would be VFIO passthrough, which this project rules
  out; nothing about the domain or the guest changes.
- **Measured before building:** for the VMs this manager creates (SPICE without
  GL; `<graphics type='spice'>` has no `<gl enable='yes'/>`), the viewer does
  not use any GPU at all.
  - Setup: real QEMU 10.2.4 (qxl, SPICE, no GL), real `remote-viewer`
    (virt-viewer 11.0, spice-gtk 0.42) under Wayland.
  - The guest displayed fine. All 52 frames were `wl_shm` (CPU) buffers, and
    no GL/EGL/GPU driver library was mapped into the process.
  - Re-run with exactly the variables `prime-run` sets, plus `DRI_PRIME=1`:
    identical.
  - The source agrees: spice-gtk switches to its GL widget only when the server
    sends a GL scanout (SPICE GL); otherwise it paints with cairo.
- **So with these VMs the difference may be none,** and the UI says so. It can
  only matter for a domain the user defined with SPICE GL, where the viewer
  composes with GL. Not testable here (no GPU).
- **The user decided to build it anyway** (asked explicitly this session). The
  wording below is chosen so it doesn't promise more than that.

### UI wording (exact)

Only on hybrid machines. With no dGPU nothing is added: no button, no line.

| element | EN | ES |
|---|---|---|
| next to **Start** | Start (display on dedicated GPU) | Iniciar (pantalla en la GPU dedicada) |
| next to **Open display** | Open display on dedicated GPU | Abrir pantalla en la GPU dedicada |
| line under them, dGPU on | Dedicated GPU (NVIDIA): only the window that shows the VM uses it; the VM itself gets no GPU. VMs without 3D, like the ones created here, are drawn on the CPU either way, so the difference may be none. | GPU dedicada (NVIDIA): solo la usa la ventana que muestra la VM; … |
| line, dGPU off (amber) | Dedicated GPU is currently disabled: \<reason\>. Only the normal start is available. | La GPU dedicada está desactivada: \<motivo\>. … |

**Reasons:** envycontrol is in integrated mode · supergfxctl is in Integrated
mode · supergfxctl has reserved it for passthrough, Vfio mode · it is bound to
vfio-pci, reserved for passthrough · no graphics driver is loaded for it.

**Button states:** with the dGPU off both buttons are visible but greyed, and a
click does nothing. With it on they follow the same rules as Start / Open
display (Start only when shut off; Open display only when running).

### Detection: reused, not a second detector

`vexyon-gpu-detect offload` runs **after the same sysfs scan and the same
mode decision** that pin the shell to the iGPU. It does not touch `env`, `lua`
or `is-igpu`: 72 outputs were compared against the committed script on every
test layout, all byte-identical.

| `vexyon-gpu-detect` mode | `offload` state | UI |
|---|---|---|
| `pin`, `nopin-external` (iGPU candidate + another GPU) | **on** | both buttons active |
| `static-single`, and the only GPU is an iGPU candidate, but a dGPU is known to be off | **off** | greyed + reason |
| `static-single` otherwise (one GPU, e.g. RTX-only tower) | none | nothing |
| `static-nvidia` (Nvidia drives the displays: MUX dGPU mode, desktop) | none | nothing; the dGPU already is the main GPU |
| `static-none` | none | nothing |

**"on": which card is the dGPU.** Any DRM card that isn't the elected iGPU;
with several, the Nvidia one, otherwise the one with the most VRAM. Not
"Nvidia exists": a lone Nvidia is `static-single` → none.

**"off": how a switched-off dGPU is found.** Only checked when the remaining
GPU is an iGPU candidate:
1. A PCI display-class device (`0x03xxxx`) with no DRM card: bound to
   `vfio-pci`, or its driver blacklisted.
2. `envycontrol --query` = `integrated`, or `supergfxctl -g` =
   `Integrated` / `Vfio`. Both run with `timeout 3`, and only if the tool is
   installed.
   - In integrated mode these tools **remove the dGPU from the PCI bus**, so
     sysfs has no trace of it. Only they know it exists.
   - **Limit:** a dGPU removed by some other means looks exactly like a
     single-GPU machine, so no button appears. That is the honest answer to
     "if the detection can reliably determine this".

**How to put one app on the dGPU** (`env=`): the same mechanisms the project
already relies on. `install.sh`/`vexyon-gpu-detect` say the session pin leaves
"prime-run/DRI_PRIME" working per app.
- **Proprietary Nvidia driver:** the trio `prime-run` sets,
  `__NV_PRIME_RENDER_OFFLOAD=1 __VK_LAYER_NV_optimus=NVIDIA_only __GLX_VENDOR_LIBRARY_NAME=nvidia`.
  The pin mode sets these three the other way for the session; per app they
  are overridden.
- **Any Mesa driver** (amdgpu, radeon, i915, xe, nouveau):
  `DRI_PRIME=pci-<domain_bus_dev_fn>` of that card.
- `prime-run` itself is **not** hard-coded: the project never installs it
  (Arch's optional `nvidia-prime`; NixOS has `nvidia-offload` only with
  `hardware.nvidia.prime.offload.enableOffloadCmd`). The decision stays in
  `vexyon-gpu-detect`.

**Launch:** `env <vars> virt-viewer <same args as before>`.
- `env` execs, so the window is still class `virt-viewer`. The bridge's
  `vexyon-virt-viewer-unset-initial-ws` rule (focused monitor, not DP-1) still
  matches, and it still opens windowed (`-f` only with
  `virtualization.viewerFullscreen`).
- "Start (display on dedicated GPU)" always opens the display when the VM is
  up, even with `virtualization.openOnStart` off. It uses the same bounded wait
  for `domdisplay` as Start.

**Cost:** one `bash vexyon-gpu-detect offload` each time the VM manager window
opens (`Vm.detectGpu()` in `onVisibleChanged`). No daemon, no timer: a dGPU
only changes state across a reboot or logout (envycontrol, supergfxctl). It is
run through `bash` because a GitHub web upload drops the `+x` bit.

### Verification

**Static, both trees.** `vexyon-gpu-detect offload` against fake sysfs trees,
through the script's own `VEXYON_GPU_SYS` override plus the new
`VEXYON_PCI_SYS`. Same results in both trees:

| layout | mode | offload |
|---|---|---|
| RTX 5080 only (the tower) | static-single | **none** |
| RTX 5080 only + envycontrol/supergfxctl claiming integrated | static-single | **none** (guard) |
| Intel + NVIDIA (proprietary) | pin | on, NVIDIA, Nvidia trio |
| Intel + NVIDIA (nouveau) | pin | on, `DRI_PRIME=pci-0000_01_00_0` |
| AMD APU + NVIDIA | pin | on, NVIDIA, Nvidia trio |
| Intel + AMD dGPU | pin | on, AMD, `DRI_PRIME=pci-0000_03_00_0` |
| AMD + AMD (no boot_vga; APU found by smaller VRAM) | pin | on, AMD dGPU, `DRI_PRIME` |
| Intel + Intel Arc (xe) | pin | on, Intel, `DRI_PRIME` |
| Intel + NVIDIA, monitor on the dGPU | nopin-external | on |
| NVIDIA bound to vfio-pci | static-single | off, no-driver / vfio-pci |
| NVIDIA with no driver | static-single | off, no-driver |
| dGPU removed + envycontrol `integrated` | static-single | off, envycontrol-integrated |
| dGPU removed + supergfxctl `Integrated` / `Vfio` / `Hybrid` | static-single | off / off / none |
| dGPU removed, no switcher | static-single | none (limit above) |
| MUX dGPU mode (NVIDIA boot_vga) | static-nvidia | none |

`bash -n` passes in both trees. qmllint (Qt 6.11.2, `qs.*` tree), old vs new:
same warning counts for `Vm.qml`, `VmManager.qml` and `I18n.qml`.

**Live** (cloud container, **not the tower**): real libvirtd 12.2.0 + QEMU
10.2.4 (TCG) with a throwaway domain `vexyon-throwaway-gpu`, deleted afterwards.
**Ryoku2 was never touched.** Real shell on headless sway, opened through the
launcher with real key presses; buttons clicked with real pointer events.
- **No GPU** (this container has none → `static-single`, the same path as the
  single-GPU tower): only **Start** and **Open display**, no line.
- **Normal Start, after the change:** VM running, `virt-viewer` with the same
  arguments as before and no offload variables, `app_id` `virt-viewer`,
  `fullscreen_mode` 0.
- **Fake Intel+NVIDIA layout** → both buttons and the line. "Open display on
  dedicated GPU" → `virt-viewer` (same arguments) with the Nvidia trio in its
  environment, class `virt-viewer`, windowed.
- **Fake Intel+AMD layout, `openOnStart` off** → "Start (display on dedicated
  GPU)" started the VM and opened the display with
  `DRI_PRIME=pci-0000_03_00_0`, tiled next to the manager.
- **Fake vfio layout** → greyed buttons + amber reason; clicking the greyed
  button launched nothing.
- **Fake removed dGPU + envycontrol shim, in Spanish** → greyed + "envycontrol
  está en modo integrada".
- **Test-only shims, all in the scratch copy, none in the repos:**
  - the KVM-device and libvirt/kvm group checks were forced to pass (the
    container has no `/dev/kvm`);
  - fake sysfs trees;
  - a fake `envycontrol`.

### Not verified (needs a real hybrid laptop)

- Real dGPU offload: whether the viewer actually lands on the dGPU, power-up
  and power-down, cross-GPU buffer sharing.
- Real `envycontrol --query` / `supergfxctl -g` output. The shims print their
  documented values.
- Hyprland itself: sway was used. The focused-monitor rule is untouched and the
  window class is unchanged, which is what it matches on.
- **This tower** (RTX 5080 only): its `static-single` path was checked with the
  fake RTX-only layout and the GPU-less container, not on the tower.
- **Arch:** checked statically only (no pacman here). Its files are identical
  to NixOS except for the pre-existing `is-igpu` lines.

### To check on a hybrid laptop

1. Open the VM manager. The two "dedicated GPU" buttons and the line should
   appear, naming the dGPU.
2. Click "Open display on dedicated GPU" for a running VM. In another terminal,
   `tr '\0' '\n' < /proc/$(pgrep -n virt-viewer)/environ | grep -E 'PRIME|NV_|GLX'`
   should show the offload variables.
3. `envycontrol -s integrated` (or `supergfxctl -m Integrated`), reboot or log
   in again, and reopen the manager: greyed buttons with the reason.

---

## Session: built-in screen recorder (wf-recorder, native Quickshell UI, Super+Shift+R)

### Files changed

Byte-identical in both trees unless noted.

| file | what |
|---|---|
| `config/vexyon/services/Recorder.qml` | **new**, the only door to the recorder: switch, detection, start/stop, wrapper script |
| `config/vexyon/modules/RecorderPanel.qml` | **new**, the picker: one tile per monitor + Region, sound choice, Stop while recording |
| `config/vexyon/modules/ScreenshotOverlay.qml` | record mode: the existing region selector hands the box to the recorder |
| `config/vexyon/modules/WidgetView.qml` | `recorder` bar indicator (elapsed time + stop), click = stop |
| `config/vexyon/services/WidgetRegistry.qml` | catalog entry `recorder` (only offered with the switch on), `barSection()`, `addWidgetAt()`, `hasWidget()` |
| `config/vexyon/modules/Bar.qml` | one line: sections come from `WidgetRegistry.barSection()` |
| `config/vexyon/modules/Settings.qml` | new page **Recording → Screen recording** |
| `config/vexyon/services/Panels.qml` | `recorder`, `recordRegion`, `signal regionPicked` |
| `config/vexyon/shell.qml` | `GlobalShortcut "recorder"` + `LazyLoader` for the picker |
| `config/vexyon/modules/Launcher.qml` | "Screen recorder" entry (switch on only) + **pre-existing search bug fixed** (below) |
| `config/vexyon/modules/KeybindEditor.qml` | "Screen recording: open / stop" in the bindable shell actions |
| `config/vexyon/services/Icons.qml` | `record`, `stop` glyphs |
| `config/vexyon/services/I18n.qml` | ES strings (62) |
| `config/vexyon/shell.json`, `share/vexyon/defaults/keybinds.json` | `recorder` keybind; seed gets `"recording": {"enabled": false}` |
| NixOS `config/vexyon/bin/vexyon-seed` | `LATE` += `recorder` |
| Arch `install.sh` | `LATE` += `recorder` (and the step label) |

**Not touched, on purpose:** `nix/module.nix`, `nix/package.nix` and the
`install.sh` package list. wf-recorder is an opt-in host prerequisite exactly
like libvirt/QEMU, not a shell dependency. The Nix package and `install.sh`
already copy `services/`, `modules/` and `config/vexyon/` wholesale, so the two
new files ship with no packaging change.

### Backend: wf-recorder, and what "PipeWire" really means here

**Chosen: `wf-recorder` 0.6.0** (latest upstream tag; HEAD has only docs/packaging
commits since). Small CLI, FFmpeg libraries for encoding, built for wlroots-style
compositors, already packaged on both platforms. Alternatives looked at:
- **gpu-screen-recorder:** monitor capture needs its KMS helper with
  `cap_sys_admin` (a NixOS module / setcap), and its portal mode shows a picker
  dialog on every start. Heavier, and not a plain opt-in package.
- **wl-screenrec:** VA-API only, no software fallback.
- **OBS:** a GUI app, the opposite of this feature.

**Capture path, verified in the sources, not assumed:**
- **Video does NOT go through the portal or PipeWire.** wf-recorder 0.6.0 speaks
  only `wlr-screencopy-unstable-v1` (`proto/meson.build`). Hyprland main (0.56,
  `CMakeLists.txt`) still serves it, next to `ext-image-copy-capture`. It is the
  same protocol `grim` uses for Vexyon's screenshots, and the one
  xdg-desktop-portal-hyprland itself uses to feed PipeWire for screen sharing.
  Going direct skips the portal's share-picker dialog and one copy.
- **Sound goes through PipeWire,** via its PulseAudio server (`pipewire-pulse`,
  already a dependency on both platforms: `services.pipewire.pulse` in the
  module, `pipewire-pulse` in `install.sh`). Arch builds wf-recorder against
  libpulse only; nixpkgs builds both PulseAudio and PipeWire backends (checked
  with `ldd`). The shell always passes `--audio-backend=pulse`, which works on
  both and keeps `@DEFAULT_MONITOR@` meaningful.
- **Hyprland permissions:** screencopy is only gated when
  `ecosystem:enforce_permissions` is on (default **off**, `ConfigValues.cpp`).
  Vexyon doesn't turn it on. A user who does needs a screencopy allow rule for
  wf-recorder, as for grim.

**Region selection needs no `slurp`.** The shell already has its own region
selector (`ScreenshotOverlay`). It now has a record mode (`Panels.recordRegion`);
Enter hands the `X,Y WxH` global geometry to `Recorder.startRegion` through
`Panels.regionPicked`.

**Package names:**

| | package | verified how |
|---|---|---|
| NixOS | `wf-recorder` (nixos-26.05: 0.6.0) | built/fetched from `channels.nixos.org/nixos-26.05`; binary run; `ldd` shows libpulse + libpipewire |
| Arch | `wf-recorder` (extra, 0.6.0-1; deps include libpulse; slurp optional) | the archlinux.org package page as indexed by web search. **The environment's network policy blocks archlinux.org and every Arch mirror, so the database itself could not be queried.** Docker images were tried as a source of `extra.db`: the official and CachyOS images ship empty `/var/lib/pacman/sync`. |
| Arch, sound only | `pipewire-pulse` (extra) | same, archlinux.org page via search |

### How a recording runs (and stops)

`Recorder._launch()` runs ONE `bash -c` wrapper as a Quickshell `Process`:
`bash -c <script> vexyon-record <dir> <Recording_date> <mp4|mkv> <wf-recorder args>`.
- **Arguments:**
  - monitor: `-o NAME`; region: `-g "X,Y WxH"`.
  - sound: `--audio-backend=pulse --audio=@DEFAULT_MONITOR@` (system) or
    `@DEFAULT_SOURCE@` (mic), only when detection says sound works.
  - Always `-y` plus a name that never clashes (`Recording_<date>[-N].<ext>`),
    so wf-recorder never stops to ask anything.
- **`recording` IS `Process.running`.** The indicator binds to it: it appears
  when the process starts and goes away when it exits. No timer, no polling.
- **Stop = close the wrapper's stdin** (`Process.stdinEnabled = false`). A
  watcher in the wrapper waits for EOF on that pipe and sends wf-recorder
  SIGINT (its graceful path: it writes the trailer).
- **Shell death or reload stops it too.** Quickshell's `Process` destructor
  SIGKILLs the wrapper, and a crashed shell closes the pipe. Either way the
  watcher gets EOF, so a recording never outlives the shell, and orphaned
  watchers clean up the temp log themselves.
- **Found live, handled:** after SIGINT wf-recorder writes and closes the file
  from its encoder thread at once, but its main thread only returns on the
  *next* screencopy frame. Captures are damage-driven, so on an idle monitor
  that frame may never come. A bare `wf-recorder` stayed alive indefinitely on
  a static screen, with the file already complete.
  - libx264 prints its `kb/s:` summary when the encoder is freed, which happens
    after the file is closed.
  - The watcher waits for that line, then ends the process. A 10 s cap ends it
    regardless.
  - Hyprland source agrees: copy-with-damage frames wait for the monitor to
    render (`ScreenshareFrame.cpp`).
- **Defaults:** the codec is wf-recorder's (libx264 superfast/crf 20, yuv420p,
  AAC 48 kHz). Odd region sizes are fine: 601×301 came out 600×300. Rotated
  monitors come out upright (wf-recorder applies the output transform).

### Detection and setup instructions (same pattern as the VM manager)

**Probe:** `Recorder.detect()`, one bash.
- `command -v wf-recorder`, plus its version.
- Audio support compiled in: the `-a, --audio[=DEVICE]` help line. Note that
  `--audio-backend` is listed even in builds without audio, so it can't be the
  test.
- PulseAudio socket: `$XDG_RUNTIME_DIR/pulse/native` or `$PULSE_SERVER`.
- `/etc/os-release`.

**When it runs:** only when the Settings page or the picker opens, or when the
switch goes on. `prime()` survives the Config-not-parsed-yet race, as
`Vm.prime()` does.

**Instructions:** shown only when something is missing, chosen from
`/etc/os-release` with the same short platform list as `Vm.platform`.
- **NixOS:** "PART A: nothing to paste as a new block" (said explicitly, so the
  VM page's two-part format still reads right). Then "PART B: ADD to a list you
  ALREADY have": `wf-recorder` inside the existing
  `environment.systemPackages`, in amber, repeating the
  "attribute already defined" warning, plus a Home Manager `home.packages`
  note. Then THEN: `sudo nixos-rebuild switch` (+ flake note); no logout needed.
- **NixOS, sound missing:** "CHANGE the line you already have":
  `services.pipewire.pulse.enable = true;`. The module already defaults it on,
  so a missing server means the user set it false somewhere, and a second
  definition would conflict.
- **Arch/CachyOS:** `sudo pacman -S --needed wf-recorder`. If sound is missing,
  also `sudo pacman -S --needed pipewire-pulse` and
  `systemctl --user enable --now pipewire-pulse.socket`.
- **Unknown system:** the generic component list, no package names.

### Zero cost with the switch off

`recording.enabled` defaults to **false** (in the seed, and the code default).
With it off:
- **Shell:** the picker's `LazyLoader` is inactive. The shortcut reads Config
  first and goes to Settings → Screen recording without touching `Recorder`.
- **Bar:** `WidgetRegistry.barSection()` drops `recorder` entries, so the bar
  doesn't even create the pill's slot. Its position in shell.json is kept for
  when the switch comes back on.
- **Widget catalog and launcher:** they read Config, not `Recorder`.
- **Settings:** the page's whole body is a `Loader` (not `visible`), so opening
  the page with the switch off does not create `Recorder`. That is stricter
  than the VM page, whose `Vm.prime()` creates `Vm`.

With it on but idle there is no process and no timer. The bar has an empty
`Item` per bar whose inner `Loader` is inactive until a recording starts.

**Proven at runtime** with test-only `console.log` lines in a scratch copy (not
in the repos):

| state | what the log showed |
|---|---|
| fresh start, switch off | nothing: no singleton, no bar slot, no picker, no child process |
| Settings page opened, switch off | still no `Recorder` |
| switch on | singleton + one empty slot per bar; no content until recording |
| recording | content created on all 3 bars; on stop, destroyed on all 3 |
| switch turned off | slots destroyed on all bars; launcher search "record" → no results; shortcut → Settings page |
| restart with switch off, `recorder` still in the bar layout | zero recorder objects, zero processes |

Within one session, a `Recorder` that was created stays: QML singletons are
never destroyed. It is a few properties and two idle `Process` objects with no
process, the same as `Vm`.

**Elapsed time:** from the shared `Time` clock. The indicator holds
`Time.ssWatchers` only while it exists, so the clock ticks per second during a
recording and drops back to per-minute afterwards.

### Bar indicator

- Catalog type `recorder`, offered only with the switch on.
- Turning the switch on adds it once at the start of the right section (if it
  is not on the bar already): without it there would be no sign a recording is
  running. It is invisible except while recording, so this changes nothing on
  the bar otherwise. If removed, Settings offers "Add the recording indicator
  to the bar".
- While recording it shows: red dot, `MM:SS` (or `H:MM:SS`), a stop square.
  Clicking the pill stops. "Saving…" shows while the file is finished.
- Vertical bars stack it.

### Keybind: Super+Shift+R

**Collision check:** Super+Shift+R is in no Vexyon default and not in the seed
shell.json.
- Super+Shift is used for C (calculator), F (fullscreen, seed only), S, the
  arrows and the workspace numbers. Mouse binds are Super+mouse buttons.
- Hyprland ships no built-in binds.
- **No collision, so no question raised.**

**Behaviour:** recording → stop. Region overlay open → cancel it. Otherwise
toggle the picker. With the switch off it opens Settings → Screen recording
(like Super+V).

**Registration:** the defaults + seed carry
`{"id":"recorder","mods":["SUPER","SHIFT"],"key":"R","action":"global","arg":"recorder"}`.
- The real bridge `build_keybinds_lua` emits
  `hl.bind("SUPER + SHIFT + R", hl.dsp.global("quickshell:recorder"))`.
- It is listed in the keybind editor's actions, and shows in the keybind guide
  (calendar panel), which lists `Config.keybinds`.
- `LATE` seeding was run on copies: added once to an existing shell.json, and
  skipped when the user already had Super+Shift+R.

### Settings → Recording → Screen recording

1. **Switch,** with its zero-cost text.
2. **Status card** (green/amber, refresh button) and the granular component list.
3. **Setup for your system** (only if something is missing).
4. **Options:**
   - Sound: No sound / System sound / Microphone. One source at a time:
     wf-recorder takes a single audio device; mixing both would need a
     combined PipeWire source.
   - Format: MP4 / MKV, both H.264 + AAC.
   - Folder: default `~/Videos/Recordings`, next to `~/Pictures/Screenshots`.
5. **Open:** the current shortcut, read from shell.json; "Open the recorder";
   the "add indicator" button when needed; the last file or last error.

### Pre-existing bug fixed in passing: launcher search

`Launcher.qml` did `(a.command || a.execString || "").toLowerCase()`.
- In Quickshell 0.3.0 `DesktopEntry.command` is a `QVector<QString>` (a list),
  so this threw for every desktop entry and **any typed query aborted
  `rebuild()`**: the list never filtered. Seen in the log as
  `TypeError: Property 'toLowerCase' of object libreoffice,--impress`.
- It has been there since the first upload, and it hid the new
  "Screen recorder" entry from search.
- Now `String(...)`. Same matching, no throw. Verified: "record" → only
  "Screen recorder".

### Verified live (cloud container, NOT the user's machine)

**Setup:**
- Real wf-recorder 0.6.0 (nixos-26.05).
- Real PipeWire 1.6.6 + WirePlumber + pipewire-pulse.
- The real shell (quickshell 0.3.0, Mesa llvmpipe) on headless sway with
  HEADLESS-1 1920×1080, **HEADLESS-2 1080×1920 portrait (transform 90)** and
  HEADLESS-3.
- A test-only fake Hyprland IPC for monitor offsets and focus.
- Every click was a real pointer event (persistent `zwlr_virtual_pointer_v1`
  helper). Every key was a real `wtype` key event.
- Sound was identified by tone: 880 Hz played on the "speakers" sink, 440 Hz
  fed into a test mic.

**Detection** (by clicks in Settings):
- wf-recorder missing → red ✗ and the setup section.
- Ubuntu → generic list.
- NixOS and CachyOS (`ID_LIKE=arch`), set through a test-only os-release
  override, → their own texts, each also with sound missing.
- Installed → green "ready (wf-recorder 0.6.0)", setup hidden.

**Recordings** (all decode fully; packet DTS strictly increasing):

| target | how chosen | sound | stop | result |
|---|---|---|---|---|
| HEADLESS-3 | Enter in the picker | system | click on the bar indicator | MP4 1920×1080, AAC; tone 880 Hz |
| HEADLESS-2 (portrait) | click on its tile | mic | Stop button in the reopened picker | MKV 1080×1920, upright; 440 Hz |
| region 601×301 on HEADLESS-2 | real drag in the overlay, Enter | | Super+Shift+R on a static screen | 600×300 with the right content; wf-recorder gone in 0.12 s |
| HEADLESS-1 | → key in the picker, Enter (Spanish, Catppuccin Latte) | mic | | |
| HEADLESS-2 | | No sound | | video-only file |

**Indicator:**
- Appeared on all three bars, portrait included, the moment recording started.
- Showed the right elapsed time (00:08 at ~9 s, counted from the click).
- Disappeared on stop.
- Frame 0 of every file is clean: the picker/overlay is unmapped first.

**Stops** (wf-recorder exit after the action):
- bar click 0.15 s; picker Stop 0.15 s; shortcut 0.12 s;
- **switch turned off mid-recording 0.25 s** (file finished);
- **shell hot-reload mid-recording ~2 s** (MKV complete);
- **`kill -9` of the shell mid-recording 0.24 s** (MP4 complete with its index).
- After each: no wf-recorder, no wrapper, no temp file.
- Standalone, on a static screen with no shell, the stdin-EOF stop took
  0.32 s where plain SIGINT never returned.

**Notifications and errors:**
- "Recording saved" with path and icon reached the notification center (Vexyon
  has no popups).
- An unwritable folder (`/proc/vexyon-nope`, typed into the field) →
  "Recording failed: Cannot create …" in Settings and as a notification;
  nothing left running.

**Launcher:** the entry exists only with the switch on, and Enter opens the
picker on the focused monitor.

**Keybind:** sway has no Hyprland global-shortcut protocol. A test sway bind on
the real Super+Shift+R key ran the `onPressed` body, copied verbatim from
shell.qml at test time. Result: picker on the focused monitor, stop while
recording, Settings with the switch off.

### Static only

- **Arch (no pacman here):** the 15 shared files are `cmp`-identical to NixOS.
  `bash -n` passes on `install.sh`, `vexyon-seed` and the wrapper script
  extracted from `Recorder.qml`.
- **qmllint** (Qt 6.11.2, `qs.*` tree), old vs new for every changed file: no
  new warning type.
  - The extra counts are the existing classes: unqualified access, `Loader.item`
    typed as QObject, `GlobalShortcut` unresolved (no Hyprland plugin for lint),
    Process `onExited` typing.
  - `Recorder.qml` has only the last of those.

### Not verified here

- Real Hyprland (no GPU in the container): its screencopy path, its damage
  timing, and the global shortcut through Hyprland itself.
- The permission prompt with `enforce_permissions` on.
- Your monitors, including the real DP-2 portrait, and fractional scales.
- CPU load of software x264 at your resolutions.

### Known limits (MVP, by design)

- One audio source at a time.
- One monitor (or one region inside one monitor) per recording; wf-recorder
  can't span outputs.
- No pause, no editing, no streaming, no webcam overlay.
- Frame rate is variable, damage-driven: an idle screen records few frames.
  That is normal for wf-recorder and keeps files small.

### To check by hand on the tower

1. Settings → Recording → Screen recording: turn it on. It should show the NixOS
   / Arch lines until wf-recorder is installed, then green after the refresh
   button.
2. Super+Shift+R on each monitor, including DP-2. Pick "This screen", wait,
   press Super+Shift+R again. Play the file (`mpv ~/Videos/Recordings/…`).
3. Super+Shift+R → R → drag a box → Enter. Stop from the bar indicator.
4. Try System sound and Microphone, and check that the file has sound.
5. After stopping: `pgrep -x wf-recorder` prints nothing. For the shell, use the
   `/proc/*/exe` recipe: there is still exactly one quickshell.
6. Turn the switch off: the indicator and the launcher entry are gone.

---

## Session: DNS selector, Vexyon fastfetch greeting, Super+Shift+C calculator

### Files changed

Byte-identical in both trees unless noted.

| file | task |
|---|---|
| `config/vexyon/services/Network.qml` | DNS: read + apply (`dnsPresets`, `refreshDns`, `setDns`) |
| `config/vexyon/modules/NetworkPanel.qml` | DNS card under the Wi-Fi / Ethernet tab |
| `config/vexyon/modules/Calculator.qml` | **new**, the calculator |
| `config/vexyon/services/Panels.qml` | `calculator` flag (part of the `closeAll()` set) |
| `config/vexyon/shell.qml` | `GlobalShortcut "calculator"` + `LazyLoader` |
| `config/vexyon/modules/KeybindEditor.qml` | "Open calculator" added to the bindable shell actions |
| `config/vexyon/modules/Settings.qml` | Behavior → Terminal: greeting choice |
| `config/vexyon/services/I18n.qml` | ES strings for all three |
| `config/vexyon/shell.json`, `share/vexyon/defaults/keybinds.json` | `calculator` keybind |
| `config/vexyon/bridge/vexyon-bridge.py` | fastfetch config + generated fish greeting. Same change set in both trees; the files differ elsewhere, so it was patched, not copied. |
| `config/fish/conf.d/vexyon-greeting.fish` | **deleted in both trees.** The bridge generates it now. When uploading, delete `config/fish/` on GitHub too. |
| NixOS `config/vexyon/bin/vexyon-seed` | `LATE` += `calculator` |
| Arch `install.sh` | `LATE` += `calculator`; the `cp config/fish` line removed (the directory no longer exists) |

No new daemon, process, poll or dependency. The calculator is pure QML,
fastfetch was already installed, and DNS uses the `nmcli` the module already
calls.

### Prerequisite: Wi-Fi module

- The `--rescan no` fix from the earlier session is present and identical in
  both trees (`Network.qml` lines with `device wifi list --rescan no`).
- **Live, with real NetworkManager 1.56:** the quick-settings tile and the
  network panel showed the connected device and its DHCP address
  immediately.
- **Not testable here:** a real Wi-Fi radio (none in the container), so the
  Wi-Fi tab itself was not clicked.

### Task 1: DNS selector

**Per connection, not global.** It writes `ipv4.dns`/`ipv6.dns` +
`ipv{4,6}.ignore-auto-dns` into the NetworkManager **profile of the active
connection** on the current tab's device (Wi-Fi tab → active Wi-Fi, Ethernet
tab → wired). So home Wi-Fi can use Cloudflare while café Wi-Fi stays
automatic, and the choice follows that profile. Nothing global
(`NetworkManager.conf`), and no root needed beyond what NM's polkit already
grants for editing connections. The card says so: "Only for this connection:
\<name\>".

**Choices:**

| choice | IPv4 | IPv6 |
|---|---|---|
| Automatic | from DHCP | from RA |
| Cloudflare | 1.1.1.1, 1.0.0.1 | 2606:4700:4700::1111, ::1001 |
| Google | 8.8.8.8, 8.8.4.4 | 2001:4860:4860::8888, ::8844 |
| Quad9 | 9.9.9.9, 149.112.112.112 | 2620:fe::fe, 2620:fe::9 |
| Custom | free list, spaces/commas, validated in the panel | (same list) |

**Shows what is really in use:** `nmcli device show <dev>` (`IP4.DNS`/`IP6.DNS`)
in the card header. That works the same with `dns=default` (NixOS default,
resolvconf) and with systemd-resolved.

**Commands** (each verified against real NM 1.56 before writing code):
1. `nmcli connection modify <uuid> ipv4.dns "<list>" ipv4.ignore-auto-dns yes|no [ipv6.dns … ipv6.ignore-auto-dns …]`
2. `nmcli device reapply <dev>`: applies to the **live** connection without
   deactivating it. Measured ~20 ms; the device stays `100 (connected)`; no
   reactivation.
3. Only if NM refuses the reapply: `nmcli connection up <uuid>` (a short
   drop). The panel shows "Reconnecting to apply DNS…" while that happens,
   then "DNS updated (reconnected)".
4. Errors from `nmcli` (invalid address, permissions) are shown in red. A
   failed `modify` changes nothing.

**IPv6:**
- A non-automatic choice ignores the automatic DNS of **both** families.
  Otherwise the router's RA DNS would keep leaking past the choice.
- IPv6 servers are set only if the list has some. IPv4 servers resolve AAAA
  too.
- NM **rejects** `ipv6.dns` when `ipv6.method` is `disabled` or `ignore`
  (tested: "this property is not allowed for method=…"). For such profiles
  only IPv4 is touched, and the card says "IPv6 off, IPv4 only".

**Cost:** read on demand (panel open, tab or connection change, after
applying). No new timer or poll.

**Verified live (cloud container, NOT the user's machine).** Setup: real NM
1.56 + **systemd-resolved** + dnsmasq (DHCP DNS 10.77.0.53), all in a private
network/mount namespace (the container's `/etc` and `/run` untouched). The
real shell was driven by real pointer and keyboard events. Results:
- **Opening:** control centre → Ethernet tile → panel → DNS card
  "Automatic · In use: 10.77.0.53".
- **Cloudflare:** `resolvectl dns` → `1.1.1.1 1.0.0.1`; NM still connected,
  same active connection; "DNS updated, without reconnecting".
- **Custom, typed:** "9.9.9.9 2620:fe::fe" → `resolvectl` 9.9.9.9; profile
  has both families. An invalid "1.2.3.400" was rejected in the panel and
  the profile left untouched. Custom via the Apply button works too.
- **Forced reapply failure** (test-only `nmcli` wrapper): the
  reconnect path ran, showed its status, and Google ended up live.
- **Restore:** "Automatic" → profile back to empty lists +
  `ignore-auto-dns no`, exactly as before; `resolvectl` back to 10.77.0.53.
- **Light theme** (Catppuccin Latte): the card reads fine.

**Test-only shims:**
- The sandbox veth reports TYPE `veth`, which the panel (rightly) ignores. A
  wrapper relabelled it `ethernet` in the device table only; every DNS
  command went to the real nmcli.
- **IPv6 could not be tested on the wire:** this container's kernel has no
  IPv6 (no `AF_INET6`). IPv6 was verified at profile level (stored by NM,
  shown in `IP6.DNS`), not by resolved.

### Task 2: Vexyon fastfetch on terminal open

**What was there:**
- The bridge already generated a themed `~/.config/vexyon/fastfetch.jsonc`
  (custom fields, theme colours, but fastfetch's stock small **distro**
  logo).
- A static `config/fish/conf.d/vexyon-greeting.fish` ran it once per
  terminal.
- **On Arch** `install.sh` copied that file. **On NixOS nothing installed
  it** (not the package, not `vexyon-seed`), so a clean NixOS home never ran
  fastfetch.
- The separator line rendered as `──�`: fastfetch's auto length repeats the
  3-byte `─` by bytes and cuts the last one.

**Now (through the existing bridge generation, both OSes):**
- **`fastfetch.jsonc`** (still `~/.config/vexyon/`):
  - Logo: a Vexyon "V" emblem + `v e x y o n` wordmark, inline `"data"` logo
    with `$1`/`$2` = theme `accent`/`accent2`, 15 columns wide like the old
    small logo.
  - Separator uses an explicit `times` = width of `user@host`, so no broken
    character.
  - Disk limited to `/`.
  - **`packages` removed**: that is the expensive probe; it walks the Nix
    profiles on NixOS.
- **`~/.config/fish/conf.d/vexyon-greeting.fish`** is now **generated** by the
  bridge (written in `regenerate_terminal`, i.e. on every `shell.json` change
  and at session start; Arch's `install.sh --oneshot` too). It follows
  `behavior.terminalGreeting`, set in **Settings → Behavior → Terminal**:
  - `vexyon` (default): `fastfetch --config ~/.config/vexyon/fastfetch.jsonc`
  - `own`: plain `fastfetch`, i.e. the user's own
    `~/.config/fastfetch/config.jsonc`, or fastfetch's default. **Vexyon
    never writes `~/.config/fastfetch/`.**
  - `off`: no greeting.
  - A `fish_greeting` defined in `~/.config/fish/config.fish` always wins
    (fish reads `conf.d/` first).
- **Unchanged:** once per new terminal (`VEXYON_GREETED`), interactive
  shells only.

**Startup cost** (same container; real fish 4.7.1 + fastfetch 2.63.1):
- **fastfetch alone** (median of 20): old config **88.6 ms** → new **8.7 ms**.
  With `--stat`, `packages` alone took ~291 ms on its cold first run.
- **Time to the first fish prompt** (pty harness answering fish's terminal
  queries like a terminal; median of 10):

| greeting | first prompt |
|---|---|
| off | 39 ms |
| new Vexyon greeting | 59 ms (+20 ms) |
| previous greeting + old config | 143 ms |

**Verified live:**
- Super+T in the headless session opened a real **Ghostty 1.3.1** showing
  the Vexyon emblem in the theme's colours. Crimson and Gruvbox were both
  checked.
- Clicking each Terminal option in Settings and regenerating gave:
  - **Off:** prompt only.
  - **My fastfetch config:** the user's own file is shown, and its md5 was
    unchanged afterwards.
  - **Vexyon:** back to the emblem.
  - A `fish_greeting` in `config.fish` overrode it.
- **Test caveats:**
  - Only the bridge's terminal step (`regenerate_terminal`) was run on each
    saved `shell.json`. The whole daemon wasn't, because its greeter sync
    writes system paths.
  - fastfetch resolves its config dir from the passwd home unless
    `XDG_CONFIG_HOME` is set, so the test home had to set it. On a real
    login HOME is the passwd home.

### Task 3: Super+Shift+C calculator

**Keybind collision check:**
- Super+Shift+C is **not** used by any Vexyon default.
- The only `C` bind is Super+C (control centre).
- The Super+Shift set is S (scratchpad), the arrows (swap) and the workspace
  numbers.
- Hyprland ships no built-in binds; Vexyon generates them all. **No
  collision, so no question raised.**
- An existing user who already put something on Super+Shift+C keeps it. The
  late-keybind seeding (`vexyon-seed` / `install.sh`, `LATE`) skips
  occupied combos.

**Registration** (the existing mechanism):
- `{"id":"calculator","mods":["SUPER","SHIFT"],"key":"C","action":"global","arg":"calculator"}`
  in the defaults and the seed.
- The bridge emits
  `hl.bind("SUPER + SHIFT + C", hl.dsp.global("quickshell:calculator"))`,
  checked by running the real `build_keybinds_lua`.
- `GlobalShortcut "calculator"` → `Panels.toggle("calculator")`.
- Listed in the keybind editor's actions, so it can be remapped.

**Placement:** `screen: Panels.openScreen`, which `Panels.toggle` sets from
`focusedScreen()` **at open time**. This is the launcher/power-menu
mechanism, not a binding to a function.

**Lazy loading:**
- `LazyLoader { active: Panels.calculator; Calculator {} }`.
- Proven at runtime with test-only log lines in a scratch copy: nothing is
  created at shell (re)load, it is created on open (on the focused monitor)
  and destroyed on close, every time.

**UI and input:**
- Basic arithmetic: + − × ÷, decimals, brackets, live "= result" preview.
- Evaluated by a small recursive-descent parser, **never `eval`**. Unclosed
  brackets are closed for you, and 0.1+0.2 shows 0.3.
- Keyboard: digits . , + - * / x ( ), Enter/= evaluate, Backspace, Delete
  clears, Esc closes. Mouse: every key on the pad. Click-outside closes.
- Theme tokens throughout. ES strings added.

**Verified live (real key and pointer events):**
- **Keyboard:** typed `12*(3+4)-5/2` → preview 81.5 → Enter 81.5; `+0.5` →
  82; `7/0` → "Can't divide by zero"; Backspace + numpad Enter → 1.75.
- **Mouse:** C 7 × 6 = → 42.
- **Esc and click-outside both close it.**
- **Monitors:** focus moved by clicking workspaces on HEADLESS-1's bar
  (pointer left there). The calculator opened on HEADLESS-1, on the
  **portrait HEADLESS-2** and on HEADLESS-3, each time on the focused
  monitor.
- **Themes:** Crimson Voltage, Catppuccin Latte, Gruvbox Dark.
- **Hotkey hop emulated:** sway can't do Hyprland's global-shortcut
  protocol, so a test sway bind on Super+Shift+C triggered the same
  `Panels.toggle("calculator")` through a scratch-copy driver.

### Static only

- **Arch (no pacman):** the shared files are `cmp`-identical to NixOS. Both
  bridges carry identical change sets and parse. `bash -n` passes on
  `install.sh` and `vexyon-seed`.
- **qmllint:** no new type or property errors in the changed files. Only the
  "unqualified access" and Process `onExited` typing classes the codebase
  already has.

### Known, pre-existing, left as is

- `PowerMenu.qml`'s backdrop `#000000aa` is fully transparent: QML reads
  8-digit hex as `#AARRGGBB`. The calculator uses `Qt.rgba`.
- In the network panel's Ethernet card, the Disconnect button sits mid-row.

### To check by hand on the tower

1. **DNS:** open the network panel on your Wi-Fi and pick Cloudflare. Check
   `resolvectl status` or `nmcli dev show`, then pick Automatic.
2. **Terminal:** Super+T shows the Vexyon emblem. Try Settings → Behavior →
   Terminal → Off / My fastfetch config.
3. **Calculator:** Super+Shift+C on each monitor; type a sum and press Enter,
   then Esc.

---

## Session: bar styles (Default / Islands / Bordered / Rail), pure Quickshell

Selectable bar **styles**: form only, orthogonal to colour themes. Three new
styles plus the existing look as **Default**. Nothing changes for anyone who
doesn't open the selector: the Default style was compared pixel-for-pixel
against the pre-change bar (see Verified).

### Files changed (byte-identical in both trees)

| file | what |
|---|---|
| `services/BarStyles.qml` (new) | the 4 presets (static data) + `apply(id)` |
| `components/ConcaveCorner.qml` (new) | inverted corner for the Rail style (plain `Rectangle` border trick, no Canvas/Shapes) |
| `modules/Bar.qml` | islands, border colour role, edge corners + input mask, auto-hide sliver |
| `modules/BarWidget.qml` | flat widget shape, automatic separators |
| `modules/WidgetView.qml` | dot workspace indicator |
| `modules/ThemeSwitcher.qml` | "Bar style" row above the colour themes |
| `services/I18n.qml` | 10 ES strings |

No new dependency, process, timer, watcher or store. No change to the bridge,
`install.sh`, the Nix package (it copies whole `components/`, `modules/`,
`services/`) or `vexyon-seed`.

### How styles are structured and kept orthogonal

- **A style is a set of `bar.*` keys**, nothing else. `BarStyles.presets` holds
  four static objects. `BarStyles.apply(id)` copies the current `bar` section,
  overlays the preset's keys, sets `bar.style = id`, and writes it with **one**
  `Config.setSection("bar", …)`.
- **No colour values in any preset.** Where a style wants emphasis it names a
  palette **role** (`borderColor: "accent"`), and `Bar.qml` resolves it through
  `Theme`. Every style therefore follows every theme, including light ones.
- **Every preset sets the same keys**, so switching never leaves a key from the
  previous style behind.
- **Never touched by a style:** position, screens, auto-hide, exclusive zone,
  maximize detection, scroll, tray tint, font/icon scale, the widget layout.
  Verified: switching style kept position/auto-hide/maximize-detect as set.
- **Tweaks made in Bar settings after picking a style stay on top of it.** The
  card stays marked active. Picking **Default** writes the shipped values back
  (the seed `shell.json`), so earlier hand-tuned spacing is replaced. That's
  intentional ("restore the shipped look"), but worth knowing.
- **Widgets are not duplicated per style.** The same `BarWidget`/`WidgetView`
  read a few keys. Style-only decorations (islands, corners, separators) sit
  behind inactive `Loader`s, so a style that doesn't use them creates nothing.

**Keys.** Existing keys used by presets: `barSize`, `edgeGap`, `marginSides`,
`padding`, `pillGap`, `cornerRadius`, `backgroundStyle`, `bgOpacity`, `border`,
`shadow`, `widgetOutline`, `widgetTransparency`.

New keys (absent = default = the original look):

| key | values | effect |
|---|---|---|
| `style` | `default` / `hyde` / `jakoolit` / `ryoku` | which card is marked active (informational) |
| `widgetShape` | `pill` / `flat` | flat: no pill at rest, a rounded veil on hover, same hit area |
| `islands` | bool | the bar background is drawn per section instead of full length |
| `separators` | bool | thin `overlay0` line between visible neighbours in a section |
| `borderColor` | `subtle` / `accent` | subtle: 1 px `overlay0`@0.4 (as before); accent: 2 px `Theme.accent` |
| `workspaceStyle` | `pill` / `dot` | dot: 8 px dots, focused one elongated, no numbers |
| `edgeFillets` | bool | concave corners where a flush bar meets the screen edge |

### What each style changes

| | Default | Islands (HyDE-like) | Bordered (JaKooLit-like) | Rail (Ryoku-like) |
|---|---|---|---|---|
| bar size / edge gap / side margin | 38 / 6 / 8 | 40 / 6 / 10 | 34 / 4 / 4 | 40 / 0 / 0 |
| padding / gap between widgets | 8 / 4 | 12 / 2 | 6 / 9 | 16 / 6 |
| corner radius | 12 | 16 (leaf) | 10 | 0 |
| background | solid, opacity 1.0 | one island per section, 0.82 | continuous, 0.94 | continuous, 1.0 |
| border | none | none | 2 px accent | none |
| widgets | pills | flat | flat + separators | flat |
| workspaces | pills | pills | pills | dots |
| extra | | | | concave corners at both ends |

Style details:
- **Islands, leaf corners:** the start section rounds top-left and
  bottom-right, the end section mirrors it, the centre rounds all four. Each
  island spans the bar's thickness and extends `padding` past its widgets.
  Measured on screen: big corners 11 px inset, small 1 px, exactly as designed.
  The existing bar blur (`appearance.barBlur`, bridge layer rule with
  `ignore_alpha 0.2`) blurs the islands and not the gaps.
- **Rail, concave corners:** corner size = `Theme.radius`. The window grows by
  that much inward. The **exclusive zone does not**: windows still tile against
  the rail, and an input mask (`Region`) makes the corner strip click-through.
  The corners only draw when the bar really is flush (edge gap 0 and, for
  horizontal bars, side margin 0); change either and they disappear. They are
  hidden while auto-hidden or flushed by fullscreen.
- **Separators** skip widgets that hide themselves (empty tray, no media,
  no battery) and are never drawn next to a user spacer/separator.
- **Dot workspaces:** the hit area stays the pill's (22 px thick, half the gap
  on each side). The pill is kept when the user enabled workspace names or app
  icons. Colours come from the existing workspace role settings.
- **Vertical bars** (left/right) get the same shapes rotated: corners,
  separators, island corners and dots.

### Persistence and regeneration path

Card click → `BarStyles.apply(id)` → `Config.setSection("bar", …)` → one atomic
`shell.json` write → `Config.data` changes → every `Config.get("bar", …)`
binding in `Bar`/`BarWidget`/`WidgetView`/`Theme` re-evaluates. This is the
same event-driven path the Bar settings page already uses.

The bridge sees the same file change it already watches. It doesn't read
`bar.*` (only `appearance.barBlur`), so nothing regenerates on the Hyprland
side, and nothing needs to. A style costs one write when chosen and nothing
while in use.

### Fixed in passing (needed by Rail)

**Auto-hide could never come back on a flush bar.** The reveal hover area was
only the edge-gap sliver (`edgeGap` px), so with `edgeGap` 0, as in Rail or
any user who set it, the hidden bar had nothing left to hover.
- The hide distance is now `barSize - max(0, 2 - edgeGap)`, keeping at least
  a 2 px sliver.
- Bars with a gap of 2 px or more slide exactly as before.
- Verified: Rail + auto-hide hides, reveals on hover at y=1 with its corners,
  and hides again.

### Settings

**Theme & colors** now opens with **Bar style**: four cards, each with a
miniature drawn from the preset's own values at ½ scale in the active theme's
tokens, a name, a one-line description and the active check mark. **Color
theme** follows with the existing grid. EN + ES strings.

### Verified (in a cloud container, NOT on the user's machine)

**Setup:** the real shell on headless sway with three outputs:
- HEADLESS-1 1920×1080
- HEADLESS-2 rotated 90°, so 1080×1920 portrait
- HEADLESS-3 1920×1080

Plus a wallpaper, and a fake Hyprland IPC that answers dispatches by really
moving workspace focus and emitting the events.

**Real clicks now work in the test setup.** The "clicks could not be verified"
limit in earlier sessions was a harness artefact: each `wlrctl` call created
and destroyed its own pointer device, so the seat's pointer capability flapped
and the client never held a `wl_pointer` when the button arrived. A test-only
persistent `zwlr_virtual_pointer_v1` client (scratchpad, stdlib Python, not in
the repos) delivers enter/press/release/wheel, confirmed in a server-side
protocol trace. **Every action below was a real pointer event**, no IPC or test
driver:

- **Settings opened by clicking:** control-centre pill → gear.
- **All 24 style × theme combinations, switched by clicking cards:** 4 styles ×
  Crimson Voltage, Catppuccin Latte, Rosé Pine Dawn, Tokyo Night, Gruvbox Dark
  and White. Every switch was a click except Crimson Voltage + Default, which
  is the startup state. Each was captured on all three monitors and
  `shell.json` checked after every click. Every style follows every theme,
  light ones included.
- **Hover:** flat widgets show the veil on hover.
- **Workspace clicks:** a click on workspace 2 dispatched
  `hl.dsp.focus({ workspace = 2 })` and the indicator followed. In dot mode, a
  click 8 px below a dot (outside it, inside the hit area) focused it.
- **Wheel on the bar** dispatched `workspace "e+1"` and the indicator moved.
- **Panels:**
  - **Islands:** the clock opens the calendar centred under the centre
    island.
  - **Rail, top:** the control centre opens Quick Settings right-aligned
    under the rail. The clock on the **portrait** monitor opens the calendar
    there.
  - **Rail, bottom:** the same panels open above the rail on HEADLESS-3 and on
    the portrait monitor.
  - Focus-aware placement code (`Panels.openAt`/`stripEdge`) is untouched and
    reads no new key. The taller Rail window only adds to the cross axis, which
    `stripEdge` takes from `barSize + edgeGap` as before.
- **Rail corner strip is click-through:** a test window on the Bottom layer
  under it received the click at y=46 (corner strip). It received nothing at
  y=20 (rail). The workspace usable area starts at y=40 on all three outputs,
  so the exclusive zone is unchanged.
- **Positions:** bottom (Rail) and left (Rail, Islands, Bordered) chosen by
  clicking Bar settings → Position. Corners, leaf islands, horizontal
  separators and vertical dots all render correctly, including on the portrait
  monitor.
- **Fullscreen flush with Islands** (maximize detection on): a solid flush
  strip while fullscreen, islands again after.
- **Default style = old bar:** pixel diff of all three bars against the
  pre-change code with the seed config. The only differences were live numbers
  (CPU 9%→10% shifting one pill; the clock's minute). After cycling through
  every style and back to Default, every form key equals the seed.
- **Logs:** no QML warnings from the changed files.
- **qmllint** (Qt 6.11.2, `qs.*` module tree):
  - `BarStyles.qml` and `ConcaveCorner.qml` are clean.
  - The changed files add only the "Unqualified access" class the codebase
    already has throughout (outer ids used inside delegates/Loader
    components).
  - No type or property errors.
- **Arch:** checked only statically (no pacman). The 7 files are
  `cmp`-identical to the NixOS tree, and `install.sh` copies `config/vexyon/`
  wholesale.
- **Not verified here:**
  - Real Hyprland: no GPU, so the island blur and Hyprland's own layer
    handling of a window taller than its exclusive zone are untested (sway
    handles it correctly).
  - Keyboard-opened panels on the focused monitor: global shortcuts don't
    exist in sway, and quickshell IPC can't bind here. That code is unchanged.
  - Your monitors and scales.

### Known, pre-existing, left as is

- `CalendarPanel.qml:196` logs `Unable to assign [undefined] to double` when
  the calendar opens. A `Translate` reads `parent.drift`, and a transform has
  no `parent`. It is unrelated to styles and was not touched.
- In a fullscreen-flushed or vertical bar, `marginSides` doesn't apply (the
  existing rule), so Islands' end islands touch the screen edge on left/right
  bars. Same as the full-length background always did.

### To check by hand on the tower

1. Settings → Theme & colors: click each Bar style card on each monitor,
   including the portrait one.
2. With Islands, check the blur behind the islands and none in the gaps.
3. With Rail:
   - check the corners on all three monitors;
   - click a window right under a corner;
   - turn auto-hide on and off.
4. Open Quick Settings and the calendar from the bar, and by shortcut on a
   non-primary monitor, in each style.
5. Pick Default to return to the shipped look.

---

## Session: add all Omarchy themes

### Prerequisite checked first

The bar-theming fix is in place in both trees, byte-identical:
- `Theme.accentFg`/`accent2Fg` exist.
- `WidgetView.qml` reads them in 32 places, with no `peach`/`mauve`/`teal`
  leftovers.
- The bar was re-rendered for every new theme below.

### Source

**Omarchy v4.0.4**, the latest release tag at the time: commit `c668141e9c42`,
2026-09-14, repository `basecamp/omarchy` (default branch `quattro`).

- **Palette:** each theme's `themes/<name>/colors.toml`.
- **Published window border:** `hyprland_active_border` in that file, or the
  theme's own `themes/<name>/hyprland.lua` where it ships one.
- **Per-theme link:**
  `https://github.com/basecamp/omarchy/blob/v4.0.4/themes/<name>/colors.toml`
- **How it was read:** a read-only shallow clone of that public repo into the
  session scratchpad. The GitHub API, tarballs and jsDelivr were blocked, and a
  directory listing was needed to find every theme. No git was used on either
  Vexyon repo.

v4.0.4 ships **22 themes**. Its manual's gallery lists 19: Last Horizon,
Lupine and Solitude are in `themes/` but not yet in the gallery.

### Added: 14 themes

Each is a new `share/vexyon/themes/<id>.json`, identical in both trees.
Display names follow Omarchy's own `omarchy-theme-list` title-casing.

| id | name | mode | accent | accent2 |
|---|---|---|---|---|
| ethereal | Ethereal | dark | `#7d82d9` | `#c2c4f0` |
| flexoki-light | Flexoki Light | light | `#205ea6` | `#4385be` |
| hackerman | Hackerman | dark | `#82fb9c` | `#2ec27e` |
| last-horizon | Last Horizon | dark | `#b59790` | `#e2dddc` |
| lumon | Lumon | dark | `#8bc9eb` | `#f2fcff` |
| lupine | Lupine | light | `#3264eb` | `#5482ff` |
| matte-black | Matte Black | dark | `#e68e0d` | `#f59e0b` |
| miasma | Miasma | dark | `#78824b` | `#78824b` |
| osaka-jade | Osaka Jade | dark | `#509475` | `#acd4cf` |
| retro-82 | Retro 82 | dark | `#faa968` | `#faa968` |
| ristretto | Ristretto | dark | `#f38d70` | `#f8a788` |
| solitude | Solitude | dark | `#798186` | `#cacccc` |
| vantablack | Vantablack | dark | `#8d8d8d` | `#8d8d8d` |
| white | White | light | `#6e6e6e` | `#1a1a1a` |

### Already present: not duplicated

| Omarchy | Vexyon | how it differs |
|---|---|---|
| catppuccin | catppuccin-mocha (bundled) | Omarchy uses a blue accent, Vexyon mauve |
| catppuccin-latte | catppuccin-latte (bundled) | blue accent vs mauve |
| gruvbox | gruvbox-dark (bundled) | Omarchy's is the Gruvbox **Material** variant (fg `#d4be98`, accent `#7daea3`) |
| kanagawa | kanagawa-wave (bundled) | Omarchy accent = its foreground `#dcd7ba` |
| rose-pine | rose-pine-dawn (bundled) | Omarchy's rose-pine is the light Dawn variant, accent foam `#56949f` vs rose |
| tokyo-night | tokyo-night (bundled) | same accent, different text tier |
| nord | nord (theme store) | accent `#81a1c1` vs `#88c0d0` |
| everforest | everforest (theme store) | accent `#7fbbb3` vs `#a7c080` |

Same families under the same names. Vexyon's versions were kept, and
Omarchy's variants were not added as near-duplicates. If you want
Omarchy-exact variants of any of these (e.g. Gruvbox Material), that's a
separate decision.

### How Omarchy's palette maps onto the existing 23 keys

**Every value is copied verbatim** from the theme's Omarchy files, lowercased
to match the existing files' style. Nothing is mixed, computed or approximated.
A provenance check confirmed all 14 × 24 values trace back to the source.

| Vexyon key | Omarchy key |
|---|---|
| base / mantle / crust | background / dark_background / darker_background |
| surface0 / surface1 / surface2 | lighter_background / selection / muted |
| overlay0, overlay1, overlay2 | dark_foreground |
| text | foreground |
| subtext1, subtext0 | light_foreground |
| accent | accent |
| red / green / yellow / blue | red / green / yellow / blue |
| peach | orange (missing in three themes → yellow, Omarchy's own fallback) |
| mauve | bright_magenta |
| teal | cyan |
| pink | magenta |
| accent2 | the end colour of the published active-border gradient if the theme has one (Hackerman, Last Horizon, Solitude), else `bright_blue` |
| onAccent | `background` or `foreground`, whichever has more contrast on `accent` |

Notes on the mapping:
- **Why it holds:** Omarchy's Catppuccin lines up exactly with Catppuccin's
  canonical tiers through this mapping.
- **`accent2`:** Omarchy sets `blue` = its accent, so `bright_blue` is the
  accent's own bright companion. With this rule, Lumon's and Retro 82's
  `accent2` is exactly their published border colour.
- **Light theme:** `dark` is `mode == "dark"`.
- **Structure:** the same 23 keys and the same file format as the existing
  themes; the JSON serialization reproduces existing files byte-for-byte.
- **One optional key:** Lupine's `accent2` (`#5482ff`) is 2.55:1 on the bar
  pill, so it gets `accent2Fg` = its own published `cyan` `#0c67de` (3.82,
  same blue family). No other new theme uses the optional keys.

**i18n:** none needed. Theme names are shown verbatim (`modelData.name`)
everywhere, and no existing theme name is in `I18n.qml`.

**Other files:**
- **README:** the "6 bundled themes" line (stale since 12) now says 26, in
  both trees.
- **No code changes.**

### Verified (in a cloud container, NOT on the user's machine)

**Bar, Quick Settings panel, OSD, power menu and lock screen** were rendered
for all 14 themes on the real shell: headless sway, quickshell 0.3.0, Qt GL on
llvmpipe, a fake Hyprland IPC, and real PipeWire with a null sink.
- Themes were switched through `Theme.apply()`.
- The OSD was triggered by real `wpctl set-volume` changes.
- Panels and the lock screen were opened through a test-only command file
  added to a **scratch copy** of `shell.qml`. It is not in the repos, and it
  calls the same `Panels.toggle`/`Lock.lock`.
- Every surface shows its theme's published colours and stays legible, light
  themes (Flexoki Light, Lupine, White) included. No QML errors.
- **Clicks could not be verified:** neither `wlrctl` nor sway's
  `seat cursor press` delivered button events in headless sway, confirmed with
  a Wayland protocol trace. Real clicks remain to be tested on the tower.

**Window borders** (Hyprland can't run here: no GPU):
- The real bridge `build_settings_lua()` output for each theme, rendered as a
  colour visualisation. Active is always clearly distinct from inactive.
- **Exact match to Omarchy's published active border:** Retro 82, Miasma and
  Vantablack (solid accent), and Solitude (its gradient). Last Horizon's
  inactive border also matches exactly (`#584e51aa`).
- **Published end colour reproduced:** Hackerman, Last Horizon and Lumon.
  Vexyon's gradient always starts at `accent`.
- **Everywhere else:** Vexyon's accent→accent2 gradient where Omarchy draws a
  solid accent. Inactive borders follow Vexyon's `surface1`+`aa` rule rather
  than Omarchy's `#595959aa`. That is the existing border rule, intentionally
  not restructured.

**Greeter:**
- The bridge's `sync_greeter_theme` produced byte-identical snapshots for
  14/14 new themes.
- The manual `vexyon-greeter-sync-theme` matched too.
- The real greeter QML renders Flexoki Light and Hackerman from the synced
  snapshot.

**Trees:** both have identical theme sets (26 files each, `md5sum` diff
empty), the same store catalog and the same README line.
- **Arch:** checked only statically (no pacman). `install.sh` copies
  `share/vexyon` on install.
- **NixOS:** new theme files are seeded copy-if-absent, and changed ones are
  refreshed once per build by `vexyon-seed`.

### Contrast caveats (published values kept, nothing invented)

- **Date text** (accent on the bar pill, small text) is under 4.5:1 for:
  Ethereal 4.36, Last Horizon 4.03, Lupine 3.68, White 3.37, Solitude 3.33,
  Osaka Jade 3.31 and Miasma 3.11. Bar icons in every new theme are ≥3.11:1.
- **Flexoki Light `accent2`** `#4385be` is 2.81:1 (memory and upload icons,
  active states). Its published palette has no darker same-hue colour.
- **Miasma** labels are 3.67:1 and its focused-workspace number 3.86:1.
  Omarchy's Miasma is deliberately muted.
- **Single-accent themes:** Miasma, Retro 82 and Vantablack have
  `accent2 == accent` in Omarchy's palette. Their bar "active" states don't
  change colour, and their borders are solid, exactly as published.

### To check by hand on the tower

Pick each new theme in the switcher, open Quick Settings, change the volume,
lock, and check window borders, including on the portrait monitor.

---

## Session: bar widgets didn't adapt to the theme (only a tonal shift)

### Files changed

Byte-identical in both trees:
- `config/vexyon/services/Theme.qml`: two optional tokens, `accentFg` and `accent2Fg`
- `config/vexyon/modules/WidgetView.qml`: bar icon colour sourcing (26 one-line swaps plus one comment)
- `share/vexyon/themes/{catppuccin-frappe,catppuccin-latte,crimson-voltage,rose-pine-dawn,solarized-light}.json`: new optional keys (plus Dawn `onAccent`)
- `share/vexyon/store/catalog.json`: the same keys for `dracula`, `solarized-dark` and `nord-light`

NixOS only:
- `config/vexyon/bin/vexyon-seed`: refreshes bundled themes and the catalog once per package build (see below). Arch has no seed: `install.sh` already overwrites `share/vexyon`.

No new mechanism, dependency, process or runtime cost: two `pc()` lookups and static JSON.

### How theme tokens reach the bar

Theme JSON `colors` → `Theme.qml` (`pc(key, fallback)`, reactive to the
`FileView` on `~/.local/share/vexyon/themes/<id>.json`) → `Theme.*` color
properties, read by bindings:
- `Bar.qml`: background in `base`.
- `BarWidget.qml`: pill fill in `surface1`/`surface2`, outline in `overlay0`.
- `WidgetView.qml`: every icon, label and workspace pill.

### Diagnosis

- **No hardcoded colours and no broken token flow.** Every bar colour was
  already a `Theme.*` token and switching was live.
- **The problem was which tokens.** Every icon rested on `Theme.text`. The
  monitor glyphs used the fixed hue slots `peach`, `mauve`, `teal`, `green`,
  `yellow` and `blue`, which are the same orange/purple/teal in every theme.
  The theme's accent appeared in only two tiny places: the focused workspace
  and the date. So every dark theme rendered as "near-black bar + grey pills +
  near-white icons", shifted only in tint.
- **Known-good examples:** the OSD (icon and level bar in `accent`), panels
  (`AnchoredPanel`'s accent blobs) and the launcher and lock screen (14–15
  accent uses each) already carried each theme's identity through its accent.

### Palette structure

The 23 existing roles were enough: every theme has distinct `accent`/`accent2`
hues. One real limitation surfaced:
- **`accent` serves two jobs:** a fill (focused-workspace pill with
  `onAccent`, panel blobs, OSD bar) and a foreground (icons and text on a
  surface). Light themes' canonical accents are tuned as fills and fail as
  foreground on the bar's pills: Rosé Pine Dawn 2.18:1, Solarized Light 2.59,
  Latte `accent2` 2.02.
- **Extended the existing structure** the way `onAccent` already works:
  optional `accentFg`/`accent2Fg` keys, falling back to `accent`/`accent2`.
  Fills keep the canonical colour.
- **Variant rule:** same hue, perceptual lightness (OKLCH) moved away from the
  pill until `accentFg` reaches ≥4.5:1 (it is also the date text) and
  `accent2Fg` ≥3:1 (icons only, WCAG non-text).
- **Only the themes that fail define them:**

| theme | key | canonical → Fg | contrast on pill |
|---|---|---|---|
| Catppuccin Frappé | accentFg | `#ca9ee6` → `#dcaff8` | 3.79 → 4.58 |
| Catppuccin Latte | accentFg / accent2Fg | `#8839ef` → `#761ad8` / `#7287fd` → `#5566d9` | 3.43 → 4.57 / 2.02 → 3.10 |
| Crimson Voltage | accentFg | `#e11d48` → `#f53858` | 3.65 → 4.56 |
| Rosé Pine Dawn | accentFg / accent2Fg | `#d7827e` → `#9a4b49` / `#907aa9` → `#8b76a4` | 2.18 → 4.63 / 2.90 → 3.08 |
| Solarized Light | accentFg / accent2Fg | `#268bd2` → `#03629c` / `#2aa198` → `#028880` | 2.59 → 4.58 / 2.23 → 3.06 |
| store: Dracula | accentFg | `#bd93f9` → `#c096fc` | 4.46 → 4.61 |
| store: Solarized Dark | accentFg | `#268bd2` → `#46a6ef` | 3.30 → 4.60 |
| store: Nord Light | accentFg / accent2Fg | `#5e81ac` → `#456690` / `#81a1c1` → `#6483a1` | 3.12 → 4.57 / 2.09 → 3.07 |

Rosé Pine Dawn `onAccent` also changed, `#464261` → `#312d4b` (same hue). The
focused-workspace number on the rose fill goes from 3.34 to 4.59.

### What changed in the bar (`WidgetView.qml`)

Rule, also commented in the file:
- **Resting icon:** `accentFg`.
- **Open / active / unread / connected:** `accent2Fg`, previously `accent`.
- **Off / muted:** `overlay2` (unchanged).
- **Real status:** `red`/`green`/`yellow` (unchanged).
- **Text:** `text`/`subtext*` (unchanged).
- **Fills:** unchanged (focused-workspace `accent` + `onAccent`, pills
  `surface1/2`).

Widgets that were neutral-only or on fixed hue slots and now follow the theme:
- **Base components** `Glyph`/`Pill` (default icon colour), which covers
  clipboard, notes, colour picker, keyboard layout and any future widget.
- **Explicit colours replaced:** launcher logo, volume, mic, network,
  bluetooth, notifications, control centre, power, idle inhibitor, battery
  (normal), weather (`blue`), media prev/play/next, CPU (`peach`), memory
  (`mauve`), disk (`teal`), CPU/GPU temperature normal (`yellow`/`green`),
  net speed arrows (`green`/`peach`), tray tint primary/secondary, and the
  clock's date.

### NixOS adaptation: `vexyon-seed`

- **Why:** the seed is copy-if-absent, so on an already-seeded `$HOME` the
  updated theme JSONs (and any future palette fix) never arrived. Icons would
  have followed the accent through the fallback, but the light themes would
  have kept their unreadable 2.2–2.6:1 foreground.
- **What it does now:** it refreshes `seed/themes/*.json` and
  `seed/store/catalog.json` **once per package build**, keyed on the
  `VEXYON_SHARE` store path recorded in `~/.local/share/vexyon/.seeded-from`.
  That matches Arch, where `install.sh` overwrites them on each install.
- **What it leaves alone:** store-installed themes and `shell.json`. Edits made
  between rebuilds are not reverted on every login.

### Verified (in a cloud container, NOT on the user's machine)

- **Real shell on headless sway** (quickshell 0.3.0, Qt GL on llvmpipe, Nerd
  Font installed, fake Hyprland IPC), with a 1920×1080 landscape and a
  **1080×1920 portrait** output.
- **All 12 bundled themes**, switched live through `shell.json`
  `theme.active` (the same path `Theme.apply()` uses) and captured with grim,
  **before and after**:
  - Before: every dark theme showed the same neutral bar.
  - After: each bar is clearly its theme's colour (amoled cyan, Catppuccin
    mauve, Crimson red, Gruvbox yellow and orange, Kanagawa and Tokyo blue,
    Rosé Pine rose, Solarized blue and teal), including on the portrait output.
  - Light themes (Latte, Dawn, Solarized) are readable.
  - Done with a crowded 17-widget test bar and with the default layout.
  - No QML errors.
- **Contrast**, all 12 bundled + 7 store themes, measured on the actually
  composited pill colour: every bar icon ≥3:1, the date ≥4.5:1, clock text
  ≥5:1. **0 failures.**
- **Greeter:** the bridge's `sync_greeter_theme` and the manual
  `vexyon-greeter-sync-theme` both still produce a snapshot byte-identical to
  the theme file. `load_theme` still parses. The real greeter QML renders
  correctly from the synced Rosé Pine Dawn snapshot. The greeter needed no
  change: it reads keys by name and ignores the new ones.
- **`vexyon-seed`:** simulated rebuild from a read-only fake store. Bundled
  themes and the catalog were refreshed and writable, the store-installed theme
  and `shell.json` were untouched, and a second login on the same build kept a
  user edit.
- **Static checks:** `qmllint` with a `qs.*` module tree shows no new warnings
  in `Theme.qml`, `WidgetView.qml`, `BarWidget.qml` or `Bar.qml`.
  `bash -n vexyon-seed` passes.
- **Arch:** cannot run here (no pacman). Its files are `cmp`-identical to the
  NixOS tree, and `install.sh` already overwrites `share/vexyon` (themes and
  catalog) on install.
- **Not verified:**
  - Your monitors.
  - Real clicks.
  - The highlight colour in a live open/unread state. It is the same
    expression shape as before, swapped token only.

### Known, pre-existing, left as is

- **Solarized Light / Nord Light focused-workspace number:** 3.68 / 4.03:1.
  Their `onAccent` is already white on a mid-tone accent fill, so only pure
  black or a darker fill (which changes the theme) would reach 4.5.
- **Status `green`/`yellow` on light themes:** Latte 2.12/1.66, Dawn
  2.62/1.72, Solarized 2.26. Canonical palette values, shown only in transient
  states (charging, VPN up, VM running/paused, updates, caps lock).
- **Portrait layout:** with a very crowded bar, the centre section overlaps the
  right section on the 1080 px portrait screen. Layout, not colour, and present
  before. The default layout is fine.
- **Log warning:** `Theme.qml` logs `Binding loop detected for property
  "activeId"` once per theme switch, both before and after this change.
- **Similar themes:** the three dark Catppuccin flavours share their accent
  family, and Tokyo Night / Kanagawa share a blue accent. They differ in
  background, text and secondary accent. That is the palettes themselves.
- **Store themes installed before this change** keep their old JSON
  (`installTheme` writes them once). Reinstall Dracula, Solarized Dark or Nord
  Light from the store to get the new keys.

### To check by hand on the tower

Switch through the themes in Control Centre and look at the bar on DP-1, DP-3
and the portrait DP-2. Open Quick Settings, or get an unread notification, to
see the `accent2Fg` highlight. Log in to the greeter once after switching to a
light theme.

---

## Session: three pre-2.0 bugs (Wi-Fi module, bar over fullscreen + scratchpad, pixelated launcher icons)

### Files changed (byte-identical in both trees)

- `config/vexyon/services/Network.qml`: Bug 1
- `config/vexyon/modules/Bar.qml`: Bug 2
- `config/vexyon/modules/Launcher.qml`: Bug 3 (3 × `IconImage` → `AppIcon`, dropped the now-unused `Quickshell.Widgets` import)
- `config/vexyon/components/AppIcon.qml`: **new**, Bug 3

No new daemons, processes, polls or dependencies. Nothing in the fixes is
distro-specific, so the Arch files are straight copies of the NixOS ones.

---

### Bug 1: Wi-Fi section dead, only Bluetooth shows

**Symptom:** the network panel only offers the Bluetooth tab. The Wi-Fi tab is
shown only when `Network.wifiDevice !== ""` and Ethernet only when
`Network.ethDevice !== ""`. Bluetooth comes from D-Bus (`Quickshell.Bluetooth`),
so it is unaffected by anything nmcli-related.

**Root cause: the earlier "merge two nmcli processes" optimisation.** Before
it, the device table (`nmcli -t -f DEVICE,TYPE,STATE device status`, which
feeds `parseDevs` → `wifiDevice`/`ethDevice`) ran in its own `devQuery`
process and returned in milliseconds. The merge folded it into `query`,
whose second command was `nmcli … device wifi` with no flags. That defaults
to `--rescan auto`: if the last scan is older than 30 s it requests a new one
and **waits up to 15 s** (`src/nmcli/devices.c`: `rescan_cutoff_msec = now - 30 s`,
`timeout_msec = 15000`). `StdioCollector` only fires when the whole command
ends, so the device table is now held hostage by a Wi-Fi scan. Until it
finishes, `wifiDevice` and `ethDevice` stay `""` and the panel shows only
Bluetooth. The old "byte-identical output" check was right about the output
but never looked at latency. The 5 s poll also ended up forcing a real Wi-Fi
scan roughly every 30 s.

**When it regressed:** the merged `query` is already in the NixOS repo's first
upload (`690193e`, 2026-08-12). In the Arch repo, the 2026-08-12 upload
(`a279dd7`) still had the separate `devQuery`, and the merge arrives in the
2026-08-19 upload (`9b485c0`). `Network.qml` has not changed in either tree
since then.

**Lua migration check:** the network module makes no `Hyprland.dispatch` or
`hyprctl` calls. All nmcli calls are argv arrays or `bash -c` strings, so the
`')' expected near` failure class can't apply.

**Fix:** the poll's Wi-Fi query is now
`nmcli -t -f IN-USE,SIGNAL,SSID device wifi list --rescan no`, and the
one-shot FREQ lookup in `infoQuery` uses the same flags. The active AP's
signal and SSID come from NM's cache. Real scans are still requested where
the user asks for them: the panel's `refreshWifi()` / refresh button keeps
`--rescan auto`. The `list` subcommand is required: real nmcli 1.56 rejects
`device wifi --rescan no` with rc 2.

**Verified (in a cloud container, NOT on the user's machine):**
- Real NetworkManager 1.56.0 (nixos-26.05) running sandboxed in its own
  network namespace with a veth: the new query is **byte-identical** to the
  old one (`cmp`). `device wifi list --rescan no` is accepted (rc 0). Terse
  output is not localized (`nmcli` source: PARSABLE skips gettext, and `radio
  wifi` forces terse), so a Spanish locale is not a factor.
- The edited `Network.qml` was loaded in quickshell 0.3.0 against that real NM
  and parses it correctly (`kind`, `name` with an escaped `\:`).
- **Timing (simulated):** there was no Wi-Fi radio available, so an `nmcli`
  shim reproduced the documented rescan wait (8 s) plus a fake `wlan0`. The
  original `Network.qml` kept `wifiDevice` empty for about 9–10 s. The edited
  one had `wifiDevice=wlan0` within the first second.
- **Not verified:** listing, connecting and disconnecting against a real Wi-Fi
  card, and clicking through the panel. If the Wi-Fi tab is *still* missing on
  the machine after this change, the remaining cause is environmental: run
  `nmcli -t -f DEVICE,TYPE,STATE device status` in the session. Empty output or
  "NetworkManager is not running" produces exactly the same Bluetooth-only
  panel, because both device fields stay empty.

---

### Bug 2: bar visible but dead over a fullscreen window with the scratchpad (Super+S) open

**Root cause (Hyprland, read from current `main` source):**
- `CInputManager::mouseMoveUnified` (InputManager.cpp): when the monitor has an
  exclusive-fullscreen window (`HAS_EXCLUSIVE_FULLSCREEN` is also true via
  `hasFullscreen(PMONITOR)` while a special workspace is open), a **Top-layer**
  surface under the cursor is discarded unless it carries
  `LAYER_FLAG_ABOVE_FULLSCREEN`. The pointer then goes to the fullscreen window
  or the scratchpad window instead.
- `CMonitor::setSpecialWorkspace` (output/Monitor.cpp) **clears**
  `LAYER_FLAG_ABOVE_FULLSCREEN` on every layer of the monitor when a special
  workspace opens.
- The renderer still draws Top layers over the open special workspace. Result:
  the bar is visible but never receives the pointer.
- Overlay layers are always hit-tested first ("overlays are above
  fullscreen"), and committing `set_layer(OVERLAY)` sets the flag
  (`CLayerSurface::onCommit`).
- This is the same family as the earlier `exclusiveZone: -1` overlay findings:
  every other shell surface (all `AnchoredPanel`s, launcher, power menu, …) is
  already Overlay. The bar was the only Top-layer surface.

**Fix (`Bar.qml`):** the existing raw-event `Connections` now also tracks
`activespecial>>NAME,MON` (open) and `>>,MON` (close) for the bar's own
monitor. The bar uses
`WlrLayershell.layer: overFullscreen ? Overlay : Top`, where
`overFullscreen = specialOpen && Hyprland.monitorFor(screen).activeWorkspace.hasFullscreen`.
It is event-driven only, with no polling. Quickshell forwards a runtime
`layer` change as a live `set_layer` request. Closing the scratchpad returns
the bar to Top, and Hyprland hides it under the fullscreen window exactly as
before. Without fullscreen, nothing changes.

**Verified:**
- The real full shell (this tree) ran on headless sway with quickshell 0.3.0,
  with a fake Hyprland IPC socket emitting the real event formats taken from
  the Hyprland source. `WAYLAND_DEBUG` showed:
  - `fullscreen>>1` alone: no layer change.
  - Scratchpad opened over fullscreen: `zwlr_layer_surface_v1.set_layer(3)` (Overlay).
  - Scratchpad closed: `set_layer(2)` (Top).
  - Scratchpad opened without fullscreen: no layer change.
- **Not verified:** clicking the bar under real Hyprland with a fullscreen
  window. Hyprland cannot run in that container (no GPU or DRM), and
  `hyprctl layers`/`clients` were not available. The input-routing conclusion
  comes from reading Hyprland's source, not from live inspection.

---

### Bug 3: some launcher icons pixelated at 1.25 / 1.5 scale

**What it was NOT:** the launcher's `IconImage` already requests DPR-correct
sizes. Measured: Qt asks the icon provider for 58 device px at 1.25 and 69 at
1.5 for the 46 px grid icons. SVG icons (nearly all of Papirus-Dark) are
always crisp.

**Root cause: a Qt 6.11 `QIconLoaderEngine::entryForSize` bug, triggered by
fractional scaling:**
- When any output is fractional, Qt's app-wide DPR becomes the integer
  `wl_output` scale (2). `scaledPixmap` uses `qCeil(dpr)` as the directory
  scale, so no normal (Scale=1) directory can match exactly any more, and Qt
  falls back to its distance heuristic.
- hicolor's `256x256/apps` is `Type=Scalable MinSize=64`, so it scores a
  perfect distance of 0.
- The loop then lets a later, *too-small* Threshold dir (16/22/24 px, which
  get a positive distance) overwrite that perfect score.
- Net effect: an app shipping hicolor PNGs such as {16, 32, 48, 256} with no
  128 px gets its **16 px** PNG stretched to 58–69 px. At 1.0 the exact-match
  path picks 48 px, which is why it only shows up under fractional scaling.
- It also hits monitors at 1.0 whenever *another* output is fractional,
  because the DPR is app-wide.
- A Python port of the Qt loop reproduces every measured pick exactly.

**Fix:** new `components/AppIcon.qml`, used for the three launcher icons. It
is a plain `IconImage` that, **only** when the delivered pixmap is smaller
than its on-screen size, re-requests once at 130 logical px. That is ≥260 px
for Qt, outside the 64..256 range that triggers the bug. The retry also turns
on mipmapping so the larger asset is downscaled without aliasing. Icons that
were fine keep exactly their previous request size and texture, so there is
no blanket upscaling. Extra memory is limited to the affected icons, each
capped by its largest real asset (about 256 KB for a 256 px PNG). The latch
resets when the icon source changes.

**Verified (real Qt Wayland fractional scaling on headless sway with Qt's
OpenGL renderer on llvmpipe, physical pixels captured with grim):**
- Before → after sharpness (edge energy) for a {16,32,48,64,256} icon:
  8.8 → 50.2 at 1.25 and 6.3 → 49.7 at 1.5. Visually, a blurred blob becomes
  a legible icon.
- The SVG, Papirus (firefox, steam), multi-size-with-128 and absolute-path
  icons render byte-for-byte the same score before and after (no regression).
- `qmllint` (Qt 6.11.2, with a `qs.*` module tree): no new warnings in any
  changed file, `AppIcon.qml` is clean, and a negative control confirmed the
  lint really type-checks it.
- **Not verified:** your DP-1/DP-2/DP-3 at 1.25/1.5. No scale settings were
  changed on your machine, so nothing needs restoring.

**Known limits:**
- Icons whose *largest* asset is 48–64 px (e.g. Wine `{16,32,48}`) stay soft
  at 1.25/1.5. There are no more pixels to use, and no request size can fix
  that.
- After switching back to 1.0 within the same session, an icon that needed the
  retry keeps the larger mipmapped request until its source changes. It
  renders fine, just marginally softer.
- Other `IconImage` users (bar taskbar/dock in `WidgetView.qml`, `TrayMenu.qml`)
  go through the same Qt code path and could hit the same bug. They were left
  alone to stay in scope; switching them to `AppIcon` would be a one-word
  change each.

---

### Verification honesty summary

| | Live on the user's machine | Done in this session |
|---|---|---|
| Bug 1 | ✗ | Real NM 1.56 + quickshell 0.3.0 parse test; simulated rescan timing |
| Bug 2 | ✗ | Real shell on sway + fake Hyprland IPC (`set_layer` traced); Hyprland source |
| Bug 3 | ✗ | Real Qt Wayland fractional scaling, GL path, pixel captures before/after |
| Arch tree | ✗ (no pacman) | Files `cmp`-identical to the NixOS tree; `qmllint` clean |

None of the three fixes was clicked or hovered on real hardware. Before
tagging 2.0, these four checks need to be done by hand on the tower:

1. Open the network panel and connect and disconnect a Wi-Fi network.
2. Fullscreen a window, press Super+S, and click and hover the bar.
3. Set one output to 1.25 and then 1.5, open the launcher, and look for any
   icon that was blocky before. Restore the original scale afterwards.
4. Confirm a single quickshell instance with the `/proc/*/exe` recipe
   (`pgrep -x quickshell` doesn't match under the Nix wrapper).
