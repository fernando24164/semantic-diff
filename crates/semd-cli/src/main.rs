//! `semd` binary: parse args, wire crates, map exit codes.

#![forbid(unsafe_code)]

mod app;
mod args;
mod config_load;
mod exit;
mod logging;

use clap::Parser as _;

fn main() {
    std::process::exit(app::run(args::Cli::parse()));
}
