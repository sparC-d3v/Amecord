// signature based location of the phoenix access gate
//
// the gate is driven by the apex experiments 2026-11-phoenix-app-access and
// 2026-11-phoenix-rollout. the rules table holds {name, len, &variants, 1, 0}
// pairs (allowed variant = 1), the check function compares the client's
// assigned variant against it. we patch two functions to always say "allowed":
//
//   variant-check  : mov eax,1 ; ret
//   allowed-wrapper: mov al,1 ; ret
//
// everything is found by scanning, no fixed offsets, so it survives updates
// as long as discord keeps the same shape.

use crate::pe::{func_bounds, Pe};

pub const NAME_A: &[u8] = b"2026-11-phoenix-app-access";
pub const NAME_B: &[u8] = b"2026-11-phoenix-rollout";
pub const BUILD_TAG: &[u8] = b"release/phoenix_desktop";

// check fn: push r15; push r14; push rsi; push rdi; push rbx
pub const PROLOGUE_CHECK: [u8; 7] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53];
// allowed fn: push rsi; sub rsp,0x20; mov rsi,rcx
pub const PROLOGUE_ALLOWED: [u8; 8] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
// ready check: cmp dword [rcx+0x8E88], 2
pub const READY_PROLOGUE: [u8; 7] = [0x83, 0xB9, 0x88, 0x8E, 0x00, 0x00, 0x02];

pub const PATCH_CHECK: [u8; 6] = [0xB8, 0x01, 0x00, 0x00, 0x00, 0xC3];
pub const PATCH_ALLOWED: [u8; 3] = [0xB0, 0x01, 0xC3];

// original first bytes at the two patch sites (the patch only overwrites these,
// so unpatch works without a sidecar on any build the signatures match)
pub const ORIG_CHECK: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57];
pub const ORIG_ALLOWED: [u8; 3] = [0x56, 0x48, 0x83];

pub struct Site {
    pub rule0_off: usize,
    pub check_fn: (u32, u32),
    pub allowed_fn: (u32, u32),
    pub check_off: usize,
    pub allowed_off: usize,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum St {
    Original,
    Patched,
    Unknown,
}

pub fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let mut i = from;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(i) = find_from(hay, needle, start) {
        out.push(i);
        start = i + 1;
    }
    out
}

