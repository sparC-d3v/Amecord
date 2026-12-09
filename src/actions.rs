use crate::cfg::{self, Cfg};
use crate::detect::{
    find_from, locate, state_of, Site, St, BUILD_TAG, ORIG_ALLOWED, ORIG_CHECK, PATCH_ALLOWED,
    PATCH_CHECK,
};
use crate::discord;
use crate::logger;
use crate::sidecar::{self, Rec, SIDECAR};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Opts {
    pub no_kill: bool,
    pub no_launch: bool,
    pub no_watch: bool,
}

fn write_at(exe: &Path, off: usize, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).open(exe)?;
    f.seek(SeekFrom::Start(off as u64))?;
    f.write_all(bytes)?;
    f.flush()
}

fn write_all(exe: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = exe.with_extension("exe.tmp");
    fs::write(&tmp, data).map_err(|e| format!("write: {}", e))?;
    fs::rename(&tmp, exe).map_err(|e| format!("replace: {}", e))?;
    Ok(())
}

fn show_banner(msg: &str) {
    let _ = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me)
            .arg("widget")
            .arg("--banner")
            .arg("--msg")
            .arg(msg)
            .spawn()
    });
}

fn show_widget(msg: &str) {
    let _ = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me).arg("widget").arg("--msg").arg(msg).spawn()
    });
}

fn launch_once(exe: &Path) {
    if !discord::running() {
        discord::launch(exe);
    }
}

fn ensure_writable(exe: &Path, opts: &Opts) -> Result<(), String> {
    if !exe.exists() {
        return Err(format!("file not found: {}", exe.display()));
    }
    if !discord::locked(exe) {
        return Ok(());
    }
    if opts.no_kill {
        return Err("Discord 縺瑚ｵｷ蜍穂ｸｭ縺ｧ縺・(--no-kill)".into());
    }
    println!("closing Discord ...");
    discord::kill();
    if !discord::wait_unlock(exe, 30) {
        return Err("Discord.exe still locks the file".into());
    }
    Ok(())
}

fn dev_state(data: &[u8], off: usize) -> St {
    match data[off] {
        0x0F => St::Original,
        0xE9 => St::Patched,
        _ => St::Unknown,
    }
}

fn kill_state(data: &[u8], off: usize) -> St {
    match data[off] {
        0x74 => St::Original,
        0xEB => St::Patched,
        _ => St::Unknown,
    }
}

const EXPIRY_ORIG: [u8; 9] = [0x0F, 0xB6, 0x42, 0x11, 0x48, 0x83, 0xF8, 0x03, 0x77];
// legacy 9-byte form (no ret, broke the instruction stream - boot crasher)
const EXPIRY_PATCHED: [u8; 9] = [0xC7, 0x01, 0x00, 0x00, 0x00, 0x00, 0x48, 0x89, 0xC8];
// current form: mov dword [rcx],0 (status 0 = valid); mov rax,rcx; ret.
// 10 bytes consume the opening ja (opcode + rel8 operand) entirely, so the
// instruction boundary after the patch stays intact
const EXPIRY2_PATCHED: [u8; 10] = [0xC7, 0x01, 0x00, 0x00, 0x00, 0x00, 0x48, 0x89, 0xC8, 0xC3];

fn expiry_state(data: &[u8], off: usize) -> St {
    if data[off..off + 10] == EXPIRY2_PATCHED {
        St::Patched
    } else if data[off..off + 9] == EXPIRY_PATCHED {
        St::Patched // legacy, still revertible
    } else if data[off..off + 9] == EXPIRY_ORIG {
        St::Original
    } else {
        St::Unknown
    }
}

