// fontchanger: let the user pick any installed windows font for discord.
//
// how: the app renders ui text in the embedded "gg sans" font (family name
// requested via mana tokens). we
//   1. rename the embedded font's internal family (utf-16be name table, in
//      place, same length) so nothing answers to "gg sans" anymore, and
//   2. register the user's font file under the family "gg sans" (renamed
//      copy in %LOCALAPPDATA%\DiscordPhoenix\fonts, per-user registry).
// discord's requests for "gg sans" then resolve to the user's font.
// fully reversible: unpatch restores the embedded names and unregisters.

use crate::win::*;
use std::fs;
use std::path::{Path, PathBuf};

pub const GG_SANS: &str = "gg sans";
pub const EMBED_REPLACEMENT: &str = "ggsans1";
pub const REG_NAME: &str = "gg sans (Amecord)";

const FONTS_SUBKEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002;
const HKEY_CURRENT_USER: isize = 0x8000_0001;
const KEY_READ: u32 = 0x20019;
const KEY_SET_VALUE: u32 = 0x2;
const REG_SZ: u32 = 1;

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(hkey: isize, sub: *const u16, opts: u32, sam: u32, out: *mut isize) -> i32;
    fn RegCloseKey(hkey: isize) -> i32;
    fn RegEnumValueW(hkey: isize, idx: u32, name: *mut u16, name_len: *mut u32, res: *mut u32, typ: *mut u32, data: *mut u8, data_len: *mut u32) -> i32;
    fn RegQueryValueExW(hkey: isize, name: *const u16, res: *mut u32, typ: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    fn RegSetValueExW(hkey: isize, name: *const u16, res: u32, typ: u32, data: *const u8, len: u32) -> i32;
    fn RegDeleteValueW(hkey: isize, name: *const u16) -> i32;
    fn RegCreateKeyExW(hkey: isize, sub: *const u16, res: u32, cls: *const u16, opts: u32, sam: u32, sec: *const u8, out: *mut isize, dis: *mut u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------- registry

fn open_fonts_key(root: isize, write: bool) -> Option<isize> {
    let sub = wide(FONTS_SUBKEY);
    let mut hk: isize = 0;
    let sam = if write { KEY_SET_VALUE } else { KEY_READ };
    unsafe {
        if RegOpenKeyExW(root, sub.as_ptr(), 0, sam, &mut hk) == 0 {
            Some(hk)
        } else {
            None
        }
    }
}

pub fn list_system_fonts() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let Some(hk) = open_fonts_key(root, false) else { continue };
        let mut idx = 0u32;
        unsafe {
            loop {
                let mut name = [0u16; 512];
                let mut name_len = 512u32;
                let mut data_len = 0u32;
                if RegEnumValueW(hk, idx, name.as_mut_ptr(), &mut name_len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), &mut data_len) != 0 {
                    break;
                }
                let s: String = String::from_utf16_lossy(
                    &name.iter().take_while(|c| **c != 0).map(|c| *c).collect::<Vec<_>>(),
                );
                let base = clean_reg_name(&s);
                let fam = strip_style_suffix(&base);
                if !fam.is_empty() && !out.contains(&fam) {
                    out.push(fam);
                }
                idx += 1;
            }
            RegCloseKey(hk);
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

fn clean_reg_name(s: &str) -> String {
    s.replace(" (TrueType)", "")
        .replace(" (OpenType)", "")
        .replace(" (TrueTypeArc)", "")
        .replace(" (TrueTypeOutline)", "")
}

fn strip_style_suffix(s: &str) -> String {
    for suf in [
        " Bold Italic", " Bold", " Italic", " Regular", " Light", " SemiBold", " Semibold",
        " Medium", " Thin", " ExtraBold", " ExtraLight", " Black", " Demibold", " DemiBold",
    ] {
        if let Some(stripped) = s.strip_suffix(suf) {
            return stripped.to_string();
        }
    }
    s.to_string()
}

pub fn find_font_files(family: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let win = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()));
    let user_fonts = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Fonts");
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let Some(hk) = open_fonts_key(root, false) else { continue };
        let mut idx = 0u32;
        unsafe {
            loop {
                let mut name = [0u16; 512];
                let mut name_len = 512u32;
                let mut data = [0u16; 512];
                let mut data_len = (512 * 2) as u32;
                let r = RegEnumValueW(hk, idx, name.as_mut_ptr(), &mut name_len, std::ptr::null_mut(), std::ptr::null_mut(), data.as_mut_ptr() as *mut u8, &mut data_len);
                if r != 0 {
                    break;
                }
                let s: String = String::from_utf16_lossy(
                    &name.iter().take_while(|c| **c != 0).map(|c| *c).collect::<Vec<_>>(),
                );
                let base = clean_reg_name(&s);
                if std::env::var("AMECORD_DEBUG").is_ok()
                    && base.to_lowercase().contains(&family.to_lowercase())
                {
                    eprintln!("[dbg] candidate base={:?} family={:?}", base, family);
                }
                if strip_style_suffix(&base).eq_ignore_ascii_case(family)
                    || base.eq_ignore_ascii_case(family)
                {
                    let file: String = String::from_utf16_lossy(
                        &data.iter().take_while(|c| **c != 0).map(|c| *c).collect::<Vec<_>>(),
                    );
                    let candidates = [
                        PathBuf::from(&file),
                        win.join("Fonts").join(&file),
                        user_fonts.join(&file),
                    ];
                    if std::env::var("AMECORD_DEBUG").is_ok() {
                        for p in &candidates {
                            eprintln!("[dbg] cand {:?} exists={}", p, p.exists());
                        }
                    }
                    for p in candidates {
                        if p.exists() && !out.contains(&p) {
                            out.push(p);
                            break;
                        }
                    }
                }
                idx += 1;
            }
            RegCloseKey(hk);
        }
    }
    out
}

