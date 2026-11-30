// status / patch / unpatch / dev

use crate::detect::{
    find_from, locate, state_of, Site, St, BUILD_TAG, ORIG_ALLOWED, ORIG_CHECK, PATCH_ALLOWED,
    PATCH_CHECK,
};
use crate::discord;
use crate::sidecar::{self, Rec, SIDECAR};
use crate::logger;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Opts {
    pub no_kill: bool,   // don't close discord even if it locks the exe
    pub no_launch: bool, // don't start discord afterwards
}

fn write_at(exe: &Path, off: usize, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new().write(true).open(exe)?;
    f.seek(SeekFrom::Start(off as u64))?;
    f.write_all(bytes)?;
    f.flush()
}

fn show_widget(msg: &str) {
    let ok = std::env::current_exe()
        .ok()
        .and_then(|me| std::process::Command::new(me).arg("widget").arg("--msg").arg(msg).spawn().ok())
        .is_some();
    if !ok {
        discord::toast("Amecord", msg);
    }
}

fn show_banner(msg: &str) {
    // draw it inside discord itself; falls back to the screen banner if the
    // app window never shows up
    let _ = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me)
            .arg("widget")
            .arg("--in-app")
            .arg("--msg")
            .arg(msg)
            .spawn()
    });
}

fn data_dir(exe: &Path) -> PathBuf {
    exe.parent().unwrap().to_path_buf()
}

/// discord は多重起動できないので、既に動いてたら起動しない
fn launch_once(exe: &Path) {
    if !discord::running() {
        discord::launch(exe);
    }
}

/// close discord when it locks the exe (this is the normal patch flow; the
/// user asked for patch -> restart). --no-kill opts out.
fn ensure_writable(exe: &Path, opts: &Opts) -> Result<(), String> {
    if !discord::locked(exe) {
        return Ok(());
    }
    if opts.no_kill {
        return Err("Discord が起動中です (--no-kill)".into());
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
        0x0F => St::Original,  // jne rel32
        0xE9 => St::Patched,   // jmp rel32
        _ => St::Unknown,
    }
}

fn kill_state(data: &[u8], off: usize) -> St {
    match data[off] {
        0x74 => St::Original, // je rel8
        0xEB => St::Patched,  // jmp rel8
        _ => St::Unknown,
    }
}

// the build-expiry status fn returns {valid=0, warn=2, expired=1/3}; our patch
// makes it always return valid. original first bytes are a stable opcode prefix.
const EXPIRY_ORIG: [u8; 9] = [0x0F, 0xB6, 0x42, 0x11, 0x48, 0x83, 0xF8, 0x03, 0x77];
const EXPIRY_PATCHED: [u8; 9] = [
    0xC7, 0x01, 0x00, 0x00, 0x00, 0x00, // mov dword ptr [rcx], 0
    0x48, 0x89, 0xC8,                    // mov rax, rcx
];

fn expiry_state(data: &[u8], off: usize) -> St {
    if data[off..off + 9] == EXPIRY_ORIG {
        St::Original
    } else if data[off..off + 9] == EXPIRY_PATCHED {
        St::Patched
    } else {
        St::Unknown
    }
}

