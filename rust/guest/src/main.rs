//! Vexyon Guest Tools — what runs inside a virtual machine.
//!
//!     vexyon-guest install [--unattended]   everything the guest needs
//!     vexyon-guest agent                    in the user's session
//!     vexyon-guest send FILE…               to the host's Downloads
//!
//! With no arguments (double click on the disc) it installs.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;
#[cfg(windows)]
mod win_agent;
#[cfg(windows)]
mod win_service;
#[cfg(windows)]
use win as sys;

#[cfg(unix)]
mod linux;
#[cfg(unix)]
use linux as sys;

fn main() {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let unattended = args.iter().any(|a| a == "--unattended");
    std::process::exit(match args.first().map(String::as_str) {
        None | Some("install") => sys::install(unattended),
        Some("agent") => sys::agent(),
        #[cfg(windows)]
        Some("service") => win_service::run(),
        Some("send") => sys::send(std::env::args_os().skip(2).collect()),
        Some("--version") => {
            println!("vexyon-guest {}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => {
            eprintln!("usage: vexyon-guest install [--unattended] | agent | send FILE… | --version");
            2
        }
    });
}
