//! An MCP server over stdio: https://modelcontextprotocol.io/specification
//!
//! Two kinds of clients exist. Since 2026-07-28 every request names its protocol version in `_meta`; before
//! that, a client opened with `initialize`. A server may serve both, and this one does.
use crate::app;
use serde_json::{json, Value};
use skulltape_control::{ask, ops, Done, Effect, Op, Request, Trouble};
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

const NEW: [&str; 1] = ["2026-07-28"];
/// With `initialize`, newest first.
const OLD: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_KEY: &str = "io.modelcontextprotocol/serverInfo";

const NOT_JSON: i64 = -32700;
const NOT_A_REQUEST: i64 = -32600;
const NO_SUCH_METHOD: i64 = -32601;
const WRONG_PARAMS: i64 = -32602;
const WRONG_VERSION: i64 = -32022;

/// Said once to the model, so only what no single tool can say.
const INSTRUCTIONS: &str = "Skulltape records the user's CS2 matches and makes a clip of every round with kills. \
    Start with list_clips, or get_clip with `latest`. Then use the id from the answer: `latest` changes while the user \
    plays. Times are seconds from the start of the clip. Trim and tracks are saved with the clip and take effect in \
    export_clip, which writes a new file. For several clips in one video: make_montage, then export_montage. Clips cannot be deleted or uploaded from here.";

type Failed = (i64, String, Option<Value>);

/// Calls that run, by request id; set to true to cancel.
type Running = Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>;

/// Until the client closes our input.
pub fn serve() {
    let running = Running::default();
    for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
        if !line.trim_ascii().is_empty() {
            receive(&line, &running);
        }
    }
    // Answers that are nearly there still go out; an export that nobody waits for does not hold us.
    let closed = Instant::now();
    while !lock(&running).is_empty() && closed.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(10));
    }
}

