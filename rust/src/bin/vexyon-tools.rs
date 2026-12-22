use vexyon_tools::{find, util, APPLETS};

fn main() {
    let mut args = util::args();
    let me = args.first().map(|a| util::basename(a).to_string()).unwrap_or_default();
    args.drain(..args.len().min(1));
    // nixpkgs' wrappers rename the real program to ".NAME-wrapped"
    let me = me.trim_start_matches('.').trim_end_matches("-wrapped").to_string();
    if let Some(run) = find(&me) {
        std::process::exit(run(args));
    }
    match args.first().map(String::as_str) {
        Some("--list") => {
            for (n, _) in APPLETS {
                println!("{n}");
            }
        }
        Some("--version") => println!("vexyon-tools {}", env!("CARGO_PKG_VERSION")),
        Some(n) if find(n).is_some() => {
            let run = find(n).unwrap();
            std::process::exit(run(args[1..].to_vec()));
        }
        _ => {
            eprintln!("usage: vexyon-tools --list | --version | HELPER ARGS…");
            std::process::exit(2);
        }
    }
}
