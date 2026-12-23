use core::fmt;
use std::ffi::OsStr;

use tracing_subscriber::filter::Targets;

/// What is logged unless `RUST_LOG` says otherwise. jsonrpsee warns of each upload that is aborted,
/// so any stranger could fill the log.
const DEFAULT_LOG_FILTER: &str = "info,jsonrpsee-server=error";

/// Which events the faucet logs: those that `rust_log`, the value of `RUST_LOG`, asks for, or the
/// default if it is not set or blank.
///
/// # Errors
///
/// See [`LogFilterError`].
pub fn log_filter(rust_log: Option<&OsStr>) -> Result<Targets, LogFilterError> {
    let rust_log = rust_log
        .unwrap_or_default()
        .to_str()
        .ok_or(LogFilterError::NotUnicode)?;
    // `Targets` reads a blank name, or one with blanks around it, as a target, which no event has.
    let directives: Vec<&str> = rust_log
        .split(',')
        .map(str::trim)
        .filter(|directive| !directive.is_empty())
        .collect();
    let filter = if directives.is_empty() {
        DEFAULT_LOG_FILTER.to_owned()
    } else {
        directives.join(",")
    };
    filter
        .parse::<Targets>()
        .map_err(|error| LogFilterError::Malformed(error.to_string()))
}

/// Why `RUST_LOG` is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum LogFilterError {
    /// It is not UTF-8.
    NotUnicode,
    /// It is not a list of `LEVEL` or `TARGET=LEVEL`, with what the parser says of it.
    Malformed(String),
}

impl fmt::Display for LogFilterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUnicode => formatter.write_str("RUST_LOG is not UTF-8"),
            Self::Malformed(reason) => {
                write!(
                    formatter,
                    "RUST_LOG is not a list of LEVEL or TARGET=LEVEL: {reason}"
                )
            }
        }
    }
}

impl std::error::Error for LogFilterError {}

#[cfg(test)]
#[path = "log_filter_test.rs"]
mod log_filter_test;
