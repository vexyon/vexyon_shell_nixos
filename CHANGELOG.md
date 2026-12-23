# Changelog

All notable changes to Vexyon. The same file is kept in both repositories:
[vexyon_shell](https://github.com/vexyon/vexyon_shell) (Arch Linux / CachyOS)
and [vexyon_shell_nixos](https://github.com/vexyon/vexyon_shell_nixos)
(NixOS). Releases before 3.0 were not recorded here; their history is in
`PROJECT_STATE.md` and the git log.

## [Unreleased]

### Added

- **VMs that install themselves.** Pick the ISO in the creation wizard, write a
  user and a password, choose the edition or the desktop, and the VM ends
  installed, with its drivers and the guest tools: Windows 10, 11 and Server,
  Ubuntu, Debian, Kali, Fedora and its family, Arch. The disc with the password
  is taken out and deleted when it finishes.
- **Copy and paste files between this computer and a VM**, both ways, folders
  too, on Windows and Linux. And drag them: onto the VM's window, or out of it
  (from Windows and from X11 desktops).
- **Vexyon Guest Tools**, one disc for Windows and Linux. If a VM starts without
  them the disc is put in by itself, with a notice.
- **The display follows the window on every Linux** too: also on Xfce and on the
  window managers that only listed the new size.
- **3D by default in new Linux VMs**, sharing this computer's GPU. If it fails,
  the VM starts without it and says so.
- **Shared folders in Windows VMs**: they show up as a drive.
- **Fast Windows VMs.** New ones get virtio disk and network from the start,
  Hyper-V enlightenments, one processor with several cores, a clock in local
  time and disk space given back when files are deleted. Existing ones: System →
  **Optimize**, with the VM off; the previous definition is saved first.
- **The display of Windows follows the window**, at any size, with the virtio
  display and the guest tools.

### Fixed

- **NixOS: the guest tools disc was never there.** The module built it but did
  not link it into the system, so no Windows VM got it.
- **Arch: "Start with 3D acceleration" never showed up**, since the GPU
  detection became a native program.
- **The number of vCPUs** of a VM can go over the one it was created with.
- A Windows VM no longer falls asleep by itself (it did not wake up again), and
  Resume wakes one that did.
- **Black screen on fullscreen video in Brave Origin** (and Opera, Helium,
  Thorium, ungoogled-chromium, Yandex and the Flatpak builds): the exception
  for Chromium browsers did not know their window names. Web apps are
  recognised whatever browser made them.
- **HDR monitors lost HDR when something SDR went fullscreen**, with a black
  screen on the way in and out. With HDR on in Settings → Displays, Hyprland's
  automatic switch is now off. It is one option for all monitors: while one is
  in HDR, the ones left in SDR do not switch on their own.

### Changed

- Vulkan (Venus) cannot be chosen when libvirt's seccomp is on: the VM came up
  without a display.
- **Wallpapers are ordinary images.** Vexyon no longer draws a wallpaper on
  the fly. There is one image per theme (33, the store's themes included,
  3840x2160), copied once into the wallpapers folder. While one of them is
  the wallpaper it changes with the theme; your own images are never
  changed. A deleted one never comes back. The "Theme default" tile is gone
  from the wallpaper picker, which now opens on the wallpaper in use. If the
  chosen file no longer exists the background is the theme's plain color,
  without an error.
- **The helpers are Rust.** The bridge, the file manager's helpers, the VM
  XML and OVA tools, the portal, the file picker, the GPU detection, the
  modules helper, screenshots, formatting, the session and greeter helpers
  were Python and bash; they are now small native programs in `rust/`.
  Vexyon no longer needs Python, Pillow or PyGObject. The bridge, which is
  always running, uses about 3 MB of memory. On Arch the installer compiles
  them (about a minute the first time); on NixOS they are part of the
  package.
- Copying folders in the file manager keeps their dates and permissions.

- **VM extras (phase 4, first part).** Snapshots show as a tree, with the
  one the current state comes from marked. Linked clones: seconds and
  almost no space — the VM's disk becomes a frozen base and both VMs get
  their own difference disk (refused, with the reason, if the VM is on, has
  more than one disk or has snapshots). Storage → Disk tools: enlarge (only
  bigger, also while running), compact, convert qcow2 ↔ raw (a new copy;
  the old file is deleted only after the VM uses the new one, and never
  while anything else uses it, a linked clone's base included), and export
  a copy as VDI, VMDK, qcow2 or raw to your own folder. USB devices given
  to a VM are kept as filters that do not block the start when the device
  is missing. "Record the VM window" opens the screen recorder. Settings →
  Virtualization says what VMs cannot do here (seamless mode, file
  copy-paste, Windows 3D, single-GPU passthrough, Wi-Fi bridging, USB
  hot-plug). Fixed: with the Snapshots tab open, picking another VM left
  its summary card half empty.

- **VM graphics (phase 3).** Display → 3D acceleration sets, per Linux VM,
  what "Start with 3D acceleration" uses: OpenGL through virgl, or OpenGL +
  Vulkan through Venus (experimental), with blob resources and a host
  memory window (1–8 GiB) in its advanced options; still a one-off start
  that leaves the saved VM untouched. Windows guests are told plainly that
  there is no 3D for them here (the experimental viogpu3d/Triton driver
  needs a patched host library and test-signed drivers) and pointed to GPU
  passthrough. New GPU passthrough (VFIO) section: it lists the GPUs and
  offers only one that does not drive this computer's display and has its
  own IOMMU group, with its HDMI audio; with one GPU, or the IOMMU off, it
  says why it is not offered. Before starting a VM with a passed GPU,
  Vexyon checks that no program here holds it and names the ones that do.
  Video memory can be set for QXL (16–64 MiB), VGA, VMware SVGA and Bochs
  (up to 256 MiB); VMware SVGA and Bochs are new display choices.

- **VM guest tools without manual steps (phase 2).** The guest tools disc
  (virtio-win 0.1.285: virtio drivers, QXL display driver, SPICE agent and
  QEMU guest agent in one `virtio-win-guest-tools.exe`) now ships with
  Vexyon: NixOS through the new option `services.vexyon.vm.guestTools`
  (default on), Arch through the installer, which downloads the official
  ISO and checks its SHA-256. Windows VMs are born with it in a second CD
  drive; any VM gets it with one button in Display → Guest tools, which
  also names the two Linux packages. New VMs get the QEMU guest agent and
  WebDAV channels; switches for the agent channels and file dropping are in
  the Display section's advanced options. The clipboard says what it
  carries (text and images), and Shared folders says plainly that SPICE
  cannot copy files with Ctrl+C/Ctrl+V and what works instead: dragging
  onto the VM window, virtiofs folders (Linux), or a WebDAV share from the
  VM window. Fixed: a VM whose definition libvirt refused left its new disk
  behind, so a retry with the same name failed.

- **VM manager reorganized, nothing removed.** A summary card (state, OS,
  RAM, CPU, disk, network) with Start/Resume, Pause, Shut down and the
  display as main buttons; Force off, Hard reset, the text console and
  Start with 3D in a quieter row. Sections like VirtualBox's — General,
  System, Display, Storage, Network, Ports and USB, Shared folders,
  Snapshots — each with the basics first and an "Advanced options" fold
  (CPU topology, firmware, boot order and TPM; storage controllers; network
  card model, MAC, IPs). Host networks moved to a header button. Expert mode
  (remembered) opens every fold and shows the VM's libvirt XML — editable,
  refused if its name or UUID changes — and the QEMU command line. The
  creation wizard asks name, OS, ISO, RAM, CPU, disk and network (NAT by
  default); "Advanced" has firmware, TPM, chipset (Q35/i440FX), disk bus
  and network card model. The guest OS is recorded in the VM's metadata for
  the summary. Fixed: after creating a VM its tabs showed the previously
  selected VM's hardware.

- **VM networking, phase 1: Bridged and Private NAT with port forwarding,
  without touching anything.** Each adapter now has a mode: NAT (default),
  Bridged or Private NAT + port forwarding (or any other libvirt network).
  Bridged is a libvirt network Vexyon makes itself (`vexyon-lan`, macvtap on
  the wired card that has the default route), created or re-pointed when a
  VM starts: the host's own connection is never reconfigured, and Docker
  and the firewall do not see it; this computer cannot reach its own
  bridged VMs (a macvtap limit, said in the UI). On Wi-Fi only, without a
  cable or without a wired card, Bridged is shown unavailable with the
  reason and Private NAT as the alternative. Private NAT uses passt
  (VirtualBox-style NAT): forwarded ports are edited in the adapter card,
  reachable from this computer always and from others only if your
  firewall allows it. Each adapter's advanced options show the card model,
  the MAC (editable with the VM off, or random) and its IP addresses. The
  old "create a bridge yourself" recipes are gone.
- **Arch: libvirt's iptables firewall backend is now always set** (unless
  you set one yourself), so installing Docker or ufw later no longer cuts
  the VMs' NAT; `passt` is installed, and `iptables` only if no `iptables`
  command exists.

### Fixed

- **Folders in the other language kept appearing** (`~/Documentos`,
  `~/Descargas`, `~/Escritorio`… under an English shell, also after an
  update). `~/.config/user-dirs.dirs`, which apps read to know where
  Documents or Downloads are, was only corrected when the folder was gone at
  shell start; an app (a browser, or Wine/Proton/Steam, which make all of
  them at once) that had recreated it first left it in the other language
  for good. Now it follows the shell's language at every start, language
  change and file manager window, and right after a folder in your home is
  deleted, renamed or created from the file manager: an empty folder in the
  other language is renamed to the shell's name (or removed when that one
  exists); one with anything inside is never touched. The screenshot,
  recording and wallpaper folders follow too (the screenshot tool recreated
  `~/Imágenes/Capturas de pantalla` at every capture). The Arch installer
  now always turns off `xdg-user-dirs-update` for the user (unless they
  have their own `user-dirs.conf`), not only on a first install: it runs at
  every login, before the shell, and made missing folders in the system's
  language.
- **Tab and Enter in forms.** Tab / Shift+Tab move between the fields of the
  file manager's SFTP form, the VM manager's dialogs and creation wizard,
  and Settings' text fields. In the SFTP form the cursor starts in the first
  field (the password for a saved connection), Enter connects and Esc
  closes; in the VM manager's dialogs Enter accepts and Esc cancels.

- **The VM manager's *Browse* and the profile photo opened Qt's generic file
  dialog.** They open the Vexyon file manager in pick mode now (the one apps
  get through the portal): it starts in the folder the field points at, with
  the field's file filters (disk images, ISO, OVA, XML) and Open / Save /
  Select. New `FilePicker.ask()`: the same window, asked from inside the
  shell, with no process and the answer to a callback.
- **`~/Documentos` came back under an English shell.** `~/.config/user-dirs.dirs`
  still named the Spanish default folders, so any app saving to Documents
  (or `xdg-user-dirs-update`, where its `user-dirs.conf` was missing) made
  them again after they were deleted. At each start and on a language
  change, an entry naming the other language's default folder, when that
  folder no longer exists, now names the shell language's one; existing
  folders and paths the user chose are left alone, and nothing is created,
  moved or deleted. `user-dirs.conf` with `enabled=False` is written if the
  user has none.

- **VM manager: a deleted VM kept its name taken** ("A VM with that name
  already exists"). Deleting ran `virsh undefine --nvram`, which libvirt
  refuses for a VM with checkpoints (and, on older versions, other attached
  state); the error left the VM defined. Now the definition goes with
  everything attached to it (saved state, snapshots, checkpoints, UEFI
  varstore, TPM state; options an older libvirt lacks are dropped one by
  one), and the manager checks the VM is really gone, saying so if not.
  Its disks are deleted by path in whatever pool they are in (before: only
  `default`), except one another VM uses or a linked clone is based on,
  which is kept with a note. Creating a VM whose disk name is already taken
  by a leftover volume now uses `<name>-2.qcow2` instead of failing, and
  leaves that volume alone.

- **Theme switcher (Super+Alt+T) lagged when an arrow key was held.** The
  list scrolled with ListView's default follow animation (about half a row
  per key repeat), so the selection left the view and the list kept moving
  after the key was released; every row also eased its colour over 100 ms.
  The list now jumps to the selection, the highlight is instant, a held key
  stops at the ends, Home/End work, and a row scrolled under a resting
  pointer no longer steals the selection.
- **Bar widgets that did not work.** *System update* ran `sudo pacman -Syu`
  on NixOS too (and its counter could never count there): on NixOS it now
  updates the flake in `/etc/nixos` (or the channel) and shows no counter.
  *GPU temperature* was always hidden on desktops whose only GPU is an
  NVIDIA card: it now reads that card through `nvidia-smi` when there is no
  integrated-GPU sensor, and only while the card is awake. *VPN* promised
  "quick connect" but opened Quick Settings: a click now connects or
  disconnects the NetworkManager VPN. *Notes* needed `nano` (not installed
  on Arch): it uses `$EDITOR` or the first editor found, else the default
  app. *Color picker* now says which colour it copied.

- **Bookmarks could not be added at all** (right-click *Add to Sidebar* or
  dragging a folder). Since the user-folders change, `vexyon-fm-helper
  bm-add`/`bm-move` unpacked `user_dirs()` as a tuple it no longer was and
  died with a traceback, so nothing was added and nothing was said. Fixed,
  and a helper that does not answer now shows "The sidebar could not be
  updated." While a folder is dragged a "Drop a folder here" slot appears
  at the end of the bookmarks (before, only a few pixels between rows
  counted, and the middle of a row moved the folder into it).
- **"Downloads" opened ~/Descargas in an English shell.** The sidebar took
  the user folders from `user-dirs.dirs` and named them by role. It now
  finds them by their real name in your home, in the shell's language
  (Desktop, Documents, Downloads, Pictures, Music, Videos; Escritorio,
  Documentos, Descargas, Imágenes, Música, Vídeos/Videos), shows that name
  and opens that folder. Changing the language renames nothing; folders of
  the other language just stop showing.
- **File manager lost operations and showed stale folders.** Starting a
  file operation while another ran, or listing a folder while another was
  being listed, was silently dropped (one process each); they now queue,
  and a listing that comes back for a folder you already left is ignored.

- **Black screen when a video goes fullscreen in Brave/Vivaldi/Chrome.**
  With Hyprland's AutoHDR (`render:cm_auto_hdr`, on by default) the
  fullscreen window is offered an HDR image description over Wayland's
  color-management protocol; Chromium takes it, Hyprland switches the
  monitor to HDR, the HDR infoframe changes and the NVIDIA driver does a
  full modeset — the screen goes black. The bridge now emits a window rule
  with `no_auto_hdr` for Chromium-based browsers only (classes from their
  `.desktop` names, case-insensitive, `--user-data-dir` and web apps
  included) in `vexyon-settings.lua`, so it reaches existing installs —
  on Hyprland 0.56 or newer, where `no_auto_hdr` exists (older versions
  skip it). AutoHDR keeps working for mpv, games and everything else.
- **The "HDR" setting did not turn HDR on.** Settings → Displays only had a
  colour-depth selector ("10 bits (HDR/WCG)"), which sets `bitdepth` and
  leaves the monitor in sRGB. There is now an HDR switch per monitor
  (`cm = "hdr"`, always with 10 bits) with SDR brightness and saturation;
  monitors whose EDID declares no HDR say so and keep the switch off. The
  depth selector is just "8 bits / 10 bits".
- **Display changes that did not apply until a reload.** `hl.monitor()`
  merges into the rule the output already has, so leaving a field out kept
  the old value: going back to 8 bits did nothing live. Bit depth (and the
  colour mode, once chosen) are now always written out.

- **Settings → Displays: a monitor turned off vanished and could not be
  turned back on.** The page read `hyprctl monitors -j`, which lists only
  enabled monitors, so the switched-off one left the list, its profile
  stopped matching ("The connected hardware doesn't match any saved
  profile"), and since the profile kept it off it went dark after every
  login (on at the login screen, off once logged in). It now reads
  `hyprctl monitors all -j` (Hyprland's own `FALLBACK` output hidden): a
  monitor that is off stays listed, says "Off" and has its switch. Turning
  on a monitor with no saved mode (off since login, reported as 0x0) gives
  it its largest mode at its highest refresh, to the right of the others.
  The last monitor that is on can no longer be turned off. Applying a
  profile, and the 10-second revert, applied only its first monitor (one
  `hyprctl` at a time, the rest were dropped); all of them now go in one
  call. A saved mode that makes no sense is asked for as `preferred`, in
  the shell and in the bridge's `vexyon-monitors.lua`.
- **English shell, Spanish words.** The file manager's sidebar named the
  user folders after the folder on disk, so an English shell over
  `~/Escritorio` showed "Escritorio". They are named by what they are, in
  the shell's language (Desktop/Escritorio, Documents/Documentos…); the
  folders themselves are not renamed. The display-change dialog said
  "…in 8 s si no confirmas" in English; it now has a proper sentence in
  each language.
- **NixOS: "pkexec must be setuid root" (Settings → Modules).**
  Recent nixpkgs no longer installs `/run/wrappers/bin/pkexec` unless
  `security.polkit.enablePkexecWrapper` is set; only the store's pkexec,
  without setuid, was left, so the module switches could not become root.
  The NixOS module now sets it (`mkDefault`, only where the option exists),
  and Settings → Modules no longer reports it as "Not authorized".

- **File choosers failed: "No file chooser is available … Could not activate
  remote peer 'org.freedesktop.portal.Desktop': startup job failed".**
  Since xdg-desktop-portal 1.21 the portal's unit is
  `Requisite=graphical-session.target`, and nothing in a greetd →
  `vexyon-start` → Hyprland session started that target (Hyprland exports
  its environment but does not start it), so every portal request — file
  choosers, screen sharing, the dark-mode setting — failed. The shell now
  starts `vexyon-session.target` (BindsTo `graphical-session.target`, like
  `sway-session.target`) once it is up, and `vexyon-start` stops
  `graphical-session.target` when the compositor exits (only if this
  session started it), so nothing bound to it outlives the display.
  Installed by `install.sh` (`/etc/systemd/user`) and the NixOS module
  (`systemd.user.targets.vexyon-session`).
- **Headset on one side after login, again** (Corsair HS80 MAX, a 2.4 GHz
  USB dongle). The login-time mixer write was not enough: the dongle can
  apply it late or lose it after PipeWire suspends the idle device. The same
  write is now also made when playback starts on the default output (its
  first link turns active — an event, nothing polled), at most once every
  20 s. Values are written back unchanged: inaudible, balance kept.
- **Screenshots showed the selector.** The saved image could carry the
  corner handles, the border and the accent tint of the selection: the
  overlay was unmapped right before grim ran and Hyprland's layer fade was
  still drawing it. Now, on Space, the overlay hides everything it draws
  while staying on screen (fully transparent), waits for that empty frame to
  be shown, captures, and only then closes. The selection looks the same
  while dragging. Region recordings start the same clean way.
- **VMs: the dedicated-GPU button did nothing.** It only moved the
  viewer window to the dGPU, and the VMs the manager creates draw no 3D, so
  nothing changed — and in dGPU-only (MUX) mode it was not even shown. It is
  now **Start with 3D acceleration** (see Added).
- **Sound from one side only after login** (reported on a hybrid laptop
  until the volume was moved). Once per output and per session, as soon as
  its channel volumes are known, the shell now makes the same mixer write a
  volume change makes: a side left at zero is brought to the level of the
  other, otherwise the same values a hair down and back (a deliberate balance
  is kept, never louder). The OSD ignores it.
- **The screen recorder could not record system sound and the microphone
  together.** New *System + microphone* choice (see Added).
- **VM manager: a failed Start passed for a success.** The command waited
  10 s for a display that never came and exited 0, so the error was hidden
  and the viewer opened on a stopped VM; it now stops at the error.
- **User folders were created at install time, in English.** The installers
  made `~/Pictures/Wallpapers` and `~/Pictures/Screenshots` (NixOS: at every
  login), and the file manager ran `xdg-user-dirs-update` in the system
  language. Now the shell creates them once, in its own language (see
  Changed).
- The shipped `config/hypr/vexyon-keybinds.lua` seed lacked eleven binds
  (VM manager, calculator, recorder, fullscreen, theme switcher, media keys);
  regenerated from the default `shell.json`. The bridge rewrites it at login
  anyway, so only the first seconds of a first session were affected.

- **File Manager: copy/paste between two windows.** Copied or cut files were
  kept in a property of the window they were copied in, so a second window
  (or any other program) had nothing to paste. They now go to the system
  clipboard as `text/uri-list` (served by `wl-copy`), and paste reads whatever
  the clipboard holds: files from another Vexyon window or process, from
  Nautilus, Thunar, Dolphin or a browser. Ctrl+C / Ctrl+X / Ctrl+V / Ctrl+A,
  multi-selection, folders (recursive), cut = move (the source is removed only
  after a complete move), cut items shown dimmed in every window.

### Added

- **Sorting in the file manager**, like Dolphin or Nautilus: by name
  (natural order, `photo2` before `photo10`, ignoring case and accents),
  size, date modified or type; ascending or descending; folders first or
  mixed. From the new sort button in the toolbar or right-click → *Sort
  by…*; remembered for every window (`fileManager.*` in `shell.json`). The
  list view now shows each file's size and date.

- **VM folders.** The VM manager's list can be arranged in folders, like
  VirtualBox's groups: create one with the folder button or right-click,
  drag a VM onto a folder to put it inside, drag VMs and folders to reorder
  them (or use right-click → Move up/down, Move to a folder, Take out of
  the folder), and click a folder to fold or unfold it. A folded folder
  still shows how many of its VMs are running. Folders only arrange the
  list (saved in `shell.json`, `vm.tree`); libvirt and the VMs themselves
  are not changed. Deleting a folder keeps its VMs. A renamed VM keeps its
  place, a clone goes right after the original, and a deleted VM leaves the
  folder, so a new VM with its name does not land back in it.

- **Format a USB drive from the file manager.** Right-click a USB stick or
  disk under *Devices* → *Format drive…*; a drive with nothing readable on it
  (blank, encrypted, an unknown file system) is listed there as *Not
  readable* and opens the same dialog. A name and a format — exFAT (default),
  FAT32, NTFS or ext4, each with one line on where it works — and *Erase and
  format*, pressed twice. `vexyon-format` does it through udisks2: a new
  partition table (MBR up to 2 TiB, GPT above) and one partition, then the
  drive is mounted and opened. It refuses anything that is not a USB or
  removable drive, or that holds a system mount or active swap. udisks'
  `tear-down` option is not used — it asks for the administrator password
  even with nothing in fstab — so what is mounted or unlocked on the drive
  is unmounted and locked first, as you; formatting then needs only
  `modify-device`, which the active session has without a password. Arch:
  `install.sh` installs `exfatprogs`, `dosfstools` and `ntfsprogs` (each only
  if its `mkfs` is missing; `ntfs-3g` on mirrors from before the split). NixOS:
  udisks already carries its own `mkfs` tools.
- **The Vexyon file manager is the file chooser of every app.** A browser's
  *Upload* or *Save as*, GTK apps and Flatpaks get a Vexyon file manager
  window in pick mode (open one or several files, choose a folder, save with
  a name; the app's file-type filters; replacing a file asks first; Esc or
  closing cancels). `vexyon-portal` is an xdg-desktop-portal FileChooser
  backend, D-Bus-activated only when an app asks and gone 30 s later;
  `vexyon-pick` asks the running shell (`qs ipc call vexyon pick`) and waits
  on a FIFO; the portal configuration puts it first with
  `xdg-desktop-portal-gtk` as the fallback, which it hands the request to by
  itself when the shell is not running. The session exports
  `GTK_USE_PORTAL=1` so GTK 3 apps and Firefox use the portal.
- **Notification center: clicking a notification runs its default action**
  (for example, opening a file an app announces). Notifications without one
  behave as before.

- **VMs: Start with 3D acceleration.** A Linux guest's graphics are drawn
  on the dedicated GPU of a hybrid laptop, or on the main GPU when it already
  is the dedicated one (MUX in dGPU mode, desktop with one NVIDIA):
  virtio-gpu with virgl, QEMU rendering on that GPU's render node through an
  egl-headless display while the usual SPICE window shows the frames.
  Transient (`virsh create`): only that start uses it, the VM's saved
  definition does not change, and a plain Start is as before. Windows guests
  have no 3D driver for virtio-gpu. The installers let QEMU open the NVIDIA
  device nodes it needs (`cgroup_device_acl`; only with the NVIDIA driver,
  never over a value you set).
- **Screen recording: what, how and sound.** Record a whole screen (the tile
  names the workspace it shows), one window (its area on screen when you
  start) or a region; at native size or scaled down to 1440p/1080p/720p; at
  the screen's own rate or a fixed 60/30 fps; with system sound, the
  microphone, or **system + microphone** in one track. The mix is a null sink
  and two loopbacks loaded into the running PipeWire only while recording,
  and removed when it ends — also if the shell dies mid-recording.

- **File Manager: user folders at their real paths.** Desktop, Documents,
  Downloads, Pictures, Music and Videos come from `user-dirs.dirs`, so
  translated folders (`~/Documentos`, `~/Bilder`…) are found; never by English
  names. A folder created later shows up on its own. `xdg-user-dirs` is
  installed by both installers.
- **File Manager: folder icons.** A symbol on top of the folder artwork for the
  user folders, and *Customize Folder Icon* for any folder: 260 symbols in 19
  categories (from the Nerd Font the shell already ships — no icon pack),
  search in English and Spanish, live preview, reset; or a local SVG/PNG, of
  which only a sanitised copy is ever loaded. Theme-aware contrast in dark and
  light themes, grid and list. Icons follow renames and moves made in Vexyon
  and renames made by other programs (same file system).
- **File Manager: sidebar bookmarks.** *Add to Sidebar* (right-click, Ctrl+D)
  or drag folders between the sidebar rows; reorder by dragging; *Remove from
  Sidebar* never touches the folder. Stored in the GTK bookmarks file shared
  with GTK file dialogs, Nautilus and Thunar; existing bookmarks are kept.
- **File Manager: pasting never overwrites.** A name that already exists is
  skipped and the card offers **Keep both**; pasting into the same folder
  makes "name (copy)"; a folder is never copied into itself; errors (missing
  source, read-only destination, permissions) are shown on the card.

### Changed

- **New folder / new file ask for the name.** They used to create "New
  folder" and leave you to find it and rename it. Now a dialog asks first
  (a free name is suggested and selected), says when the name exists or is
  not valid, and the new item is selected and scrolled to. The background
  menu gained *New file*; Ctrl+Shift+N makes a folder.
- **One Trash for every drive.** Files deleted on another internal drive go,
  as before, to that drive's own trash folder (`.Trash-UID`: moving them home
  would copy them), but **Trash** now lists all of them together with the
  home trash; *Restore* puts each one back on its drive and *Empty trash*
  empties them all. On an external drive (USB) deleting no longer drops the
  file into a hidden `.Trash-1000` on the stick: the file manager says it
  will be deleted permanently and asks first. When a drive has no usable
  trash, it asks before deleting permanently instead of failing. Shift+Delete
  deletes permanently, after asking.
- **Screen recording is on Super+R** (was Super+Shift+V). Existing
  installs are moved once, only while Super+R is free; a later choice of
  your own is never undone. Super+Shift+C opens the calculator, as before.
- **User folders are created once, in the shell's language**, when the
  welcome screen is closed: Desktop/Documents/Downloads… in English,
  Escritorio/Documentos/Descargas… in Spanish (xdg-user-dirs' own names), plus
  the wallpaper, screenshot and recording folders inside them. An install
  that already went past the welcome screen gets them at its next start, in
  its current language. Never again after that, never over an existing
  `user-dirs.dirs`, and `user-dirs.conf` (`enabled=False`) keeps
  `xdg-user-dirs-update` from recreating or renaming them.

- **Much lower idle cost, same features.** With the default bar the shell
  used to start about 6 processes a second (a bash pipeline every 2 s for the
  CPU/RAM pills); it now starts none: CPU, memory and network are read from
  `/proc` inside the shell. Measured in the lab (same machine, 120 s idle,
  default config): processes started 720 → 0, shell CPU time 6.12 s → 0.31 s.
  With every monitor pill on the bar (disk, temperatures, network, VPN, Caps
  Lock, brightness): 537 → 54 processes in 30 s. Refresh rates are unchanged.
  - Disk usage (`df`) and temperatures are read only while a disk or
    temperature pill, or the system monitor, shows them. Temperatures no
    longer wake an idle AMD dGPU when nothing displays them.
  - Brightness: `brightnessctl` runs once to find the backlight; the level is
    then read from sysfs every 3 s (it used to cost ~80 processes a minute on
    every laptop). Changes made outside the shell still show the OSD.
  - Network state (`nmcli` every 5 s) is polled only while the network pill,
    Quick Settings, the network panel or the Settings network page is open;
    before, it kept polling all session once anything had looked at it.
  - Keyboard layout follows Hyprland's own events instead of a 4 s poll; the
    Caps Lock LED is read inside the shell (and found again if the keyboard
    is unplugged and plugged back).
  - The VPN pill, the system monitor's process list: fewer processes per
    refresh (no `bash`/`grep`/`head` around the real command).
  - The bridge (`vexyon-bridge`) waits for changes to `shell.json` with
    inotify instead of checking it twice a second; it falls back to the old
    check if inotify is not available.
  - Settings builds its page on first open instead of at login.
- **README screenshots are WebP** (1.3 MB instead of 19 MB). On NixOS the
  flake source is downloaded and stored with every update, so this is what it
  saves on disk and download each time.

### Removed

- **AirDrop.** Taken out of Vexyon on both platforms, and nothing of it is
  left: no module, bar button, panel or Settings page, no omdrop or
  omdrop-owl, and no firewall port (TCP 8771 on `awdl0` was the only port
  Vexyon opened). Updating cleans an install that had it. Arch: `install.sh`
  uninstalls the omdrop-owl package it built (its root helper, polkit
  action, NetworkManager rule and `awdl0` link), removes the omdrop plugin,
  the `omdrop` command, its compat helper and `/etc/omdrop`, deletes the ufw
  or firewalld rule, and drops the old files from `~/.config/vexyon`; the
  packages it had pulled in that other software may use (git, base-devel,
  hostapd, libheif, python-libarchive-c, keyutils) stay. NixOS: the flake
  loses its `omdrop-owl` input, so the rebuild takes away the radio, its
  polkit action, NetworkManager rule and firewall port. Both: at the next
  start the shell removes, once, AirDrop's bar button and settings from
  `shell.json` and what omdrop set up in the home folder — the receiver's
  user service, `~/.config/airdrop`, `~/.config/omdrop`, the AirDrop
  identity in `~/.omdrop`, the `omdrop` link, its link-file handler and file
  types (also from `mimeapps.list`) and its caches. Received files are kept.
- Dead code: 12 unused translations, three unused functions (`Audio.nodeVolume`,
  `Vm.reboot_`, `Vm.setUsbRedir`), compiled Python caches that were committed
  by mistake (`.gitignore` added), and a calendar-panel animation that never
  moved anything (it read `parent` inside a `Translate`, which has none) but
  kept running while the panel was open.

## [3.0.0] — 2026-10-08

### Added

- **Settings → Modules.** Virtual machines, Bluetooth and screen recording
  are optional modules: installed and on by default, each with a switch, its
  current state, the state it will have after the next restart, and when the
  change applies.
  - Virtual machines and Bluetooth have background services. Turning one off
    keeps its services from starting at the next boot (systemd start
    conditions decided once per boot by `vexyon-modules.service`); nothing
    running is stopped mid-session. Packages, VMs, disks, networks and
    Bluetooth pairings are kept, so turning it back on needs no download and
    no command.
  - Screen recording has no service and applies at once.
  - The switch asks for the admin password through polkit; the only thing it
    can do is record that choice (`vexyon-modules`, action
    `org.vexyon.modules.set`).
  - Services used by other installed software (virt-manager,
    cockpit-machines, GNOME, Plasma, Blueman…) are never stopped; only
    Vexyon's part is hidden, and the card says why.
- **Out-of-the-box installation.** The Arch installer and the NixOS module
  now install and configure everything every feature needs:
  - virtual machines: libvirt, QEMU, virt-viewer, swtpm, virtiofsd, UEFI
    firmware, dnsmasq, the libvirt daemon, the user's libvirt group, libvirt's
    default NAT network, and the firewall integration (NixOS firewall
    exceptions for `virbr*`; libvirt's iptables backend on Arch when Docker or
    ufw is installed);
  - Bluetooth (BlueZ), screen recording (wf-recorder), the color picker
    (hyprpicker), `pactl`, `fuser`, the update counter (`checkupdates`, Arch),
    and NetworkManager on Arch when no other network manager is active.
- `AGENTS.md` / `CLAUDE.md` with the project's permanent rules, including the
  out-of-the-box policy and the README policy.
- NixOS: a VM test of the module gating across four real boots
  (`nix/tests/modules-gating.nix`, flake output
  `tests.<system>.modules-gating`).

### Changed

- The screen recorder's default shortcut is **Super+Shift+V** (was
  Super+Shift+R). Existing installs still on the old default are moved once,
  only if Super+Shift+V is free.
- Settings → Virtualization and Settings → Screen recording start with the
  module's card and no longer show installation recipes; when something is
  missing they say how to recover (re-run the installer / rebuild) and what no
  installer can do (turning on VT-x / AMD-V in the firmware).
- The VM manager no longer requires the `kvm` group (libvirt runs QEMU itself);
  it requires `/dev/kvm` to exist.
- Starting a VM first starts the libvirt networks it uses, and marking a VM to
  start with the computer also marks its networks. A network's dnsmasq now
  runs only when a VM needs it, and a VM no longer fails to start because its
  network was stopped (for example the `default` network on NixOS, or after an
  OVA import).
- The Bluetooth quick-settings tile says "Module off" and opens Settings →
  Modules when the Bluetooth module is off.
- About shows version 3.0. The NixOS package version is 3.0.0.

### Upgrading from 2.x

- If the old Settings → Virtualization switch was off, the Virtual machines
  module starts off too (turn it on in Settings → Modules, then restart).
  Everything else starts on. The same applies to the screen-recording switch,
  which keeps its old value.
- **Arch:** `git pull`, run `./install.sh` again, reboot.
- **NixOS:** update the flake input, `nixos-rebuild switch`, reboot. The old
  configuration lines Vexyon 2.x asked for (`virtualisation.libvirtd`,
  `virt-viewer`, the `libvirtd` group, firewall lines) can be deleted; they
  keep working if left in.
