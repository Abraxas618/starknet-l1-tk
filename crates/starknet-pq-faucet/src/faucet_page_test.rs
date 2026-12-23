use jsonrpsee::types::{ErrorObjectOwned, error::INVALID_PARAMS_CODE};
use starknet_pq_ledger_core::Amount;

use super::*;
use crate::{
    PAYOUT, PAYOUT_INTERVAL_SECS, PayoutRefusal, faucet_methods::PayoutStateName,
    payout_desk::RequestRefusal,
};

fn page_with(wallet_url: &str) -> FaucetPage {
    FaucetPage::new(Some(&wallet_url.parse().unwrap()))
}

/// The example of the specification (Content Security Policy Level 2, section 7.15.2).
#[test]
fn hashes_a_script_as_the_specification_does() {
    assert_eq!(
        csp_hash("alert('Hello, world.');"),
        "'sha256-qznLcsROx4GACP2dm0UCKCzCG+HiZ1guq6ZZDob/Tng='"
    );
}

#[test]
fn takes_the_text_between_an_elements_tags() {
    let html = "<p>a</p><style>\nb\n</style><script>c < d</script>";
    assert_eq!(element_text(html, "style"), "\nb\n");
    assert_eq!(element_text(html, "script"), "c < d");
}

/// The policy covers one style and one script, and no attribute that holds either.
#[test]
fn the_page_has_no_other_style_or_script_and_names_no_host() {
    let html = FaucetPage::new(None).html;
    for once in ["<style", "<style>", "<script", "<script>"] {
        assert_eq!(html.matches(once).count(), 1, "{once}");
    }
    for absent in [
        " style=",
        " onclick=",
        " onload=",
        "://",
        "src=",
        "url(",
        "@import",
        "<link",
        "<iframe",
        "innerHTML",
        "Storage",
        "cookie",
    ] {
        assert!(!html.contains(absent), "{absent}");
    }
}

#[test]
fn the_page_names_what_a_payout_pays() {
    assert_eq!(PAYOUT, Amount(10_000_000_000_000_000_000));
    let html = page_with("https://wallet.example.com/").html;
    assert!(html.contains("<h1>Get <span id=\"amount\">10 STRK</span></h1>"));
    assert!(html.contains(" id=\"get\">Get 10 STRK</button>"));
    for marker in [PAYOUT_AMOUNT_MARKER, WALLET_LINK_MARKER] {
        assert!(!html.contains(marker), "{marker}");
    }
}

#[test]
fn the_page_says_that_an_address_waits_a_day() {
    assert_eq!(PAYOUT_INTERVAL_SECS, 24 * 60 * 60);
    assert!(PAGE_TEMPLATE.contains("once a day per address."));
}

#[test]
fn the_page_has_a_message_for_every_refusal() {
    let refusal_codes = [
        RequestRefusal::Queue(PayoutRefusal::FaucetAddress),
        RequestRefusal::Queue(PayoutRefusal::QueueFull),
        RequestRefusal::ClientLimit,
        RequestRefusal::ClientUnknown,
    ]
    .map(|refusal| ErrorObjectOwned::from(refusal).code());
    for code in refusal_codes.into_iter().chain([INVALID_PARAMS_CODE]) {
        assert_eq!(
            PAGE_TEMPLATE.matches(&format!("\n  [{code}, \"")).count(),
            1,
            "{code}"
        );
    }
}

#[test]
fn the_page_names_the_payout_states_as_the_faucet_does() {
    let states = [
        PayoutStateName::Queued,
        PayoutStateName::Sent,
        PayoutStateName::Included,
    ];
    let names = serde_json::to_string(&states).unwrap().replace(',', ", ");
    assert!(
        PAGE_TEMPLATE.contains(&format!("const PAYOUT_STATES = {names};")),
        "{names}"
    );
}

#[test]
fn links_to_the_wallet_only_when_it_has_one() {
    assert_eq!(PAGE_TEMPLATE.matches(WALLET_LINK_MARKER).count(), 1);
    let without_wallet = FaucetPage::new(None).html;
    assert!(without_wallet.contains("<footer>Test tokens have no value.</footer>"));
    let with_wallet = page_with("https://wallet.example.com/new").html;
    assert!(with_wallet.contains(
        "<footer>Test tokens have no value. No address yet? \
         <a href=\"https://wallet.example.com/new\">\
         Create one in the demo wallet</a></footer>"
    ));
}

#[test]
fn the_wallets_url_cannot_leave_its_attribute() {
    assert_eq!(escape_html("&<>\"'a"), "&amp;&lt;&gt;&quot;&#39;a");
    // The fragment takes any visible character.
    let page = page_with("https://wallet.example.com/?a=1&b=2#\"><script>'");
    assert!(page.html.contains(
        "href=\"https://wallet.example.com/?a=1&amp;b=2#&quot;&gt;&lt;script&gt;&#39;\">Create"
    ));
    assert_eq!(
        page.content_security_policy,
        FaucetPage::new(None).content_security_policy
    );
}
