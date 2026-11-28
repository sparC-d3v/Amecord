mod actions;
mod detect;
mod discord;
mod pe;
mod sidecar;
mod widget;
mod win;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut cmd = "status".to_string();
    let mut exe: Option<PathBuf> = None;
    let mut msg = String::new();
    let mut opts = actions::Opts { no_kill: false, no_launch: false };
    let mut it = args.iter().skip(1).peekable();
    let mut pending: Option<String> = None;
    while let Some(a) = pending.take().or_else(|| it.next().cloned()) {
        let a = a;
        match a.as_str() {
            "status" | "patch" | "unpatch" | "widget" => cmd = a.clone(),
            "--no-kill" => opts.no_kill = true,
            "--no-launch" => opts.no_launch = true,
            "--msg" => {
                // swallow everything up to the next flag so "Amecord patched ^^"
                // survives sloppy quoting
                let mut parts: Vec<String> = Vec::new();
                while let Some(next) = it.next() {
                    if next.starts_with("--") || next == "status" || next == "patch" || next == "unpatch" || next == "widget" {
                        // push back is impossible with a peephole iterator; stash and break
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
                eprintln!("usage: amecord [status|patch|unpatch|widget] [--exe <path>] [--no-kill] [--no-launch] [--msg <text>]");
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
        "widget" => widget::show(&msg),
        _ => unreachable!(),
    };
    if let Err(e) = r {
        eprintln!("[x] {}", e);
        std::process::exit(1);
    }
}
