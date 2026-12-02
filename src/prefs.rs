// device_prefs.json editor.
//
// the file is a flat json object with one "key": <json value> per line, all
// values being json strings. we edit it line based (no real json parser) and
// always rebuild with correct commas + the closing brace. all functions take
// the discord data dir so tests on copied installs never touch the live file.

use std::fs;
use std::path::{Path, PathBuf};

pub fn prefs_file(dir: &Path) -> PathBuf {
    dir.join("device_prefs.json")
}

type Entry = (String, String); // (key, raw json value text)

fn parse_entries(txt: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for ln in txt.lines() {
        let s = ln.trim();
        if s.len() < 4 || !s.starts_with('"') {
            continue;
        }
        let Some(p) = s.find("\": ") else { continue };
        let key = s[1..p].to_string();
        let mut val = s[p + 3..].to_string();
        if val.ends_with(',') {
            val.pop();
        }
        out.push((key, val));
    }
    out
}

fn serialize(entries: &[Entry]) -> String {
    let mut out = String::from("{\n");
    for (i, (k, v)) in entries.iter().enumerate() {
        out.push_str(&format!("  \"{}\": {}{}\n", k, v, if i + 1 < entries.len() { "," } else { "" }));
    }
    out.push('}');
    out
}

fn read(dir: &Path) -> Result<Vec<Entry>, String> {
    let txt = fs::read_to_string(prefs_file(dir))
        .map_err(|e| format!("cannot read {}: {}", prefs_file(dir).display(), e))?;
    Ok(parse_entries(&txt))
}

fn write(dir: &Path, entries: &[Entry]) -> Result<(), String> {
    let path = prefs_file(dir);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serialize(entries)).map_err(|e| format!("write: {}", e))?;
    // the client keeps the file open for a bit around boot/shutdown; wait it out
    let mut last = String::new();
    for _ in 0..8 {
        match fs::rename(&tmp, &path) {
            Ok(()) => return Ok(()),
            Err(e) => last = format!("rename: {}", e),
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err(last)
}

pub fn get(dir: &Path, key: &str) -> Option<String> {
    read(dir)
        .ok()?
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| {
            // stored values are json strings; unwrap one level of quotes
            v.trim_matches('"').to_string()
        })
}

pub fn set(dir: &Path, key: &str, value: &str) -> Result<(), String> {
    let mut entries = read(dir)?;
    let val_text = format!("\"{}\"", json_escape(value));
    if let Some(e) = entries.iter_mut().find(|(k, _)| k == key) {
        e.1 = val_text;
    } else {
        entries.push((key.to_string(), val_text));
    }
    write(dir, &entries)
}

pub fn remove(dir: &Path, key: &str) -> Result<(), String> {
    let mut entries = read(dir)?;
    let before = entries.len();
    entries.retain(|(k, _)| k != key);
    if entries.len() == before {
        return Ok(());
    }
    write(dir, &entries)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}
