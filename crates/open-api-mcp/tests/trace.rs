//! Integration tests for the redirect-chain tracer against a local server.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

use open_api_mcp::{handle_message, http_trace};
use serde_json::{json, Value};

/// Read the request head; return the path of the request line.
fn read_path(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return String::new();
    }
    // drain the rest of the head
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
    }
    request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string()
}

fn respond(mut stream: TcpStream, status: u16, location: Option<&str>, body: &str) {
    let reason = match status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        404 => "Not Found",
        _ => "X",
    };
    let mut response = format!("HTTP/1.1 {} {}\r\nConnection: close\r\n", status, reason);
    if let Some(loc) = location {
        response.push_str(&format!("Location: {}\r\n", loc));
    }
    response.push_str(&format!("Content-Length: {}\r\n\r\n{}", body.len(), body));
    stream.write_all(response.as_bytes()).unwrap();
}

/// Spawn a test server (one request per connection, then close). `route` maps
/// a path to `(status, location, body)`; it receives the server port so
/// absolute `Location` headers can point back at it. Returns the base URL.
fn test_server(route: fn(&str, u16) -> (u16, Option<String>, &'static str)) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let path = read_path(&stream);
            let (status, location, body) = route(&path, port);
            respond(stream, status, location.as_deref(), body);
        }
    });
    format!("http://127.0.0.1:{}", port)
}

fn chain_route(path: &str, _port: u16) -> (u16, Option<String>, &'static str) {
    match path {
        "/start" => (301, Some("/mid".into()), ""),
        "/mid" => (302, Some("/final".into()), ""),
        "/final" => (200, None, "done"),
        "/loop-a" => (302, Some("/loop-b".into()), ""),
        "/loop-b" => (302, Some("/loop-a".into()), ""),
        "/bare-redirect" => (302, None, ""),
        _ => (404, None, "nope"),
    }
}

#[test]
fn follows_redirect_chain_to_final() {
    let base = test_server(chain_route);
    let report = http_trace::trace(&format!("{}/start", base), 20, 5);

    assert!(report.error.is_none(), "{:?}", report.error);
    assert_eq!(report.steps.len(), 3);
    assert_eq!(report.steps[0].status, 301);
    assert_eq!(report.steps[0].location.as_deref(), Some("/mid"));
    assert_eq!(report.steps[0].url, format!("{}/start", base));
    assert_eq!(report.steps[0].reason, "Moved Permanently");
    assert_eq!(report.steps[1].status, 302);
    assert_eq!(report.steps[2].url, format!("{}/final", base));
    assert_eq!(report.steps[2].status, 200);
    assert_eq!(report.steps[2].reason, "OK");
    assert!(report.steps[2].location.is_none());
}

#[test]
fn detects_redirect_loop() {
    let base = test_server(chain_route);
    let report = http_trace::trace(&format!("{}/loop-a", base), 20, 5);

    assert_eq!(report.steps.len(), 2);
    let error = report.error.expect("loop should be reported");
    assert!(error.contains("loop"), "{}", error);
}

#[test]
fn stops_at_redirect_cap() {
    let base = test_server(chain_route);
    let report = http_trace::trace(&format!("{}/loop-a", base), 1, 5);

    assert_eq!(report.steps.len(), 1);
    let error = report.error.expect("cap should be reported");
    assert!(error.contains("cap"), "{}", error);
}

#[test]
fn redirect_status_without_location_ends_chain() {
    let base = test_server(chain_route);
    let report = http_trace::trace(&format!("{}/bare-redirect", base), 20, 5);

    assert!(report.error.is_none(), "{:?}", report.error);
    assert_eq!(report.steps.len(), 1);
    assert_eq!(report.steps[0].status, 302);
}

#[test]
fn final_error_status_is_not_a_trace_error() {
    let base = test_server(chain_route);
    let report = http_trace::trace(&format!("{}/missing", base), 20, 5);

    assert!(report.error.is_none(), "{:?}", report.error);
    assert_eq!(report.steps.len(), 1);
    assert_eq!(report.steps[0].status, 404);
}

#[test]
fn transport_failure_is_captured_in_report() {
    // nothing listens on this port (it was closed right after binding)
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let report = http_trace::trace(&format!("http://127.0.0.1:{}/x", port), 20, 2);

    assert!(report.steps.is_empty());
    assert!(report.error.is_some());
}

#[test]
fn normalizes_schemeless_input() {
    let base = test_server(chain_route);
    let without_scheme = base.strip_prefix("http://").unwrap().to_string();
    // schemeless input gets https://, so this must fail against our plain-http
    // server — proving normalization happened
    let report = http_trace::trace(&format!("{}/final", without_scheme), 20, 2);
    assert_eq!(report.url, format!("https://{}/final", without_scheme));
    assert!(report.error.is_some());
}

#[test]
fn follows_absolute_location() {
    fn absolute_route(path: &str, port: u16) -> (u16, Option<String>, &'static str) {
        match path {
            "/abs" => (301, Some(format!("http://127.0.0.1:{}/final", port)), ""),
            _ => (200, None, "done"),
        }
    }
    let base = test_server(absolute_route);
    let report = http_trace::trace(&format!("{}/abs", base), 20, 5);

    assert!(report.error.is_none(), "{:?}", report.error);
    assert_eq!(report.steps.len(), 2);
    assert_eq!(report.steps[1].url, format!("{}/final", base));
    assert_eq!(report.steps[1].status, 200);
}

fn rpc_call(name: &str, arguments: Value) -> Value {
    handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": name, "arguments": arguments}
    }))
    .unwrap()
}

#[test]
fn mcp_http_trace_tool_traces_chain() {
    let base = test_server(chain_route);
    let resp = rpc_call(
        "http_trace",
        json!({"url": format!("{}/start", base), "max_hops": 20, "timeout": 5}),
    );

    assert_eq!(resp["result"]["isError"], false);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let payload: Value = serde_json::from_str(text).unwrap();
    assert_eq!(payload["steps"].as_array().unwrap().len(), 3);
    assert_eq!(payload["steps"][2]["status"], 200);
    assert!(payload["error"].is_null());
}

#[test]
fn mcp_http_trace_requires_url() {
    let resp = rpc_call("http_trace", json!({}));
    assert_eq!(resp["result"]["isError"], true);
    assert!(resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("url"));
}

#[test]
fn mcp_http_trace_defaults_apply() {
    let base = test_server(chain_route);
    let resp = rpc_call("http_trace", json!({"url": format!("{}/final", base)}));
    assert_eq!(resp["result"]["isError"], false);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let payload: Value = serde_json::from_str(text).unwrap();
    assert_eq!(payload["steps"].as_array().unwrap().len(), 1);
}