fn receive(line: &[u8], running: &Running) {
    let message: Value = match serde_json::from_slice(line) {
        Ok(message) => message,
        Err(_) => {
            return send(&error(
                &Value::Null,
                (NOT_JSON, "This line is not JSON.".into(), None),
            ))
        }
    };
    let (method, id, params) = (
        message["method"].as_str(),
        &message["id"],
        &message["params"],
    );
    match (method, id) {
        (Some("notifications/cancelled"), Value::Null) => {
            if let Some(cancel) = lock(running).get(&params["requestId"].to_string()) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        (Some(_), Value::Null) => {}
        (Some(method), Value::String(_) | Value::Number(_)) => match request(method, params) {
            Ok(Next::Answer(result)) => {
                send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
            }
            Ok(Next::Call(op)) => call(op, id.clone(), params.clone(), running.clone()),
            Err(failed) => send(&error(id, failed)),
        },
        _ => send(&error(
            &Value::Null,
            (
                NOT_A_REQUEST,
                "This is not a JSON-RPC request.".into(),
                None,
            ),
        )),
    }
}

enum Next {
    Answer(Value),
    /// Takes time, so it gets a thread.
    Call(&'static Op),
}

fn request(method: &str, params: &Value) -> Result<Next, Failed> {
    if method == "initialize" {
        // We name the version we speak if the client's is another; it decides whether it goes on.
        let asked = params["protocolVersion"].as_str().unwrap_or_default();
        return Ok(Next::Answer(json!({
            "protocolVersion": OLD.iter().find(|v| **v == asked).unwrap_or(&OLD[0]),
            "capabilities": {"tools": {}},
            "serverInfo": server(),
            "instructions": INSTRUCTIONS,
        })));
    }
    let new = is_new(params);
    if new {
        let asked = &params["_meta"][VERSION_KEY];
        if !NEW.iter().any(|v| asked == v) {
            let supported: Vec<_> = NEW.iter().chain(&OLD).collect();
            let data = json!({"supported": supported, "requested": asked});
            return Err((
                WRONG_VERSION,
                "Unsupported protocol version".into(),
                Some(data),
            ));
        }
        if !params["_meta"][CAPABILITIES_KEY].is_object() {
            return Err((
                WRONG_PARAMS,
                format!("_meta lacks {CAPABILITIES_KEY}."),
                None,
            ));
        }
    }
    // The answers are the same for everyone until Skulltape is updated.
    let lasting = |mut result: Value| {
        if new {
            result["ttlMs"] = 3_600_000.into();
            result["cacheScope"] = "public".into();
        }
        Ok(Next::Answer(finish(result, new)))
    };
    match method {
        "ping" => Ok(Next::Answer(finish(json!({}), new))),
        "server/discover" if new => lasting(json!({
            "supportedVersions": NEW,
            "capabilities": {"tools": {}},
            "instructions": INSTRUCTIONS,
        })),
        "tools/list" => lasting(json!({"tools": ops::OPS.iter().map(tool).collect::<Vec<_>>()})),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !matches!(params["arguments"], Value::Null | Value::Object(_)) {
                return Err((WRONG_PARAMS, "`arguments` must be an object.".into(), None));
            }
            match ops::find(name) {
                Some(op) => Ok(Next::Call(op)),
                None => Err((WRONG_PARAMS, format!("Unknown tool: {name}"), None)),
            }
        }
        _ => Err((NO_SUCH_METHOD, format!("Unknown method: {method}"), None)),
    }
}

fn is_new(params: &Value) -> bool {
    !params["_meta"][VERSION_KEY].is_null()
}

/// What clients since 2026-07-28 expect in every result.
fn finish(mut result: Value, new: bool) -> Value {
    if new {
        result["resultType"] = "complete".into();
        result["_meta"] = json!({SERVER_KEY: server()});
    }
    result
}

fn server() -> Value {
    json!({"name": "skulltape", "version": env!("CARGO_PKG_VERSION")})
}

fn tool(op: &Op) -> Value {
    json!({
        "name": op.name,
        "title": op.title,
        "description": op.what,
        "inputSchema": op.input_schema(),
        "annotations": {
            "readOnlyHint": op.effect == Effect::Read,
            // No operation loses anything the user made.
            "destructiveHint": false,
            "idempotentHint": op.effect != Effect::Make,
            "openWorldHint": false,
        },
    })
}

fn call(op: &'static Op, id: Value, params: Value, running: Running) {
    let cancel = Arc::new(AtomicBool::new(false));
    lock(&running).insert(id.to_string(), cancel.clone());
    thread::spawn(move || {
        let result = finish(perform(op, &params, &cancel), is_new(&params));
        let mut running = lock(&running);
        running.remove(&id.to_string());
        // Nothing may follow a cancellation.
        if !cancel.load(Ordering::Relaxed) {
            send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
        }
    });
}

fn perform(op: &Op, params: &Value, cancel: &AtomicBool) -> Value {
    let request = Request {
        op: op.name.into(),
        args: params["arguments"].as_object().cloned().unwrap_or_default(),
    };
    let token = &params["_meta"]["progressToken"];
    let mut last = -1.0;
    let mut progress = |done: f32| {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if !token.is_null() {
            // At least one more each time: the app reports no smaller steps, and it must grow.
            let percent = f64::from(done * 100.0).round().max(last + 1.0);
            last = percent;
            let params = json!({"progressToken": token, "progress": percent / 100.0, "total": 1});
            send(&json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": params}));
        }
        true
    };
    let done = app::reach().and_then(|pipe| {
        ask(pipe, &request, &mut progress).map_err(|trouble| match trouble {
            Trouble::App(failure) => failure.message,
            Trouble::Lost | Trouble::Stopped => app::LOST.into(),
        })
    });
    match done {
        // Some clients drop the content when there is a structuredContent, and the picture with it.
        Ok(Done {
            data,
            image: Some(image),
        }) => json!({
            "content": [
                {"type": "image", "data": image.base64, "mimeType": image.mime},
                {"type": "text", "text": data.to_string()},
            ],
            "isError": false,
        }),
        Ok(Done { data, image: None }) => json!({
            "content": [{"type": "text", "text": data.to_string()}],
            "structuredContent": data,
            "isError": false,
        }),
        Err(message) => json!({"content": [{"type": "text", "text": message}], "isError": true}),
    }
}

fn error(id: &Value, (code, message, data): Failed) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    let mut out = json!({"jsonrpc": "2.0"});
    if !id.is_null() {
        out["id"] = id.clone();
    }
    out["error"] = error;
    out
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    // If the client is gone, our input closes too and we end.
    let _ = writeln!(out, "{message}").and_then(|_| out.flush());
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
