mod actions;
mod detect;
mod discord;
mod font;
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
    let mut msg = String::new();
    let mut banner = false;
    let mut in_app = false;
    let mut opts = actions::Opts { no_kill: false, no_launch: false };
    let mut it = args.iter().skip(1).peekable();
    let mut pending: Option<String> = None;
    while let Some(a) = pending.take().or_else(|| it.next().cloned()) {
        match a.as_str() {
            "status" | "patch" | "unpatch" | "widget" | "dev" | "premium" | "start"
            | "prefs-restore" | "font" | "log" | "watch" | "panel" => cmd = a.clone(),
            "on" | "off" if cmd == "dev" || cmd == "premium" || cmd == "log" => arg_val = Some(a.clone()),
            "list" | "reset" if cmd == "font" => arg_val = Some(a.clone()),
            "scan" if cmd == "log" => arg_val = Some(a.clone()),
            _ if cmd == "font" && (arg_val.is_none() || !a.starts_with("--")) => {
                // family names contain spaces: join everything non-flag
                let part = arg_val.take().unwrap_or_default();
                arg_val = Some(if part.is_empty() { a.clone() } else { format!("{} {}", part, a) });
            }
            "--no-kill" => opts.no_kill = true,
            "--no-launch" => opts.no_launch = true,
            "--banner" => banner = true,
            "--in-app" => in_app = true,
            "--msg" => {
                // swallow everything up to the next flag so "Amecord patched ^^"
                // survives sloppy quoting
                let mut parts: Vec<String> = Vec::new();
                while let Some(next) = it.next() {
                    if next.starts_with("--")
                        || matches!(
                            next.as_str(),
                            "status" | "patch" | "unpatch" | "widget" | "dev" | "premium" | "start"
                                | "prefs-restore" | "font" | "list" | "reset" | "on" | "off"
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
            _ => {
                eprintln!("unknown arg: {}", a);
                eprintln!("usage: amecord [status|patch|unpatch|premium|dev|font|start|panel|log|watch|widget|prefs-restore]");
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
        "widget" => {
            if in_app {
                widget::banner_in_discord(&msg, 30_000)
            } else if banner {
                widget::banner(&msg)
            } else {
                widget::show(&msg)
            }
        }
        "dev" => actions::dev(&exe, &opts, arg_val.as_deref()),
        "premium" => actions::premium(&exe, &opts, arg_val.as_deref()),
        "start" => actions::start(&exe),
        "prefs-restore" => actions::prefs_restore(&exe, &opts),
        "font" => actions::font_cmd(&exe, &opts, arg_val.as_deref()),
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
