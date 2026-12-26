//! treesize – Baumstruktur mit Dateigrößen.
//!
//! Ein einzelnes Binary: im echten Terminal startet eine interaktive TUI,
//! bei einer Pipe/einem Redirect die Textausgabe (wie `git`/`ls`).

mod cli;
mod size;
mod text;
mod tui;

use std::io::IsTerminal;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let opts = match cli::parse(&args) {
        cli::Parsed::Help => {
            print!("{}", cli::HELP);
            return;
        }
        cli::Parsed::Version => {
            println!("{}", cli::VERSION);
            return;
        }
        cli::Parsed::Error(msg) => {
            eprintln!("treesize: {msg}");
            std::process::exit(1);
        }
        cli::Parsed::Run(opts) => opts,
    };

    // TUI nur bei echtem Terminal und ohne erzwungene Textausgabe.
    let use_tui = !opts.no_tui
        && !opts.summary_only
        && std::env::var_os("TREESIZE_NO_TUI").is_none()
        && std::io::stdout().is_terminal();

    if use_tui {
        if let Err(err) = tui::run(&opts) {
            eprintln!("treesize: {err}");
            std::process::exit(1);
        }
    } else {
        text::run(&opts);
    }
}
