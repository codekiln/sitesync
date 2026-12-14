#![forbid(unsafe_code)]
//! The `sitesync` command. It parses arguments, calls the SDK and prints.

use std::process::ExitCode;

const HELP: &str = "\
sitesync: publish one web application to several hosts and keep its readers' data in git

Usage: sitesync <command>

Commands:
  help      Print this help

Options:
  -h, --help     Print this help
  -V, --version  Print the version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("help" | "-h" | "--help") => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("sitesync {}", sitesync_sdk::VERSION);
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("sitesync: unknown command {other:?}\n\n{HELP}");
            ExitCode::from(2)
        }
    }
}
