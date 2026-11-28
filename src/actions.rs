// status / patch / unpatch

use crate::detect::{find_from, locate, state_of, St, BUILD_TAG, PATCH_ALLOWED, PATCH_CHECK};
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
        discord::toast("Amecord", "Amecord patched ^^");
    }
    Ok(())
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

    let recs = sidecar::read(exe).ok_or("no sidecar found (nothing to restore)")?;
    let data = fs::read(exe).map_err(|e| format!("cannot read: {}", e))?;
    for r in &recs {
        if r.off + r.orig.len() > data.len() {
            return Err(format!("{}: offset out of range", r.name));
        }
        if !r.new.is_empty() && data[r.off..r.off + r.new.len()] != r.new[..] {
            return Err(format!("{}: current bytes don't match the patch record", r.name));
        }
    }
    for r in &recs {
        write_at(exe, r.off, &r.orig).map_err(|e| format!("write failed: {}", e))?;
        println!("[+] {} restored", r.name);
    }
    let p = sidecar::sidecar_path(exe);
    if p.exists() {
        let _ = fs::remove_file(&p);
    }
    let lp = sidecar::legacy_path(exe);
    if lp.exists() {
        let _ = fs::remove_file(&lp);
    }
    println!("[ok] restored");

    if !opts.no_launch {
        discord::launch(exe);
        println!("[ok] discord restarted");
        discord::toast("Amecord", "Amecord unpatched");
    }
    Ok(())
}