// ---------------------------------------------------------------- sfnt

#[derive(Clone, Copy)]
struct TableRec {
    tag: [u8; 4],
    checksum: u32,
    offset: u32,
    length: u32,
}

fn u32be(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn table_checksum(bytes: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    for chunk in bytes.chunks(4) {
        let mut b = [0u8; 4];
        b[..chunk.len()].copy_from_slice(chunk);
        sum = sum.wrapping_add(u32::from_be_bytes(b));
    }
    sum
}

fn u16be(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}

/// rebuild one sfnt font with every family name (id 1/4/16) set to `family`
fn rename_sfnt(sub: &[u8], family: &str) -> Result<Vec<u8>, String> {
    if sub.len() < 12 {
        return Err("font too small".into());
    }
    let num_tables = u16be(sub, 4) as usize;
    if num_tables > 512 {
        return Err("bad table count".into());
    }
    let mut tables: Vec<TableRec> = Vec::new();
    for i in 0..num_tables {
        let o = 12 + i * 16;
        if o + 16 > sub.len() {
            return Err("bad table directory".into());
        }
        tables.push(TableRec {
            tag: [sub[o], sub[o + 1], sub[o + 2], sub[o + 3]],
            checksum: u32be(sub, o + 4),
            offset: u32be(sub, o + 8),
            length: u32be(sub, o + 12),
        });
    }
    let nt = tables.iter().find(|t| t.tag == *b"name").ok_or("no name table")?;
    let nt_start = nt.offset as usize;
    let nt_len = nt.length as usize;
    if nt_start + nt_len > sub.len() || nt_len < 6 {
        return Err("bad name table".into());
    }
    let nt = &sub[nt_start..nt_start + nt_len];
    let count = u16be(nt, 2) as usize;
    let str_off = u16be(nt, 4) as usize;

    let mut records: Vec<(u16, u16, u16, u16, Vec<u8>)> = Vec::new();
    for i in 0..count {
        let o = 6 + i * 12;
        if o + 12 > nt.len() {
            return Err("bad name record".into());
        }
        let len = u16be(nt, o + 8) as usize;
        let soff = u16be(nt, o + 10) as usize;
        let abs = str_off + soff;
        let bytes = nt.get(abs..abs + len).ok_or("name string out of range")?.to_vec();
        records.push((u16be(nt, o), u16be(nt, o + 2), u16be(nt, o + 4), u16be(nt, o + 6), bytes));
    }

    let fam16 = family.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let fam_ascii = family.as_bytes().to_vec();
    for r in records.iter_mut() {
        // platform 1 (mac) records hold single-byte strings; writing utf-16be
        // into them makes the whole font invalid for gdi
        let bytes = if r.0 == 1 { fam_ascii.clone() } else { fam16.clone() };
        if matches!(r.3, 1 | 4 | 16) {
            r.4 = bytes;
        } else if r.3 == 6 {
            r.4 = bytes; // postscript name
        }
    }

    let mut heap: Vec<u8> = Vec::new();
    let mut recs_out: Vec<(u16, u16, u16, u16, u16, u16)> = Vec::new();
    for (plat, enc, lang, nid, bytes) in &records {
        let soff = heap.len() as u16;
        heap.extend_from_slice(bytes);
        if heap.len() % 2 != 0 {
            heap.push(0);
        }
        recs_out.push((*plat, *enc, *lang, *nid, bytes.len() as u16, soff));
    }

    let mut new_nt: Vec<u8> = Vec::new();
    new_nt.extend_from_slice(&0u16.to_be_bytes());
    new_nt.extend_from_slice(&(recs_out.len() as u16).to_be_bytes());
    new_nt.extend_from_slice(&((6 + recs_out.len() * 12) as u16).to_be_bytes());
    for (plat, enc, lang, nid, len, soff) in &recs_out {
        new_nt.extend_from_slice(&plat.to_be_bytes());
        new_nt.extend_from_slice(&enc.to_be_bytes());
        new_nt.extend_from_slice(&lang.to_be_bytes());
        new_nt.extend_from_slice(&nid.to_be_bytes());
        new_nt.extend_from_slice(&len.to_be_bytes());
        new_nt.extend_from_slice(&soff.to_be_bytes());
    }
    new_nt.extend_from_slice(&heap);

    // re-emit the font
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&sub[0..12]);
    for _ in 0..num_tables * 16 {
        out.push(0);
    }
    let mut new_tables: Vec<(TableRec, Vec<u8>)> = Vec::new();
    for t in &tables {
        let bytes = if t.tag == *b"name" {
            new_nt.clone()
        } else {
            let s = t.offset as usize;
            let e = s + t.length as usize;
            sub.get(s..e).ok_or("table out of range")?.to_vec()
        };
        let checksum = if t.tag == *b"name" {
            table_checksum(&bytes)
        } else {
            t.checksum
        };
        new_tables.push((TableRec { tag: t.tag, checksum, offset: 0, length: bytes.len() as u32 }, bytes));
    }
    let dir_size = 12 + num_tables * 16;
    let mut cursor = dir_size;
    for (t, bytes) in new_tables.iter_mut() {
        while cursor % 4 != 0 {
            out.push(0);
            cursor += 1;
        }
        t.offset = cursor as u32;
        out.extend_from_slice(bytes);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        cursor = out.len();
    }
    for (idx, (t, _)) in new_tables.iter().enumerate() {
        let o = 12 + idx * 16;
        out[o..o + 4].copy_from_slice(&t.tag);
        out[o + 4..o + 8].copy_from_slice(&t.checksum.to_be_bytes());
        out[o + 8..o + 12].copy_from_slice(&t.offset.to_be_bytes());
        out[o + 12..o + 16].copy_from_slice(&t.length.to_be_bytes());
    }
    // head.checkSumAdjustment
    if let Some((t, _)) = new_tables.iter().find(|(t, _)| t.tag == *b"head") {
        let adj = t.offset as usize + 8;
        if adj + 4 <= out.len() {
            out[adj..adj + 4].copy_from_slice(&[0u8; 4]);
            let mut sum: u32 = 0;
            for chunk in out.chunks(4) {
                let mut b = [0u8; 4];
                b[..chunk.len()].copy_from_slice(chunk);
                sum = sum.wrapping_add(u32::from_be_bytes(b));
            }
            out[adj..adj + 4].copy_from_slice(&0xB1B0_AFBAu32.wrapping_sub(sum).to_be_bytes());
        }
    }
    Ok(out)
}

