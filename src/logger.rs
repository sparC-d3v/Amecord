// messagelogger (best effort): watches the client's message cache and keeps a
// copy of everything we saw, so deleted/edited messages stay readable.
// this reads the cache database from outside the process - messages that are
// created AND deleted between two polls inside a checkpoint window can be
// missed; the in-process loader will close that gap later.

use crate::sqlite::Reader;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn store_dir(exe: &Path) -> PathBuf {
    // DiscordPhoenix\store\<user id>\cache.sqlite
    let dir = exe.parent().unwrap().parent().unwrap().join("store");
    let mut found = None;
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path().join("cache.sqlite").exists() {
                found = Some(e.path());
                break;
            }
        }
    }
    found.unwrap_or(dir)
}

pub fn cache_db(exe: &Path) -> PathBuf {
    store_dir(exe).join("cache.sqlite")
}

#[derive(Clone)]
pub struct MsgRow {
    pub key: String,
    pub id: String,
    pub channel: String,
    pub author: String,
    pub content: String,
    pub edited: String,
}

/// extract a top level string field out of a json object (no serde).
/// builds a byte buffer so utf-8 content survives.
pub fn json_str_field(obj: &str, field: &str) -> String {
    json_str_field_bytes(obj.as_bytes(), format!("\"{}\":\"", field).as_bytes())
}