pub fn status(exe: &Path) -> Result<(), String> {
    let data = fs::read(exe).map_err(|e| format!("cannot read {}: {}", exe.display(), e))?;
    println!("exe   : {}", exe.display());
    if find_from(&data, BUILD_TAG, 0).is_none() {
        return Err("not a phoenix build".into());
    }
    let site = locate(&data)?;
    let (cs, as_) = state_of(&data, &site);
    let dir = data_dir(exe);
    let cfg = cfg::read(&dir);

    println!("gate        : {}", if cs == St::Patched { "on" } else { "off" });
    println!("dev         : {}", if site.dev_sites.iter().any(|(_f, off)| dev_state(&data, *off) == St::Patched) { "on" } else { "off" });
    match (&site.kill_fn, site.kill_site_off) {
        (Some(_), Some(off)) => println!("killswitch  : {}", if kill_state(&data, off) == St::Patched { "on" } else { "off" }),
        _ => println!("killswitch  : n/a"),
    }
    println!("premium     : {}", if crate::prefs::get(&dir, "libdiscord.premium_type_override").is_some() { "on" } else { "off" });
    println!("messagelogger: {}", if logger::running() { "on" } else { "off" });
    let fr = crate::font::count_embed_renamed(&data);
    println!("font        : {}", if fr > 0 { "on" } else { "off" });
    println!("\ncfg         : gate={} dev={} killswitch={} premium={} messagelogger={}", cfg.gate, cfg.dev, cfg.killswitch, cfg.premium, cfg.messagelogger);
    Ok(())
}

pub fn gate_recs(site: &Site, data: &[u8]) -> Vec<Rec> {
    let (cs, as_) = state_of(data, site);
    let mut recs = Vec::new();
    if cs == St::Original {
        recs.push(Rec {
            name: "variant-check".into(),
            off: site.check_off,
            rva: site.check_fn.0,
            orig: data[site.check_off..site.check_off + 6].to_vec(),
            new: PATCH_CHECK.to_vec(),
        });
    }
    if as_ == St::Original {
        recs.push(Rec {
            name: "allowed-wrapper".into(),
            off: site.allowed_off,
            rva: site.allowed_fn.0,
            orig: data[site.allowed_off..site.allowed_off + 3].to_vec(),
            new: PATCH_ALLOWED.to_vec(),
        });
    }
    recs
}

fn gate_revert(site: &Site, data: &mut Vec<u8>, recs: &Option<Vec<Rec>>) -> bool {
    let (cs, as_) = state_of(data, site);
    if cs == St::Original && as_ == St::Original {
        return false;
    }
    let find_orig = |name: &str| -> Option<Vec<u8>> {
        let rs = recs.as_ref()?;
        let r = rs.iter().find(|r| r.name == name)?;
        if data[r.off..r.off + r.orig.len()] == r.orig[..] {
            Some(r.orig.clone())
        } else {
            None
        }
    };
    let orig_check = find_orig("variant-check");
    let orig_allowed = find_orig("allowed-wrapper");

    if cs == St::Patched {
        let orig = orig_check.unwrap_or_else(|| ORIG_CHECK.to_vec());
        data[site.check_off..site.check_off + orig.len()].copy_from_slice(&orig);
    }
    if as_ == St::Patched {
        let orig = orig_allowed.unwrap_or_else(|| ORIG_ALLOWED.to_vec());
        data[site.allowed_off..site.allowed_off + orig.len()].copy_from_slice(&orig);
    }
    true
}

pub fn dev_recs(site: &Site, data: &[u8]) -> Vec<Rec> {
    let mut recs = Vec::new();
    for (f, off) in &site.dev_sites {
        if dev_state(data, *off) == St::Original {
            let rel = i32::from_le_bytes(data[off + 2..off + 6].try_into().unwrap());
            let mut new = Vec::with_capacity(6);
            new.push(0xE9);
            new.extend_from_slice(&(rel.wrapping_add(1)).to_le_bytes());
            new.push(0x90);
            recs.push(Rec {
                name: "dev-unlock".into(),
                off: *off,
                rva: f.0,
                orig: data[*off..*off + 6].to_vec(),
                new,
            });
        }
    }
    recs
}

