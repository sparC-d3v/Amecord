mod actions;
mod detect;
mod discord;
mod pe;
mod sidecar;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut cmd = "status".to_string();
    let mut exe: Option<PathBuf> = None;
    let mut opts = actions::Opts { no_kill: false, no_launch: false };
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "status" | "patch" | "unpatch" => cmd = a.clone(),
            "--no-kill" => opts.no_kill = true,
            "--no-launch" => opts.no_launch = true,
            "--exe" => exe = it.next().map(PathBuf::from),
            _ => {
                eprintln!("unknown arg: {}", a);
                eprintln!("usage: amecord [status|patch|unpatch] [--exe <path>] [--no-kill] [--no-launch]");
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
        _ => unreachable!(),
    };
    if let Err(e) = r {
        eprintln!("[x] {}", e);
        std::process::exit(1);
    }
}
