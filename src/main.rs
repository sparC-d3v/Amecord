mod actions;
mod cfg;
mod detect;
mod discord;
mod font;
mod inject;
mod logger;
mod pe;
mod prefs;
mod sidecar;
mod sqlite;
mod widget;
mod win;

use std::path::PathBuf;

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
            | "messagelogger" | "inject" => cmd = a.clone(),
            "on" | "off" if matches!(cmd.as_str(), "dev" | "premium" | "log" | "gate" | "killswitch" | "messagelogger") => {
                arg_val = Some(a.clone());
            }
            "list" | "reset" if cmd == "font" => arg_val = Some(a.clone()),
            _ if (cmd == "font") && (arg_val.is_none() || !a.starts_with("--")) => {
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
                eprintln!("usage: amecord [status|patch|unpatch|gate|dev|killswitch|premium|messagelogger|font|start|inject|panel|log|widget] [on|off|<family>]");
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
        "prefs-restore" => actions::prefs_restore(&exe, &opts),
        "panel" => widget::log_panel(),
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