fn dev_revert(site: &Site, data: &mut Vec<u8>) -> bool {
    let mut changed = false;
    for (_f, off) in &site.dev_sites {
        if dev_state(data, *off) == St::Patched {
            // ggsans1 style recovery: jmp rel32 -> jne rel32 (rel - 1)
            let rel_jmp = i32::from_le_bytes(data[off + 1..off + 5].try_into().unwrap());
            let mut orig = vec![0x0F, 0x85];
            orig.extend_from_slice(&(rel_jmp.wrapping_sub(1)).to_le_bytes());
            data[*off..*off + 6].copy_from_slice(&orig);
            changed = true;
        }
    }
    changed
}

pub fn kill_recs(site: &Site, data: &[u8]) -> Vec<Rec> {
    let mut recs = Vec::new();
    if let (Some(f), Some(off)) = (&site.kill_fn, site.kill_site_off) {
        if kill_state(data, off) == St::Original {
            recs.push(Rec {
                name: "killswitch".into(),
                off,
                rva: f.0,
                orig: vec![0x74],
                new: vec![0xEB],
            });
        }
    }
    recs
}

fn kill_revert(site: &Site, data: &mut Vec<u8>) -> bool {
    let Some(off) = site.kill_site_off else { return false };
    if kill_state(data, off) == St::Patched {
        data[off] = 0x74;
        return true;
    }
    false
}

pub fn expiry_recs(site: &Site, data: &[u8]) -> Vec<Rec> {
    let mut recs = Vec::new();
    if let (Some(f), Some(off)) = (&site.expiry_fn, site.expiry_site_off) {
        if expiry_state(data, off) == St::Original {
            recs.push(Rec {
                name: "build-expiry".into(),
                off,
                rva: f.0,
                orig: data[off..off + 10].to_vec(),
                new: EXPIRY2_PATCHED.to_vec(),
            });
        }
    }
    recs
}

fn expiry_revert(site: &Site, data: &mut Vec<u8>, recs: &[Rec]) -> bool {
    let Some(off) = site.expiry_site_off else { return false };
    match expiry_state(data, off) {
        St::Patched => {
            // current 10-byte form overwrote the ja operand: only the sidecar
            // knows the original byte
            if let Some(r) = recs.iter().find(|r| r.off == off && r.orig.len() == 10) {
                data[off..off + 10].copy_from_slice(&r.orig);
                return true;
            }
            false
        }
        _ => {
            // legacy 9-byte form left the operand untouched
            if data[off..off + 9] == EXPIRY_PATCHED {
                data[off..off + 9].copy_from_slice(&EXPIRY_ORIG);
                return true;
            }
            false
        }
    }
}

pub fn toggle(exe: &Path, opts: &Opts, feature: &str, on: bool) -> Result<(), String> {
    // only the byte-patch features need the exe; prefs/watcher ones must not
    // touch discord while it runs
    if matches!(feature, "gate" | "dev" | "killswitch") {
        ensure_writable(exe, opts)?;
    }
    let dir = data_dir(exe);
    let mut c = cfg::read(&dir);

    let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let site = locate(&data)?;
    let mut data = data;
    let mut changed = false;

    match feature {
        "gate" => {
            c.gate = on;
            if on {
                for r in gate_recs(&site, &data) {
                    data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
                    changed = true;
                }
            } else {
                let recs = sidecar::read(exe);
                changed |= gate_revert(&site, &mut data, &recs);
            }
        }
        "dev" => {
            c.dev = on;
            if on {
                for r in dev_recs(&site, &data) {
                    data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
                    changed = true;
                }
            } else {
                changed |= dev_revert(&site, &mut data);
            }
        }
        "killswitch" => {
            c.killswitch = on;
            if on {
                // router je->jmp + the expiry status entry patch (10-byte form,
                // status=0 and return - the old 9-byte one broke the stream)
                for r in kill_recs(&site, &data) {
                    data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
                    changed = true;
                }
                for r in expiry_recs(&site, &data) {
                    data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
                    changed = true;
                }
            } else {
                changed |= kill_revert(&site, &mut data);
                let recs = sidecar::read(exe);
                changed |= expiry_revert(&site, &mut data, recs.as_deref().unwrap_or(&[]));
            }
        }
        "premium" => {
            c.premium = on;
            if on {
                // plain json string: the nested-quote form gets dropped by
                // the client's own prefs rewrite (type mismatch)
                crate::prefs::set(&dir, "libdiscord.premium_type_override", "tier_2")?;
            } else {
                crate::prefs::remove(&dir, "libdiscord.premium_type_override")?;
            }
        }
        "messagelogger" => {
            c.messagelogger = on;
            if on && !opts.no_watch {
                logger::spawn_watcher(exe)?;
            } else if !on {
                logger::stop_watcher();
            }
        }
        _ => return Err("unknown feature".into()),
    }

    if changed {
        write_all(exe, &data)?;
    }
    cfg::write(&dir, &c)?;
    println!("[ok] {} = {}", feature, on);

    if !opts.no_launch && !discord::running() && changed {
        launch_once(exe);
        println!("[ok] discord started");
    }
    Ok(())
}

