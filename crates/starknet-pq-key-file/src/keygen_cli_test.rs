use std::ffi::OsString;
use std::io;

use starknet_pq_ledger_core::SignatureScheme;

use super::{KeygenError, run_keygen};
use crate::account_key_file::{AccountKeyFile, KeyFileError};

/// What a command wrote, and how it ended.
struct Outcome {
    result: Result<(), KeygenError>,
    stdout: String,
    stderr: String,
}

fn keygen(args: &[&str], stdin: &str, stdout_is_terminal: bool) -> Outcome {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let result = run_keygen(
        &args,
        &mut stdin.as_bytes(),
        &mut stdout,
        &mut stderr,
        stdout_is_terminal,
    );
    Outcome {
        result,
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
    }
}

/// The key line a command wrote, and the line `address` prints for it.
fn key_and_address(args: &[&str]) -> (AccountKeyFile, String) {
    let made = keygen(args, "", false);
    made.result.unwrap();
    let address = keygen(&["address"], &made.stdout, false);
    address.result.unwrap();
    (AccountKeyFile::parse(&made.stdout).unwrap(), address.stdout)
}

#[test]
fn a_new_key_is_written_to_stdout_and_its_address_to_stderr() {
    for scheme in SignatureScheme::ALL {
        let made = keygen(&["--scheme", scheme.name()], "", false);
        made.result.unwrap();
        let key = AccountKeyFile::parse(&made.stdout).unwrap().signing_key();
        assert_eq!(key.scheme(), scheme);
        assert_eq!(made.stderr, format!("address 0x{}\n", key.address()));

        let address = keygen(&["address"], &made.stdout, false);
        address.result.unwrap();
        assert_eq!(address.stdout, made.stderr);
        assert_eq!(address.stderr, "");
    }
}

#[test]
fn a_new_key_is_of_the_proven_scheme_by_default() {
    let (key_file, _) = key_and_address(&[]);
    assert_eq!(
        key_file.signing_key().scheme(),
        SignatureScheme::SlhBlake2s128s
    );
}

#[test]
fn a_scheme_is_named_in_any_case() {
    let made = keygen(&["--scheme", "slh-dsa-sha2-128f"], "", false);
    made.result.unwrap();
    let key_file = AccountKeyFile::parse(&made.stdout).unwrap();
    assert_eq!(
        key_file.signing_key().scheme(),
        SignatureScheme::SlhDsaSha2_128f
    );
}

#[test]
fn a_devnet_key_has_the_address_the_genesis_funds() {
    // The pins of `funded_keys_have_the_pinned_addresses` in starknet-pq-devnet: SNL1_DEVNET,
    // account 0 of the scheme.
    let devnet = ["devnet", "--chain-id", "SNL1_DEVNET", "--scheme-index", "0"];
    let (_, address) = key_and_address(&[&devnet[..], &["--scheme", "SLH-DSA-SHA2-128s"]].concat());
    assert_eq!(
        address,
        "address 0x379644af45a091c91af86d962cfd8cd593f2508a1c96f4ee7f27adff6f7f985d\n"
    );
    let (_, address) = key_and_address(&devnet);
    assert_eq!(
        address,
        "address 0x2a10601f03a0bc715ce1a050d1d9d19f8f06ede5de71bab42b03a9e81ce86288\n"
    );
}

#[test]
fn no_key_is_written_to_a_terminal() {
    for args in [
        &[][..],
        &["devnet", "--chain-id", "SNL1_DEVNET", "--scheme-index", "0"],
    ] {
        let refused = keygen(args, "", true);
        let Err(error @ KeygenError::TerminalStdout) = refused.result else {
            panic!("a key was made for a terminal");
        };
        assert_eq!(
            error.to_string(),
            "the key goes to stdout: pipe it into the secret store"
        );
        assert_eq!(refused.stdout, "");
        assert_eq!(refused.stderr, "");
    }
}

#[test]
fn an_address_is_printed_to_a_terminal() {
    let made = keygen(&[], "", false);
    made.result.unwrap();
    let address = keygen(&["address"], &made.stdout, true);
    address.result.unwrap();
    assert_eq!(address.stdout, made.stderr);
}

#[test]
fn a_command_line_that_is_not_of_the_usage_is_refused_without_repeating_it() {
    for args in [
        &["SECRETWORD"][..],
        &["--scheme"],
        &["--scheme", "SECRETWORD"],
        &["address", "SECRETWORD"],
        &["devnet", "--chain-id", "SNL1_DEVNET"],
        &["devnet", "--chain-id", "bad-id", "--scheme-index", "0"],
        &[
            "devnet",
            "--chain-id",
            "SNL1_DEVNET",
            "--scheme-index",
            "-1",
        ],
        &[
            "devnet",
            "--chain-id",
            "SNL1_DEVNET",
            "--chain-id",
            "SNL1_TESTNET",
            "--scheme-index",
            "0",
        ],
        &["--chain-id", "SNL1_DEVNET"],
    ] {
        let refused = keygen(args, "", false);
        let Err(error @ KeygenError::Usage) = refused.result else {
            panic!("{args:?} was not refused as usage");
        };
        assert!(!error.to_string().contains("SECRETWORD"));
        assert_eq!(refused.stdout, "");
        assert_eq!(refused.stderr, "");
    }
}

#[test]
fn address_reads_no_more_than_a_key_file_may_hold() {
    let refused = keygen(&["address"], &"a".repeat(1025), false);
    assert!(matches!(
        refused.result,
        Err(KeygenError::KeyFile(KeyFileError::TooLong))
    ));
    assert_eq!(refused.stdout, "");
}

/// A pipe whose reader is gone.
struct ClosedPipe;

impl io::Write for ClosedPipe {
    fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn no_address_is_shown_for_a_key_that_was_not_written() {
    let mut stderr = Vec::new();
    let result = run_keygen(&[], &mut io::empty(), &mut ClosedPipe, &mut stderr, false);
    assert!(matches!(result, Err(KeygenError::Output(_))));
    assert_eq!(stderr, b"");
}
