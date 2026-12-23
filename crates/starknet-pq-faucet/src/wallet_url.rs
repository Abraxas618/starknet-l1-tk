use core::fmt;
use core::str::FromStr;

use http::Uri;

/// The hosts that plain `http` may name: this machine.
const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// The page of a wallet, which the faucet's page links to: an `https` URL, or an `http` one of this
/// machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletUrl(String);

impl WalletUrl {
    /// The URL as it was given. It may hold characters that HTML gives a meaning.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for WalletUrl {
    type Err = WalletUrlError;

    fn from_str(url: &str) -> Result<Self, WalletUrlError> {
        let uri: Uri = url.parse().map_err(|_| WalletUrlError::NotAUrl)?;
        // The parser drops a fragment without a look at it.
        if !url.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(WalletUrlError::NotAUrl);
        }
        let host = uri.host().unwrap_or_default();
        match uri.scheme_str() {
            Some("https") => {}
            Some("http") if LOCAL_HOSTS.contains(&host) => {}
            _ => return Err(WalletUrlError::NotSecure),
        }
        // Nothing stands beside the host but a port: no user, and none of the other text that the
        // parser lets through in a port's place.
        let host_and_port = match uri.port_u16() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        };
        if host.is_empty()
            || uri.authority().map(|authority| authority.as_str()) != Some(&host_and_port)
        {
            return Err(WalletUrlError::NotAUrl);
        }
        Ok(Self(url.to_owned()))
    }
}

/// Why a string is not a [`WalletUrl`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalletUrlError {
    /// It is not a URL, or its host is missing or has more than a port beside it.
    NotAUrl,
    /// It is neither `https` nor `http` on this machine.
    NotSecure,
}

impl fmt::Display for WalletUrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotAUrl => "not a URL of the form https://HOST[:PORT][/PATH]",
            Self::NotSecure => "it must be https, or http on localhost",
        })
    }
}

impl std::error::Error for WalletUrlError {}

#[cfg(test)]
#[path = "wallet_url_test.rs"]
mod wallet_url_test;