pub fn status(exe: &Path) -> Result<(), String> {
    let data = fs::read(exe).map_err(|e| format!("cannot read {}: {}", exe.display(), e))?;
    println!("exe   : {}", exe.display());
    println!("size  : {} bytes", data.len());
    if find_from(&data, BUILD_TAG, 0).is_none() {
        return Err("release/phoenix_desktop tag missing - not the phoenix client".into());
    }
    let site = locate(&data)?;
    let (cs, as_) = state_of(&data, &site);
    println!("build : release/phoenix_desktop");
    println!("rules : file 0x{:X}", site.rule0_off);
    println!(
        "gate  : variant-check @ rva 0x{:X} [{:?}], allowed @ rva 0x{:X} [{:?}]",
        site.check_fn.0, cs, site.allowed_fn.0, as_
    );
    match site.dev_sites.len() {
        0 => println!("dev   : not found in this build (skipped)"),
        _ => {
            let states: Vec<String> = site
                .dev_sites
                .iter()
                .map(|(f, off)| format!("0x{:X}[{:?}]", f.0, dev_state(&data, *off)))
                .collect();
            println!("dev   : {} is_developer check(s) {}", site.dev_sites.len(), states.join(", "));
        }
    }
    match (&site.kill_fn, site.kill_site_off) {
        (Some(f), Some(off)) => println!(
            "kill  : build expiry router @ rva 0x{:X} [{:?}]",
            f.0,
            kill_state(&data, off)
        ),
        _ => println!("kill  : router not found in this build"),
    }
    match (&site.expiry_fn, site.expiry_site_off) {
        (Some(f), Some(off)) => println!(
            "expir : status fn @ rva 0x{:X} [{:?}]",
            f.0,
            expiry_state(&data, off)
        ),
        _ => println!("expir : not found in this build"),
    }
    let font_renamed = crate::font::count_embed_renamed(&data);
    if font_renamed > 0 {
        println!("font  : patched ({} renamed site(s))", font_renamed);
    } else {
        println!("font  : vanilla (gg sans embedded)");
    }
    let has_own = sidecar::sidecar_path(exe).exists();
    let has_legacy = sidecar::legacy_path(exe).exists();
    if has_own || has_legacy {
        println!(
            "backup: {}{}",
            SIDECAR,
            if has_legacy && !has_own { " (legacy json)" } else { "" }
        );
    }
    if cs == St::Patched && as_ == St::Patched {
        println!("\ngate is OFF (patched)");
    } else if cs == St::Original && as_ == St::Original {
        println!("\ngate is ON (not patched)");
    } else {
        println!("\nstate is mixed - unpatch first");
    }
    Ok(())
}

