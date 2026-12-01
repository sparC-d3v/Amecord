// amecord in-process hook dll. loaded by `amecord inject`.
// keep this small: everything here runs inside discord's address space.

#![allow(non_snake_case)]

use std::fs::OpenOptions;
use std::io::Write;
use std::os::raw::{c_int, c_void};
use std::time::SystemTime;

const VERSION: &str = "0.1.0";

type HINSTANCE = isize;
type DWORD = u32;
type BOOL = i32;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameW(inst: HINSTANCE, buf: *mut u16, len: DWORD) -> DWORD;
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn GetCurrentProcessId() -> DWORD;
    fn GetCurrentProcess() -> isize;
    fn VirtualProtect(addr: *mut c_void, size: usize, protect: DWORD, old: *mut DWORD) -> BOOL;
    fn FlushInstructionCache(proc_: isize, addr: *const c_void, size: DWORD) -> BOOL;
}

fn log_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    let dir = std::path::PathBuf::from(base).join("DiscordPhoenix");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn exe_path() -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(0, buf.as_mut_ptr(), buf.len() as DWORD) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

fn now_text() -> String {
    let d = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs() + 9 * 3600; // jst, good enough for a log line
    let (days, rem) = (secs / 86400, secs % 86400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // days since 1970 -> y/m/d, civil from days algorithm
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, mth, day, h, m, s)
}

fn append_log(line: &str) {
    let Some(dir) = log_dir() else { return };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("amecord_hook.log")) {
        let _ = writeln!(f, "{}", line);
    }
}

fn init() {
    // give the host a moment to finish booting before we touch anything
    std::thread::sleep(std::time::Duration::from_millis(1500));
    append_log(&format!(
        "{} pid={} exe={} hook={}",
        now_text(),
        unsafe { GetCurrentProcessId() },
        exe_path(),
        VERSION
    ));
    patch_in_memory();
}

// apply the same byte patches `amecord patch` writes to disk, but straight to
// the loaded image. started suspended -> runs before any discord code, so the
// gate never even sees the real check. on a live inject it only matters for
// checks that run later (killswitch timer, dev gates).
fn patch_in_memory() {
    let exe = exe_path();
    let path = std::path::PathBuf::from(&exe);
    let Ok(data) = std::fs::read(&path) else {
        append_log(&format!("{} exe unreadable, skipping patches", now_text()));
        return;
    };
    let Ok(site) = amecord::detect::locate(&data) else {
        // normal for non-phoenix hosts, that's fine
        append_log(&format!("{} host is not a phoenix build, no patches", now_text()));
        return;
    };
    let Some(dir) = path.parent().and_then(|p| p.parent()) else { return };
    let cfg = amecord::cfg::read(dir);
    let pe = amecord::pe::Pe::parse(&data);
    let image = unsafe { GetModuleHandleW(std::ptr::null()) } as u64;

    let mut recs = Vec::new();
    if cfg.gate {
        recs.extend(amecord::actions::gate_recs(&site, &data));
    }
    if cfg.dev {
        recs.extend(amecord::actions::dev_recs(&site, &data));
    }
    if cfg.killswitch {
        recs.extend(amecord::actions::kill_recs(&site, &data));
        recs.extend(amecord::actions::expiry_recs(&site, &data));
    }

    let mut ok = 0usize;
    for r in &recs {
        if let Some(rva) = pe.off_to_rva(r.off) {
            if write_mem(image + rva as u64, &r.new) {
                ok += 1;
            }
        }
    }
    append_log(&format!(
        "{} patched {}/{} sites (gate={} dev={} killswitch={})",
        now_text(), ok, recs.len(), cfg.gate, cfg.dev, cfg.killswitch
    ));
}

fn write_mem(addr: u64, bytes: &[u8]) -> bool {
    unsafe {
        let a = addr as *mut c_void;
        let mut old = 0u32;
        // PAGE_EXECUTE_READWRITE
        if VirtualProtect(a, bytes.len(), 0x40, &mut old) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len());
        let mut tmp = 0u32;
        VirtualProtect(a, bytes.len(), old, &mut tmp);
        FlushInstructionCache(GetCurrentProcess(), a, bytes.len() as DWORD);
        true
    }
}

#[no_mangle]
extern "system" fn DllMain(_inst: HINSTANCE, reason: DWORD, _reserved: *mut c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: DWORD = 1;
    if reason == DLL_PROCESS_ATTACH {
        std::thread::spawn(init);
    }
    1
}

// exported so the loader can verify the dll actually loaded and is ours
#[no_mangle]
pub extern "system" fn amecord_hook_version() -> c_int {
    // 0x0001_0000 = major.minor packed
    0x0001_0000
}

// referenced so GetModuleHandleW import stays used; cheap handle cache for later hooks
#[allow(dead_code)]
fn self_module() -> HINSTANCE {
    unsafe { GetModuleHandleW(wide("amecord_hook.dll").as_ptr()) }
}
