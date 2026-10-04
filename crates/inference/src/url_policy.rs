//! Allowlist policy for model download URLs and redirect destinations.
//!
//! `docs/CONTRACTS.md` requires: "Allow downloads only from documented upstream HTTPS model/CDN
//! hosts, including verified redirect destinations."
//!
//! This module is the single place that decides whether a URL may be contacted. It is pure
//! inspection: it opens no socket, resolves no name, and performs no DNS lookup, so a rejected URL
//! is refused before any request reaches a disallowed target.
//!
//! Host matching is exact, or a proper DNS label suffix of an approved domain. A naive `ends_with`
//! would accept `evil-huggingface.co`, `huggingface.co.evil.example`, and `not-hf.co`, so the
//! boundary is checked on a dot boundary explicitly.

use crate::error::{ErrorCode, InferenceError};

/// Hosts that may be contacted for a pinned model file.
///
/// Every entry is here because of observed or documented evidence, never because it looks like a
/// plausible sibling of an approved name. Guessing a hostname that no request has ever reached
/// would silently widen the grant the contract asks to be narrow.
///
/// Evidence, re-verifiable from this worktree:
///
/// - `huggingface.co` is the origin of every pinned URL in `models/manifest.json` and answers the
///   `/resolve/<revision>/` requests directly.
/// - `us.aws.cdn.hf.co` is the redirect target observed live for the pinned SigLIP 2 files
///   (`curl -D - --max-redirs 0` on each pinned URL returned `us.aws.cdn.hf.co/xet-bridge-us/...`).
/// - `hf.co` is Hugging Face's own apex; it resolves and answers with an HF redirect.
/// - `cdn-lfs.hf.co`, `cdn-lfs-us-1.hf.co`, and `cas-bridge.xethub.hf.co` are Hugging Face's
///   documented LFS/Xet storage endpoints; each resolves and answers from HF-owned infrastructure.
///
/// Regional variants of the Xet bridge that this crate has never been redirected to are *not*
/// listed. An unlisted region fails closed, and the fix is a deliberate one-line addition backed by
/// an observed redirect, not a wildcard.
///
/// A trailing dot or any other variation is refused rather than normalised, because a trailing dot
/// is a distinct DNS name and normalising would hide intent.
const APPROVED_HOSTS: &[&str] = &[
    // Origin that serves /resolve URLs and redirects.
    "huggingface.co",
    // Short apex used by some Hub links.
    "hf.co",
    // Documented Hugging Face LFS/CDN endpoints.
    "cdn-lfs.hf.co",
    "cdn-lfs-us-1.hf.co",
    "cas-bridge.xethub.hf.co",
    // Region-scoped Xet bridge, observed live for the pinned SigLIP files.
    "us.aws.cdn.hf.co",
];

/// Region labels observed on the `<region>.aws.cdn.hf.co` bridge.
///
/// Only `us` is listed because only `us` was observed. `eu`, `ap`, `us-east-1`, and `us-west-1` were
/// guessed and are deliberately absent: `eu`, `ap`, and `us-west-1` do not even resolve today, so a
/// wildcard would grant names that exist only in imagination.
const APPROVED_CDN_LABELS: &[&str] = &["us"];

/// Maximum redirects followed for one file, including the first hop.
pub const MAX_REDIRECTS: usize = 5;

/// Outcome of a policy check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyDecision {
    /// The URL may be requested.
    Allowed {
        /// Host that will be contacted, already normalised to lowercase.
        host: String,
    },
    /// The URL may be requested as part of an in-flight redirect chain.
    Redirect {
        /// Redirect hops still available after this one.
        hops_remaining: usize,
    },
}

/// Allowlist for download URLs and redirect destinations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlPolicy {
    approved: Vec<String>,
    max_redirects: usize,
}

impl Default for UrlPolicy {
    fn default() -> Self {
        Self {
            approved: APPROVED_HOSTS.iter().map(|h| (*h).to_string()).collect(),
            max_redirects: MAX_REDIRECTS,
        }
    }
}

impl UrlPolicy {
    /// Checks a URL that the downloader is about to request.
    ///
    /// # Errors
    /// Returns [`ErrorCode::ManifestInvalid`] when the URL is malformed, is not HTTPS, carries
    /// credentials, uses a non-default port, or names a host outside the allowlist.
    pub fn check(&self, url: &str) -> Result<PolicyDecision, InferenceError> {
        let parsed = parse(url)?;
        self.check_parts(&parsed)?;
        Ok(PolicyDecision::Allowed {
            host: parsed.host.clone(),
        })
    }

