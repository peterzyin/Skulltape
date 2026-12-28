//! The real program against a library in memory: pipe, commands and MCP, without a window.
use serde_json::{json, Value};
use skulltape_control::{
    fake::{Fake, JPEG},
    ops, pipe_name, serve, to_base64,
};
use std::{
    io::{BufRead, BufReader, Lines, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

/// A settings folder of its own, and so a pipe of its own.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("skulltape-cli-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn with_app(name: &str) -> (Self, Arc<Fake>) {
        let (home, app) = (Self::new(name), Arc::new(Fake::default()));
        serve(&pipe_name(&home.0), app.clone()).unwrap();
        (home, app)
    }

    fn cli(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_skulltape-cli"));
        c.args(args)
            .env("SKULLTAPE_HOME", &self.0)
            .current_dir(&self.0);
        c
    }

    fn run(&self, line: &str) -> (i32, String, String) {
        let Output {
            status,
            stdout,
            stderr,
        } = self
            .cli(&line.split(' ').collect::<Vec<_>>())
            .output()
            .unwrap();
        let text = |b| String::from_utf8(b).unwrap().trim().to_owned();
        (status.code().unwrap(), text(stdout), text(stderr))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Agent {
    child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Agent {
    fn new(home: &Home) -> Self {
        let mut child = home
            .cli(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Self {
            child,
            input,
            lines,
        }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    fn next(&mut self) -> Value {
        serde_json::from_str(&self.lines.next().unwrap().unwrap()).unwrap()
    }

    fn ask(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let answer = self.next();
        assert_eq!(
            (&answer["id"], &answer["jsonrpc"]),
            (&json!(id), &json!("2.0")),
            "{answer}"
        );
        answer
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.ask(
            7,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        )["result"]
            .clone()
    }

    /// Closes the input, as a client does.
    fn leave(mut self) {
        drop(self.input);
        let started = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "it does not end with its client"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn commands() {
    let (home, app) = Home::with_app("commands");
    let (code, out, _) = home.run("list");
    assert_eq!(code, 0);
    assert!(
        out.contains("m1_r14") && out.contains("Mirage R14 3K"),
        "{out}"
    );

    let (code, out, _) = home.run("trim m1_r14 --first-kill -2 --json");
    let answer: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &answer["kills_inside"]), (0, &json!([2, 3])));

    let (code, out, _) = home.run("rename m1_r14 --name Clutch");
    assert!(code == 0 && out.contains("Clutch"), "{out}");
    let (_, out, _) = home.run("list --name clutch");
    assert!(out.contains("m1_r14") && !out.contains("m1_r3"), "{out}");

    let (code, out, _) = home.run("export m1_r14 --original --copy");
    assert!(code == 0 && out.contains(r"C:\exports\m1_r14.mp4"), "{out}");
    assert!(app.exports.lock().unwrap()[0].copy);

    let (code, out, _) = home.run("montage m1_r14 latest m1_r3 --name Best");
    assert!(code == 0 && out.contains("m1_r14, m2_r7, m1_r3"), "{out}");
    let (code, out, _) = home.run("export-montage latest --limit-mb 25 --copy");
    assert!(code == 0 && out.contains(r"C:\exports\Best.mp4"), "{out}");
    assert_eq!(app.montage_exports.lock().unwrap()[0].limit_mb, Some(25));
    assert!(home.run("montages").1.contains("montage_1"));

    let (code, out, _) = home.run("frame latest --out still.jpg");
    assert!(code == 0 && out.contains("still.jpg"), "{out}");
    assert_eq!(std::fs::read(home.0.join("still.jpg")).unwrap(), JPEG);
    home.run("frame latest --at 5");
    assert!(home.0.join("m2_r7 5.0s.jpg").exists());
}

#[test]
fn exit_codes() {
    let (home, app) = Home::with_app("codes");
    let (code, _, err) = home.run("get nothing");
    assert_eq!(code, 1);
    // In the words of the command line.
    assert!(err.contains("Use an id from list,"), "{err}");
    assert_eq!(home.run("get").0, 2);
    assert_eq!(home.run("list --limit 999").0, 2);
    app.settings.lock().unwrap().agent_control = false;
    let (code, _, err) = home.run("list");
    assert!(code == 4 && err.contains("Settings > App"), "{err}");
    let (code, out, _) = home.run("list --json");
    assert!(code == 4 && serde_json::from_str::<Value>(&out).unwrap()["error"].is_string());
    let (code, _, err) = Home::new("empty").run("list");
    assert!(code == 3 && err.contains("Start Skulltape"), "{err}");
    assert_eq!(home.run("help").0, 0);
}

#[test]
fn mcp_with_a_handshake() {
    let (home, app) = Home::with_app("mcp-old");
    let mut agent = Agent::new(&home);
    let hello = |version| json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}});
    let answer = agent.ask(0, "initialize", hello("2025-06-18"));
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(answer["result"]["serverInfo"]["name"], "skulltape");
    assert!(answer["result"]["capabilities"]["tools"].is_object());
    assert_eq!(
        agent.ask(0, "initialize", hello("1999-01-01"))["result"]["protocolVersion"],
        "2025-11-25"
    );
    // No answer to this one, so the next line belongs to the ping.
    agent.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    assert_eq!(agent.ask(1, "ping", json!({}))["result"], json!({}));

    let list = agent.ask(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), ops::OPS.len());
    let trim = tools.iter().find(|t| t["name"] == "trim_clip").unwrap();
    assert_eq!(trim["inputSchema"]["required"], json!(["clip"]));
    assert_eq!(
        trim["inputSchema"]["properties"]["first_kill"]["type"],
        "integer"
    );
    assert_eq!(
        trim["annotations"],
        json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false})
    );
    assert!(
        list.to_string().len() < 12_700,
        "the tools must not fill the model's context: {}",
        list.to_string().len()
    );

    let clip = agent.tool("get_clip", json!({"clip": "latest"}));
    assert_eq!(
        (&clip["isError"], &clip["structuredContent"]["id"]),
        (&json!(false), &json!("m2_r7"))
    );
    let text: Value = serde_json::from_str(clip["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, clip["structuredContent"]);

    let frame = agent.tool("clip_frame", json!({"clip": "latest"}));
    let picture = json!({"type": "image", "data": to_base64(JPEG), "mimeType": "image/jpeg"});
    assert_eq!(
        (&frame["content"][0], &frame["structuredContent"]),
        (&picture, &Value::Null)
    );

    // The model can correct these, so they are results.
    let wrong = agent.tool("trim_clip", json!({"clip": "latest", "first_kill": 9}));
    assert!(
        wrong["isError"] == true
            && wrong["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("1 to 5")
    );
    app.settings.lock().unwrap().agent_control = false;
    let off = agent.tool("status", json!({}));
    assert!(
        off["isError"] == true
            && off["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Settings > App")
    );
    // These it cannot.
    let code = |answer: Value| answer["error"]["code"].as_i64().unwrap();
    assert_eq!(
        code(agent.ask(3, "tools/call", json!({"name": "delete_clip"}))),
        -32602
    );
    assert_eq!(
        code(agent.ask(4, "tools/call", json!({"name": "status", "arguments": 3}))),
        -32602
    );
    assert_eq!(code(agent.ask(5, "resources/list", json!({}))), -32601);
    writeln!(agent.input, "{{nonsense").unwrap();
    assert_eq!(code(agent.next()), -32700);
    agent.send(json!([1]));
    assert_eq!(code(agent.next()), -32600);
    agent.leave();
}

#[test]
fn mcp_without_a_handshake() {
    let (home, _app) = Home::with_app("mcp-new");
    let mut agent = Agent::new(&home);
    let meta = |version: &str| json!({"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {}});
    let found = agent.ask(1, "server/discover", json!({"_meta": meta("2026-07-28")}));
    let result = &found["result"];
    assert_eq!(
        (&result["resultType"], &result["supportedVersions"]),
        (&json!("complete"), &json!(["2026-07-28"]))
    );
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "skulltape"
    );
    let list = agent.ask(2, "tools/list", json!({"_meta": meta("2026-07-28")}));
    assert!(list["result"]["ttlMs"].is_number() && list["result"]["cacheScope"] == "public");
    let call = agent.ask(
        3,
        "tools/call",
        json!({"name": "status", "_meta": meta("2026-07-28")}),
    );
    assert_eq!(
        (&call["result"]["resultType"], &call["result"]["isError"]),
        (&json!("complete"), &json!(false))
    );

    let wrong = agent.ask(4, "tools/list", json!({"_meta": meta("2099-01-01")}));
    assert_eq!(
        (
            &wrong["error"]["code"],
            &wrong["error"]["data"]["supported"][0]
        ),
        (&json!(-32022), &json!("2026-07-28"))
    );
    let bare = agent.ask(
        5,
        "tools/list",
        json!({"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}),
    );
    assert_eq!(bare["error"]["code"], -32602);
    agent.leave();
}

#[test]
fn mcp_progress_and_cancelling() {
    let (home, app) = Home::with_app("mcp-long");
    *app.export_step.lock().unwrap() = Duration::from_millis(5);
    let mut agent = Agent::new(&home);
    let export = |id: &str| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params":
            {"name": "export_clip", "arguments": {"clip": "latest"}, "_meta": {"progressToken": id}}})
    };
    agent.send(export("a"));
    let mut last = 0.0;
    let answer = loop {
        let message = agent.next();
        if message["method"] != "notifications/progress" {
            break message;
        }
        let done = message["params"]["progress"].as_f64().unwrap();
        assert!(message["params"]["progressToken"] == "a" && done > last);
        last = done;
    };
    assert!(
        last > 0.9 && answer["id"] == "a" && answer["result"]["isError"] == false,
        "{answer}"
    );

    agent.send(export("b"));
    // Other calls are answered meanwhile.
    agent.send(
        json!({"jsonrpc": "2.0", "id": "c", "method": "tools/call", "params": {"name": "status"}}),
    );
    while agent.next()["id"] != "c" {}
    agent.send(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "b"}}));
    let started = Instant::now();
    while !app.cancelled.load(Ordering::Relaxed) {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the export went on"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    agent.send(json!({"jsonrpc": "2.0", "id": "d", "method": "ping"}));
    loop {
        let message = agent.next();
        assert_ne!(message["id"], "b", "a cancelled call gets no answer");
        if message["id"] == "d" {
            break;
        }
    }
    agent.leave();
}
