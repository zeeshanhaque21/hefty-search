//! Reproducer for the download URL and redirect policy gap.
//!
//! `docs/CONTRACTS.md` requires: "Allow downloads only from documented upstream HTTPS model/CDN
//! hosts, including verified redirect destinations."
//!
//! Before this policy existed, `download_one` contacted whatever host the manifest or a redirect
//! chain named. These tests are offline: a rejected URL must be refused by inspection alone, with no
//! socket opened, so an unsafe redirect is blocked *before* the request reaches a disallowed target.

use hefty_inference::url_policy::{PolicyDecision, UrlPolicy};

/// The single pinned distribution host used by the bundled manifest.
const UPSTREAM: &str = "https://huggingface.co";

fn policy() -> UrlPolicy {
    UrlPolicy::default()
}

/// Asserts a URL is refused, and that the message leaks neither credentials nor query secrets.
fn assert_refused(policy: &UrlPolicy, url: &str, expected_reason: &str) {
    match policy.check(url) {
        Ok(PolicyDecision::Allowed { .. }) => {
            panic!("{url} must be refused but was allowed")
        }
        Ok(PolicyDecision::Redirect { .. }) => {}
        Err(error) => {
            let message = error.message();
            assert!(
                message.contains(expected_reason),
                "reason for {url} should mention {expected_reason:?}, got: {message}"
            );
            // Redaction: no userinfo, no query string, no signature material in the message.
            for secret in ["secret", "token", "X-Amz-Signature", "Policy=", "sig=", "@"] {
                assert!(
                    !message.contains(secret),
                    "message for {url} leaks {secret:?}: {message}"
                );
            }
        }
    }
}

#[test]
fn approved_upstream_and_its_documented_cdn_are_allowed() {
    let policy = policy();
    for good in [
        "https://huggingface.co/Snowflake/snowflake-arctic-embed-m-v1.5/resolve/e58a8f/x/tokenizer.json",
        // Observed live redirect target for the pinned SigLIP files.
        "https://us.aws.cdn.hf.co/xet-bridge-us/67b91a/9c509?etag=abc",
        // Other documented Hugging Face storage/CDN hosts.
        "https://cdn-lfs.hf.co/repos/aa/bb",
        "https://cdn-lfs-us-1.hf.co/repos/aa/bb",
        "https://cas-bridge.xethub.hf.co/xet-bridge-us/aa",
        "https://hf.co/datasets/x/y",
    ] {
        assert!(
            policy.check(good).is_ok(),
            "{good} should be allowed: {:?}",
            policy.check(good)
        );
    }
}

#[test]
fn non_https_schemes_are_refused() {
    let policy = policy();
    assert_refused(&policy, "http://huggingface.co/a/b", "https");
    assert_refused(&policy, "ftp://huggingface.co/a/b", "https");
    assert_refused(&policy, "file:///etc/passwd", "https");
    assert_refused(&policy, "gopher://huggingface.co/x", "https");
}

#[test]
fn embedded_credentials_are_refused() {
    let policy = policy();
    assert_refused(&policy, "https://user@huggingface.co/a/b", "credential");
    assert_refused(
        &policy,
        "https://user:secret@huggingface.co/a/b",
        "credential",
    );
    assert_refused(
        &policy,
        "https://user:secret@huggingface.co:8443/a",
        "credential",
    );
}

#[test]
fn lookalike_hosts_are_refused() {
    let policy = policy();
    // Suffix and prefix confusion must not pass a naive ends_with check.
    assert_refused(
        &policy,
        "https://evil-huggingface.co/a/b",
        "not an approved host",
    );
    assert_refused(
        &policy,
        "https://huggingface.co.evil.example/a/b",
        "not an approved host",
    );
    assert_refused(&policy, "https://not-hf.co/a/b", "not an approved host");
    assert_refused(
        &policy,
        "https://hf.co.evil.example/a/b",
        "not an approved host",
    );
    assert_refused(&policy, "https://xhf.co/a/b", "not an approved host");
    assert_refused(
        &policy,
        "https://huggingface.co./a/b",
        "not an approved host",
    );
    // Userinfo tricks are refused on the host that would actually be contacted, which is the point:
    // the real destination here is evil.example, not the decoy in the userinfo field.
    assert_refused(
        &policy,
        "https://huggingface.co@evil.example/a/b",
        "evil.example",
    );
    assert_refused(
        &policy,
        "https://cdn-lfs.hf.co.evil.example/a",
        "not an approved host",
    );
}