/// rename a font file (ttf/otf/ttc) so every face's family becomes `family`
pub fn rename_font_file(src: &Path, dst: &Path, family: &str) -> Result<(), String> {
    let data = fs::read(src).map_err(|e| format!("read font: {}", e))?;
    let out = if data.len() > 12 && &data[0..4] == b"ttcf" {
        let n = u32be(&data, 8) as usize;
        if n == 0 || n > 64 || 12 + n * 4 > data.len() {
            return Err("bad ttc".into());
        }
        let mut renamed: Vec<Vec<u8>> = Vec::new();
        for i in 0..n {
            let off = u32be(&data, 12 + i * 4) as usize;
            renamed.push(rename_sfnt(&data[off..], family)?);
        }
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"ttcf");
        out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        out.extend_from_slice(&(renamed.len() as u32).to_be_bytes());
        let dir_size = 12 + renamed.len() * 4;
        let mut cursor = dir_size;
        let mut offsets = Vec::new();
        for f in &renamed {
            cursor = (cursor + 3) / 4 * 4;
            offsets.push(cursor as u32);
            cursor += f.len();
        }
        for o in &offsets {
            out.extend_from_slice(&o.to_be_bytes());
        }
        for f in &renamed {
            while out.len() % 4 != 0 {
                out.push(0);
            }
            out.extend_from_slice(f);
        }
        out
    } else {
        rename_sfnt(&data, family)?
    };
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dst, out).map_err(|e| format!("write font: {}", e))?;
    Ok(())
}

// ---------------------------------------------------------------- registration