    /// Checks a redirect destination before the request to it is issued.
    ///
    /// `previous` is the URL that produced the redirect, reported for context only.
    ///
    /// # Errors
    /// Returns [`ErrorCode::DownloadFailed`] when the hop count is exhausted or the destination fails
    /// the same checks as an initial URL.
    pub fn check_redirect(
        &self,
        previous: &str,
        next: &str,
        hop: usize,
    ) -> Result<PolicyDecision, InferenceError> {
        // `hop` is 1-based: the first redirect is hop 1.
        if hop > self.max_redirects {
            return Err(InferenceError::new(
                ErrorCode::DownloadFailed,
                format!(
                    "refusing to follow more than {} redirects for this file (last hop from {})",
                    self.max_redirects,
                    host_of(previous).unwrap_or_else(|| "an unparsable url".to_string())
                ),
            ));
        }
        let parsed = parse(next)?;
        self.check_parts(&parsed).map_err(|error| {
            InferenceError::new(
                error.code(),
                format!(
                    "refusing redirect from {} to {}: {}",
                    host_of(previous).unwrap_or_else(|| "an unparsable url".to_string()),
                    parsed.host,
                    error.message()
                ),
            )
        })?;
        Ok(PolicyDecision::Redirect {
            hops_remaining: self.max_redirects - hop,
        })
    }

    /// Shared structural checks for both an initial URL and a redirect destination.
    fn check_parts(&self, parsed: &ParsedUrl) -> Result<(), InferenceError> {
        if parsed.scheme != "https" {
            return Err(refusal(
                &parsed.host,
                format!("only https is allowed, found {}", parsed.scheme),
            ));
        }
        if parsed.has_credentials {
            // Never echo the credentials themselves.
            return Err(refusal(
                &parsed.host,
                "urls must not embed credentials".to_string(),
            ));
        }
        if let Some(port) = parsed.port {
            if port != 443 {
                return Err(refusal(
                    &parsed.host,
                    format!("only port 443 is allowed, found {port}"),
                ));
            }
        }
        if !self.is_approved_host(&parsed.host) {
            return Err(refusal(
                &parsed.host,
                format!("{} is not an approved host", parsed.host),
            ));
        }
        Ok(())
    }

    /// Exact match against the enumerated list, plus the explicit region-scoped CDN rule.
    ///
    /// Deliberately not a generic "ends with an approved domain" test. Such a test accepts any
    /// subdomain of an approved domain, which is a far wider grant than the contract asks for and
    /// would admit hosts nobody has reviewed. An unlisted but legitimate CDN host fails closed and
    /// gets added to the list deliberately.
    fn is_approved_host(&self, host: &str) -> bool {
        // A trailing dot is a different DNS name; refuse rather than silently strip it.
        if host.is_empty() || host.ends_with('.') || host.contains("..") {
            return false;
        }
        if self.approved.iter().any(|a| a == host) {
            return true;
        }
        // Region-scoped CDN: exactly `<region>.aws.cdn.hf.co` with an approved region label.
        // The suffix is matched on a literal string that already contains both dot boundaries, so
        // `xaws.cdn.hf.co` and `us.aws.cdn.hf.co.evil.example` cannot pass.
        host.strip_suffix(".aws.cdn.hf.co")
            .is_some_and(|region| APPROVED_CDN_LABELS.contains(&region))
    }
}

struct ParsedUrl {
    scheme: String,
    host: String,
    port: Option<u16>,
    has_credentials: bool,
}

/// Minimal, allocation-light URL reader for the fields this policy needs.
///
/// A full parser is unnecessary and a hand-rolled one must not be fooled, so the rules are strict:
/// an unrecognised shape is a refusal, never a pass.
fn parse(url: &str) -> Result<ParsedUrl, InferenceError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(refusal("(empty)", "the url is empty".to_string()));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(refusal(
            "(none)",
            "the url has no scheme; only https is allowed".to_string(),
        ));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme.is_empty() {
        return Err(refusal("(none)", "the url has an empty scheme".to_string()));
    }
    // Scheme is checked before anything else so the message names the real problem for a
    // `file://` or `gopher://` url rather than a downstream parse artefact.
    if scheme != "https" {
        return Err(refusal(
            "(none)",
            format!("only https is allowed, found {scheme}"),
        ));
    }
    if rest.is_empty() {
        return Err(refusal("(none)", "the url has no host".to_string()));
    }
    // Authority ends at the first '/', '?' or '#'.
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(refusal(
            "(none)",
            "the url has an empty authority".to_string(),
        ));
    }
    let has_credentials = authority.contains('@');
    // Everything before the last '@' is userinfo and is discarded without being echoed.
    let hostport = match authority.rsplit_once('@') {
        Some((_userinfo, hostport)) => hostport,
        None => authority,
    };
    if hostport.is_empty() {
        return Err(refusal("(none)", "the url has an empty host".to_string()));
    }

    let (host_raw, port) = split_host_port(hostport)?;
    let host = host_raw.to_ascii_lowercase();
    if host.is_empty() {
        return Err(refusal("(none)", "the url has an empty host".to_string()));
    }
    // Reject hosts that are not plausible DNS names or IP literals. Anything exotic (spaces,
    // backslashes, percent-encoded hosts, control characters) is refused.
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(refused_with_host(
            &redact_host(&host),
            "the host contains characters that are not valid in a DNS name".to_string(),
        ));
    }
    Ok(ParsedUrl {
        scheme,
        host,
        port,
        has_credentials,
    })
}

