// tiny sidecar that remembers what we changed, so unpatch can undo it.
// plain text on purpose, no json parsing needed.

use std::fs;
use std::path::Path;

pub struct Rec {
    pub name: String,
    pub off: usize,
    pub rva: u32,
    pub orig: Vec<u8>,
    pub new: Vec<u8>,
}

pub const SIDECAR: &str = "amecord.unpatch";
pub const LEGACY_SIDECAR: &str = "phoenix_gate_patcher.json";

pub fn sidecar_path(exe: &Path) -> std::path::PathBuf {
    exe.parent().unwrap().join(SIDECAR)
}

pub fn legacy_path(exe: &Path) -> std::path::PathBuf {
    exe.parent().unwrap().join(LEGACY_SIDECAR)
}

pub fn write(exe: &Path, recs: &[Rec]) -> std::io::Result<()> {
    let mut txt = String::from("amecord-unpatch-v1\n");
    txt.push_str(&format!("patched_at_unix={}\n", now_unix()));
    txt.push_str(&format!("exe_size={}\n", fs::metadata(exe)?.len()));
    for r in recs {
        txt.push_str(&format!(
            "patch={},offset={},rva={},orig={},new={}\n",
            r.name,
            r.off,
            r.rva,
            hex(&r.orig),
            hex(&r.new)
        ));
    }
    fs::write(sidecar_path(exe), txt)
}

pub fn read(exe: &Path) -> Option<Vec<Rec>> {
    if let Ok(txt) = fs::read_to_string(sidecar_path(exe)) {
        let recs = parse_own(&txt);
        if !recs.is_empty() {
            return Some(recs);
        }
    }
    if let Ok(txt) = fs::read_to_string(legacy_path(exe)) {
        let recs = parse_legacy(&txt);
        if !recs.is_empty() {
            return Some(recs);
        }
    }
    None
}

fn parse_own(txt: &str) -> Vec<Rec> {
    let mut recs = Vec::new();
    for line in txt.lines() {
        if !line.starts_with("patch=") {
            continue;
        }
        let mut name = String::new();
        let mut off = 0usize;
        let mut rva = 0u32;
        let (mut orig, mut new) = (Vec::new(), Vec::new());
        for part in line[6..].split(',') {
            let Some((k, v)) = part.split_once('=') else { continue };
            match k {
                "offset" => off = v.parse().unwrap_or(0),
                "rva" => rva = v.parse().unwrap_or(0),
                "orig" => orig = unhex(v).unwrap_or_default(),
                "new" => new = unhex(v).unwrap_or_default(),
                _ => name = k.to_string(),
            }
        }
        if !orig.is_empty() {
            recs.push(Rec { name, off, rva, orig, new });
        }
    }
    recs
}

// the json sidecar the first python version wrote; still readable
fn parse_legacy(txt: &str) -> Vec<Rec> {
    let mut recs = Vec::new();
    let b = txt.as_bytes();
    let mut i = 0;
    while let Some(p) = find_from(&b[i..], b"\"file_offset\":", 0) {
        let mut start = i + p + b"\"file_offset\":".len();
        while start < b.len() && (b[start] == b' ' || b[start] == b'\t') {
            start += 1;
        }
        let digits: String = b[start..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .map(|c| *c as char)
            .collect();
        let Ok(off) = digits.parse::<usize>() else { break };
        let Some(hp) = find_from(&b[start..], b"\"original_hex\": \"", 0) else { break };
        let hs = start + hp + b"\"original_hex\": \"".len();
        let Some(he) = find_from(&b[hs..], b"\"", 0) else { break };
        let Some(orig) = unhex(&txt[hs..hs + he]) else { break };
        let name = if recs.is_empty() { "variant-check" } else { "allowed-wrapper" };
        recs.push(Rec { name: name.into(), off, rva: 0, orig, new: Vec::new() });
        i = hs + he;
    }
    recs
}

fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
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

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{:02x}", x));
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