pub fn register_font(path: &Path) -> Result<(), String> {
    let p = wide(&path.to_string_lossy());
    unsafe {
        // if a previous amecord font is registered, unload + delete it first
        if let Some(hk) = create_fonts_key() {
            let name = wide(REG_NAME);
            let mut old = [0u16; 512];
            let mut old_len = (512 * 2) as u32;
            if RegQueryValueExW(hk, name.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), old.as_mut_ptr() as *mut u8, &mut old_len) == 0 {
                let old_path: String = String::from_utf16_lossy(
                    &old.iter().take_while(|c| **c != 0).map(|c| *c).collect::<Vec<_>>(),
                );
                RemoveFontResourceW(wide(&old_path).as_ptr());
                let _ = fs::remove_file(&old_path);
            }
            RegCloseKey(hk);
        }
        if AddFontResourceW(p.as_ptr()) == 0 {
            return Err("AddFontResourceW failed".into());
        }
        let Some(hk) = create_fonts_key() else {
            return Err("cannot open user fonts registry".into());
        };
        let name = wide(REG_NAME);
        let val = wide(&path.to_string_lossy());
        RegSetValueExW(hk, name.as_ptr(), 0, REG_SZ, val.as_ptr() as *const u8, (val.len() * 2) as u32);
        RegCloseKey(hk);
        broadcast_font_change();
    }
    Ok(())
}

fn create_fonts_key() -> Option<isize> {
    let sub = wide(FONTS_SUBKEY);
    let mut hk: isize = 0;
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut hk, std::ptr::null_mut()) == 0 {
            Some(hk)
        } else {
            None
        }
    }
}

pub fn unregister_font(path: Option<&Path>) {
    unsafe {
        if let Some(p) = path {
            let w = wide(&p.to_string_lossy());
            RemoveFontResourceW(w.as_ptr());
        }
        if let Some(hk) = create_fonts_key() {
            let name = wide(REG_NAME);
            RegDeleteValueW(hk, name.as_ptr());
            RegCloseKey(hk);
        }
        broadcast_font_change();
    }
}

pub fn registered_font_path() -> Option<PathBuf> {
    let hk = open_fonts_key(HKEY_CURRENT_USER, false)?;
    let name = wide(REG_NAME);
    let mut buf = [0u16; 512];
    let mut len = (512 * 2) as u32;
    unsafe {
        if RegQueryValueExW(hk, name.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), buf.as_mut_ptr() as *mut u8, &mut len) != 0 {
            RegCloseKey(hk);
            return None;
        }
        RegCloseKey(hk);
    }
    let s: String = String::from_utf16_lossy(
        &buf.iter().take_while(|c| **c != 0).map(|c| *c).collect::<Vec<_>>(),
    );
    let p = PathBuf::from(s);
    p.exists().then_some(p)
}

#[allow(dead_code)]
pub fn fonts_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join(r"DiscordPhoenix\fonts")
}

fn broadcast_font_change() {
    unsafe {
        SendMessageTimeoutW(0xFFFF, 0x001D, 0, 0, 2, 1000, std::ptr::null_mut());
    }
}

// ---------------------------------------------------------------- exe patch

/// rename the embedded font family inside discord.exe:
/// utf-16be "gg sans" -> "ggsans1", except where " mono" follows.
/// same length, in place. returns the number of sites patched.
pub fn patch_embedded(data: &mut [u8]) -> usize {
    let from = GG_SANS.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let to = EMBED_REPLACEMENT.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mono = " mono".encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mut n = 0;
    let mut i = 0;
    while i + from.len() <= data.len() {
        if &data[i..i + from.len()] == from {
            let is_mono = i + from.len() + mono.len() <= data.len()
                && &data[i + from.len()..i + from.len() + mono.len()] == mono;
            if !is_mono {
                data[i..i + to.len()].copy_from_slice(&to);
                n += 1;
                i += to.len();
                continue;
            }
        }
        i += 1;
    }
    n
}

/// restore the embedded names (ggsans1 -> gg sans)
pub fn restore_embedded(data: &mut [u8]) -> usize {
    let from = EMBED_REPLACEMENT.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let to = GG_SANS.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mut n = 0;
    let mut i = 0;
    while i + from.len() <= data.len() {
        if &data[i..i + from.len()] == from {
            data[i..i + to.len()].copy_from_slice(&to);
            n += 1;
            i += to.len();
        } else {
            i += 1;
        }
    }
    n
}

pub fn count_embed_renamed(data: &[u8]) -> usize {
    let from = EMBED_REPLACEMENT.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mut n = 0;
    let mut i = 0;
    while i + from.len() <= data.len() {
        if &data[i..i + from.len()] == from {
            n += 1;
            i += from.len();
        } else {
            i += 1;
        }
    }
    n
}

pub fn count_embed_original(data: &[u8]) -> usize {
    let from = GG_SANS.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mono = " mono".encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<u8>>();
    let mut n = 0;
    let mut i = 0;
    while i + from.len() <= data.len() {
        if &data[i..i + from.len()] == from {
            let is_mono = i + from.len() + mono.len() <= data.len()
                && &data[i + from.len()..i + from.len() + mono.len()] == mono;
            if !is_mono {
                n += 1;
            }
        }
        i += 1;
    }
    n
}
