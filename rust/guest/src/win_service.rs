//! The one privileged thing in Windows: the port with the host may only be
//! opened by SYSTEM, so this service opens it and gives the open handle to
//! the agent of whoever sits at the screen. It never sees what goes through.

use crate::win::log;
use std::sync::OnceLock;
use windows::core::{w, Free, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::Services::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE};

type R<T> = windows::core::Result<T>;
pub const NAME: PCWSTR = w!("VexyonGuest");
const PIPE: PCWSTR = w!("\\\\.\\pipe\\vexyon-guest");
const PORT: PCWSTR = w!("\\\\.\\Global\\org.vexyon.guest.0");

static STATUS: OnceLock<isize> = OnceLock::new();

fn tell(state: SERVICE_STATUS_CURRENT_STATE) {
    if let Some(&h) = STATUS.get() {
        let s = SERVICE_STATUS { dwServiceType: SERVICE_WIN32_OWN_PROCESS, dwCurrentState: state, dwControlsAccepted: SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN, ..Default::default() };
        let _ = unsafe { SetServiceStatus(SERVICE_STATUS_HANDLE(h as _), &s) };
    }
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    if code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN {
        tell(SERVICE_STOPPED);
        std::process::exit(0); // it holds nothing: the handles are the agents'
    }
    0
}

/// A handle to the port that belongs to the program at the other end.
fn give(pipe: HANDLE) -> R<u64> {
    unsafe {
        let (mut pid, mut session) = (0, 0);
        GetNamedPipeClientProcessId(pipe, &mut pid)?;
        ProcessIdToSessionId(pid, &mut session)?;
        if session != WTSGetActiveConsoleSessionId() {
            return Err(ERROR_ACCESS_DENIED.to_hresult().into());
        }
        let mut client = OpenProcess(PROCESS_DUP_HANDLE, false, pid)?;
        let port = CreateFileW(PORT, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None);
        let r = port.and_then(|port| {
            let mut theirs = HANDLE::default();
            DuplicateHandle(GetCurrentProcess(), port, client, &mut theirs, 0, false, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE)?;
            Ok(theirs.0 as u64)
        });
        client.free();
        r
    }
}

fn serve() -> R<()> {
    unsafe {
        // SYSTEM, and whoever is logged on at this machine
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;GA;;;SY)(A;;GRGW;;;IU)"), SDDL_REVISION_1, &mut sd, None)?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let pipe = CreateNamedPipeW(PIPE, PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 64, 64, 0, Some(&sa));
        if pipe.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        loop {
            // "already connected" is what a quick client gives
            if let Err(e) = ConnectNamedPipe(pipe, None) {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    let _ = DisconnectNamedPipe(pipe);
                    continue;
                }
            }
            // the handle, or 0 and the reason
            let (h, why) = match give(pipe) { Ok(h) => (h, 0), Err(e) => (0, e.code().0) };
            let mut m = h.to_le_bytes().to_vec();
            m.extend(why.to_le_bytes());
            let mut n = 0;
            let _ = WriteFile(pipe, Some(&m), Some(&mut n), None);
            let _ = FlushFileBuffers(pipe);
            let _ = DisconnectNamedPipe(pipe);
        }
    }
}

unsafe extern "system" fn service(_: u32, _: *mut PWSTR) {
    let Ok(h) = (unsafe { RegisterServiceCtrlHandlerExW(NAME, Some(control), None) }) else { return };
    let _ = STATUS.set(h.0 as isize);
    tell(SERVICE_RUNNING);
    std::thread::spawn(shared_folders);
    if let Err(e) = serve() {
        log(&format!("service: {e}"));
    }
    tell(SERVICE_STOPPED);
}

/// The first time a VM has a shared folder, Windows sets its driver up when the
/// service that shows it (VirtioFsSvc) has already given up: it is started
/// here. Without shared folders there is no such driver, and this ends.
fn shared_folders() {
    for _ in 0..40 {
        if sc(&["query", "VirtioFsDrv"]).is_some_and(|o| o.contains("RUNNING")) {
            if sc(&["query", "VirtioFsSvc"]).is_some_and(|o| o.contains("STOPPED")) {
                sc(&["start", "VirtioFsSvc"]);
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

fn sc(args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new("sc.exe").args(args).creation_flags(0x0800_0000).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn run() -> i32 {
    let mut name: Vec<u16> = "VexyonGuest\0".encode_utf16().collect();
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(service) }, SERVICE_TABLE_ENTRYW::default()];
    match unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } { Ok(()) => 0, Err(_) => 1 }
}

/// The agent's side: an open port, or why not.
pub fn ask() -> R<HANDLE> {
    unsafe {
        let _ = WaitNamedPipeW(PIPE, 5000);
        let mut p = CreateFileW(PIPE, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)?;
        let (mut m, mut n) = ([0u8; 12], 0);
        let r = ReadFile(p, Some(&mut m), Some(&mut n), None);
        p.free();
        r?;
        let h = u64::from_le_bytes(m[..8].try_into().unwrap());
        if n < 12 || h == 0 {
            return Err(windows::core::HRESULT(i32::from_le_bytes(m[8..].try_into().unwrap())).into());
        }
        Ok(HANDLE(h as _))
    }
}
