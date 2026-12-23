use std::os::unix::ffi::OsStrExt;

use tracing::Level;

use super::*;

/// The target that jsonrpsee's server logs under.
const JSONRPSEE_SERVER: &str = "jsonrpsee-server";

#[test]
fn by_default_an_aborted_upload_is_not_logged() {
    for rust_log in [None, Some(""), Some(" "), Some(" , ")] {
        let filter = log_filter(rust_log.map(OsStr::new)).unwrap();
        assert!(!filter.would_enable(JSONRPSEE_SERVER, &Level::WARN));
        assert!(filter.would_enable(JSONRPSEE_SERVER, &Level::ERROR));
        assert!(filter.would_enable("faucet", &Level::INFO));
        assert!(!filter.would_enable("faucet", &Level::DEBUG));
    }
}

#[test]
fn rust_log_replaces_the_default() {
    for rust_log in ["warn,faucet=debug", " warn , faucet=debug, "] {
        let filter = log_filter(Some(OsStr::new(rust_log))).unwrap();
        assert!(filter.would_enable(JSONRPSEE_SERVER, &Level::WARN));
        assert!(!filter.would_enable(JSONRPSEE_SERVER, &Level::INFO));
        assert!(filter.would_enable("faucet", &Level::DEBUG));
    }
}

#[test]
fn refuses_a_level_that_does_not_exist() {
    let refused = log_filter(Some(OsStr::new("faucet=loud"))).unwrap_err();
    let reason = "faucet=loud".parse::<Targets>().unwrap_err().to_string();
    assert_eq!(refused, LogFilterError::Malformed(reason));
}

#[test]
fn refuses_a_value_that_is_not_utf_8() {
    let refused = log_filter(Some(OsStr::from_bytes(b"info\xff")));
    assert_eq!(refused.unwrap_err(), LogFilterError::NotUnicode);
}