/// push the embedded commit_time to the year 2286 so the 14-day build expiry
/// never fires (10 ascii digits max - the closest thing to a -1)
pub fn refresh_expiry(exe: &Path, opts: &Opts) -> Result<bool, String> {
    ensure_writable(exe, opts)?;
    let mut data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let Some(off) = crate::detect::find_commit_time(&data) else {
        return Err("commit_time not found in this build (expiry logic changed?)".into());
    };
    data[off..off + 10].copy_from_slice(b"9999999999");
    write_all(exe, &data)?;
    Ok(true)
}

pub fn patch(exe: &Path, opts: &Opts) -> Result<(), String> {
    ensure_writable(exe, opts)?;
    let dir = data_dir(exe);
    let c = cfg::read(&dir);

    let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let site = locate(&data)?;
    let mut data = data;
    let mut changed = false;

    if c.gate {
        for r in gate_recs(&site, &data) {
            data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
            changed = true;
        }
    }
    if c.dev {
        for r in dev_recs(&site, &data) {
            data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
            changed = true;
        }
    }
    if c.killswitch {
        for r in kill_recs(&site, &data) {
            data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
            changed = true;
        }
        for r in expiry_recs(&site, &data) {
            data[r.off..r.off + r.new.len()].copy_from_slice(&r.new);
            changed = true;
        }
    }
    // push the build expiry to 2286 while we're in here
    if let Some(off) = crate::detect::find_commit_time(&data) {
        data[off..off + 10].copy_from_slice(b"9999999999");
        changed = true;
    }
    write_all(exe, &data)?;

    if crate::prefs::prefs_file(&dir).exists() {
        if c.premium {
            let _ = crate::prefs::set(&dir, "libdiscord.premium_type_override", "tier_2");
        }
        let _ = crate::prefs::set(&dir, "libdiscord.developer_options", "true");
    }
    if c.messagelogger && !opts.no_watch {
        logger::spawn_watcher(exe)?;
    }

    println!("[ok] amecord applied");
    if !opts.no_launch {
        launch_once(exe);
        show_banner("Amecord Loaded ^^");
    }
    Ok(())
}

pub fn unpatch(exe: &Path, opts: &Opts) -> Result<(), String> {
    ensure_writable(exe, opts)?;
    let dir = data_dir(exe);

    let mut data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let site = locate(&data)?;
    let recs = sidecar::read(exe);

    if gate_revert(&site, &mut data, &recs) {
        println!("[+] gate reverted");
    }
    if dev_revert(&site, &mut data) {
        println!("[+] dev reverted");
    }
    if kill_revert(&site, &mut data) {
        println!("[+] killswitch reverted");
    }
    if expiry_revert(&site, &mut data, recs.as_deref().unwrap_or(&[])) {
        println!("[+] build-expiry reverted");
    }
    if crate::font::count_embed_renamed(&data) > 0 {
        let n = crate::font::restore_embedded(&mut data);
        println!("[+] font restored ({} sites)", n);
        if let Some(p) = crate::font::registered_font_path() {
            crate::font::unregister_font(Some(&p));
            let _ = fs::remove_file(&p);
        }
    }
    write_all(exe, &data)?;

    let _ = crate::prefs::remove(&dir, "libdiscord.premium_type_override");
    let _ = crate::prefs::remove(&dir, "libdiscord.developer_options");
    logger::stop_watcher();
    let _ = fs::remove_file(sidecar::sidecar_path(exe));
    let _ = fs::remove_file(sidecar::legacy_path(exe));
    println!("[ok] amecord fully removed");

    if !opts.no_launch {
        launch_once(exe);
        println!("[ok] discord started");
    }
    Ok(())
}

