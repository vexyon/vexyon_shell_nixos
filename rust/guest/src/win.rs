//! Windows 10, 11 and Server.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, SW_SHOWNORMAL};

const NO_WINDOW: u32 = 0x0800_0000;

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into())).join("Vexyon")
}
fn program_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join("Vexyon")
}

/// To C:\ProgramData\Vexyon\guest.log (the installer) or, for the agent, who
/// may not write there, %LOCALAPPDATA%\Vexyon\guest.log: nobody sees this
/// program's output.
pub fn log(m: &str) {
    let own = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Vexyon"));
    for d in [Some(data_dir()), own].into_iter().flatten() {
        let _ = std::fs::create_dir_all(&d);
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(d.join("guest.log")) {
            let _ = writeln!(f, "{m}\r");
            return;
        }
    }
}

fn run(prog: impl AsRef<Path>, args: &[&str]) -> i32 {
    let prog = prog.as_ref();
    let r = Command::new(prog).args(args).creation_flags(NO_WINDOW).status();
    let code = r.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
    log(&format!("{} {}: {code}", prog.display(), args.join(" ")));
    code
}

fn elevated() -> bool {
    unsafe {
        let mut t = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        let _ = CloseHandle(t);
        ok.is_ok() && e.TokenIsElevated != 0
    }
}

/// The label of the disc in each CD drive: (letter, label).
fn discs() -> Vec<(char, String)> {
    ('A'..='Z')
        .filter_map(|c| unsafe {
            let root = HSTRING::from(format!("{c}:\\"));
            if GetDriveTypeW(&root) != 5 {
                return None;
            }
            let mut name = [0u16; 64];
            GetVolumeInformationW(&root, Some(&mut name), None, None, None, None).ok()?;
            let n = name.iter().position(|&x| x == 0).unwrap_or(name.len());
            Some((c, String::from_utf16_lossy(&name[..n])))
        })
        .collect()
}

fn eject(letter: char) {
    unsafe {
        let path = HSTRING::from(format!("\\\\.\\{letter}:"));
        let Ok(h) = CreateFileW(&path, GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else {
            return;
        };
        for code in [FSCTL_LOCK_VOLUME, FSCTL_DISMOUNT_VOLUME, IOCTL_STORAGE_EJECT_MEDIA] {
            let mut n = 0;
            let r = DeviceIoControl(h, code, None, 0, None, 0, Some(&mut n), None);
            log(&format!("eject {letter}: {code:#x} {r:?}"));
        }
        let _ = CloseHandle(h);
    }
}

fn build() -> u32 {
    let k = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let out = Command::new("reg.exe").args(["query", k, "/v", "CurrentBuildNumber"]).creation_flags(NO_WINDOW).output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last()?.parse().ok()).unwrap_or(0)
}

/// Copies a file of the disc: what comes from a CD is read-only.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Ok(m) = to.metadata() {
        let mut p = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        let _ = std::fs::set_permissions(to, p);
    }
    std::fs::write(to, std::fs::read(from)?)
}

/// The service that gives the display the size of the VM's window (and the
/// program it runs in the session, which does it). virtio-win has both, but
/// its installer leaves them out unless asked, and only the newest ones can
/// be asked: they come on the disc and are registered here.
fn resolution_service(disc: &Path) {
    if ["VioGpuSrv", "vgpusrv"].iter().any(|s| run("sc.exe", &["query", s]) == 0) {
        return;
    }
    let dir = if build() >= 22000 { "w11" } else { "w10" };
    for f in ["vgpusrv.exe", "viogpuap.exe"] {
        if let Err(e) = put(&disc.join("viogpudo").join(dir).join(f), &program_dir().join(f)) {
            return log(&format!("{f}: {e}"));
        }
    }
    run(program_dir().join("vgpusrv.exe"), &["-i"]);
    run("sc.exe", &["start", "vgpusrv"]); // the name it gives itself
}

