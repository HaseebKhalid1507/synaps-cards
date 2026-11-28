//! B5's baseline, frozen: what the agent sees at 5e1f872, the commit B5's
//! measurement is calibrated against (`fixtures/blocks/b5-baseline/`). The
//! built extension, on the wire, against bytes captured there, not against
//! today's own declaration: the two descriptions, the two schemas, the
//! `initialize` result, and `cards_block`'s answer to every call in the
//! corpus, under every setting that leaves `blocks/2` off. This file runs
//! unchanged at 5e1f872 itself. A change to any of it is a B5 change: the
//! baseline moves only in a reviewed PR that says so (after B5b, say).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn base(name: &str) -> String {
    let p = root().join("fixtures/blocks/b5-baseline").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn base_json(name: &str) -> Value {
    serde_json::from_str(&base(name)).unwrap()
}

/// Every config that leaves `blocks/2` off, and whether `blocks` is on:
/// `blocks` off (with or without a catalog), then on, in two spellings,
/// with `blocks_catalog` absent or anything but 2.
fn configs() -> Vec<(Value, bool)> {
    let mut all = vec![
        (json!({}), false),
        (json!({ "blocks": false }), false),
        (json!({ "blocks": "false" }), false),
        (json!({ "blocks_catalog": 2 }), false),
        (json!({ "blocks": "no", "blocks_catalog": "2" }), false),
    ];
    let catalogs = [
        json!(null),
        json!(1),
        json!("1"),
        json!(" 1 "),
        json!("blocks/1"),
        json!(""),
        json!(3),
        json!("3"),
        json!("blocks/3"),
        json!(0),
        json!(-2),
        json!(2.0),
        json!("2.0"),
        json!("two"),
        json!("blocks/02"),
        json!(true),
        json!([2]),
    ];
    for on in [json!(true), json!("true")] {
        all.push((json!({ "blocks": on }), true));
        for c in &catalogs {
            all.push((json!({ "blocks": on, "blocks_catalog": c }), true));
        }
    }
    all
}

struct Ext {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Ext {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_cards-ext"))
            .current_dir(root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Ext { child, stdin, stdout, next: 1 }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
        self.stdin.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
        self.stdin.flush().unwrap();
        let mut length = None;
        loop {
            let mut line = String::new();
            assert!(self.stdout.read_line(&mut line).unwrap() > 0, "the extension closed stdout");
            let line = line.trim();
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').unwrap();
            if name.trim().eq_ignore_ascii_case("Content-Length") {
                length = Some(value.trim().parse::<usize>().unwrap());
            }
        }
        let mut body = vec![0; length.expect("Content-Length")];
        self.stdout.read_exact(&mut body).unwrap();
        let reply: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(reply["id"], id, "{reply}");
        reply
    }

    /// `initialize` as `dev` sends it, with the config the host resolved.
    fn initialize(config: &Value) -> (Self, Value) {
        let mut ext = Ext::start();
        let reply = ext.request(
            "initialize",
            json!({
                "synaps_version": "0.12.0",
                "extension_protocol_version": 1,
                "plugin_id": "cards",
                "plugin_root": root().to_string_lossy(),
                "config": config,
                "features": ["inject.forget"],
            }),
        );
        assert!(reply.get("error").is_none(), "{config}: {reply}");
        let result = reply["result"].clone();
        (ext, result)
    }

    fn close(mut self) {
        assert_eq!(self.request("shutdown", Value::Null)["result"], Value::Null);
        assert!(self.child.wait().unwrap().success());
    }
}

fn tools(result: &Value) -> &Vec<Value> {
    result["capabilities"]["tools"].as_array().unwrap()
}

/// The descriptions, byte for byte: `description.md` and, on,
/// `description-block.md`, as 5e1f872 declares them (trimmed at the end).
#[test]
fn the_descriptions_are_5e1f872s() {
    let want = [base("description.md"), base("description-block.md")];
    for (config, on) in configs() {
        let (ext, result) = Ext::initialize(&config);
        let got: Vec<&str> = tools(&result).iter().map(|t| t["description"].as_str().unwrap()).collect();
        let want: Vec<&str> = want.iter().take(if on { 2 } else { 1 }).map(|d| d.trim_end()).collect();
        assert_eq!(got, want, "{config}");
        ext.close();
    }
}

/// The input schemas: `schema.json` and, on, `schema-blocks.json`, prose
/// included.
#[test]
fn the_schemas_are_5e1f872s() {
    let want = [base_json("schema.json"), base_json("schema-blocks.json")];
    for (config, on) in configs() {
        let (ext, result) = Ext::initialize(&config);
        let got: Vec<&Value> = tools(&result).iter().map(|t| &t["input_schema"]).collect();
        let want: Vec<&Value> = want.iter().take(if on { 2 } else { 1 }).collect();
        assert_eq!(got, want, "{config}");
        ext.close();
    }
}

/// The whole `initialize` result: the protocol, the tools, their names and
/// keys, nothing added.
#[test]
fn the_declaration_is_5e1f872s() {
    let frozen = base_json("initialize.json");
    for (config, on) in configs() {
        let (ext, result) = Ext::initialize(&config);
        assert_eq!(result, frozen[if on { "blocks_on" } else { "blocks_off" }], "{config}");
        ext.close();
    }
}

/// `cards_block`'s answers: every call of the corpus (`outputs.json`), the
/// top strip's included, gets 5e1f872's result line or its JSON-RPC error.
/// Sixteen calls to a chat, so the rate (30 a minute) stays out of it.
#[test]
fn blocks_1_answers_as_5e1f872_did() {
    let frozen = base_json("outputs.json");
    let cases = frozen["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 209);
    for (config, _) in configs().into_iter().filter(|(_, on)| *on) {
        let (mut ext, _) = Ext::initialize(&config);
        for (i, case) in cases.iter().enumerate() {
            let params =
                json!({ "name": "block", "input": case["input"], "session_id": format!("b5-{}", i / 16), "cwd": "/home/u/project" });
            let reply = ext.request("tool.call", params);
            let got = match case.get("error") {
                Some(_) => json!({ "error": reply["error"] }),
                None => json!({ "result": reply["result"]["content"] }),
            };
            let want = match case.get("error") {
                Some(e) => json!({ "error": e }),
                None => json!({ "result": case["result"] }),
            };
            assert_eq!(got, want, "{config}: {}: {reply}", case["about"]);
        }
        ext.close();
    }
}
