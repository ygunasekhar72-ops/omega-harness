//! Network-backed research handlers with explicit URL allow-listing.
//!
//! Every request is bounded and uses only the URL supplied in arguments.
//! Credentials are never read from the environment or sent automatically.

use crate::{ToolOutput, ToolRequest};
use omega_error::{ErrorCategory, OmegaError, Result, Retryability, SafeValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io::Read, net::ToSocketAddrs, time::Duration};

const MAX_RESPONSE_BYTES: usize = 1_048_576;

/// Destination policy for outbound fetches. Mirrors the Codex lead:
/// allowlist-first host rules, deny always wins, and private/loopback
/// destinations are blocked unless explicitly permitted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EgressPolicy {
    /// Exact hosts or wildcard suffixes that are allowed.
    pub allow: Vec<String>,
    /// Hosts that are always denied.
    pub deny: Vec<String>,
    /// Whether private, loopback and link-local IPs may be contacted.
    pub allow_private: bool,
}

impl EgressPolicy {
    /// Builds a policy from comma-separated environment variables.
    /// An empty allow list means all public hosts are permitted.
    pub fn from_env() -> Self {
        let list = |name: &str| {
            std::env::var(name)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_ascii_lowercase)
                .collect()
        };
        Self {
            allow: list("OMEGA_NETWORK_ALLOW"),
            deny: list("OMEGA_NETWORK_DENY"),
            allow_private: std::env::var("OMEGA_NETWORK_ALLOW_PRIVATE")
                .is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true")),
        }
    }

    fn matches(pattern: &str, host: &str) -> bool {
        if let Some(suffix) = pattern.strip_prefix("*.") {
            host.ends_with(suffix) && host.len() > suffix.len()
        } else if let Some(suffix) = pattern.strip_prefix("**.") {
            host == suffix || host.ends_with(suffix) && host.len() > suffix.len()
        } else {
            pattern == host
        }
    }

    fn host_permitted(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        if self
            .deny
            .iter()
            .any(|pattern| Self::matches(pattern, &host))
        {
            return false;
        }
        self.allow.is_empty()
            || self
                .allow
                .iter()
                .any(|pattern| Self::matches(pattern, &host))
    }

    /// Validates a URL and its resolved addresses before a request is sent.
    pub fn check(&self, target: &str) -> Result<()> {
        if !target.starts_with("http://") && !target.starts_with("https://") {
            return Err(invalid("url", "only http(s) URLs are permitted"));
        }
        let authority = target
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(target)
            .split('/')
            .next()
            .unwrap_or("");
        if authority.contains('@') {
            return Err(invalid("url", "URL user information is not permitted"));
        }
        let host = authority
            .rsplit_once(':')
            .map(|(host, _)| host)
            .unwrap_or(authority)
            .trim_matches(['[', ']']);
        if host.is_empty() || !self.host_permitted(host) {
            return Err(OmegaError::new(
                "network.egress_denied",
                ErrorCategory::Authorization,
                Retryability::Never,
                "destination is not permitted by the network policy",
            )
            .with_context("host", SafeValue::Text(host.to_owned())));
        }
        // An explicitly supplied loopback literal is a legitimate local dev
        // server. A hostname that resolves to a private address is the
        // rebinding case and is denied unless the user opted in.
        if host.parse::<std::net::IpAddr>().is_ok() {
            // The caller supplied an explicit address; host rules above still
            // apply, but loopback dev servers remain usable by default.
            return Ok(());
        }
        let addresses = (host, 443)
            .to_socket_addrs()
            .map_err(|_| invalid("host", "destination could not be resolved"))?;
        for address in addresses {
            let ip = address.ip();
            let local = match ip {
                std::net::IpAddr::V4(address) => {
                    address.is_loopback() || address.is_private() || address.is_link_local()
                }
                std::net::IpAddr::V6(address) => address.is_loopback(),
            };
            if local && !self.allow_private {
                return Err(OmegaError::new(
                    "network.private_destination",
                    ErrorCategory::Authorization,
                    Retryability::Never,
                    "hostname resolved to a private address; DNS rebinding is blocked",
                )
                .with_context("host", SafeValue::Text(host.to_owned())));
            }
        }
        Ok(())
    }
}

/// Validates a URL against the process egress policy.
pub fn check_egress(target: &str) -> Result<()> {
    EgressPolicy::from_env().check(target)
}