#[test]
fn loopback_private_and_link_local_endpoints_are_refused() {
    let policy = policy();
    assert_refused(&policy, "https://localhost/a/b", "not an approved host");
    assert_refused(&policy, "https://localhost:443/a", "not an approved host");
    assert_refused(&policy, "https://127.0.0.1/a/b", "not an approved host");
    // Bracketed IPv6 literal: refused because it cannot be an approved DNS name.
    assert_refused(&policy, "https://[::1]/a/b", "approved");
    assert_refused(&policy, "https://10.0.0.5/a/b", "not an approved host");
    assert_refused(&policy, "https://192.168.1.10/a/b", "not an approved host");
    assert_refused(
        &policy,
        "https://169.254.169.254/latest/meta-data/",
        "not an approved host",
    );
    assert_refused(&policy, "https://0.0.0.0/a/b", "not an approved host");
}

#[test]
fn non_default_ports_are_refused() {
    let policy = policy();
    assert_refused(&policy, "https://huggingface.co:8443/a/b", "port");
    assert_refused(&policy, "https://huggingface.co:80/a/b", "port");
    assert_refused(&policy, "https://us.aws.cdn.hf.co:9000/x", "port");
    // An explicit 443 is the same endpoint and stays allowed.
    assert!(policy.check("https://huggingface.co:443/a/b").is_ok());
}