pub fn patch(exe: &Path, opts: &Opts) -> Result<(), String> {
    ensure_writable(exe, opts)?;

    let data = fs::read(exe).map_err(|e| format!("cannot read {}: {}", exe.display(), e))?;
    let site = locate(&data)?;
    let (cs, _as_) = state_of(&data, &site);
    if cs != St::Original && cs != St::Patched {
        return Err(format!("unexpected gate bytes: check={:?}", cs));
    }

    let mut recs: Vec<Rec> = Vec::new();
    if cs == St::Original {
        recs.push(Rec {
            name: "variant-check".into(),
            off: site.check_off,
            rva: site.check_fn.0,
            orig: data[site.check_off..site.check_off + 6].to_vec(),
            new: PATCH_CHECK.to_vec(),
        });
        recs.push(Rec {
            name: "allowed-wrapper".into(),
            off: site.allowed_off,
            rva: site.allowed_fn.0,
            orig: data[site.allowed_off..site.allowed_off + 3].to_vec(),
            new: PATCH_ALLOWED.to_vec(),
        });
    }

    // dev unlock: turn every is_developer jne rel32 into an unconditional jmp.
    // jne is 6 bytes (0F 85 rel32); jmp rel32 is 5 (E9 rel32) so we emit
    // E9 (rel+1) + a padding nop.
    let mut dev_skipped = 0;
    for (f, off) in &site.dev_sites {
        match dev_state(&data, *off) {
            St::Original => {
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
            St::Patched => {}
            St::Unknown => dev_skipped += 1,
        }
    }

    // killswitch: flip the build-expiry je so the expired build can never
    // route to the gate screen
    if let (Some(f), Some(off)) = (&site.kill_fn, site.kill_site_off) {
        match kill_state(&data, off) {
            St::Original => {
                recs.push(Rec {
                    name: "killswitch".into(),
                    off,
                    rva: f.0,
                    orig: vec![0x74],
                    new: vec![0xEB],
                });
            }
            St::Patched => {}
            St::Unknown => println!("[!] killswitch: unexpected byte, skipped"),
        }
    }

    let byte_changes = !recs.is_empty();
    for r in &recs {
        write_at(exe, r.off, &r.new).map_err(|e| format!("write failed: {}", e))?;
        println!(
            "[+] {:16} file 0x{:X} (rva 0x{:X}): {} -> {}",
            r.name,
            r.off,
            r.rva,
            sidecar::hex(&r.orig),
            sidecar::hex(&r.new)
        );
    }
    if dev_skipped > 0 {
        println!("[!] dev-unlock: {} site(s) had unexpected bytes, skipped", dev_skipped);
    }
    if byte_changes {
        sidecar::write(exe, &recs).map_err(|e| format!("sidecar: {}", e))?;
    }

    // build-expiry functional disable: the status fn always returns valid
    if let (Some(f), Some(off)) = (&site.expiry_fn, site.expiry_site_off) {
        match expiry_state(&data, off) {
            St::Original => {
                write_at(exe, off, &EXPIRY_PATCHED).map_err(|e| format!("write failed: {}", e))?;
                println!("[+] build-expiry disabled ({} bytes @ rva 0x{:X})", EXPIRY_PATCHED.len(), f.0);
            }
            St::Patched => {}
            St::Unknown => println!("[!] build-expiry: unexpected bytes, skipped"),
        }
    }

    if byte_changes {
        println!("[ok] patched");
    } else {
        println!("[ok] already patched (prefs refreshed)");
    }

    // prefs: amecord applies these too, idempotent. only when this looks like
    // a real install dir (has device_prefs.json)
    let dir = data_dir(exe);
    if crate::prefs::prefs_file(&dir).exists() {
        match crate::prefs::set(&dir, DEV_KEY, "true") {
            Ok(()) => println!("[+] {} = true", DEV_KEY),
            Err(e) => println!("[!] prefs: {}", e),
        }
        match crate::prefs::set(&dir, PREMIUM_KEY, "\"tier_2\"") {
            Ok(()) => println!("[+] {} = tier_2", PREMIUM_KEY),
            Err(e) => println!("[!] prefs: {}", e),
        }
    }

    if !opts.no_launch {
        launch_once(exe);
        println!("[ok] discord started");
        show_banner("Amecord Loaded ^^");
        show_widget("Amecord patched ^^");
        // messagelogger is part of the amecord patch
        let _ = logger::spawn_watcher(exe);
    }
    Ok(())
}

/// restore the original bytes. works without a sidecar: every patch only
/// overwrites bytes whose original values are known constants, and the sites
/// are re-found by signature each run.
fn restore_list(recs: Option<Vec<Rec>>, site: &Site, data: &[u8]) -> Vec<(String, usize, Vec<u8>)> {
    let mut out = Vec::new();

    let pick = |name: &str| -> Option<Vec<u8>> {
        recs.as_ref().and_then(|rs| {
            rs.iter()
                .find(|r| r.name == name && data[r.off..r.off + r.orig.len()] == r.orig[..])
                .map(|r| r.orig.clone())
        })
    };

    out.push((
        "variant-check".into(),
        site.check_off,
        pick("variant-check").unwrap_or_else(|| ORIG_CHECK.to_vec()),
    ));
    out.push((
        "allowed-wrapper".into(),
        site.allowed_off,
        pick("allowed-wrapper").unwrap_or_else(|| ORIG_ALLOWED.to_vec()),
    ));
    for (_f, off) in &site.dev_sites {
        if data[*off] == 0xE9 && off + 6 <= data.len() {
            // recover the original jne rel32 from our jmp: rel_jmp = rel_jne + 1
            let rel_jmp = i32::from_le_bytes(data[off + 1..off + 5].try_into().unwrap());
            let mut orig = vec![0x0F, 0x85];
            orig.extend_from_slice(&(rel_jmp.wrapping_sub(1)).to_le_bytes());
            out.push(("dev-unlock".into(), *off, orig));
        }
    }
    out
}

pub fn unpatch(exe: &Path, opts: &Opts) -> Result<(), String> {
    ensure_writable(exe, opts)?;

    let mut data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let site = locate(&data)?;
    let (cs, as_) = state_of(&data, &site);

    let font_vanilla = crate::font::count_embed_renamed(&data) == 0;
    let gate_vanilla = cs == St::Original && as_ == St::Original;
    let dev_vanilla = site
        .dev_sites
        .iter()
        .all(|(_f, off)| dev_state(&data, *off) != St::Patched);
    let kill_vanilla = site
        .kill_site_off
        .map(|off| kill_state(&data, off) != St::Patched)
        .unwrap_or(true);
    let expiry_vanilla = site
        .expiry_site_off
        .map(|off| expiry_state(&data, off) != St::Patched)
        .unwrap_or(true);

    if gate_vanilla && dev_vanilla && font_vanilla && kill_vanilla && expiry_vanilla {
        println!("exe already vanilla");
        let _ = fs::remove_file(sidecar::sidecar_path(exe));
        let _ = fs::remove_file(sidecar::legacy_path(exe));
        return Ok(());
    }
    if cs == St::Unknown || as_ == St::Unknown {
        return Err(format!("unexpected bytes: check={:?} allowed={:?}", cs, as_));
    }

    // every restore goes into the in-memory buffer first, then ONE write
    if !font_vanilla {
        let n = crate::font::restore_embedded(&mut data);
        println!("[+] embedded font names restored ({} sites)", n);
    }
    if !gate_vanilla {
        let recs = sidecar::read(exe);
        for (name, off, orig) in restore_list(recs, &site, &data) {
            data[off..off + orig.len()].copy_from_slice(&orig);
            println!("[+] {} restored", name);
        }
    }
    if let Some(off) = site.kill_site_off {
        if data[off] == 0xEB {
            data[off] = 0x74;
            println!("[+] killswitch restored");
        }
    }
    if let Some(off) = site.expiry_site_off {
        if expiry_state(&data, off) == St::Patched {
            data[off..off + 9].copy_from_slice(&EXPIRY_ORIG);
            println!("[+] build-expiry restored");
        }
    }
    write_bytes(exe, &data)?;

    if !font_vanilla {
        if let Some(p) = crate::font::registered_font_path() {
            crate::font::unregister_font(Some(&p));
            let _ = fs::remove_file(&p);
            println!("[+] user font unregistered");
        }
    }
    let _ = fs::remove_file(sidecar::sidecar_path(exe));
    let _ = fs::remove_file(sidecar::legacy_path(exe));

    // prefs: remove everything amecord applied
    let dir = data_dir(exe);
    if crate::prefs::prefs_file(&dir).exists() {
        match crate::prefs::remove(&dir, PREMIUM_KEY) {
            Ok(()) => println!("[+] {} removed", PREMIUM_KEY),
            Err(e) => println!("[!] prefs: {}", e),
        }
        match crate::prefs::remove(&dir, DEV_KEY) {
            Ok(()) => println!("[+] {} removed", DEV_KEY),
            Err(e) => println!("[!] prefs: {}", e),
        }
    }
    println!("[ok] amecord fully removed");

    if !opts.no_launch {
        launch_once(exe);
        println!("[ok] discord started");
        show_widget("Amecord unpatched");
    }
    Ok(())
}

// ---- dev panel pref (kept for reference) -------------------------------
// flipping libdiscord.developer_options alone did not reveal the panel on
// this build; the real gate is the is_developer check patched in `patch`.

const DEV_KEY: &str = "libdiscord.developer_options";

pub fn dev(exe: &Path, opts: &Opts, arg: Option<&str>) -> Result<(), String> {
    let dir = data_dir(exe);
    let cur = crate::prefs::get(&dir, DEV_KEY).unwrap_or_else(|| "(unset)".into());
    match arg {
        None => println!("{} = {}", DEV_KEY, cur),
        Some(v) if v != "on" && v != "off" => return Err("usage: amecord dev [on|off]".into()),
        Some(v) => {
            ensure_writable(exe, opts)?;
            crate::prefs::set(&dir, DEV_KEY, if v == "on" { "true" } else { "false" })
                .map_err(|e| format!("prefs: {}", e))?;
            println!("[+] {} = {}", DEV_KEY, v);
            if !opts.no_launch {
                launch_once(exe);
                println!("[ok] discord started");
            }
        }
    }
    Ok(())
}

// ---- client-side nitro unlock (themes etc) -----------------------------
// the appearance settings gate custom themes behind nitro. the client has a
// built-in local override (the same one the hidden developer panel uses):
// libdiscord.premium_type_override = tier_2 (Nitro Standard). writing that
// pref unlocks every client-side nitro feature without touching the exe.
// server side perks stay server side, of course.

const PREMIUM_KEY: &str = "libdiscord.premium_type_override";

pub fn premium(exe: &Path, opts: &Opts, arg: Option<&str>) -> Result<(), String> {
    let dir = data_dir(exe);
    let cur = crate::prefs::get(&dir, PREMIUM_KEY).unwrap_or_else(|| "(unset)".into());
    match arg {
        None => {
            println!("{} = {}", PREMIUM_KEY, cur);
            return Ok(());
        }
        Some(v) if v != "on" && v != "off" => {
            return Err("usage: amecord premium [on|off]".into());
        }
        _ => {}
    }
    let want = arg == Some("on");

    ensure_writable(exe, opts)?;
    if want {
        crate::prefs::set(&dir, PREMIUM_KEY, "\"tier_2\"").map_err(|e| format!("prefs: {}", e))?;
        println!("[+] {} = tier_2 (Nitro Standard, local)", PREMIUM_KEY);
    } else {
        crate::prefs::remove(&dir, PREMIUM_KEY).map_err(|e| format!("prefs: {}", e))?;
        println!("[+] {} removed", PREMIUM_KEY);
    }

    if !opts.no_launch {
        launch_once(exe);
        println!("[ok] discord started");
        show_banner(if want {
            "Amecord Loaded ^^ (nitro: local)"
        } else {
            "Amecord Loaded ^^ (nitro: off)"
        });
    }
    Ok(())
}

/// start discord with the loaded banner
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

// ---- fontchanger --------------------------------------------------------
// discord renders ui text in the embedded "gg sans" font. we rename that
// embedded family inside the exe and register the user's chosen font under
// the "gg sans" name, so every request resolves to the user's font.

pub fn font_cmd(exe: &Path, opts: &Opts, arg: Option<&str>) -> Result<(), String> {
    let dir = data_dir(exe);
    match arg {
        None | Some("list") => {
            println!("installed fonts:");
            for f in crate::font::list_system_fonts() {
                println!("  {}", f);
            }
            println!("\nusage: amecord font \"<family>\"   # 適用");
            println!("       amecord font reset        # 戻す");
            return Ok(());
        }
        Some("reset") => {
            ensure_writable(exe, opts)?;
            let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
            let mut data = data;
            let n = crate::font::restore_embedded(&mut data);
            if n > 0 {
                write_bytes(exe, &data)?;
                println!("[+] embedded font names restored ({} sites)", n);
            } else {
                println!("[i] embedded font names are already original");
            }
            if let Some(p) = crate::font::registered_font_path() {
                crate::font::unregister_font(Some(&p));
                let _ = fs::remove_file(&p);
                println!("[+] user font unregistered");
            }
            if !opts.no_launch {
                launch_once(exe);
                println!("[ok] discord restarted");
                show_banner("Amecord Loaded ^^ (font reset)");
            }
            return Ok(());
        }
        Some(family) => {
            let files = crate::font::find_font_files(family);
            if std::env::var("AMECORD_DEBUG").is_ok() {
                eprintln!("[dbg] find_font_files -> {:?}", files);
            }
            if files.is_empty() {
                return Err(format!("font \"{}\" not found in the registry", family));
            }
            ensure_writable(exe, opts)?;
            // build renamed copies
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

            // patch the embedded font family inside the exe
            let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
            let mut data = data;
            let before = crate::font::count_embed_original(&data);
            let n = crate::font::patch_embedded(&mut data);
            write_bytes(exe, &data)?;
            println!("[+] embedded \"gg sans\" renamed to \"{}\" at {} / {} site(s)", crate::font::EMBED_REPLACEMENT, n, before);

            // register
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

fn write_bytes(exe: &Path, data: &[u8]) -> Result<(), String> {
    let tmp = exe.with_extension("exe.fontmp");
    fs::write(&tmp, data).map_err(|e| format!("write: {}", e))?;
    fs::rename(&tmp, exe).map_err(|e| format!("replace: {}", e))?;
    Ok(())
}

/// put the recovered device_prefs.json back (discord must be closed)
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
