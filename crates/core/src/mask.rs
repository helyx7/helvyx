//! Hiding feed URLs. ICS feed URLs embed access tokens (a `?authtoken=`, a
//! `/cal/<token>/` path, `user:pass@`, a `#fragment`): error texts and API
//! answers only ever show the host.

use crate::lang::tr;

/// `webcal://` (Outlook, Apple) is plain HTTPS underneath.
fn https_form(url: &str) -> String {
    match url.get(..9).filter(|p| p.eq_ignore_ascii_case("webcal://")) {
        Some(_) => format!("https://{}", &url[9..]),
        None => url.to_string(),
    }
}

/// Host-only hint of a feed URL: `moodle.example.ch/…`. Path, query, fragment
/// and credentials are dropped.
pub fn url_hint(url: &str) -> String {
    match url::Url::parse(&https_form(url)) {
        Ok(u) => match u.host_str() {
            Some(host) => format!("{host}/…"),
            None => tr("hidden address", "adresse masquée").into(),
        },
        Err(_) => tr("hidden address", "adresse masquée").into(),
    }
}

/// Replace every URL in a free-text message by its host hint. Used on error
/// texts before they are stored or returned. Scheme match ignores case.
pub fn mask_urls(text: &str) -> String {
    // ASCII lowercase keeps byte offsets identical to `text`.
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    loop {
        let next = ["https://", "http://", "webcal://"]
            .iter()
            .filter_map(|p| lower[pos..].find(p))
            .min();
        let Some(rel) = next else {
            out.push_str(&text[pos..]);
            return out;
        };
        let start = pos + rel;
        out.push_str(&text[pos..start]);
        let tail = &text[start..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | '"' | '\'' | '>' | ']'))
            .unwrap_or(tail.len());
        out.push_str(&url_hint(&tail[..end]));
        pos = start + end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_keep_only_the_host() {
        assert_eq!(
            url_hint("https://moodle.ex.ch/calendar/export.php?authtoken=SECRET"),
            "moodle.ex.ch/…"
        );
        assert_eq!(url_hint("webcal://o.ex.com/x/ABC.ics"), "o.ex.com/…");
        assert_eq!(url_hint("pas une url"), "hidden address");
    }

    #[test]
    fn credentials_path_tokens_and_fragments_never_survive() {
        for (raw, leaked) in [
            ("échec https://bob:hunter2@cal.ex.ch/a.ics fini", "hunter2"),
            (
                "échec https://cal.ex.ch/cal/TOKEN123/feed.ics fini",
                "TOKEN123",
            ),
            ("échec https://cal.ex.ch/a.ics#FRAG456 fini", "FRAG456"),
            (
                "échec (https://cal.ex.ch/x?authtoken=SECRET&a=b): délai",
                "SECRET",
            ),
            ("échec HTTPS://cal.ex.ch/TOKEN789 fini", "TOKEN789"),
            ("échec Webcal://cal.ex.ch/TOKEN000.ics fini", "TOKEN000"),
        ] {
            let masked = mask_urls(raw);
            assert!(!masked.contains(leaked), "{raw} -> {masked}");
            assert!(masked.contains("cal.ex.ch/…"), "{raw} -> {masked}");
            assert!(masked.starts_with("échec "), "{masked}");
        }
    }

    #[test]
    fn text_without_a_url_is_untouched_and_several_urls_are_all_masked() {
        assert_eq!(mask_urls("rien à masquer"), "rien à masquer");
        let m = mask_urls("a https://x.ch/T1 b http://y.ch/T2 c");
        assert_eq!(m, "a x.ch/… b y.ch/… c");
    }
}
