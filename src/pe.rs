// minimal PE32+ reader, just enough for what we need

pub struct Section {
    pub name: String,
    pub va: u32,
    pub vsize: u32,
    pub praw: u32,
    pub rsize: u32,
    pub chars: u32,
}

pub struct Pe {
    pub base: u64,
    pub sections: Vec<Section>,
}

impl Pe {
    pub fn parse(data: &[u8]) -> Pe {
        let g32 = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        let e_lfanew = g32(0x3C) as usize;
        assert_eq!(&data[e_lfanew..e_lfanew + 4], b"PE\0\0", "not a PE file");
        let coff = e_lfanew + 4;
        let nsec = u16::from_le_bytes([data[coff + 2], data[coff + 3]]) as usize;
        let opt_size = u16::from_le_bytes([data[coff + 16], data[coff + 17]]) as usize;
        let opt = coff + 20;
        let magic = u16::from_le_bytes([data[opt], data[opt + 1]]);
        assert_eq!(magic, 0x20B, "not PE32+");
        let base = u64::from_le_bytes(data[opt + 24..opt + 32].try_into().unwrap());
        let sec_tab = opt + opt_size;
        let mut sections = Vec::new();
        for i in 0..nsec {
            let o = sec_tab + i * 40;
            let name = String::from_utf8_lossy(&data[o..o + 8])
                .trim_end_matches('\0')
                .to_string();
            sections.push(Section {
                name,
                va: g32(o + 12),
                vsize: g32(o + 8),
                rsize: g32(o + 16),
                praw: g32(o + 20),
                chars: g32(o + 36),
            });
        }
        Pe { base, sections }
    }

    pub fn off_to_rva(&self, off: usize) -> Option<u32> {
        for s in &self.sections {
            let praw = s.praw as usize;
            if off >= praw && off < praw + s.rsize as usize {
                return Some(off as u32 - s.praw + s.va);
            }
        }
        None
    }

    pub fn rva_to_off(&self, rva: u32) -> Option<usize> {
        for s in &self.sections {
            let end = s.va + s.vsize.max(s.rsize);
            if rva >= s.va && rva < end {
                return Some((rva - s.va + s.praw) as usize);
            }
        }
        None
    }

    pub fn is_exec(s: &Section) -> bool {
        s.chars & 0x20000000 != 0
    }

    /// runtime function table (.pdata), sorted by begin rva
    pub fn pdata(&self, data: &[u8]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for s in &self.sections {
            if s.name != ".pdata" {
                continue;
            }
            let mut o = s.praw as usize;
            let end = o + s.rsize as usize;
            while o + 12 <= end {
                let beg = u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
                if beg == 0 {
                    break;
                }
                let e = u32::from_le_bytes(data[o + 4..o + 8].try_into().unwrap());
                out.push((beg, e));
                o += 12;
            }
            break;
        }
        out
    }
}

pub fn func_bounds(funcs: &[(u32, u32)], rva: u32) -> Option<(u32, u32)> {
    let mut lo = 0usize;
    let mut hi = funcs.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if funcs[mid].0 <= rva {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return None;
    }
    let f = funcs[lo - 1];
    (f.0 <= rva && rva < f.1).then_some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    // only runs when a phoenix exe is around; the hook dll depends on this
    // mapping being exact, so keep a real cross-check in the tree
    #[test]
    fn off_to_rva_matches_detect() {
        let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap())
            .join(r"DiscordPhoenix\app\Discord.exe");
        if !p.exists() {
            return;
        }
        let data = std::fs::read(&p).unwrap();
        let pe = Pe::parse(&data);
        let site = crate::detect::locate(&data).unwrap();
        assert_eq!(pe.off_to_rva(site.check_off), Some(site.check_fn.0));
        assert_eq!(pe.off_to_rva(site.allowed_off), Some(site.allowed_fn.0));
        for (_, off) in &site.dev_sites {
            assert!(pe.off_to_rva(*off).is_some());
        }
        if let (Some((rva, _)), Some(off)) = (site.kill_fn, site.kill_site_off) {
            // the je sits inside the fn, not at its start — mapping must exist
            assert!(pe.off_to_rva(off).is_some(), "killswitch site rva unmapped");
        }
        if let (Some((rva, _)), Some(off)) = (site.expiry_fn, site.expiry_site_off) {
            // only require a valid mapping; the je sits inside the fn, not at its start
            assert!(pe.off_to_rva(off).is_some(), "expiry site rva unmapped");
        }
    }

    // manual decoder feed for the expiry site: prints surrounding bytes
    #[test]
    fn dump_expiry_site() {
        let p = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap())
            .join(r"DiscordPhoenix\app\Discord.exe");
        if !p.exists() {
            return;
        }
        let data = std::fs::read(&p).unwrap();
        let site = crate::detect::locate(&data).unwrap();
        let Some(off) = site.expiry_site_off else { return };
        let lo = off.saturating_sub(0x20);
        for (i, b) in data[lo..off + 0x40].iter().enumerate() {
            if i % 16 == 0 {
                print!("\n+{:04X}: ", lo + i - (lo % 16) + (0));
            }
            let mark = if lo + i == off { ">" } else { " " };
            print!("{}{:02X} ", mark, b);
        }
        println!();
        let rva = site.expiry_fn.map(|f| f.0);
        println!("expiry_site_off=0x{:X} fn={:X?} kill={:X?}", off, rva, site.kill_fn);
    }
}
