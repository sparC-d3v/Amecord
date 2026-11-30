use std::fs;
use std::path::{Path, PathBuf};

pub fn cfg_file(dir: &Path) -> PathBuf {
    dir.join("amecord.cfg")
}

#[derive(Clone)]
pub struct Cfg {
    pub gate: bool,
    pub dev: bool,
    pub killswitch: bool,
    pub premium: bool,
    pub messagelogger: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { gate: true, dev: true, killswitch: true, premium: true, messagelogger: true }
    }
}

pub fn read(dir: &Path) -> Cfg {
    let mut c = Cfg::default();
    let Ok(txt) = fs::read_to_string(cfg_file(dir)) else { return c };
    for line in txt.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let on = v.trim() == "on";
        match k.trim() {
            "gate" => c.gate = on,
            "dev" => c.dev = on,
            "killswitch" => c.killswitch = on,
            "premium" => c.premium = on,
            "messagelogger" => c.messagelogger = on,
            _ => {}
        }
    }
    c
}

pub fn write(dir: &Path, c: &Cfg) -> Result<(), String> {
    let txt = format!(
        "gate={}\ndev={}\nkillswitch={}\npremium={}\nmessagelogger={}\n",
        on(c.gate), on(c.dev), on(c.killswitch), on(c.premium), on(c.messagelogger)
    );
    fs::write(cfg_file(dir), txt).map_err(|e| e.to_string())
}

fn on(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}
