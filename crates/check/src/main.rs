//! `subline-check`: drives and checks a running subline from outside, through the same paths a
//! person and real clients use.

mod gestures;
mod inject;
mod live;
mod lock;
mod pen;
mod toplevels;
mod uinput;

const USAGE: &str = "usage: subline-check live ...       check a running session (see `live --help`)
       subline-check inject ...     touches and keys through uinput
       subline-check lock [--seconds S]  lock the session and unlock it again
       subline-check pen ...        how long a pen's sample takes to reach the screen (see `pen --help`)
       subline-check toplevels      the windows wlr-foreign-toplevel lists, as JSON";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("live") if args.get(1).is_some_and(|a| a == "--help") => Err(live::USAGE.into()),
        Some("live") => live::run(&args[1..]),
        Some("inject") if args.len() == 1 => Err(inject::USAGE.into()),
        Some("inject") => inject::run(&args[1..]),
        Some("lock") => lock::run(&args[1..]),
        Some("pen") if args.get(1).is_some_and(|a| a == "--help") => Err(pen::USAGE.into()),
        Some("pen") => pen::run(&args[1..]),
        Some("toplevels") => {
            toplevels::list().map(|t| println!("{}", serde_json::to_string_pretty(&t).unwrap()))
        }
        _ => Err(USAGE.into()),
    };
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(2);
    }
}
