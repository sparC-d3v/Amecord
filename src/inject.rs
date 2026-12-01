// loads amecord_hook.dll into discord. works on a running process directly,
// or on a fresh one we start suspended. no restart needed for the live case.

use crate::discord;
use crate::win::*;
use std::os::raw::c_void;
use std::path::{Path, PathBuf};

fn wide_mut(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn dll_path() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dll = me.parent().unwrap().join("amecord_hook.dll");
    if !dll.exists() {
        return Err(format!("{} not found (cargo build makes it, keep it next to amecord.exe)", dll.display()));
    }
    Ok(dll)
}

/// load the dll into an existing pid, return the remote thread exit code
fn force_load(hproc: isize, dll: &Path) -> Result<u32, String> {
    let path = wide_mut(&dll.display().to_string());
    let bytes = (path.len() * 2) as usize;

    let mem = unsafe {
        VirtualAllocEx(hproc, 0, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
    };
    if mem == 0 {
        return Err("VirtualAllocEx failed".into());
    }
    let ok = unsafe {
        WriteProcessMemory(hproc, mem, path.as_ptr() as *const _, bytes, std::ptr::null_mut())
    };
    if ok == 0 {
        unsafe { VirtualFreeEx(hproc, mem, 0, MEM_RELEASE) };
        return Err("WriteProcessMemory failed".into());
    }

    let k32 = unsafe { GetModuleHandleW(wide("kernel32.dll").as_ptr()) };
    let loadlib = unsafe { GetProcAddress(k32, b"LoadLibraryW\0".as_ptr()) };
    if loadlib == 0 {
        unsafe { VirtualFreeEx(hproc, mem, 0, MEM_RELEASE) };
        return Err("LoadLibraryW not found (?!)".into());
    }

    let mut tid = 0u32;
    let thread = unsafe {
        CreateRemoteThread(hproc, std::ptr::null_mut(), 0, loadlib, mem as *mut c_void, 0, &mut tid)
    };
    if thread == 0 {
        unsafe { VirtualFreeEx(hproc, mem, 0, MEM_RELEASE) };
        return Err("CreateRemoteThread failed".into());
    }
    unsafe { WaitForSingleObject(thread, 10_000) };
    let mut code = 0u32;
    unsafe { GetExitCodeThread(thread, &mut code) };
    unsafe { CloseHandle(thread) };
    unsafe { VirtualFreeEx(hproc, mem, 0, MEM_RELEASE) };
    Ok(code)
}

pub fn inject(exe: &Path, pid: Option<u32>) -> Result<(), String> {
    let dll = dll_path()?;

    if let Some(pid) = pid.or_else(discord::find_pid) {
        let hproc = unsafe { OpenProcess(PROCESS_ALL_ACCESS, 0, pid) };
        if hproc == 0 {
            return Err(format!("cannot open pid {} (run as the same user)", pid));
        }
        let code = force_load(hproc, &dll)?;
        unsafe { CloseHandle(hproc) };
        if code == 0 {
            return Err("LoadLibraryW returned 0 (dll rejected)".into());
        }
        println!("[+] hook loaded (pid {})", pid);
        return Ok(());
    }

    // not running: start it suspended, inject, resume
    let exe_str = exe.display().to_string();
    let app = wide_mut(&exe_str);
    let mut cmd = wide_mut(&format!("\"{}\"", exe_str));
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(), cmd.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut(),
            0, CREATE_SUSPENDED, std::ptr::null_mut(), std::ptr::null(), &mut si, &mut pi,
        )
    };
    if ok == 0 {
        return Err(format!("cannot start {}", exe.display()));
    }
    let code = force_load(pi.process, &dll);
    unsafe { ResumeThread(pi.thread) };
    if let Ok(c) = code {
        if c == 0 {
            return Err("LoadLibraryW returned 0 (dll rejected)".into());
        }
    }
    unsafe { CloseHandle(pi.thread) };
    unsafe { CloseHandle(pi.process) };
    println!("[+] hook loaded, discord starting (pid {})", pi.pid);
    Ok(())
}
