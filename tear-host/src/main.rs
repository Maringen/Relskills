//! A tear model of the Relskills HTTP API.
//!
//! Each trial starts the real `relskills` binary on a fresh in-memory store
//! (no seed) and drives it over HTTP: create employees, try an unauthenticated
//! write, and relate two existing employees. The model tracks only what the
//! API's replies promise; the graph itself is read back from `GET /graph`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tear_host::{
    expect_eq, serve_tests, Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World,
};

const ADMIN_TOKEN: &str = "tear-secret";

// ----------------------------------------------------------------------
// The app under test: a real server process
// ----------------------------------------------------------------------

struct App {
    child: Child,
    port: u16,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|addr| addr.port())
        .expect("a loopback port")
}

/// Minimal HTTP/1.1 client: the host only needs status + JSON body.
fn http(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;

    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        request.push_str("Content-Type: application/json\r\n");
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes())?;
    if let Some(body) = body {
        stream.write_all(body.as_bytes())?;
    }

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = match raw.split_once("\r\n\r\n") {
        Some(parts) => parts,
        None => (raw.as_str(), ""),
    };
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);

    let chunked = head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked");
    let body = if chunked {
        decode_chunked(body)
    } else {
        body.to_string()
    };
    Ok((status, body))
}

fn decode_chunked(mut body: &str) -> String {
    let mut out = String::new();
    loop {
        let Some((size, rest)) = body.split_once("\r\n") else {
            break;
        };
        let Ok(size) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        if rest.len() < size {
            break;
        }
        out.push_str(&rest[..size]);
        body = rest[size..].strip_prefix("\r\n").unwrap_or(&rest[size..]);
    }
    out
}

fn binary_path() -> String {
    std::env::var("RELSKILLS_BIN").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../target/debug/relskills").to_string()
    })
}

