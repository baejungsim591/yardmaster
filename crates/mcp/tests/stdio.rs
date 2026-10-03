//! Drives the real binary over stdio: initialize, list tools, call `whois` on a port this
//! test holds, and `list_ports`. Guards against protocol drift in `rmcp` and against the
//! server hanging when the client closes stdin.

// Integration-test helpers are not under `cfg(test)`, so clippy's tests exemption misses
// them; tests may panic on unexpected states (CLAUDE.md).
#![allow(clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

fn rpc(id: u64, method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

/// Spawn the server, send every message, close stdin, and collect the JSON responses.
/// The server must exit on its own once stdin reaches EOF.
fn run_session(messages: &[String]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_yardmaster-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn yardmaster-mcp");
    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");

    // Safety net: never let a broken server hang the test suite.
    let pid = child.id();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(30));
        let _ = Command::new(if cfg!(windows) { "taskkill" } else { "kill" })
            .args(if cfg!(windows) {
                vec!["/PID".to_string(), pid.to_string(), "/F".to_string()]
            } else {
                vec!["-9".to_string(), pid.to_string()]
            })
            .output();
    });

    for m in messages {
        writeln!(stdin, "{m}").expect("write");
    }
    stdin.flush().expect("flush");
    drop(stdin);

    let responses: Vec<Value> = BufReader::new(stdout)
        .lines()
        .map(|l| l.expect("read line"))
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(&l).expect("json line"))
        .collect();
    let status = child.wait().expect("wait");
    assert!(status.success(), "server exited with {status}");
    responses
}

fn by_id(responses: &[Value], id: u64) -> &Value {
    responses
        .iter()
        .find(|r| r["id"] == json!(id))
        .unwrap_or_else(|| panic!("no response with id {id}: {responses:?}"))
}

#[test]
fn handshake_list_tools_and_call() {
    let held = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = held.local_addr().expect("addr").port();

    let messages = [
        rpc(
            1,
            "initialize",
            &json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "yardmaster-test", "version": "0" }
            }),
        ),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        rpc(2, "tools/list", &json!({})),
        rpc(
            3,
            "tools/call",
            &json!({ "name": "whois", "arguments": { "port": port } }),
        ),
        rpc(
            4,
            "tools/call",
            &json!({ "name": "list_ports", "arguments": {} }),
        ),
        rpc(
            5,
            "tools/call",
            &json!({ "name": "get_free_port", "arguments": { "from": port, "to": port.saturating_add(50) } }),
        ),
    ];
    let responses = run_session(&messages);
    let by_id = |id: u64| by_id(&responses, id);

    let init = by_id(1);
    assert_eq!(init["result"]["serverInfo"]["name"], "yardmaster");
    assert!(init["result"]["instructions"]
        .as_str()
        .is_some_and(|s| s.contains("kill_port")));

    let tools: Vec<&str> = by_id(2)["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "list_ports",
        "whois",
        "get_free_port",
        "kill_port",
        "wait_for_port",
        "my_footprint",
    ] {
        assert!(
            tools.contains(&expected),
            "missing tool {expected}: {tools:?}"
        );
    }
    let kill = by_id(2)["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|t| t["name"] == "kill_port")
        .expect("kill_port");
    assert_eq!(kill["annotations"]["destructiveHint"], json!(true));

    let whois = &by_id(3)["result"]["structuredContent"];
    assert_eq!(whois["listening"], json!(true));
    assert_eq!(whois["listener"]["pid"], json!(std::process::id()));
    assert_eq!(whois["listener"]["port"], json!(port));

    let list = &by_id(4)["result"]["structuredContent"];
    assert!(list["ports"].is_array());
    assert!(list["notes"].is_array());

    let free = &by_id(5)["result"]["structuredContent"];
    let got = free["port"].as_u64().expect("port");
    assert_ne!(got, u64::from(port), "must skip the port this test holds");
}
