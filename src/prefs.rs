// device_prefs.json editor. the file is a flat json map of string -> json-string
// values; we only need to set/replace one key, so no real json parser.

use std::fs;
use std::path::PathBuf;

pub fn prefs_path() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join(r"DiscordPhoenix\device_prefs.json")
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

/// get the raw (unescaped) value text of a key, or None
pub fn get(key: &str) -> Option<String> {
    let txt = fs::read_to_string(prefs_path()).ok()?;
    let pat = format!("\"{}\"", key);
    let mut from = 0;
    loop {
        let p = txt[from..].find(&pat)? + from;
        // must be followed by ':' (skip whitespace)
        let after = &txt[p + pat.len()..];
        let trimmed = after.trim_start();
        if !trimmed.starts_with(':') {
            from = p + pat.len();
            continue;
        }
        let vstart = after.len() - trimmed.len() + 1; // index of first char after ':'
        let rest = &after[vstart..];
        let vtrim = rest.trim_start();
        let q = rest.len() - vtrim.len(); // offset of value in `after`
        let val_abs_start = p + pat.len() + q;
        let bytes = txt.as_bytes();
        if val_abs_start >= bytes.len() || bytes[val_abs_start] != b'"' {
            return None;
        }
        // scan to the closing unescaped quote
        let mut i = val_abs_start + 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => break,
                _ => i += 1,
            }
        }
        if i >= bytes.len() {
            return None;
        }
        let raw = &txt[val_abs_start + 1..i];
        // unescape
        let mut out = String::new();
        let mut cs = raw.chars();
        while let Some(c) = cs.next() {
            if c == '\\' {
                match cs.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => {}
                }
            } else {
                out.push(c);
            }
        }
        return Some(out);
    }
}

/// set key to the json-string `value` (stored as a json string)
pub fn set(key: &str, value: &str) -> Result<(), String> {
    let path = prefs_path();
    let txt = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let needle = format!("\"{}\"", key);
    let new_val_text = format!("\"{}\"", json_escape(value));

    let mut out = String::with_capacity(txt.len() + 64);
    let bytes = txt.as_bytes();
    let mut i = 0usize;
    let mut replaced = false;
    while i < bytes.len() {
        if bytes[i] == b'"' && txt[i..].starts_with(&needle) {
            // confirm it's a key (next non-ws char is ':')
            let mut j = i + needle.len();
            while j < bytes.len() && (bytes[j] as char).is_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b':' {
                out.push_str(&txt[i..j + 1]);
                // copy old value until its closing quote (respecting escapes)
                let mut k = j + 1;
                while k < bytes.len() && (bytes[k] as char).is_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'"' {
                    let mut m = k + 1;
                    while m < bytes.len() {
                        match bytes[m] {
                            b'\\' => m += 2,
                            b'"' => break,
                            _ => m += 1,
                        }
                    }
                    out.push_str(&new_val_text);
                    i = m + 1;
                    replaced = true;
                    continue;
                }
            }
            out.push_str(&txt[i..i + 1]);
            i += 1;
            continue;
        }
        out.push_str(&txt[i..i + 1]);
        i += 1;
    }

    if !replaced {
        // insert before the final '}'
        let close = out.rfind('}').ok_or("device_prefs.json: no closing brace")?;
        let head = out[..close].trim_end();
        let sep = if head.ends_with('{') { "\n" } else { ",\n" };
        out = format!("{}{}  \"{}\": {}\n", head, sep, key, new_val_text);
    }

    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, out).map_err(|e| format!("write: {}", e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
    Ok(())
}

/// remove a key entirely (used for overrides we want cleared)
pub fn remove(key: &str) -> Result<(), String> {
    let path = prefs_path();
    let txt = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let needle = format!("\"{}\"", key);
    let Some(p) = txt.find(&needle) else { return Ok(()) };

    // line start
    let line_start = txt[..p].rfind('\n').map(|n| n + 1).unwrap_or(0);
    // value end: first unescaped quote after the colon
    let bytes = txt.as_bytes();
    let mut i = p + needle.len();
    while i < bytes.len() && bytes[i] != b':' {
        i += 1;
    }
    while i < bytes.len() && (bytes[i] as char).is_whitespace() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'"' {
        i += 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => {
                    i += 1;
                    break;
                }
                _ => i += 1,
            }
        }
    }
    // eat trailing comma or keep it balanced: if next non-ws is ',', drop it
    while i < bytes.len() && (bytes[i] as char).is_whitespace() {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b',' {
        i += 1;
        while i < bytes.len() && ((bytes[i] as char) == '\r' || (bytes[i] as char) == '\n' || (bytes[i] as char) == ' ') {
            i += 1;
        }
    } else {
        // key was last in the object: drop the preceding comma instead
        let head = txt[..line_start].trim_end();
        if head.ends_with(',') {
            let cut = head.len() - 1;
            let out = format!("{}\n{}", &txt[..cut], &txt[i..]);
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, out).map_err(|e| format!("write: {}", e))?;
            fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
            return Ok(());
        }
    }
    let out = format!("{}{}", &txt[..line_start], &txt[i..]);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, out).map_err(|e| format!("write: {}", e))?;
    fs::rename(&tmp, &path).map_err(|e| format!("rename: {}", e))?;
    Ok(())
}
