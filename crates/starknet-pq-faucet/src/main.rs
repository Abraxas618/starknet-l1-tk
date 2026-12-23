//! `spq-faucet`: the faucet of a Starknet L1 test network. See `spq-faucet --help`.

use std::process::ExitCode;

use starknet_pq_faucet::{FAUCET_USAGE, FaucetCommand, parse_faucet_args, run_until_stopped};
use tokio::runtime::Runtime;
use tracing::Level;

fn main() -> ExitCode {
    let config = match parse_faucet_args(std::env::args_os().skip(1)) {
        Ok(FaucetCommand::Help) => {
            println!("{FAUCET_USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(FaucetCommand::Run(config)) => config,
        Err(error) => {
            eprintln!("{error}\n\n{FAUCET_USAGE}");
            return ExitCode::from(2);
        }
    };
    tracing_subscriber::fmt()
        .with_max_level(Level::INFO)
        .with_writer(std::io::stderr)
        .init();
    let stopped = match Runtime::new() {
        Ok(runtime) => runtime.block_on(run_until_stopped(config)),
        Err(error) => {
            eprintln!("runtime failed to start: {error}");
            return ExitCode::FAILURE;
        }
    };
    match stopped {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("spq-faucet stopped: {error}");
            ExitCode::FAILURE
        }
    }
}
