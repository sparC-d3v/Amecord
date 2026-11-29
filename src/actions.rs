// status / patch / unpatch

use crate::detect::{
    find_from, locate, state_of, St, BUILD_TAG, ORIG_ALLOWED, ORIG_CHECK, PATCH_ALLOWED, PATCH_CHECK,
};
use crate::discord;
use crate::sidecar::{self, Rec, SIDECAR};
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

pub struct Opts {
    pub no_kill: bool,   // never kill discord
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

// ---- dev panel unlocker -----------------------------------------------
// the developer settings panel (experiments, build overrides, premium type
// override, ...) reads the bool pref libdiscord.developer_options. this just
// flips that pref and restarts discord - no binary patch involved.

const DEV_KEY: &str = "libdiscord.developer_options";

pub fn dev(exe: &Path, opts: &Opts, arg: Option<&str>) -> Result<(), String> {
    let cur = crate::prefs::get(DEV_KEY).unwrap_or_else(|| "(unset)".into());
    match arg {
        None => {
            println!("{} = {}", DEV_KEY, cur);
            return Ok(());
        }
        Some(v) if v != "on" && v != "off" => {
            return Err("usage: amecord dev [on|off]".into());
        }
        _ => {}
    }
    let want = arg == Some("on");

    let was_locked = discord::locked(exe);
    if was_locked {
        if opts.no_kill {
            return Err("target exe is locked (Discord running from it, --no-kill set)".into());
        }
        println!("closing Discord ...");
        discord::kill();
        if !discord::wait_unlock(exe, 15) {
            return Err("Discord.exe still locks the file".into());
        }
    }

    crate::prefs::set(DEV_KEY, if want { "true" } else { "false" })
        .map_err(|e| format!("prefs: {}", e))?;
    println!("[+] {} = {}", DEV_KEY, want);

    if !opts.no_launch {
        discord::launch(exe);
        println!("[ok] discord restarted");
        show_widget(if want {
            "dev options ON - check settings"
        } else {
            "dev options OFF"
        });
    }
    Ok(())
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
    let was_locked = discord::locked(exe);
    if was_locked {
        if opts.no_kill {
            return Err("target exe is locked (Discord running from it, --no-kill set)".into());
        }
        println!("closing Discord ...");
        discord::kill();
        if !discord::wait_unlock(exe, 15) {
            return Err("Discord.exe still locks the file".into());
        }
    }

    let data = fs::read(exe).map_err(|e| format!("cannot read {}: {}", exe.display(), e))?;
    let site = locate(&data)?;
    let (cs, as_) = state_of(&data, &site);
    if cs == St::Patched && as_ == St::Patched {
        println!("already patched");
        if was_locked && !opts.no_launch {
            discord::launch(exe);
        }
        return Ok(());
    }
    if cs != St::Original || as_ != St::Original {
        return Err(format!("unexpected bytes: check={:?} allowed={:?}", cs, as_));
    }

    let recs = vec![
        Rec {
            name: "variant-check".into(),
            off: site.check_off,
            rva: site.check_fn.0,
            orig: data[site.check_off..site.check_off + 6].to_vec(),
            new: PATCH_CHECK.to_vec(),
        },
        Rec {
            name: "allowed-wrapper".into(),
            off: site.allowed_off,
            rva: site.allowed_fn.0,
            orig: data[site.allowed_off..site.allowed_off + 3].to_vec(),
            new: PATCH_ALLOWED.to_vec(),
        },
    ];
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
    sidecar::write(exe, &recs).map_err(|e| format!("sidecar: {}", e))?;
    println!("[ok] patched");

    if !opts.no_launch {
        discord::launch(exe);
        println!("[ok] discord restarted");
        show_widget("Amecord patched ^^");
    }
    Ok(())
}

/// restore the original prologues. works without a sidecar: the patch only
/// ever overwrites the first bytes of the two functions, and those bytes are
/// the same on every build the signatures match.
fn restore_orig(recs: Option<Vec<Rec>>, site: &crate::detect::Site, data: &[u8]) -> Vec<(String, usize, Vec<u8>)> {
    let mut out = Vec::new();
    // check fn
    let from_sidecar = recs.as_ref().and_then(|rs| {
        rs.iter().find(|r| r.off == site.check_off && r.orig.len() == 6 && data[r.off..r.off + 6] == PATCH_CHECK[..])
            .map(|r| r.orig.clone())
    });
    out.push((
        "variant-check".into(),
        site.check_off,
        from_sidecar.unwrap_or_else(|| ORIG_CHECK.to_vec()),
    ));
    // allowed fn
    let from_sidecar = recs.as_ref().and_then(|rs| {
        rs.iter().find(|r| r.off == site.allowed_off && r.orig.len() == 3 && data[r.off..r.off + 3] == PATCH_ALLOWED[..])
            .map(|r| r.orig.clone())
    });
    out.push((
        "allowed-wrapper".into(),
        site.allowed_off,
        from_sidecar.unwrap_or_else(|| ORIG_ALLOWED.to_vec()),
    ));
    out
}

pub fn unpatch(exe: &Path, opts: &Opts) -> Result<(), String> {
    let was_locked = discord::locked(exe);
    if was_locked {
        if opts.no_kill {
            return Err("target exe is locked (Discord running from it, --no-kill set)".into());
        }
        println!("closing Discord ...");
        discord::kill();
        if !discord::wait_unlock(exe, 15) {
            return Err("Discord.exe still locks the file".into());
        }
    }

    let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    let site = locate(&data)?;
    let (cs, as_) = state_of(&data, &site);
    if cs == St::Original && as_ == St::Original {
        println!("already vanilla");
        let _ = fs::remove_file(sidecar::sidecar_path(exe));
        let _ = fs::remove_file(sidecar::legacy_path(exe));
        return Ok(());
    }
    if cs != St::Patched || as_ != St::Patched {
        return Err(format!("unexpected bytes: check={:?} allowed={:?}", cs, as_));
    }

    let recs = sidecar::read(exe);
    for (name, off, orig) in restore_orig(recs, &site, &data) {
        write_at(exe, off, &orig).map_err(|e| format!("write failed: {}", e))?;
        println!("[+] {} restored", name);
    }
    let _ = fs::remove_file(sidecar::sidecar_path(exe));
    let _ = fs::remove_file(sidecar::legacy_path(exe));
    println!("[ok] restored");

    if !opts.no_launch {
        discord::launch(exe);
        println!("[ok] discord restarted");
        show_widget("Amecord unpatched");
    }
    Ok(())
}
