//! **The command `docs/guide/clients.md` tells a reader to check the server with actually works.**
//!
//! `bevy_fairy#1` was filed from that page: a hand-written `initialize` without `protocolVersion`
//! and `clientInfo` is not a valid MCP request, `rmcp` refuses it in the words of its own untagged
//! enum, and the reader is left believing the server is broken. The page's own check line had the
//! same fault (it printed `protocolVersion` but not `clientInfo`, and never sent the `initialized`
//! notification), so following the documentation reproduced the issue exactly.
//!
//! This test reads the JSON out of that code block and pipes it to the real binary, so the page's
//! claim — one JSON line on stdout, exit 0, nothing on stderr — is checked rather than asserted in
//! prose. A page edited into an invalid handshake fails here.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

/// The JSON requests printed in the `sh` block under `## Check it before blaming the agent`.
///
/// Read from the page rather than copied: the point is that the *published* commands work, and a
/// copy would keep passing after the page was rewritten.
fn documented_requests() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/guide/clients.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("reading {} failed: {e}", path.display()));

    let mut in_section = false;
    let mut in_block = false;
    let mut requests = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !in_section {
            in_section = trimmed == "## Check it before blaming the agent";
            continue;
        }
        if !in_block {
            in_block = trimmed == "```sh";
            continue;
        }
        if trimmed == "```" {
            break;
        }
        // Each JSON request is single-quoted so the shell passes it through untouched. The page has
        // no single quote inside a request; a quote in prose is not a JSON document and is skipped.
        let mut rest = line;
        while let Some(start) = rest.find('\'') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('\'') else { break };
            if let Ok(value) = serde_json::from_str::<Value>(&after[..end]) {
                requests.push(value);
            }
            rest = &after[end + 1..];
        }
    }
    assert!(
        in_section,
        "docs/guide/clients.md has no `Check it before blaming the agent` section"
    );
    assert!(in_block, "that section has no ```sh block");

    // The block holds three checks and only two of them are a stdio handshake: the `curl` line sends
    // a BRP call to the *game*, not to this binary. Anything else the page grows is **not** silently
    // dropped — a method this test does not know about is a change the page made and this test has
    // not been taught, so it is named and refused here rather than ignored.
    const STDIO_METHODS: &[&str] = &["initialize", "notifications/initialized"];
    const BRP_ONLY_METHODS: &[&str] = &["bevy_fairy/status"];
    let mut handshake = Vec::new();
    for request in requests {
        match request.get("method").and_then(Value::as_str) {
            Some(method) if STDIO_METHODS.contains(&method) => handshake.push(request),
            Some(method) if BRP_ONLY_METHODS.contains(&method) => {
                // Sent to the game over HTTP by its own line, never to this binary's stdin.
            }
            Some(method) => panic!(
                "docs/guide/clients.md's check sends `{method}`, which this test does not know: a \
                 method sent to the game and one sent to the server are different checks, and this \
                 test only replays the server's handshake. Teach it which one `{method}` is."
            ),
            None => {
                panic!("docs/guide/clients.md's block prints a request with no method: {request}")
            }
        }
    }
    handshake
}

/// **The page's handshake, run exactly as printed**: one JSON answer on stdout, exit 0, no stderr.
#[test]
fn the_documented_handshake_is_accepted_by_the_binary() {
    let requests = documented_requests();
    let methods: Vec<&str> = requests
        .iter()
        .filter_map(|r| r.get("method").and_then(Value::as_str))
        .collect();
    assert!(
        methods.contains(&"initialize") && methods.contains(&"notifications/initialized"),
        "the page's check sends a complete handshake: initialize and the initialized notification. \
         It sends {methods:?} (bevy_fairy#1)"
    );
    let initialize = requests
        .iter()
        .find(|r| r.get("method").and_then(Value::as_str) == Some("initialize"))
        .expect("an initialize request");
    let params = &initialize["params"];
    assert!(
        params.get("protocolVersion").is_some(),
        "`initialize` needs `protocolVersion`; rmcp refuses the whole line without it: {initialize}"
    );
    assert!(
        params.get("clientInfo").is_some(),
        "`initialize` needs `clientInfo`; rmcp refuses the whole line without it: {initialize}"
    );

    let mut child = Command::new(env!("CARGO_BIN_EXE_bevy-fairy"))
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the bevy-fairy binary");
    {
        let stdin = child.stdin.as_mut().expect("stdin is piped");
        for request in &requests {
            writeln!(stdin, "{request}").expect("write a documented request");
        }
        stdin.flush().expect("flush the documented requests");
    }
    let out = child
        .wait_with_output()
        .expect("the server exits when stdin closes");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "the documented handshake must exit 0; got {:?}\nstdout: {stdout}\nstderr: {stderr}",
        out.status
    );
    assert!(
        stderr.trim().is_empty(),
        "a valid handshake logs nothing; the page says one JSON line and nothing else. stderr: {stderr}"
    );

    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 1, "one JSON line on stdout, got: {stdout}");
    let reply: Value = serde_json::from_str(lines[0]).expect("the answer is JSON");
    assert_eq!(
        reply["id"],
        serde_json::json!(1),
        "the answer carries the request's id: {reply}"
    );
    assert!(
        reply["result"]["protocolVersion"].is_string(),
        "the answer is an initialize result: {reply}"
    );
}

/// **The reported call, refused for the reason it is refused.** `bevy_fairy#1`'s `initialize` has
/// no `clientInfo`; the binary rejects it rather than answering it, and this pins the diagnosis so
/// a future reader does not have to re-derive it from an `untagged enum JsonRpcMessage` error.
#[test]
fn the_issues_initialize_is_refused_because_it_is_not_a_complete_mcp_request() {
    let reported = serde_json::json!({
        "jsonrpc": "2.0", "method": "initialize", "params": {"capabilities": {}}, "id": 1
    });

    let mut child = Command::new(env!("CARGO_BIN_EXE_bevy-fairy"))
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the bevy-fairy binary");
    {
        let stdin = child.stdin.as_mut().expect("stdin is piped");
        writeln!(stdin, "{reported}").expect("write the reported request");
        stdin.flush().expect("flush it");
    }
    let out = child
        .wait_with_output()
        .expect("the server exits when stdin closes");

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stdout.trim().is_empty(),
        "an incomplete initialize gets no answer, not a partial one: {stdout}"
    );
    assert!(
        !out.status.success(),
        "and the server exits non-zero rather than pretending it ran"
    );
    assert!(
        stderr.contains("JsonRpcMessage"),
        "rmcp's own words name the refusal, which is what the issue quotes: {stderr}"
    );
}