#[test]
fn malformed_urls_are_refused_without_panicking() {
    let policy = policy();
    for bad in [
        "",
        "not a url",
        "https://",
        "://huggingface.co",
        "https:///no-host",
        "https://huggingface.co:notaport/a",
        "huggingface.co/a/b",
        "https://[::1/a",
    ] {
        let outcome = policy.check(bad);
        assert!(outcome.is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn host_comparison_is_case_insensitive_and_dns_dot_bounded() {
    let policy = policy();
    assert!(policy.check("https://HuggingFace.co/a").is_ok());
    assert!(policy.check("https://US.AWS.CDN.HF.CO/a").is_ok());
    // A trailing dot is a distinct DNS name; refuse it rather than normalising silently.
    assert_refused(
        &policy,
        "https://us.aws.cdn.hf.co./a",
        "not an approved host",
    );
}

#[test]
fn redirect_policy_allows_only_approved_hosts_and_bounds_the_chain() {
    let policy = policy();

    // Approved CDN hop is followed.
    match policy.check_redirect(
        UPSTREAM,
        "https://us.aws.cdn.hf.co/xet-bridge-us/aa?etag=z",
        1,
    ) {
        Ok(PolicyDecision::Redirect { hops_remaining }) => {
            assert_eq!(hops_remaining, 4, "one hop consumed of a five-hop budget")
        }
        other => panic!("approved CDN redirect must be allowed, got {other:?}"),
    }

    // Cross-host hop to an unapproved host is refused.
    match policy.check_redirect(UPSTREAM, "https://evil.example/payload.bin", 1) {
        Ok(_) => panic!("unapproved redirect target must be refused"),
        Err(error) => assert!(
            error.message().contains("not an approved host"),
            "unexpected message: {}",
            error.message()
        ),
    }

    // Scheme downgrade mid-chain is refused even to an approved host.
    match policy.check_redirect(UPSTREAM, "http://huggingface.co/a", 1) {
        Ok(_) => panic!("downgrade must be refused"),
        Err(error) => assert!(error.message().contains("https"), "{}", error.message()),
    }

    // Budget exhaustion is refused rather than looping.
    match policy.check_redirect(UPSTREAM, "https://us.aws.cdn.hf.co/a", 99) {
        Ok(_) => panic!("exhausted redirect budget must be refused"),
        Err(error) => assert!(
            error.message().contains("redirect"),
            "unexpected message: {}",
            error.message()
        ),
    }
}

#[test]
fn redirect_messages_do_not_leak_signed_query_material() {
    let policy = policy();
    let error = policy
        .check_redirect(
            UPSTREAM,
            "https://cdn-lfs.hf.co.evil.example/x?X-Amz-Signature=deadbeef&token=abc123",
            1,
        )
        .expect_err("must refuse");
    let message = error.message();
    assert!(message.contains("cdn-lfs.hf.co.evil.example"), "{message}");
    for leak in ["deadbeef", "abc123", "X-Amz-Signature", "?"] {
        assert!(!message.contains(leak), "message leaks {leak:?}: {message}");
    }
}

#[test]
fn bundled_manifest_urls_satisfy_the_policy_before_any_network() {
    let manifest = hefty_inference::Manifest::bundled().expect("bundled manifest");
    let policy = policy();
    for spec in [&manifest.visual, &manifest.text] {
        for file in &spec.files {
            assert!(
                policy.check(&file.url).is_ok(),
                "pinned url rejected by policy: {} ({:?})",
                file.url,
                policy.check(&file.url)
            );
        }
    }
}

#[test]
fn manifest_validation_rejects_a_url_that_the_policy_refuses() {
    // A manifest is developer-authored but still untrusted input at runtime: it must not be able to
    // point the downloader at an arbitrary host, and it must fail before any socket is opened.
    let template =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/models/manifest.json"))
            .expect("bundled manifest file");

    // Take a real pinned url from the file rather than hardcoding it, so this test cannot silently
    // stop exercising anything if the manifest is repinned.
    let mut parsed: serde_json::Value =
        serde_json::from_str(&template).expect("bundled manifest parses");

    // Take a real pinned url from the file rather than hardcoding it, so this test cannot silently
    // stop exercising anything if the manifest is repinned.
    let original = parsed["visual"]["files"][0]["url"]
        .as_str()
        .expect("pinned url is a string")
        .to_string();
    assert!(
        template.contains(&original),
        "test bug: the needle url is not present in the manifest text"
    );

    for hostile in [
        "http://huggingface.co/x/tokenizer.json",
        "https://evil.example/x/tokenizer.json",
        "https://user:secret@huggingface.co/x/tokenizer.json",
        "https://127.0.0.1/x/tokenizer.json",
        "https://huggingface.co:8443/x/tokenizer.json",
        "https://evil-huggingface.co/x/tokenizer.json",
        "https://us.aws.cdn.hf.co.evil.example/x/tokenizer.json",
        "https://[::1]/x/tokenizer.json",
    ] {
        parsed["visual"]["files"][0]["url"] = serde_json::Value::String(hostile.to_string());
        let tampered = serde_json::to_string_pretty(&parsed).expect("tampered manifest serialises");
        // Assert the substitution really happened: `serde_json` may reformat or reorder keys, so a
        // bare text comparison against the template would pass even if the needle never landed.
        let reparsed: serde_json::Value =
            serde_json::from_str(&tampered).expect("tampered manifest is still valid JSON");
        assert_eq!(
            reparsed["visual"]["files"][0]["url"].as_str(),
            Some(hostile),
            "test bug: {hostile} was not substituted"
        );
        assert_ne!(original, hostile);
        let error = hefty_inference::Manifest::from_json(&tampered)
            .expect_err("a manifest with an unapproved url must be rejected");
        assert_eq!(
            error.code(),
            hefty_inference::ErrorCode::ManifestInvalid,
            "wrong code for {hostile}: {}",
            error.message()
        );
        // The message must not echo the hostile URL's secrets.
        assert!(!error.message().contains("secret"), "{}", error.message());
    }
}