// ----------------------------------------------------------------------
// Actions and replies
// ----------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    /// `POST /employees` with the admin token.
    AddEmployee { id: String, name: String },
    /// The same write without a token: it must never touch the graph.
    AddEmployeeAnon { id: String, name: String },
    /// `POST /relate` between two employees that already exist.
    Relate { source: String, target: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct Reply {
    status: u16,
    body: Value,
}

#[derive(Debug, Default, Serialize)]
struct Model {
    /// Business id -> the name the API should have stored for it.
    nodes: BTreeMap<String, String>,
    /// Business ids whose relationship a successful `relate` created.
    edges: BTreeSet<(String, String)>,
}

// ----------------------------------------------------------------------
// Host
// ----------------------------------------------------------------------

struct ApiHost;

impl Host for ApiHost {
    type App = App;
    type Action = Action;
    type Reply = Reply;
    type Snap = Value;

    fn open(&self, _ctx: &HostCtx) -> Result<App, Failure> {
        let binary = binary_path();
        if !std::path::Path::new(&binary).exists() {
            return Err(Failure::assert(
                "server-binary",
                format!("{binary} is missing; build it with `cargo build --bin relskills`"),
            ));
        }
        let port = free_port();
        let child = Command::new(&binary)
            .env("BIND_ADDR", format!("127.0.0.1:{port}"))
            .env("RELATE_DATABASE", ":memory:")
            .env("RELSKILLS_SEED", "0")
            .env("ADMIN_TOKEN", ADMIN_TOKEN)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| Failure::assert("spawn", format!("could not start {binary}: {err}")))?;

        let app = App { child, port };
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match http(app.port, "GET", "/health", None, None) {
                Ok((200, _)) => return Ok(app),
                Ok((status, _)) => {
                    if Instant::now() > deadline {
                        return Err(Failure::assert(
                            "server-ready",
                            format!("the server answered {status} on /health"),
                        ));
                    }
                }
                Err(_) if Instant::now() > deadline => {
                    return Err(Failure::assert(
                        "server-ready",
                        "the server never started listening",
                    ));
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn act(&self, app: &mut App, action: Action, _ctx: &HostCtx) -> Result<Reply, Failure> {
        let (status, body) = match action {
            Action::AddEmployee { id, name } => {
                let payload = json!({ "id": id, "name": name }).to_string();
                http(app.port, "POST", "/employees", Some(&payload), Some(ADMIN_TOKEN))
            }
            Action::AddEmployeeAnon { id, name } => {
                let payload = json!({ "id": id, "name": name }).to_string();
                http(app.port, "POST", "/employees", Some(&payload), None)
            }
            Action::Relate { source, target } => {
                let payload = json!({
                    "source_label": "Employee",
                    "source_id": source,
                    "target_label": "Employee",
                    "target_id": target,
                    "rel_type": "REPORTS_TO",
                })
                .to_string();
                http(app.port, "POST", "/relate", Some(&payload), Some(ADMIN_TOKEN))
            }
        }
        .map_err(|err| Failure::assert("http", format!("request failed: {err}")))?;

        let body = serde_json::from_str(&body).unwrap_or(Value::String(body));
        Ok(Reply { status, body })
    }

    fn observe(&self, app: &App, _ctx: &HostCtx) -> Option<Value> {
        let (status, body) = http(app.port, "GET", "/graph", None, None).ok()?;
        (status == 200).then(|| serde_json::from_str(&body).unwrap_or(Value::Null))
    }
}

// ----------------------------------------------------------------------
// Test
// ----------------------------------------------------------------------

/// `padded` writes names with surrounding whitespace; the core variant does
/// not, so the auth and relationship invariants are exercised on their own
/// while the whitespace bug is reported separately.
struct ApiTest {
    padded: bool,
}

impl Test for ApiTest {
    type State = Model;
    type Action = Action;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: if self.padded {
                "relskills-api-padded".to_owned()
            } else {
                "relskills-api".to_owned()
            },
            description: Some("employees, auth and relationships over HTTP".to_owned()),
            max_steps: Some(12),
            bug: None,
            services: None,
            hosts: vec!["api".to_owned()],
            concurrency: Some(2),
            allow_pending: None,
            processes: Some(2),
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("api", ApiHost)
    }

    fn state(&self) -> Model {
        Model::default()
    }

    fn choices(&self, w: &World<'_, Model>) -> Vec<Choice<Action>> {
        let step = w.step;
        // Every other write carries the padding a client may send; the rest
        // are plain. Names are unique per step so a label identifies a node.
        let name = if self.padded && step % 2 == 1 {
            format!("  Emp {step}  ")
        } else {
            format!("Emp {step}")
        };
        let mut choices = vec![
            Choice::exact(Action::AddEmployee {
                id: format!("e{step}"),
                name,
            })
            .weight(3),
            Choice::exact(Action::AddEmployeeAnon {
                id: format!("anon{step}"),
                name: format!("Anon {step}"),
            }),
        ];
        let ids: Vec<&String> = w.state.nodes.keys().collect();
        if let [first, second, ..] = ids.as_slice() {
            choices.push(Choice::exact(Action::Relate {
                source: (*first).clone(),
                target: (*second).clone(),
            }));
        }
        choices
    }

    fn act(&self, w: &mut World<'_, Model>, action: Action) -> Result<(), Failure> {
        w.send("api", action);
        Ok(())
    }

    fn reply(
        &self,
        w: &mut World<'_, Model>,
        sent: &Sent,
        reply: Value,
    ) -> Result<(), Failure> {
        let reply: Reply = serde_json::from_value(reply)
            .map_err(|err| Failure::assert("reply", format!("undecodable reply: {err}")))?;
        let action: Action = sent
            .decode::<Action>()
            .map_err(|err| Failure::assert("reply", format!("undecodable action: {err}")))?;

        match &action {
            Action::AddEmployee { id, name } => {
                expect_eq!("create-status", reply.status, 200u16);
                w.state
                    .nodes
                    .insert(id.trim().to_owned(), name.trim().to_owned());
            }
            Action::AddEmployeeAnon { .. } => {
                // A missing token must be refused before anything is written.
                expect_eq!("anonymous-write-refused", reply.status, 401u16);
            }
            Action::Relate { source, target } => {
                expect_eq!("relate-status", reply.status, 200u16);
                let created = reply
                    .body
                    .pointer("/counters/relationships_created")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if created >= 1 {
                    w.state
                        .edges
                        .insert((source.clone(), target.clone()));
                }
            }
        }
        Ok(())
    }

    fn check(&self, w: &World<'_, Model>) -> Result<(), Failure> {
        let graph = &w.snapshots["api"];
        let nodes = graph["nodes"].as_array().cloned().unwrap_or_default();
        let edges = graph["edges"].as_array().cloned().unwrap_or_default();

        expect_eq!("node-count", nodes.len(), w.state.nodes.len());

        let mut observed: Vec<String> = nodes
            .iter()
            .filter_map(|node| node["label"].as_str().map(str::to_owned))
            .collect();
        observed.sort();
        let mut expected: Vec<String> = w.state.nodes.values().cloned().collect();
        expected.sort();
        expect_eq!("node-labels", observed, expected);

        // Element ids are opaque, so an edge is checked by the labels of the
        // nodes it connects; the model's names are unique.
        let label_of: BTreeMap<&str, &str> = nodes
            .iter()
            .filter_map(|node| {
                Some((
                    node["id"].as_str()?,
                    node["label"].as_str().unwrap_or_default(),
                ))
            })
            .collect();
        for (source, target) in &w.state.edges {
            let source_label = w.state.nodes.get(source).map(String::as_str).unwrap_or("");
            let target_label = w.state.nodes.get(target).map(String::as_str).unwrap_or("");
            let found = edges.iter().any(|edge| {
                let from = edge["source"].as_str().and_then(|id| label_of.get(id));
                let to = edge["target"].as_str().and_then(|id| label_of.get(id));
                from == Some(&source_label) && to == Some(&target_label)
            });
            if !found {
                return Err(Failure::assert(
                    "edge-exists",
                    format!("no {source_label} -> {target_label} edge after a successful relate"),
                ));
            }
        }
        Ok(())
    }
}

fn main() {
    let tests = vec![
        Box::new(ApiTest { padded: false }) as Box<dyn tear_host::ErasedTest>,
        Box::new(ApiTest { padded: true }),
    ];
    if let Err(err) = serve_tests(tests) {
        eprintln!("relskills-tear-host: {err}");
        std::process::exit(1);
    }
}