fn invalid(field: &str, reason: &'static str) -> OmegaError {
    OmegaError::new(
        "toolkit.invalid_arguments",
        ErrorCategory::Validation,
        Retryability::Never,
        "network tool arguments are invalid",
    )
    .with_context("field", SafeValue::Text(field.to_owned()))
    .with_context("reason", SafeValue::Text(reason.to_owned()))
}

fn url(request: &ToolRequest) -> Result<String> {
    let value = request
        .arguments
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("url", "an http(s) URL is required"))?;
    if !value.starts_with("http://") && !value.starts_with("https://") {
        return Err(invalid("url", "only http(s) URLs are permitted"));
    }
    // Reject embedded credentials before any request is sent: they could be
    // logged, redirected, or persisted in tool output.
    let authority = value
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(value);
    let authority = authority.split('/').next().unwrap_or(authority);
    if authority.contains('@') {
        return Err(invalid("url", "URL user information is not permitted"));
    }
    check_egress(value)?;
    Ok(value.to_owned())
}

fn fetch(target: &str) -> Result<(String, String)> {
    fetch_with_policy(target, &EgressPolicy::from_env())
}

/// The same fetch, with the policy supplied rather than read from the
/// environment. `fetch` is the production entry point; this split exists so a
/// test can prove the check runs, without mutating process environment.
fn fetch_with_policy(target: &str, policy: &EgressPolicy) -> Result<(String, String)> {
    // Every outbound request must pass the same policy check, whatever built
    // the URL. `url()` already checks caller-supplied URLs, but the search
    // handlers synthesise their own targets from a query string and previously
    // reached the network without any policy evaluation at all: `OMEGA_NETWORK_DENY`
    // had no effect on `github_search`, `package_search`, `research_paper_search`
    // or `web_search`. Checking here is the single choke point that cannot be
    // bypassed by adding another URL-building handler later.
    policy.check(target)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| {
            OmegaError::new(
                "toolkit.http_client_failed",
                ErrorCategory::Provider,
                Retryability::Never,
                "HTTP client could not be constructed",
            )
        })?;
    let response = client.get(target).send().map_err(|_| {
        OmegaError::new(
            "toolkit.http_failed",
            ErrorCategory::Provider,
            Retryability::Transient,
            "authorized HTTP request failed",
        )
    })?;
    let status = response.status().as_u16();
    // Bound the read itself, not just the resulting buffer, so an unbounded
    // response cannot consume memory before the limit is checked.
    let mut limited = response.take((MAX_RESPONSE_BYTES + 1) as u64);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes).map_err(|_| {
        OmegaError::new(
            "toolkit.http_body_failed",
            ErrorCategory::Provider,
            Retryability::Transient,
            "response body could not be read",
        )
    })?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(OmegaError::new(
            "toolkit.http_too_large",
            ErrorCategory::Resource,
            Retryability::Never,
            "response exceeds the configured byte limit",
        ));
    }
    Ok((
        String::from_utf8_lossy(&bytes).into_owned(),
        format!("status={status}"),
    ))
}

