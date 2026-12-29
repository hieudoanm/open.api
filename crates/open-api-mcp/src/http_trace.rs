//! URL redirect-chain tracer.
//!
//! Follows a URL's redirect chain hop by hop (unlike [`crate::http_exec`],
//! which lets ureq follow redirects transparently) and records the status,
//! `Location` header and elapsed time of every step. Lives in `open-api-mcp`
//! next to `http_exec` because `open-api-core` stays pure/offline.
//!
//! Shared by `open-api trace` and the `http_trace` MCP tool.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use serde::Serialize;
use ureq::http::{Method, Request, Uri};

/// One hop in a redirect chain.
#[derive(Debug, Clone, Serialize)]
pub struct TraceStep {
    /// The URL that was requested.
    pub url: String,
    /// HTTP status code of the response.
    pub status: u16,
    /// Reason phrase (e.g. "Moved Permanently").
    pub reason: String,
    /// Raw `Location` header value when the response is a redirect.
    pub location: Option<String>,
    /// Time the request took, in milliseconds.
    pub elapsed_ms: u128,
}

/// Result of tracing one URL: the hops followed plus an optional error.
///
/// Transport failures, redirect loops and the hop cap do not abort the
/// report — the steps gathered so far are always returned, with `error`
/// describing why the trace stopped early. A `None` error means the chain
/// reached a final (non-redirect) response.
#[derive(Debug, Clone, Serialize)]
pub struct TraceReport {
    /// Normalized start URL (`https://` prepended when missing).
    pub url: String,
    /// Hops in order; the last step is the final response unless `error` is set.
    pub steps: Vec<TraceStep>,
    /// Why the trace stopped early: transport failure, loop, hop cap, …
    pub error: Option<String>,
}

/// Default maximum number of hops before the tracer gives up.
pub const DEFAULT_MAX_HOPS: usize = 20;
/// Default per-request timeout in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 10;

/// Prepend `https://` when the input has no scheme, trim whitespace.
pub fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    }
}

/// Whether a status code is a redirect the tracer follows
/// (301, 302, 303, 307, 308 — not 304/305/306).
pub fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Resolve a `Location` header value against the URL that produced it,
/// per RFC 3986 section 5 (the practical subset redirects use).
///
/// Handles absolute URLs, scheme-relative (`//host/path`), root-relative
/// (`/path`) and relative (`path`, `./path`, `../path`) locations.
pub fn resolve_location(base: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.is_empty() {
        return Err("empty Location header".to_string());
    }
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_string());
    }
    if location.contains("://") {
        return Err(format!("unsupported URL scheme in {:?}", location));
    }

    let base_uri: Uri = base
        .parse()
        .map_err(|e| format!("invalid base URL {:?}: {}", base, e))?;
    let scheme = base_uri
        .scheme_str()
        .filter(|s| matches!(*s, "http" | "https"))
        .ok_or_else(|| format!("base URL {:?} has no http(s) scheme", base))?;
    let authority = base_uri
        .authority()
        .map(|a| a.as_str().to_string())
        .ok_or_else(|| format!("base URL {:?} has no host", base))?;

    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{}://{}", scheme, rest));
    }
    if let Some(rest) = location.strip_prefix('/') {
        return Ok(format!("{}://{}/{}", scheme, authority, rest));
    }

    // Relative to the base path's directory.
    let base_path = base_uri.path();
    let dir = match base_path.rfind('/') {
        Some(index) => &base_path[..=index],
        None => "/",
    };
    let mut segments: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for part in location.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let joined = segments.join("/");
    if joined.is_empty() {
        Ok(format!("{}://{}/", scheme, authority))
    } else {
        Ok(format!("{}://{}/{}", scheme, authority, joined))
    }
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .build();
    ureq::Agent::new_with_config(config)
}

fn one_hop(agent: &ureq::Agent, url: &str) -> Result<TraceStep, String> {
    let uri: Uri = url
        .parse()
        .map_err(|e| format!("invalid URL {:?}: {}", url, e))?;
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(())
        .map_err(|e| format!("failed to build request: {}", e))?;

    let started = Instant::now();
    let response = agent
        .run(request)
        .map_err(|e| format!("request to {} failed: {}", url, e))?;
    let elapsed_ms = started.elapsed().as_millis();

    let status = response.status();
    let location = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    // Drain the body so the connection can be reused for the next hop.
    let _ = response.into_body().read_to_vec();

    Ok(TraceStep {
        url: url.to_string(),
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or("").to_string(),
        location,
        elapsed_ms,
    })
}