pub fn install(unattended: bool) -> i32 {
    let Ok(me) = std::env::current_exe() else { return 1 };
    if !elevated() {
        // Asks for permission and goes on in the elevated copy.
        let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(me.as_os_str()), w!("install"), PCWSTR::null(), SW_SHOWNORMAL) };
        return if r.0 as isize > 32 { 0 } else { 1 };
    }
    let disc = me.parent().unwrap_or(Path::new("\\")).to_path_buf();
    log(&format!("install {} from {}", env!("CARGO_PKG_VERSION"), disc.display()));
    let _ = std::fs::create_dir_all(program_dir());

    // Drivers, SPICE agent and QEMU guest agent, all signed by their project.
    let gt = disc.join("virtio-win-guest-tools.exe");
    let (mut reboot, mut tools) = (false, !gt.exists());
    // Seen at the first logon of a new Windows 11: one of its packages fails
    // because Windows is still setting itself up, and it undoes them all. A
    // moment later the same thing works.
    for wait in [0, 15, 45, 90] {
        if tools {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
        let code = run(&gt, &["/install", "/quiet", "/norestart"]);
        tools = matches!(code, 0 | 1641 | 3010);
        reboot = code == 3010;
    }
    resolution_service(&disc);
    // Shared folders: virtiofs on Windows is a WinFsp file system.
    let fsp = disc.join("winfsp.msi");
    if fsp.exists() {
        let msi = fsp.display().to_string();
        reboot |= run("msiexec.exe", &["/i", &msi, "/qn", "/norestart"]) == 3010;
        run("sc.exe", &["config", "VirtioFsSvc", "start=", "auto", "depend=", "WinFsp.Launcher/VirtioFsDrv"]);
        run("sc.exe", &["start", "VirtioFsSvc"]);
    }

    let to = program_dir().join("vexyon-guest.exe");
    run("sc.exe", &["stop", "VexyonGuest"]); // an earlier version of it
    let _ = std::fs::rename(&to, to.with_extension("old")); // in use: it can be renamed, not written
    let copied = put(&me, &to);
    log(&format!("copy: {copied:?}"));
    let _ = std::fs::remove_file(to.with_extension("old"));
    // sc.exe wants the space after each "="
    let svc = format!("\"{}\" service", to.display());
    if run("sc.exe", &["create", "VexyonGuest", "binPath=", &svc, "start=", "auto", "DisplayName=", "Vexyon Guest Tools"]) == 1073 {
        run("sc.exe", &["config", "VexyonGuest", "binPath=", &svc, "start=", "auto"]);
    }
    run("sc.exe", &["description", "VexyonGuest", "Opens the port to the host computer for the user at the screen: files copied and pasted between both."]);
    run("sc.exe", &["start", "VexyonGuest"]);
    let agent = format!("\"{}\" agent", to.display());
    run("reg.exe", &["add", "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run", "/v", "VexyonGuest", "/d", &agent, "/f"]);

    if unattended {
        // A virtual machine that falls asleep only looks broken from outside.
        run("powercfg.exe", &["/change", "standby-timeout-ac", "0"]);
        run("powercfg.exe", &["/hibernate", "off"]);
        // Setup leaves the automatic logon's password in the registry.
        let k = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon";
        run("reg.exe", &["delete", k, "/v", "DefaultPassword", "/f"]);
        run("reg.exe", &["add", k, "/v", "AutoAdminLogon", "/d", "0", "/f"]);
    }
    log(&format!("done, reboot needed: {reboot}"));
    let ok = copied.is_ok() && tools;
    if unattended {
        // The host takes the disc with the answers away when it comes out.
        for (l, label) in discs() {
            if label.starts_with("VEXYON_") && !disc.starts_with(format!("{l}:\\")) {
                eject(l);
            }
        }
    } else {
        let t = if ok { "The guest tools are installed. Restart Windows to finish." } else { "The guest tools could not be installed. See C:\\ProgramData\\Vexyon\\guest.log" };
        unsafe { MessageBoxW(None, &HSTRING::from(t), w!("Vexyon Guest Tools"), MB_ICONINFORMATION) };
    }
    if ok { 0 } else { 1 }
}

pub fn agent() -> i32 {
    // An installation whose answers disc is still in (it carries a password).
    for (l, label) in discs() {
        if label == "VEXYON_SEED" {
            eject(l);
        }
    }
    crate::win_agent::run()
}

pub fn send(files: Vec<std::ffi::OsString>) -> i32 {
    crate::win_agent::send(files)
}
