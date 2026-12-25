//! Both per-request MCP and the initialize/initialized handshake used by
//! earlier stdio clients. No model, shell, network, or arbitrary writes.
use super::{Service, scope::revision};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

const VERSION: &str = "2026-07-28";
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const INFO: &str = "Saved, read-only project snapshot. Proposals require review in Prism. Re-enable access in the project window for a fresh snapshot.";

#[derive(Default)]
pub(super) enum Connection {
    #[default]
    New,
    Starting,
    Ready,
}

pub(super) enum Dispatch {
    Reply(Value),
    Call {
        id: Value,
        params: Value,
        modern: bool,
    },
    Cancel(Value),
    Silent,
}

pub(super) fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
pub(super) fn result(id: &Value, mut value: Value, modern: bool) -> Value {
    if modern {
        value["resultType"] = json!("complete");
    }
    json!({"jsonrpc":"2.0","id":id,"result":value})
}

impl Connection {
    pub fn dispatch(&mut self, line: &[u8]) -> Dispatch {
        use Dispatch::*;
        let Ok(request) = serde_json::from_slice::<Value>(line) else {
            return Reply(error(&Value::Null, -32700, "Parse error"));
        };
        let invalid = || Reply(error(&Value::Null, -32600, "Invalid request"));
        if request["jsonrpc"] != "2.0" {
            return invalid();
        }
        let Some(method) = request["method"].as_str() else {
            return invalid();
        };
        let params = &request["params"];
        let Some(id) = request.get("id") else {
            return match method {
                "notifications/initialized" if matches!(self, Self::Starting) => {
                    *self = Self::Ready;
                    Silent
                }
                "notifications/cancelled" => Cancel(params["requestId"].clone()),
                _ => Silent,
            };
        };
        if !(id.is_i64() || id.is_u64() || id.is_string()) || method.starts_with("notifications/") {
            return invalid();
        }
        let bad_params = || Reply(error(id, -32602, "Invalid parameters"));
        if request.get("params").is_some_and(|p| !p.is_object()) {
            return bad_params();
        }
        let metadata = &params["_meta"];
        let version = metadata.get("io.modelcontextprotocol/protocolVersion");
        let modern = version.is_some();
        let reply = |v| Reply(result(id, v, modern));
        let info = json!({"name":"prism","version":env!("CARGO_PKG_VERSION")});
        if let Some(v) = version {
            if v != VERSION {
                let mut e = error(id, -32022, "Unsupported protocol version");
                e["error"]["data"] = json!({"supported":[VERSION],"requested":v});
                return Reply(e);
            }
            if !metadata["io.modelcontextprotocol/clientCapabilities"].is_object() {
                return bad_params();
            }
        } else if method == "initialize" && matches!(self, Self::New) {
            let Some(version) = params["protocolVersion"].as_str() else {
                return bad_params();
            };
            let version = if LEGACY.contains(&version) {
                version
            } else {
                LEGACY[0]
            };
            *self = Self::Starting;
            return reply(
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":info,"instructions":INFO}),
            );
        } else if method != "ping" && !matches!(self, Self::Ready) {
            return Reply(error(
                id,
                -32600,
                "Initialize the client or supply MCP request metadata",
            ));
        }
        match method {
            "ping" => reply(json!({})),
            "server/discover" if modern => reply(json!({
                "supportedVersions":[VERSION],"capabilities":{"tools":{}},
                "instructions":INFO,"ttlMs":0,"cacheScope":"private",
                "_meta":{"io.modelcontextprotocol/serverInfo":info}
            })),
            "tools/list" => reply(json!({"tools":tools()})),
            "tools/call" if params["name"].is_string() => Call {
                id: id.clone(),
                params: params.clone(),
                modern,
            },
            "tools/call" => bad_params(),
            _ => Reply(error(id, -32601, "Method not found")),
        }
    }
}

fn tools() -> Value {
    let no_args = json!({"type":"object","properties":{},"additionalProperties":false});
    json!([
        {"name":"list_sources","description":"List saved LaTeX sources and the build entry in the shared snapshot.","inputSchema":no_args},
        {"name":"read_source","description":"Read one listed UTF-8 source and its revision.","inputSchema":{
            "type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}},
        {"name":"propose_edit","description":"Queue a single literal replacement for the author in Prism. No file changes until approval.","inputSchema":{
            "type":"object","properties":{"path":{"type":"string"},"revision":{"type":"string"},
                "old_text":{"type":"string","minLength":1},"new_text":{"type":"string"}},
            "required":["path","revision","old_text","new_text"],"additionalProperties":false}},
        {"name":"compile","description":"Run an offline check on the original shared snapshot. Return diagnostics without publishing a PDF.","inputSchema":no_args}
    ])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    revision: String,
    old_text: String,
    new_text: String,
}

pub(super) fn call(
    service: &Service,
    id: &Value,
    params: &Value,
    modern: bool,
    cancel: &AtomicBool,
) -> Value {
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let invalid = || error(id, -32602, "Unknown tool or invalid arguments");
    let Some(fields) = args.as_object() else {
        return invalid();
    };
    let scope = &service.scope;
    let response = match params["name"].as_str().unwrap_or_default() {
        "list_sources" if fields.is_empty() => {
            Ok(json!({"main":scope.main,"sources":scope.sources.keys().collect::<Vec<_>>()}))
        }
        "read_source" if fields.len() == 1 => {
            let Some(path) = args["path"].as_str() else {
                return invalid();
            };
            scope
                .source(path)
                .map(|text| json!({"path":path,"revision":revision(text),"text":text}))
        }
        "propose_edit" => {
            let Ok(edit) = serde_json::from_value::<Edit>(args) else {
                return invalid();
            };
            scope
                .proposal(&edit.path, &edit.revision, &edit.old_text, &edit.new_text)
                .and_then(|p| service.propose(p, cancel))
                .map(|()| json!({"status":"pending_review","path":edit.path}))
        }
        "compile" if fields.is_empty() => scope
            .diagnostics(cancel)
            .map_err(|_| anyhow::anyhow!("Could not check the shared snapshot.")),
        _ => return invalid(),
    };
    let payload = match response {
        Ok(v) => json!({"content":[{"type":"text","text":v.to_string()}],"isError":false}),
        Err(e) => json!({"content":[{"type":"text","text":e.to_string()}],"isError":true}),
    };
    result(id, payload, modern)
}
