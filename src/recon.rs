// recon helpers for the gpui hook work: find where a string lives and which
// code references it. throwaway-grade but the results get written down.

use crate::pe::{func_bounds, Pe};
use std::fs;

fn find_all(data: &[u8], needle: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(p) = crate::detect::find_from(data, needle, from) {
        out.push(p);
        from = p + 1;
    }
    out
}

/// print every occurrence of a string and every rip-relative code reference
/// to it (7-byte forms: opcode bytes + disp32 ending right before the target).
pub fn xref(exe: &std::path::Path, text: &str) -> Result<(), String> {
    let data = fs::read(exe).map_err(|e| e.to_string())?;
    let pe = Pe::parse(&data);
    let needle = text.as_bytes();
    let hits = find_all(&data, needle);
    if hits.is_empty() {
        println!("no occurrences of {:?}", text);
        return Ok(());
    }
    let funcs = pe.pdata(&data);
    println!("string {:?} ({} bytes):", text, needle.len());
    let mut targets: Vec<u32> = Vec::new();
    for off in &hits {
        let rva = pe.off_to_rva(*off);
        println!("  off 0x{:X} rva {}", off, match rva {
            Some(r) => format!("0x{:X}", r),
            None => "(unmapped)".into(),
        });
        if let Some(r) = rva {
            targets.push(r);
        }
    }

    // scan exec sections: at every position, bytes [i..i+4] are a candidate
    // disp32 whose instruction ends at i+4 (lea reg,[rip+d] style)
    println!("rip-relative refs:");
    let mut n = 0;
    for s in &pe.sections {
        if !Pe::is_exec(s) {
            continue;
        }
        let (praw, rsize) = (s.praw as usize, s.rsize as usize);
        let end = praw + rsize;
        let mut i = praw;
        while i + 4 <= end {
            let disp = i32::from_le_bytes(data[i..i + 4].try_into().unwrap());
            let ref_rva = (s.va as i64) + (i + 4 - praw) as i64 + disp as i64;
            if ref_rva >= 0 && targets.contains(&(ref_rva as u32)) {
                let fnb = func_bounds(&funcs, (ref_rva as u64 & 0xFFFF_FFFF) as u32 - (ref_rva as u32));
                let _ = fnb;
                let ctx = &data[i.saturating_sub(8)..(i + 4).min(end)];
                let hex: String = ctx.iter().map(|b| format!("{:02X}", b)).collect();
                println!(
                    "  code off 0x{:X} rva 0x{:X} (+{} from str) bytes[..{}]",
                    i, s.va + (i - praw) as u32, ref_rva as u32, hex
                );
                n += 1;
                if n > 40 {
                    println!("  ... (truncated)");
                    return Ok(());
                }
            }
            i += 1;
        }
    }
    if n == 0 {
        println!("  (none found with 7-byte forms)");
    }
    Ok(())
}

/// find all occurrences of a hex byte pattern, with context
pub fn bfind(exe: &std::path::Path, hex: &str) -> Result<(), String> {
    let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    let mut needle = Vec::new();
    for i in (0..clean.len()).step_by(2) {
        needle.push(u8::from_str_radix(&clean[i..i + 2], 16).map_err(|e| e.to_string())?);
    }
    let data = fs::read(exe).map_err(|e| e.to_string())?;
    let mut from = 0;
    let mut n = 0;
    while let Some(p) = crate::detect::find_from(&data, &needle, from) {
        let lo = p.saturating_sub(8);
        let hexs: String = data[lo..(p + needle.len() + 8).min(data.len())]
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect();
        println!("off 0x{:X}: {}", p, hexs);
        from = p + 1;
        n += 1;
        if n > 30 {
            println!("...(truncated)");
            break;
        }
    }
    if n == 0 {
        println!("not found");
    }
    Ok(())
}

/// hex dump around a file offset, for manual decoding
pub fn dump(exe: &std::path::Path, off: usize, len: usize) -> Result<(), String> {
    let data = fs::read(exe).map_err(|e| e.to_string())?;
    if off >= data.len() {
        return Err("offset out of range".into());
    }
    let lo = off.saturating_sub(0x10);
    let hi = (off + len).min(data.len());
    let pe = Pe::parse(&data);
    for chunk_start in (lo..hi).step_by(16) {
        let row_end = (chunk_start + 16).min(hi);
        let mut hex = String::new();
        let mut ascii = String::new();
        for (j, b) in data[chunk_start..row_end].iter().enumerate() {
            let mark = if lo + j == off || chunk_start + j == off { ">" } else { " " };
            hex.push_str(&format!("{}{:02X} ", mark, b));
            ascii.push(if b.is_ascii_graphic() { *b as char } else { '.' });
        }
        let rva = pe
            .off_to_rva(chunk_start)
            .map(|r| format!("rva 0x{:X}", r))
            .unwrap_or_else(|| "unmapped".into());
        println!("0x{:08X} {} | {} | {}", chunk_start, rva, hex, ascii);
    }
    Ok(())
}