/// Trace the redirect chain of `url`, following at most `max_hops` hops with
/// a per-request timeout of `timeout_secs` seconds.
///
/// Never fails as a whole — check [`TraceReport::error`] for early stops.
pub fn trace(url: &str, max_hops: usize, timeout_secs: u64) -> TraceReport {
    let start = normalize_url(url);
    let agent = agent(timeout_secs);
    let mut steps = Vec::new();
    let mut visited = HashSet::new();
    let mut error = None;
    let mut current = start.clone();

    loop {
        if steps.len() >= max_hops {
            error = Some(format!("stopped after {} hops (redirect cap)", max_hops));
            break;
        }
        visited.insert(current.clone());

        let step = match one_hop(&agent, &current) {
            Ok(step) => step,
            Err(e) => {
                error = Some(e);
                break;
            }
        };

        let next = if is_redirect_status(step.status) {
            match &step.location {
                Some(location) => match resolve_location(&step.url, location) {
                    Ok(resolved) => Some(resolved),
                    Err(e) => {
                        error = Some(format!("cannot follow redirect: {}", e));
                        None
                    }
                },
                None => None, // redirect status without Location: chain ends here
            }
        } else {
            None
        };
        steps.push(step);

        match next {
            Some(target) => {
                if visited.contains(&target) {
                    error = Some(format!("redirect loop detected at {}", target));
                    break;
                }
                current = target;
            }
            None => break,
        }
    }

    TraceReport {
        url: start,
        steps,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_prepends_https() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(
            normalize_url("  http://example.com/x  "),
            "http://example.com/x"
        );
    }

    #[test]
    fn redirect_statuses() {
        for status in [301, 302, 303, 307, 308] {
            assert!(is_redirect_status(status));
        }
        for status in [200, 300, 304, 305, 404] {
            assert!(!is_redirect_status(status));
        }
    }

    #[test]
    fn resolve_absolute_location() {
        assert_eq!(
            resolve_location("https://a.com/x", "https://b.com/y").unwrap(),
            "https://b.com/y"
        );
        assert_eq!(
            resolve_location("https://a.com/x", "http://b.com/y").unwrap(),
            "http://b.com/y"
        );
    }

    #[test]
    fn resolve_scheme_relative() {
        assert_eq!(
            resolve_location("https://a.com/x", "//b.com/y").unwrap(),
            "https://b.com/y"
        );
        assert_eq!(
            resolve_location("http://a.com/x", "//b.com/y").unwrap(),
            "http://b.com/y"
        );
    }

    #[test]
    fn resolve_root_relative() {
        assert_eq!(
            resolve_location("https://a.com/deep/x", "/y").unwrap(),
            "https://a.com/y"
        );
    }

    #[test]
    fn resolve_relative_paths() {
        assert_eq!(
            resolve_location("https://a.com/dir/page", "next").unwrap(),
            "https://a.com/dir/next"
        );
        assert_eq!(
            resolve_location("https://a.com/dir/page", "../up").unwrap(),
            "https://a.com/up"
        );
        assert_eq!(
            resolve_location("https://a.com/dir/page", "./dot").unwrap(),
            "https://a.com/dir/dot"
        );
        assert_eq!(
            resolve_location("https://a.com/dir/sub/page", "../../root").unwrap(),
            "https://a.com/root"
        );
        // going above root clamps at root
        assert_eq!(
            resolve_location("https://a.com/x", "../../../top").unwrap(),
            "https://a.com/top"
        );
    }

    #[test]
    fn resolve_preserves_port_and_keeps_query_in_location() {
        assert_eq!(
            resolve_location("http://a.com:8080/x", "/y?q=1").unwrap(),
            "http://a.com:8080/y?q=1"
        );
    }

    #[test]
    fn resolve_empty_location_errors() {
        assert!(resolve_location("https://a.com", "  ").is_err());
    }

    #[test]
    fn trace_invalid_url_captured_in_report() {
        let report = trace("http://:80/x", 20, 1);
        assert!(report.steps.is_empty());
        assert!(report.error.is_some());
    }

    #[test]
    fn resolve_base_without_http_scheme_errors() {
        assert!(resolve_location("file:opaque", "/x").is_err());
        assert!(resolve_location("relative", "/x").is_err());
    }

    #[test]
    fn resolve_unsupported_scheme_location_errors() {
        assert!(resolve_location("https://a.com/x", "ftp://b.com/y").is_err());
    }

    #[test]
    fn resolve_relative_at_root() {
        assert_eq!(
            resolve_location("https://a.com", "plain").unwrap(),
            "https://a.com/plain"
        );
        assert_eq!(
            resolve_location("https://a.com/", "../plain").unwrap(),
            "https://a.com/plain"
        );
    }
}
