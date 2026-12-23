use super::*;

#[test]
fn takes_https_and_http_on_this_machine_as_they_are_given() {
    for url in [
        "https://wallet.example.com",
        "https://wallet.example.com:8443/new?network=testnet&from=faucet#account",
        "http://localhost:3000/",
        "http://127.0.0.1:3000",
        "http://[::1]:3000",
    ] {
        assert_eq!(url.parse::<WalletUrl>().unwrap().as_str(), url);
    }
}

#[test]
fn refuses_plain_http_elsewhere_and_other_schemes() {
    for url in [
        "http://wallet.example.com",
        "http://localhost.example.com",
        "http://127.0.0.1.example.com/",
        "http://127.0.0.2/",
        "http://localhost@example.com/",
        "ftp://wallet.example.com",
        "javascript:alert(1)",
        "wallet.example.com",
        "/wallet",
        "//wallet.example.com",
    ] {
        assert_eq!(
            url.parse::<WalletUrl>(),
            Err(WalletUrlError::NotSecure),
            "{url}"
        );
    }
}

#[test]
fn refuses_what_is_not_a_plain_url() {
    for url in [
        "",
        "https://",
        "https:///wallet",
        "https://:443/",
        "data:text/html,wallet",
        "https://user@wallet.example.com",
        "https://user:password@wallet.example.com/",
        "https://wallet.example.com:",
        "https://wallet.example.com:port",
        "https://wallet.example.com:65536",
        "https://wallet.example.com\\@example.org/",
        "https://wallet example.com",
        " https://wallet.example.com",
        "https://wallet.example.com/\n",
        "https://wallet.example.com/#a b",
        "https://wallet.example.com/\u{e9}",
        "http://user@localhost/",
    ] {
        assert_eq!(
            url.parse::<WalletUrl>(),
            Err(WalletUrlError::NotAUrl),
            "{url}"
        );
    }
}
