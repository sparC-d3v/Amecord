use amecord::{actions, inject, logger, recon, widget};
use std::path::PathBuf;

fn exe_offset(s: &str) -> usize {
    let s = s.trim().trim_start_matches("0x");
    usize::from_str_radix(s, 16).unwrap_or(0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut cmd = "status".to_string();
    let mut arg_val: Option<String> = None;
    let mut exe: Option<PathBuf> = None;
    let mut pid: Option<u32> = None;
    let mut msg = String::new();
    let mut banner = false;
    let mut in_app = false;
    let mut opts = actions::Opts { no_kill: false, no_launch: false, no_watch: false };
    let mut it = args.iter().skip(1).peekable();
    let mut pending: Option<String> = None;
    while let Some(a) = pending.take().or_else(|| it.next().cloned()) {
        match a.as_str() {
            "status" | "patch" | "unpatch" | "widget" | "dev" | "premium" | "start"
            | "prefs-restore" | "font" | "log" | "watch" | "panel" | "gate" | "killswitch"
            | "messagelogger" | "inject" | "xref" | "dump" | "settings" | "win-test"
            | "bfind" | "expiry" => cmd = a.clone(),
            "on" | "off" if matches!(cmd.as_str(), "dev" | "premium" | "log" | "gate" | "killswitch" | "messagelogger") => {
                arg_val = Some(a.clone());
            }
            "list" | "reset" if cmd == "font" => arg_val = Some(a.clone()),
            _ if (cmd == "font" || cmd == "xref" || cmd == "dump" || cmd == "bfind")
                && (arg_val.is_none() || !a.starts_with("--")) =>
            {
                let part = arg_val.take().unwrap_or_default();
                arg_val = Some(if part.is_empty() { a.clone() } else { format!("{} {}", part, a) });
            }
            "--no-kill" => opts.no_kill = true,
            "--no-launch" => opts.no_launch = true,
            "--no-watch" => opts.no_watch = true,
            "--banner" => banner = true,
            "--in-app" => in_app = true,
            "--msg" => {
                let mut parts: Vec<String> = Vec::new();
                while let Some(next) = it.next() {
                    if next.starts_with("--")
                        || matches!(
                            next.as_str(),
                            "status" | "patch" | "unpatch" | "widget" | "dev" | "premium" | "start"
                                | "prefs-restore" | "font" | "list" | "reset" | "on" | "off" | "inject"
                        )
                    {
                        pending = Some(next.clone());
                        break;
                    }
                    parts.push(next.clone());
                }
                msg = parts.join(" ");
            }
            "--exe" => exe = it.next().map(PathBuf::from),
            "--pid" => pid = it.next().and_then(|v| v.parse().ok()),
            _ => {
                eprintln!("unknown arg: {}", a);
                eprintln!("usage: amecord [status|patch|unpatch|gate|dev|killswitch|premium|messagelogger|font|start|inject|panel|log|widget|xref|dump] [on|off|<family>]");
                std::process::exit(2);
            }
        }
    }
    let default = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join(r"DiscordPhoenix\app\Discord.exe");
    let exe = exe.unwrap_or(default);

    let r = match cmd.as_str() {
        "status" => actions::status(&exe),
        "patch" => actions::patch(&exe, &opts),
        "unpatch" => actions::unpatch(&exe, &opts),
        "gate" | "dev" | "killswitch" | "premium" | "messagelogger" => {
            if arg_val.is_none() {
                println!("usage: amecord {} on|off", cmd);
                Ok(())
            } else {
                actions::toggle(&exe, &opts, cmd.as_str(), arg_val.as_deref() == Some("on"))
            }
        }
        "widget" => {
            if in_app {
                widget::banner_in_discord(&msg, 30_000)
            } else if banner {
                widget::banner(&msg)
            } else {
                widget::show(&msg)
            }
        }
        "font" => actions::font_cmd(&exe, &opts, arg_val.as_deref()),
        "start" => actions::start(&exe),
        "inject" => inject::inject(&exe, pid),
        "expiry" => match actions::refresh_expiry(&exe, &opts) {
            Ok(true) => {
                println!("[ok] build expiry pushed to year 2286 (+ status fn patched)");
                Ok(())
            }
            Ok(false) => {
                println!("[i] no commit_time found, nothing to do");
                Ok(())
            }
            Err(e) => Err(e),
        },
        "xref" => match arg_val.as_deref() {
            Some(s) => recon::xref(&exe, s),
            None => Err("usage: amecord xref <text>".into()),
        },
        "dump" => match arg_val.as_deref().and_then(|v| v.split_whitespace().next()) {
            Some(off) => {
                let len = arg_val
                    .as_deref()
                    .and_then(|v| v.split_whitespace().nth(1))
                    .and_then(|v| usize::from_str_radix(v.trim_start_matches("0x"), 16).ok())
                    .unwrap_or(0x80);
                recon::dump(&exe, exe_offset(off), len)
            }
            None => Err("usage: amecord dump <hex offset> [len]".into()),
        },
        "prefs-restore" => actions::prefs_restore(&exe, &opts),
        "panel" => widget::log_panel(),
        "settings" => widget::settings_panel(),
        "win-test" => widget::win_test(),
        "bfind" => match arg_val.as_deref() {
            Some(h) => recon::bfind(&exe, h),
            None => Err("usage: amecord bfind <hex>".into()),
        },
        "log" => match arg_val.as_deref() {
            Some("scan") => logger::scan_summary(&exe),
            Some("on") => logger::spawn_watcher(&exe),
            Some("off") => logger::stop_watcher(),
            _ => logger::view(50),
        },
        "watch" => logger::watch(&exe),
        _ => unreachable!(),
    };
    if let Err(e) = r {
        eprintln!("[x] {}", e);
        std::process::exit(1);
    }
}
