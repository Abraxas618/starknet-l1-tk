use starknet_pq_json_rpc_client::json_rpc_endpoint::EndpointError;

use super::*;

const URL: &str = "http://127.0.0.1:9545/v0";
const WALLET: &str = "https://wallet.example.com/new";
/// What a person could paste in the place of a flag's value.
const KEY_LINE: &str = "SLH-BLAKE2s-128s 00112233";

fn parse(args: &[&str]) -> Result<FaucetCommand, FaucetCliError> {
    parse_faucet_args(args.iter().map(OsString::from))
}

fn error(args: &[&str]) -> Option<FaucetCliError> {
    parse(args).err()
}

#[test]
fn reads_every_flag() {
    let mut args = vec![
        "--key-file",
        "key",
        "--node-url",
        URL,
        "--listen",
        "0.0.0.0:80",
    ];
    for is_behind_load_balancer in [false, true] {
        if is_behind_load_balancer {
            args.push("--behind-load-balancer");
        }
        let Ok(FaucetCommand::Run(config)) = parse(&args) else {
            panic!("a complete command line runs the faucet");
        };
        assert_eq!(config.key_file, PathBuf::from("key"));
        assert_eq!(config.listen, "0.0.0.0:80".parse().unwrap());
        assert_eq!(config.is_behind_load_balancer, is_behind_load_balancer);
        assert_eq!(config.wallet_url, None);
    }
    args.extend(["--wallet-url", WALLET]);
    let Ok(FaucetCommand::Run(config)) = parse(&args) else {
        panic!("a complete command line runs the faucet");
    };
    assert_eq!(config.wallet_url, Some(WALLET.parse().unwrap()));
}

#[test]
fn refuses_a_command_line_without_a_needed_flag() {
    let flags = [
        ("--key-file", "key"),
        ("--node-url", URL),
        ("--listen", "[::1]:80"),
    ];
    for (missing, _) in flags {
        let args: Vec<&str> = flags
            .into_iter()
            .filter(|&(flag, _)| flag != missing)
            .flat_map(|(flag, value)| [flag, value])
            .collect();
        assert_eq!(
            error(&args),
            Some(FaucetCliError::MissingFlag { flag: missing })
        );
        assert_eq!(
            error(&[missing]),
            Some(FaucetCliError::MissingValue { flag: missing })
        );
    }
}

#[test]
fn refuses_what_it_does_not_know_without_repeating_it() {
    let cases = [
        (
            vec![KEY_LINE],
            FaucetCliError::UnknownArgument { position: 1 },
        ),
        (
            vec!["--key-file", "key", KEY_LINE],
            FaucetCliError::UnknownArgument { position: 3 },
        ),
        (vec!["--listen", KEY_LINE], FaucetCliError::NotAnAddress),
        (
            vec!["--node-url", KEY_LINE],
            FaucetCliError::NodeUrl(NodeUrlError::Url(EndpointError::NotAUrl)),
        ),
        (
            vec!["--wallet-url", KEY_LINE],
            FaucetCliError::WalletUrl(WalletUrlError::NotAUrl),
        ),
        (
            vec!["--wallet-url", "http://00112233.example.com/"],
            FaucetCliError::WalletUrl(WalletUrlError::NotSecure),
        ),
    ];
    for (args, expected) in cases {
        let error = error(&args).unwrap();
        assert_eq!(error, expected);
        assert!(!error.to_string().contains("00112233"), "{error}");
    }
}

#[test]
fn help_wins_over_what_follows_it() {
    assert!(matches!(
        parse(&["--help", "--nope"]),
        Ok(FaucetCommand::Help)
    ));
}
