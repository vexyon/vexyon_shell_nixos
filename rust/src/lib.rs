//! Vexyon's helper programs.
//!
//! The same crate ships in both repositories, byte for byte. What differs
//! between Arch and NixOS (where the greeter keeps its files, which cursor
//! themes are packaged) is decided by `platform()`, not by a second copy.
//!
//! `vexyon-tools` is one binary that acts as the name it is called by: the
//! installers put a link per helper next to it (bin/vexyon-fm-helper ->
//! vexyon-tools), so the QML keeps calling them as always. `vexyon-tools
//! NAME ARGS…` does the same thing by hand.

pub mod bridge;
pub mod dom;
pub mod fm_helper;
pub mod fm_xfer;
pub mod format;
pub mod gpu;
pub mod greeter;
pub mod iso;
pub mod modules;
pub mod pick;
pub mod seed;
pub mod session;
pub mod util;
pub mod vm_install;
pub mod vm_link;
pub mod vm_ova;
pub mod vm_xml;
pub mod wallpapers;

/// A helper: its arguments (without the program name) in, exit code out.
pub type Applet = fn(Vec<String>) -> i32;

/// name -> what it runs. The installers read this list (`vexyon-tools
/// --list`) to make the links, so a new helper only has to be added here.
pub const APPLETS: &[(&str, Applet)] = &[
    ("vexyon-bridge", bridge::main),
    ("vexyon-fm-helper", fm_helper::main),
    ("vexyon-fm-xfer", fm_xfer::main),
    ("vexyon-format", format::main),
    ("vexyon-gpu-detect", gpu::detect_main),
    ("vexyon-gpu-hotplug", gpu::hotplug_main),
    ("vexyon-greeter-sync-theme", greeter::sync_theme_main),
    ("vexyon-lock-pam-setup", greeter::lock_pam_main),
    ("vexyon-open-browser", session::open_browser_main),
    ("vexyon-pick", pick::main),
    ("vexyon-screenshot", session::screenshot_main),
    ("vexyon-seed", seed::main),
    ("vexyon-session", session::session_main),
    ("vexyon-vm-install", vm_install::main),
    ("vexyon-vm-link", vm_link::main),
    ("vexyon-vm-ova", vm_ova::main),
    ("vexyon-vm-xml", vm_xml::main),
    ("vexyon-wallpapers", wallpapers::main),
];

pub fn find(name: &str) -> Option<Applet> {
    APPLETS.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
}