fn data_dir(exe: &Path) -> PathBuf {
    exe.parent().unwrap().parent().unwrap().to_path_buf()
}

pub fn font_cmd(exe: &Path, opts: &Opts, arg: Option<&str>) -> Result<(), String> {
    match arg {
        None | Some("list") => {
            println!("installed fonts:");
            for f in crate::font::list_system_fonts() {
                println!("  {}", f);
            }
            println!("\nusage: amecord font \"<family>\"");
            println!("       amecord font reset");
            return Ok(());
        }
        Some("reset") => {
            ensure_writable(exe, opts)?;
            let mut data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
            let n = crate::font::restore_embedded(&mut data);
            if n > 0 {
                write_all(exe, &data)?;
                println!("[+] embedded font names restored ({} sites)", n);
            } else {
                println!("[i] already original");
            }
            if let Some(p) = crate::font::registered_font_path() {
                crate::font::unregister_font(Some(&p));
                let _ = fs::remove_file(&p);
                println!("[+] user font unregistered");
            }
            if !opts.no_launch {
                launch_once(exe);
                println!("[ok] discord started");
                show_banner("Amecord Loaded ^^ (font reset)");
            }
            return Ok(());
        }
        Some(family) => {
            ensure_writable(exe, opts)?;
            let files = crate::font::find_font_files(family);
            if files.is_empty() {
                return Err(format!("font \"{}\" not found in the registry", family));
            }
            let fdir = crate::font::fonts_dir();
            let mut out_paths = Vec::new();
            for f in &files {
                let out = fdir.join(format!(
                    "{} - {}",
                    family,
                    f.file_name().unwrap_or_default().to_string_lossy()
                ));
                crate::font::rename_font_file(f, &out, crate::font::GG_SANS)?;
                out_paths.push(out);
            }
            println!("[+] renamed {} font file(s) to family \"{}\"", out_paths.len(), crate::font::GG_SANS);

            let mut data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
            let n = crate::font::patch_embedded(&mut data);
            write_all(exe, &data)?;
            println!("[+] embedded \"gg sans\" renamed at {} site(s)", n);

            let mut registered = false;
            for p in &out_paths {
                match crate::font::register_font(p) {
                    Ok(()) => registered = true,
                    Err(e) => println!("[!] register {}: {}", p.display(), e),
                }
            }
            if !registered {
                return Err("font registration failed".into());
            }
            println!("[+] font \"{}\" registered as \"{}\"", family, crate::font::GG_SANS);

            if !opts.no_launch {
                launch_once(exe);
                println!("[ok] discord restarted");
                show_banner(&format!("Amecord Loaded ^^ (font: {})", family));
            }
            Ok(())
        }
    }
}

pub fn start(exe: &Path) -> Result<(), String> {
    if discord::running() {
        println!("discord is already running");
        return Ok(());
    }
    discord::launch(exe);
    println!("[ok] discord started");
    show_banner("Amecord Loaded ^^");
    Ok(())
}

pub fn prefs_restore(exe: &Path, opts: &Opts) -> Result<(), String> {
    ensure_writable(exe, opts)?;
    let dir = data_dir(exe);
    let recovered = dir.join("device_prefs.json.recovered");
    if !recovered.exists() {
        return Err(format!("{} not found", recovered.display()));
    }
    fs::copy(&recovered, crate::prefs::prefs_file(&dir)).map_err(|e| format!("copy: {}", e))?;
    println!("[ok] device_prefs.json restored from .recovered");
    if !opts.no_launch {
        launch_once(exe);
        println!("[ok] discord started");
        show_banner("Amecord Loaded ^^");
    }
    Ok(())
}
