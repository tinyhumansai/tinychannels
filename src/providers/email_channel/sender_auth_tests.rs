use super::*;
use mail_parser::MessageParser;

const TRUSTED: &str = "mx.example.net";

fn verified(headers: &str) -> bool {
    let raw = format!("{headers}From: Alice <alice@example.com>\r\nSubject: Hi\r\n\r\nbody\r\n");
    let parsed = MessageParser::default().parse(raw.as_bytes()).unwrap();
    from_domain_verified(&parsed, "alice@example.com", TRUSTED)
}

#[test]
fn dmarc_pass_for_the_from_domain_is_accepted() {
    assert!(verified(
        "Authentication-Results: mx.example.net;\r\n dmarc=pass (p=reject) header.from=example.com\r\n"
    ));
    assert!(verified(
        "authentication-results: MX.EXAMPLE.NET 1; dmarc = pass header.from = \"Example.COM\"\r\n"
    ));
}

#[test]
fn dmarc_pass_for_another_domain_is_refused() {
    assert!(!verified(
        "Authentication-Results: mx.example.net; dmarc=pass header.from=evil.test\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; dmarc=pass\r\n"
    ));
}

#[test]
fn failing_or_missing_verdicts_are_refused() {
    assert!(!verified(""));
    assert!(!verified(
        "Authentication-Results: mx.example.net; none\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; dmarc=fail header.from=example.com;\r\n dkim=softfail header.d=example.com; spf=neutral smtp.mailfrom=example.com\r\n"
    ));
}

#[test]
fn a_verdict_from_an_untrusted_server_is_ignored() {
    assert!(!verified(
        "Authentication-Results: mx.evil.test; dmarc=pass header.from=example.com\r\n"
    ));
}

#[test]
fn only_the_topmost_header_counts() {
    assert!(!verified(
        "Authentication-Results: mx.example.net; dmarc=fail header.from=example.com\r\nAuthentication-Results: mx.example.net; dmarc=pass header.from=example.com\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: relay.other.test; dmarc=pass header.from=example.com\r\nAuthentication-Results: mx.example.net; dmarc=pass header.from=example.com\r\n"
    ));
}

#[test]
fn aligned_dkim_or_spf_passes_are_accepted() {
    assert!(verified(
        "Authentication-Results: mx.example.net; dkim=pass header.d=example.com header.s=s1\r\n"
    ));
    assert!(verified(
        "Authentication-Results: mx.example.net; dkim=pass header.i=@mail.example.com\r\n"
    ));
    assert!(verified(
        "Authentication-Results: mx.example.net; spf=pass smtp.mailfrom=bounce@bounces.example.com\r\n"
    ));
}

#[test]
fn unaligned_dkim_or_spf_passes_are_refused() {
    assert!(!verified(
        "Authentication-Results: mx.example.net; dkim=pass header.d=evil.test\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; dkim=pass header.d=com\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; spf=pass smtp.mailfrom=notexample.com\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; spf=pass (example.com) smtp.mailfrom=evil.test\r\n"
    ));
}

#[test]
fn quoted_and_commented_text_cannot_add_statements() {
    assert!(!verified(
        "Authentication-Results: mx.example.net; spf=fail reason=\"x; dmarc=pass header.from=example.com\"\r\n"
    ));
    assert!(!verified(
        "Authentication-Results: mx.example.net; spf=fail (x; dmarc=pass header.from=example.com)\r\n"
    ));
}

#[test]
fn a_quoted_value_ending_in_equals_does_not_absorb_the_next_property() {
    assert!(verified(
        "Authentication-Results: mx.example.net; dkim=pass reason=\"verified=\" header.d=example.com\r\n"
    ));
}