pub fn locate(data: &[u8]) -> Result<Site, String> {
    let pe = Pe::parse(data);
    let base = pe.base;

    let mut va_a = Vec::new();
    let mut va_b = Vec::new();
    for off in find_all(data, NAME_A) {
        if let Some(rva) = pe.off_to_rva(off) {
            va_a.push(base + rva as u64);
        }
    }
    for off in find_all(data, NAME_B) {
        if let Some(rva) = pe.off_to_rva(off) {
            va_b.push(base + rva as u64);
        }
    }
    if va_a.is_empty() || va_b.is_empty() {
        return Err("experiment name strings not found (not a phoenix build?)".into());
    }

    let rd64 =
        |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap());

    // rules table: {&nameA,26,&list,1,0} at p, {&nameB,23,&list,1,0} at p+0x28
    let mut rule0 = None;
    'rules: for p in (0..data.len().saturating_sub(0x50)).step_by(8) {
        let v = rd64(p);
        if !va_a.contains(&v) || rd64(p + 8) != NAME_A.len() as u64 {
            continue;
        }
        let list_ptr = rd64(p + 16);
        if rd64(p + 24) != 1 {
            continue;
        }
        match pe.rva_to_off((list_ptr - base) as u32) {
            Some(loff) if rd64(loff) == 1 => {}
            _ => continue,
        }
        if !va_b.contains(&rd64(p + 0x28)) || rd64(p + 0x30) != NAME_B.len() as u64 {
            continue;
        }
        if rd64(p + 0x38) != list_ptr || rd64(p + 0x40) != 1 {
            continue;
        }
        rule0 = Some(p);
        break 'rules;
    }
    let rule0 = rule0.ok_or("rules table not found")?;
    let rule0_rva = pe.off_to_rva(rule0).ok_or("rules table not in a section")?;

    let funcs = pe.pdata(data);
    if funcs.is_empty() {
        return Err(".pdata not readable".into());
    }

    // check fn: contains lea reg,[rip->rule0]
    let mut check_fn = None;
    'text: for s in &pe.sections {
        if !Pe::is_exec(s) {
            continue;
        }
        let (rsize, praw) = (s.rsize as usize, s.praw as usize);
        if rsize < 4 {
            continue;
        }
        for i in 0..rsize - 4 {
            let disp = i32::from_le_bytes(data[praw + i..praw + i + 4].try_into().unwrap());
            let next_rva = s.va as i64 + i as i64 + 4;
            if next_rva + disp as i64 != rule0_rva as i64 {
                continue;
            }
            if let Some(fb) = func_bounds(&funcs, s.va + i as u32) {
                let foff = pe.rva_to_off(fb.0).unwrap();
                let head = &data[foff..foff + 7];
                if head == PROLOGUE_CHECK || head[..6] == PATCH_CHECK {
                    check_fn = Some(fb);
                    break 'text;
                }
            }
        }
    }
    let check_fn = check_fn.ok_or("variant-check fn not found")?;

    // allowed fn: e8 caller of check fn, prologue or patch bytes at its start
    let check_rva = check_fn.0;
    let mut allowed_fn = None;
    'calls: for s in &pe.sections {
        let (rsize, praw) = (s.rsize as usize, s.praw as usize);
        if rsize < 5 {
            continue;
        }
        for i in 0..rsize - 5 {
            if data[praw + i] != 0xE8 {
                continue;
            }
            let rel = i32::from_le_bytes(data[praw + i + 1..praw + i + 5].try_into().unwrap());
            if s.va as i64 + i as i64 + 5 + rel as i64 != check_rva as i64 {
                continue;
            }
            let Some(fb) = func_bounds(&funcs, s.va + i as u32) else { continue };
            let foff = pe.rva_to_off(fb.0).unwrap();
            let head = &data[foff..foff + 8];
            if head[..3] == PATCH_ALLOWED {
                allowed_fn = Some(fb);
                break 'calls;
            }
            if head != PROLOGUE_ALLOWED {
                continue;
            }
            let fend = pe.rva_to_off(fb.1).unwrap_or(foff + 0x80);
            let mut ok = false;
            for o in foff..fend.min(foff + 0x80) {
                if data[o] != 0xE8 || o + 5 > data.len() {
                    continue;
                }
                let rel = i32::from_le_bytes(data[o + 1..o + 5].try_into().unwrap());
                let callee = pe.off_to_rva(o).unwrap() as i64 + 5 + rel as i64;
                if let Some(coff) = pe.rva_to_off(callee as u32) {
                    if coff + 7 <= data.len() && &data[coff..coff + 7] == READY_PROLOGUE {
                        ok = true;
                        break;
                    }
                }
            }
            if ok {
                allowed_fn = Some(fb);
                break 'calls;
            }
        }
    }
    let allowed_fn = allowed_fn.ok_or("allowed fn not found")?;

    Ok(Site {
        rule0_off: rule0,
        check_fn,
        allowed_fn,
        check_off: pe.rva_to_off(check_fn.0).unwrap(),
        allowed_off: pe.rva_to_off(allowed_fn.0).unwrap(),
    })
}

pub fn state_of(data: &[u8], site: &Site) -> (St, St) {
    let c = &data[site.check_off..site.check_off + 8];
    let a = &data[site.allowed_off..site.allowed_off + 8];
    let cs = if c[..6] == PATCH_CHECK {
        St::Patched
    } else if c[..7] == PROLOGUE_CHECK {
        St::Original
    } else {
        St::Unknown
    };
    let as_ = if a[..3] == PATCH_ALLOWED {
        St::Patched
    } else if a[..8] == PROLOGUE_ALLOWED {
        St::Original
    } else {
        St::Unknown
    };
    (cs, as_)
}