/// Splits `host[:port]`, handling bracketed IPv6 literals.
fn split_host_port(hostport: &str) -> Result<(&str, Option<u16>), InferenceError> {
    if let Some(stripped) = hostport.strip_prefix('[') {
        // IPv6 literal. Refused here with the allowlist reason rather than falling through to the
        // DNS-character check, which would report a confusing "invalid character" complaint for a
        // syntactically perfect address. An address literal can never match an approved DNS name,
        // including for a private, loopback, or link-local address.
        let Some(close) = stripped.find(']') else {
            return Err(refusal(
                "(ipv6)",
                "the url has an unterminated IPv6 literal".to_string(),
            ));
        };
        if stripped[close + 1..].is_empty() && !stripped[..close].is_empty() {
            return Err(refusal(
                "(ipv6)",
                "an IP address literal is not an approved host; downloads are allowed only by approved DNS name".to_string(),
            ));
        }
        let host = &hostport[..close + 2];
        let remainder = &hostport[close + 2..];
        if remainder.is_empty() {
            return Ok((host, None));
        }
        let Some(port_text) = remainder.strip_prefix(':') else {
            return Err(refusal(
                host,
                "the url has trailing junk after the host".to_string(),
            ));
        };
        return Ok((host, Some(parse_port(port_text)?)));
    }
    match hostport.rsplit_once(':') {
        Some((host, port)) => parse_port(port).map(|port| (host, Some(port))),
        None => Ok((hostport, None)),
    }
}

fn parse_port(raw: &str) -> Result<u16, InferenceError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(refusal(
            "(none)",
            "the url has a non-numeric port".to_string(),
        ));
    }
    raw.parse::<u16>()
        .map_err(|_| refusal("(none)", "the url has an out-of-range port".to_string()))
}

/// Source of a hop, for reporting, without ever echoing userinfo or query material.
///
/// Falls back to the raw authority when [`parse`] refuses the URL, because "unparsable url" is a
/// useless thing to tell someone whose download died on a `http://` origin.
fn host_of(url: &str) -> Option<String> {
    if let Ok(parsed) = parse(url) {
        return Some(parsed.host);
    }
    let rest = url.trim().split_once("://")?.1;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return None;
    }
    // Drop userinfo before reporting, keeping only the shape of what remains.
    let hostport = match authority.rsplit_once('@') {
        Some((_userinfo, hostport)) => hostport,
        None => authority,
    };
    Some(redact_host(hostport))
}

/// Keeps only the shape of an unusable host string so an error can still be located.
fn redact_host(host: &str) -> String {
    let cleaned: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "(empty)".to_string()
    } else {
        cleaned
    }
}

fn refusal(host: &str, reason: String) -> InferenceError {
    refused_with_host(&redact_host(host), reason)
}

fn refused_with_host(host: &str, reason: String) -> InferenceError {
    InferenceError::new(
        ErrorCode::ManifestInvalid,
        format!("refusing download url for host {host}: {reason}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_approves_the_pinned_origin() {
        let policy = UrlPolicy::default();
        assert!(policy.check("https://huggingface.co/a/b").is_ok());
    }

    #[test]
    fn region_label_must_be_approved() {
        let policy = UrlPolicy::default();
        assert!(policy.check("https://us.aws.cdn.hf.co/x").is_ok());
        assert!(policy.check("https://zz.aws.cdn.hf.co/x").is_err());
        assert!(policy
            .check("https://us.aws.cdn.hf.co.evil.example/x")
            .is_err());
    }

    #[test]
    fn matching_is_exact_not_generic_suffix() {
        let policy = UrlPolicy::default();
        // Approved names match exactly.
        assert!(policy.check("https://cdn-lfs.hf.co/x").is_ok());
        // An unlisted subdomain of an approved domain fails closed rather than being trusted.
        assert!(policy.check("https://a.b.cdn-lfs.hf.co/x").is_err());
        assert!(policy.check("https://evilcdn-lfs.hf.co/x").is_err());
        assert!(policy.check("https://xhf.co/x").is_err());
        assert!(policy.check("https://sub.huggingface.co/x").is_err());
    }
}