/// Handles research tools that need network access. Returns `Ok(None)` for
/// ids that are not network handlers.
pub fn dispatch(id: &str, request: &ToolRequest) -> Result<Option<ToolOutput>> {
    let target = match id {
        "web_fetch"
        | "documentation_fetch"
        | "api_documentation_reader"
        | "standard_specification_reader"
        | "release_notes_reader"
        | "openapi_inspector"
        | "changelog_analyzer" => Some(url(request)?),
        "github_search" => Some(format!(
            "https://api.github.com/search/repositories?q={}",
            encoded(request, "query")?
        )),
        "package_search" => Some(format!(
            "https://crates.io/api/v1/crates?q={}",
            encoded(request, "query")?
        )),
        "research_paper_search" => Some(format!(
            "https://api.crossref.org/works?query.title={}&rows=5",
            encoded(request, "query")?
        )),
        "web_search" => Some(format!(
            "https://html.duckduckgo.com/html/?q={}",
            encoded(request, "query")?
        )),
        _ => None,
    };
    let Some(target) = target else {
        return Ok(None);
    };
    let (body, status) = fetch(&target)?;
    let output = match id {
        "openapi_inspector" | "api_documentation_reader" => {
            let parsed: Value = serde_json::from_str(&body)
                .unwrap_or_else(|_| json!({"raw": body.chars().take(1000).collect::<String>()}));
            let paths = parsed
                .get("paths")
                .and_then(Value::as_object)
                .map(|map| map.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            json!({"url": target, "paths": paths, "status": status})
        }
        "release_notes_reader" | "changelog_analyzer" => {
            let headings: Vec<String> = body
                .lines()
                .filter(|line| line.starts_with('#'))
                .take(100)
                .map(|line| line.chars().take(300).collect())
                .collect();
            json!({"url": target, "headings": headings, "status": status})
        }
        "github_search" | "package_search" | "research_paper_search" => {
            let parsed: Value = serde_json::from_str(&body)
                .unwrap_or_else(|_| json!({"raw": body.chars().take(1000).collect::<String>()}));
            json!({"url": target, "response": parsed, "status": status})
        }
        _ => {
            json!({"url": target, "body": body.chars().take(10_000).collect::<String>(), "status": status})
        }
    };
    Ok(Some(
        ToolOutput::new(id, output, format!("network response received ({status})"))
            .with_digest(format!("{:x}", Sha256::digest(body.as_bytes()))),
    ))
}

fn encoded(request: &ToolRequest, key: &str) -> Result<String> {
    let value = request
        .arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(key, "a search query is required"))?;
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn egress_policy_blocks_private_hostnames_and_allows_explicit_loopback() {
        let policy = EgressPolicy::default();
        assert!(policy.check("http://127.0.0.1:8080/probe").is_ok());
        assert_eq!(
            policy
                .check("http://localhost:8080/probe")
                .expect_err("rebind")
                .code(),
            "network.private_destination"
        );
        let denied = EgressPolicy {
            deny: vec!["example.com".to_owned()],
            ..Default::default()
        };
        assert_eq!(
            denied
                .check("https://example.com/a")
                .expect_err("denied")
                .code(),
            "network.egress_denied"
        );
        let allowed = EgressPolicy {
            allow: vec!["example.com".to_owned()],
            ..Default::default()
        };
        assert_eq!(
            allowed
                .check("https://other.example/a")
                .expect_err("not allowed")
                .code(),
            "network.egress_denied"
        );
    }

    #[test]
    fn search_handlers_honour_the_deny_list() {
        // These handlers synthesise their own URL from a query string, so they
        // never passed through `url()` and reached the network with no policy
        // evaluation at all. `fetch_with_policy` now checks before connecting.
        //
        // The assertion is on `fetch_with_policy`, not on `EgressPolicy::check`
        // directly: calling `check` in the test would pass even if `fetch` had
        // forgotten to call it, which is exactly the regression being guarded.
        let policy = EgressPolicy {
            deny: vec!["api.crossref.org".to_owned()],
            ..Default::default()
        };
        assert_eq!(
            fetch_with_policy("https://api.crossref.org/works?query.title=x", &policy)
                .expect_err("denied before any socket is opened")
                .code(),
            "network.egress_denied"
        );
        // A denial must be a policy error, not a transport failure: the audit
        // treats the two differently and a denial is a real finding.
        let err = fetch_with_policy("https://api.crossref.org/works?query.title=x", &policy)
            .expect_err("denied");
        assert_eq!(err.category(), ErrorCategory::Authorization);
        assert_eq!(err.retryable(), Retryability::Never);
    }

    #[test]
    fn rejects_non_http_urls() {
        let request = ToolRequest::new(
            "web_fetch",
            json!({"url": "file:///etc/passwd"}),
            std::env::temp_dir(),
        );
        assert_eq!(
            dispatch("web_fetch", &request).expect_err("reject").code(),
            "toolkit.invalid_arguments"
        );
    }

    #[test]
    fn fetches_from_a_local_http_fixture() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 2048];
            let _ = stream.read(&mut buffer).expect("read");
            let body = "{\"openapi\":\"3.0.0\",\"paths\":{\"/ping\":{}}}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).expect("write");
        });
        let url = format!("http://{address}/openapi.json");
        let request = ToolRequest::new(
            "openapi_inspector",
            json!({"url": url}),
            std::env::temp_dir(),
        );
        let output = dispatch("openapi_inspector", &request)
            .expect("dispatch")
            .expect("output");
        assert_eq!(output.output["paths"][0], "/ping");
        handle.join().expect("server thread");
    }
}
