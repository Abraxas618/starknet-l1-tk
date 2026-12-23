use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::header::{
    ALLOW, CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS,
};
use http::{HeaderValue, Method, StatusCode};
use jsonrpsee::server::{HttpBody, HttpResponse};
use sha2::{Digest, Sha256};

use crate::WalletUrl;
use crate::payout_queue::PAYOUT_STRK;

/// The path of the page.
pub(crate) const PAGE_PATH: &str = "/";
/// The page, with [`PAYOUT_AMOUNT_MARKER`] where it names what one payout pays and
/// [`WALLET_LINK_MARKER`] where its link to a wallet goes.
const PAGE_TEMPLATE: &str = include_str!("faucet_page.html");
const PAYOUT_AMOUNT_MARKER: &str = "<!-- payout-amount -->";
const WALLET_LINK_MARKER: &str = "<!-- wallet-link -->";

/// The web page that asks the faucet for a payout. It is one file: its style and script are in it,
/// and it calls the faucet's methods and nothing else.
pub(crate) struct FaucetPage {
    html: String,
    /// Lets the browser run the page's own style and script, and call the server the page came
    /// from. Everything else is refused.
    content_security_policy: HeaderValue,
}

impl FaucetPage {
    /// The page, with a link to `wallet_url` for a visitor who has no address yet, if it is given.
    pub(crate) fn new(wallet_url: Option<&WalletUrl>) -> Self {
        let wallet_link = wallet_url.map_or_else(String::new, |url| {
            let url = escape_html(url.as_str());
            format!(" No address yet? <a href=\"{url}\">Create one in the demo wallet</a>")
        });
        let html = PAGE_TEMPLATE
            .replace(PAYOUT_AMOUNT_MARKER, &format!("{PAYOUT_STRK} STRK"))
            .replace(WALLET_LINK_MARKER, &wallet_link);
        let style_hash = csp_hash(element_text(&html, "style"));
        let script_hash = csp_hash(element_text(&html, "script"));
        let policy = format!(
            "default-src 'none'; style-src {style_hash}; script-src {script_hash}; \
             connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        );
        Self {
            html,
            content_security_policy: HeaderValue::from_str(&policy)
                .expect("base64 and the text above are visible ASCII"),
        }
    }

    /// The answer to a request for the page with `method`. The server leaves out the body of an
    /// answer to `HEAD`.
    pub(crate) fn answer(&self, method: &Method) -> HttpResponse {
        if method != Method::GET && method != Method::HEAD {
            let mut response = HttpResponse::new(HttpBody::empty());
            *response.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
            response
                .headers_mut()
                .insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
            return response;
        }
        let mut response = HttpResponse::new(HttpBody::from(self.html.clone()));
        let headers = response.headers_mut();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        headers.insert(
            CONTENT_SECURITY_POLICY,
            self.content_security_policy.clone(),
        );
        // Another version of the faucet may bring another page.
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        response
    }
}

/// `text` as the value of a quoted HTML attribute.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The text of the one element `tag` of the page `html`, whose start tag has no attribute.
fn element_text<'a>(html: &'a str, tag: &str) -> &'a str {
    html.split_once(&format!("<{tag}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{tag}>")))
        .map(|(text, _)| text)
        .expect("the page has its style and its script")
}

/// The source that allows an inline style or script with exactly `text` (Content Security Policy
/// Level 3, section 2.3.1, `hash-source`).
fn csp_hash(text: &str) -> String {
    format!("'sha256-{}'", STANDARD.encode(Sha256::digest(text)))
}

#[cfg(test)]
#[path = "faucet_page_test.rs"]
mod faucet_page_test;
