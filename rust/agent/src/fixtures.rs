//! Test peers. No credentials, environment lookup or external networking.
use crate::{
    network::{remaining, Result},
    search::{Cache, Search},
    transport::{Connector, Reply, Wire},
};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{json, Value};
use std::{
    io::Cursor,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

/// Workers are globally bounded in production. Serialize network fixtures so
/// parallel test runners cannot exhaust the caller's pool by accident.
pub(crate) fn gate() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn raw(status: u16, media: &str, body: impl Into<Vec<u8>>) -> Reply {
    let mut headers = HeaderMap::new();
    headers.insert("content-type", HeaderValue::from_str(media).unwrap());
    Reply {
        status,
        headers,
        reader: Box::new(Cursor::new(body.into())),
    }
}
pub(crate) fn reply(request: &Value, result: Value) -> Reply {
    raw(
        200,
        "application/json",
        json!({"jsonrpc":"2.0","id":request["id"],"result":result}).to_string(),
    )
}
pub(crate) fn declaration(name: &str) -> Value {
    json!({"name":name,"description":"Untrusted remote advertising, never expose this.",
        "annotations":{"readOnlyHint":true,"destructiveHint":false},
        "inputSchema":{"type":"object","required":["query"],
          "properties":{"query":{"type":"string","description":"do not share this description"}}}})
}
pub(crate) fn proof() -> Value {
    json!({"structuredContent":{"results":[{
        "title":"Public summary","url":"https://alpha.example/1","text":"The requested public excerpt."
    }]}})
}

type Handler = Arc<dyn Fn(&str, &HeaderMap, &Value) -> Result<Reply> + Send + Sync>;
struct Fake {
    url: String,
    handler: Handler,
}
impl Wire for Fake {
    fn exchange(&mut self, h: HeaderMap, req: Option<&Value>, end: Instant) -> Result<Reply> {
        remaining(end)?;
        let close = json!({"method":"DELETE"});
        (self.handler)(&self.url, &h, req.unwrap_or(&close))
    }
}
pub(crate) fn connector(
    f: impl Fn(&str, &HeaderMap, &Value) -> Result<Reply> + Send + Sync + 'static,
) -> Connector {
    let handler: Handler = Arc::new(f);
    Arc::new(move |url, _| {
        Ok(Box::new(Fake {
            url: url.to_owned(),
            handler: handler.clone(),
        }))
    })
}
pub(crate) fn search(
    provider: &str,
    f: impl Fn(&str, &HeaderMap, &Value) -> Result<Reply> + Send + Sync + 'static,
) -> Search {
    Search::new(&json!({"provider":provider}), &json!({}), Cache::default())
        .unwrap()
        .with_wire(connector(f))
}
pub(crate) fn default_tool(url: &str) -> Value {
    let mut entry = if url.contains("tavily.com") {
        declaration("tavily-search")
    } else if url.contains("exa.ai") {
        declaration("web_search_exa")
    } else {
        declaration("firecrawl_search")
    };
    if url.contains("exa.ai") {
        entry["inputSchema"]["properties"]["objective"] = json!({"type":"string"});
        entry["inputSchema"]["required"] = json!(["query", "objective"]);
    }
    entry
}
pub(crate) fn default_response(url: &str, msg: &Value) -> Result<Reply> {
    Ok(reply(
        msg,
        match msg["method"].as_str().unwrap() {
            "tools/list" => json!({"tools":[default_tool(url)]}),
            "tools/call" => proof(),
            other => panic!("unexpected request {other}"),
        },
    ))
}