fn json_str_field_bytes(b: &[u8], pat: &[u8]) -> String {
    let Some(p) = find_sub(b, pat) else { return String::new() };
    let start = p + pat.len();
    let mut i = start;
    let mut out: Vec<u8> = Vec::new();
    while i < b.len() {
        match b[i] {
            b'"' => break,
            b'\\' => {
                if i + 1 < b.len() {
                    match b[i + 1] {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hex_end = (i + 6).min(b.len());
                            if let Ok(cp) = u32::from_str_radix(&String::from_utf8_lossy(&b[i + 2..hex_end]), 16) {
                                if let Some(c) = char::from_u32(cp) {
                                    let mut buf = [0u8; 4];
                                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                                }
                            }
                            i += 6;
                            continue;
                        }
                        other => out.push(other),
                    }
                    i += 2;
                } else {
                    break;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|i| &hay[*i..*i + needle.len()] == needle)
}

/// extract the "author":{"username":"..."} nested username
fn author_name(obj: &str) -> String {
    let b = obj.as_bytes();
    let Some(p) = find_sub(b, b"\"author\":{") else { return String::new() };
    // slice out the author object (brace matching)
    let start = p + b"\"author\":".len();
    let mut depth = 0usize;
    let mut end = b.len();
    for (i, c) in b[start..].iter().enumerate() {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = start + i + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let sub = &obj[start..end];
    json_str_field(sub, "username")
}

pub fn scan(exe: &Path) -> Result<Vec<MsgRow>, String> {
    let db = cache_db(exe);
    if !db.exists() {
        return Err(format!("cache not found: {}", db.display()));
    }
    let reader = Reader::open(&db, true)?;
    let rows = reader.read_kv_table("messages")?;
    let mut out = Vec::new();
    for (key, val) in rows {
        out.push(MsgRow {
            key: key.clone(),
            id: json_str_field(&val, "id"),
            channel: json_str_field(&val, "channel_id"),
            author: author_name(&val),
            content: json_str_field(&val, "content"),
            edited: json_str_field(&val, "edited_timestamp"),
        });
    }
    Ok(out)
}

fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn append_event(line: &str) -> Result<(), String> {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let path = PathBuf::from(dir).join(r"DiscordPhoenix\amelog.jsonl");
    let mut f = fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
    writeln!(f, "{}", line).map_err(|e| e.to_string())
}

pub fn watch_once(exe: &Path, shadow: &mut HashMap<String, String>) -> Result<usize, String> {
    let rows = scan(exe)?;
    let mut events = 0;
    let now = now_unix();
    for r in &rows {
        match shadow.get(&r.key) {
            None => {
                shadow.insert(r.key.clone(), r.content.clone());
                if !r.content.is_empty() || r.edited.is_empty() {
                    append_event(&format!(
                        "{{\"type\":\"sent\",\"at\":{},\"id\":\"{}\",\"channel\":\"{}\",\"author\":\"{}\",\"content\":\"{}\"}}",
                        now, json_escape(&r.id), json_escape(&r.channel), json_escape(&r.author), json_escape(&r.content)
                    ))?;
                    events += 1;
                }
            }
            Some(old) if *old != r.content => {
                append_event(&format!(
                    "{{\"type\":\"edited\",\"at\":{},\"id\":\"{}\",\"channel\":\"{}\",\"author\":\"{}\",\"old\":\"{}\",\"content\":\"{}\"}}",
                    now, json_escape(&r.id), json_escape(&r.channel), json_escape(&r.author), json_escape(old), json_escape(&r.content)
                ))?;
                shadow.insert(r.key.clone(), r.content.clone());
                events += 1;
            }
            _ => {}
        }
    }
    // deletions: keys in shadow that vanished from the live cache
    let live: std::collections::HashSet<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    let gone: Vec<String> = shadow
        .keys()
        .filter(|k| !live.contains(k.as_str()))
        .cloned()
        .collect();
    for k in gone {
        if let Some(content) = shadow.remove(&k) {
            append_event(&format!(
                "{{\"type\":\"deleted\",\"at\":{},\"key\":\"{}\",\"content\":\"{}\"}}",
                now, json_escape(&k), json_escape(&content)
            ))?;
            events += 1;
        }
    }
    Ok(events)
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn scan_summary(exe: &Path) -> Result<(), String> {    let rows = scan(exe)?;
    println!("cached messages: {}", rows.len());
    let with_content = rows.iter().filter(|r| !r.content.is_empty()).count();
    println!("with content    : {}", with_content);
    println!("channels        : {}", rows.iter().map(|r| r.channel.clone()).collect::<std::collections::HashSet<_>>().len());
    for r in rows.iter().rev().take(5) {
        println!("  [{}] {}: {}", r.author, r.channel, r.content.chars().take(60).collect::<String>());
    }
    Ok(())
}

pub fn view(count: usize) -> Result<(), String> {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let path = PathBuf::from(dir).join(r"DiscordPhoenix\amelog.jsonl");
    if !path.exists() {
        println!("no log yet (amelog.jsonl)");
        return Ok(());
    }
    let txt = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = txt.lines().collect();
    let start = lines.len().saturating_sub(count);
    for l in &lines[start..] {
        let t = json_str_field(l, "type");
        let at = json_str_field(l, "at");
        let author = json_str_field(l, "author");
        let id = json_str_field(l, "id");
        match t.as_str() {
            "deleted" => println!("[deleted] {}", json_str_field(l, "content")),
            "edited" => println!(
                "[edited] {} ({}): {} -> {}",
                author, id, json_str_field(l, "old"), json_str_field(l, "content")
            ),
            _ => println!(
                "[{}] {} ({}): {}",
                t, author, id, json_str_field(l, "content")
            ),
        }
        let _ = at;
    }
    Ok(())
}

pub fn watch(exe: &Path) -> Result<(), String> {
    let mut shadow: HashMap<String, String> = HashMap::new();
    loop {
        if let Err(e) = watch_once(exe, &mut shadow) {
            eprintln!("[watch] {}", e);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

// start the watcher so it outlives us: null stdio (a child holding our stdout
// pipe would keep whoever captured our output waiting forever) and try to
// break away from any job object that tracks the process tree
fn spawn_detached(me: &Path) -> std::io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    let base = || {
        let mut c = std::process::Command::new(me);
        c.arg("watch")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        c
    };
    match base().creation_flags(0x0800_0000 | 0x0100_0000).spawn() {
        Ok(c) => Ok(c), // NO_WINDOW | BREAKAWAY_FROM_JOB
        Err(_) => base().creation_flags(0x0800_0000).spawn(),
    }
}

pub fn spawn_watcher(exe: &Path) -> Result<(), String> {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let pidfile = PathBuf::from(dir).join(r"DiscordPhoenix\amelog.pid");
    if let Ok(txt) = fs::read_to_string(&pidfile) {
        if let Ok(pid) = txt.trim().parse::<u32>() {
            let alive = std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {}", pid), "/FO", "CSV", "/NH"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).contains("amecord"))
                .unwrap_or(false);
            if alive {
                return Ok(());
            }
        }
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // run the watcher from a stable copy so a cargo rebuild never fights the
    // running process over amecord.exe
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let watch_exe = PathBuf::from(dir).join(r"DiscordPhoenix\amecord_watch.exe");
    let src = if me.ends_with("amecord_watch.exe") {
        me.clone()
    } else {
        match fs::copy(&me, &watch_exe) {
            Ok(_) => watch_exe,
            Err(_) => me.clone(),
        }
    };
    let child = spawn_detached(&src).map_err(|e| format!("spawn: {}", e))?;
    fs::write(&pidfile, child.id().to_string()).ok();
    Ok(())
}

pub fn stop_watcher() -> Result<(), String> {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let pidfile = PathBuf::from(dir).join(r"DiscordPhoenix\amelog.pid");
    if let Ok(txt) = fs::read_to_string(&pidfile) {
        if let Ok(pid) = txt.trim().parse::<u32>() {
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
        let _ = fs::remove_file(&pidfile);
    }
    println!("[ok] watch stopped (if it was running)");
    Ok(())
}

/// the log file path
pub fn log_file() -> PathBuf {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    PathBuf::from(dir).join(r"DiscordPhoenix\amelog.jsonl")
}

/// watcher pid file
pub fn pid_file() -> PathBuf {
    let dir = std::env::var("LOCALAPPDATA").unwrap_or_default();
    PathBuf::from(dir).join(r"DiscordPhoenix\amelog.pid")
}

pub fn running() -> bool {
    if let Ok(txt) = fs::read_to_string(pid_file()) {
        if let Ok(pid) = txt.trim().parse::<u32>() {
            return std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {}", pid), "/FO", "CSV", "/NH"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).contains("amecord"))
                .unwrap_or(false);
        }
    }
    false
}

pub struct LogEvent {
    pub kind: String,
    pub author: String,
    pub content: String,
    pub id: String,
}

/// parse amelog.jsonl into events (oldest first)
pub fn read_events() -> Vec<LogEvent> {
    let mut out = Vec::new();
    let Ok(txt) = fs::read_to_string(log_file()) else { return out };
    for line in txt.lines() {
        if line.trim().is_empty() {
            continue;
        }
        out.push(LogEvent {
            kind: json_str_field(line, "type"),
            author: json_str_field(line, "author"),
            content: json_str_field(line, "content"),
            id: json_str_field(line, "id"),
        });
    }
    out
}
