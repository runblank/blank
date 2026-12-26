//! Runs Blank's server on a machine of its own.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next(), args.next(), args.next()) {
        (Some(flag), None, None) if flag == "--version" => {
            println!("blank-server {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        (Some(command), Some(path), None) if command == "run" => {
            match blank_server::run_machine(Path::new(&path)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("the Blank server stopped: {error:#}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: blank-server run <settings file>");
            ExitCode::FAILURE
        }
    }
}
