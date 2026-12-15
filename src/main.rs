//! `pandion-server` entry point.

use std::process::ExitCode;

use pandion_server::{Command, help_text, parse_args};

fn main() -> ExitCode {
    match parse_args(std::env::args_os()) {
        Ok(Command::Run(settings)) => {
            let profile = settings
                .memory_profile
                .map_or("dev", |profile| profile.as_str());
            println!(
                "pandion-server {}: listen={} data_dir={} profile={} log={}",
                env!("CARGO_PKG_VERSION"),
                settings.listen,
                settings.data_dir.display(),
                profile,
                settings.log_filter.as_str(),
            );
            println!("stage composition is not implemented yet; see TODO.md");
            ExitCode::SUCCESS
        }
        Ok(Command::Help) => {
            println!("{}", help_text());
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("pandion-server {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}
