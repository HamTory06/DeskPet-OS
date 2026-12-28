//! MCP Streamable HTTP, negotiated before disclosing a query. One session
//! per endpoint per operation. No tools/call replay or server-initiated actions.
use crate::{
    clip,
    network::{http_error, https, issue, quota, remaining, Result},
    strict,
};
use reqwest::{
    blocking::Client,
    header::{HeaderMap, HeaderValue},
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use url::Url;

pub(crate) const MODERN: &str = "2026-07-28";
pub(crate) const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const MAX: u64 = 524_288;
fn info() -> Value {
    json!({"name":"deskpet","version":"1.0"})
}

pub(crate) struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub reader: Box<dyn Read>,
}

/// The mock connector implements the same request boundary as real HTTPS.
pub(crate) trait Wire: Send {
    fn exchange(
        &mut self,
        headers: HeaderMap,
        request: Option<&Value>,
        deadline: Instant,
    ) -> Result<Reply>;
}
pub(crate) type Connector = Arc<dyn Fn(&str, Instant) -> Result<Box<dyn Wire>> + Send + Sync>;
struct Secure {
    url: String,
    client: Client,
}
pub(crate) fn connect(url: &str, deadline: Instant) -> Result<Box<dyn Wire>> {
    let target = Url::parse(url).map_err(|_| issue("settings"))?;
    if target.scheme() != "https"
        || target.port_or_known_default() != Some(443)
        || !target.username().is_empty()
        || target.password().is_some()
        || target.fragment().is_some()
        || target.query().is_some()
    {
        return Err(issue("blocked"));
    }
    let client = https(target.host_str().ok_or_else(|| issue("blocked"))?, deadline)?;
    Ok(Box::new(Secure {
        url: url.into(),
        client,
    }))
}
impl Wire for Secure {
    fn exchange(
        &mut self,
        headers: HeaderMap,
        request: Option<&Value>,
        deadline: Instant,
    ) -> Result<Reply> {
        let req = match request {
            Some(data) => self.client.post(&self.url).body(data.to_string()),
            None => self.client.delete(&self.url),
        };
        let response = req
            .headers(headers)
            .timeout(remaining(deadline)?)
            .send()
            .map_err(http_error)?;
        Ok(Reply {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            reader: Box::new(response),
        })
    }
}

fn io_issue(e: std::io::Error) -> crate::network::Issue {
    issue(
        if matches!(
            e.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        ) {
            "timeout"
        } else {
            "network"
        },
    )
}
fn bytes(reader: impl Read) -> Result<Vec<u8>> {
    let mut payload = Vec::new();
    reader
        .take(MAX + 1)
        .read_to_end(&mut payload)
        .map_err(io_issue)?;
    if payload.len() as u64 > MAX {
        return Err(issue("oversize"));
    }
    Ok(payload)
}

fn event(reader: impl Read, id: u64, deadline: Instant) -> Result<Value> {
    let mut reader = BufReader::new(reader.take(MAX + 1));
    let mut total = 0;
    let mut payload = Vec::new();
    let mut line = Vec::new();
    loop {
        remaining(deadline)?;
        line.clear();
        let read = reader.read_until(b'\n', &mut line).map_err(io_issue)?;
        total += read;
        if total as u64 > MAX {
            return Err(issue("oversize"));
        }
        if let Some(data) = line.strip_prefix(b"data:") {
            if !payload.is_empty() {
                payload.push(b'\n');
            }
            payload.extend_from_slice(data.trim_ascii());
        }
        if line.trim_ascii().is_empty() && !payload.is_empty() {
            let raw = payload.trim_ascii();
            if !raw.is_empty() && raw != b"[DONE]" {
                let packet = strict::parse(raw).ok_or_else(|| issue("protocol"))?;
                if packet["id"].as_u64() == Some(id) && packet.get("method").is_none() {
                    return Ok(packet);
                }
            }
            payload.clear();
        }
        if read == 0 {
            return Err(issue("protocol"));
        }
    }
}
fn send_header(h: &mut HeaderMap, key: &'static str, value: &str, sensitive: bool) -> Result<()> {
    let mut item = HeaderValue::from_str(value).map_err(|_| issue("settings"))?;
    item.set_sensitive(sensitive);
    h.insert(key, item);
    Ok(())
}
pub(crate) fn auth(provider: &str, key: &str) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    send_header(&mut headers, "content-type", "application/json", false)?;
    send_header(
        &mut headers,
        "accept",
        "application/json, text/event-stream",
        false,
    )?;
    match provider {
        "tavily" if key.is_empty() => {
            send_header(&mut headers, "x-tavily-access-mode", "keyless", false)?
        }
        "tavily" => send_header(
            &mut headers,
            "authorization",
            &format!("Bearer {key}"),
            true,
        )?,
        "exa" if !key.is_empty() => send_header(&mut headers, "x-api-key", key, true)?,
        _ => {}
    }
    Ok(headers)
}
pub(crate) struct Session {
    wire: Box<dyn Wire>,
    pub(crate) withdrawn: Option<Arc<AtomicBool>>,
    version: &'static str,
    deadline: Instant,
    seq: u64,
    headers: HeaderMap,
    sid: Option<String>,
}
impl Session {
    pub(crate) fn new(wire: Box<dyn Wire>, headers: HeaderMap, deadline: Instant) -> Self {
        Self {
            wire,
            withdrawn: None,
            version: MODERN,
            deadline,
            seq: 0,
            headers,
            sid: None,
        }
    }
    pub(crate) fn version(&self) -> &'static str {
        self.version
    }

    fn authorized(&self) -> Result<()> {
        if self
            .withdrawn
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Acquire))
        {
            return Err(issue("cancelled"));
        }
        remaining(self.deadline).map(|_| ())
    }

    fn rpc(&mut self, method: &str, mut params: Value, probe: bool) -> Result<Value> {
        self.authorized()?;
        let notification = method == "notifications/initialized";
        let mut h = self.headers.clone();
        if self.version == MODERN {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion":MODERN,
                "io.modelcontextprotocol/clientInfo":info(),
                "io.modelcontextprotocol/clientCapabilities":{}
            });
            send_header(&mut h, "mcp-method", method, false)?;
            if method == "tools/call" {
                send_header(
                    &mut h,
                    "mcp-name",
                    params["name"].as_str().ok_or_else(|| issue("tool"))?,
                    false,
                )?;
            }
        }
        if method != "initialize" {
            send_header(&mut h, "mcp-protocol-version", self.version, false)?;
        }
        if let Some(sid) = &self.sid {
            send_header(&mut h, "mcp-session-id", sid, true)?;
        }
        let mut body = json!({"jsonrpc":"2.0","method":method,"params":params});
        if !notification {
            self.seq += 1;
            body["id"] = self.seq.into();
        }
        self.authorized()?;
        let reply = self.wire.exchange(h, Some(&body), self.deadline)?;
        self.authorized()?;
        match reply.status {
            429 => {
                let wait = reply
                    .headers
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| re!(r"^[0-9]{1,6}$").is_match(s))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                return Err(quota(wait));
            }
            401 | 403 => return Err(issue("credentials")),
            408 | 504 => return Err(issue("timeout")),
            300..=399 => return Err(issue("blocked")),
            400 | 404 | 405 if probe => {
                let raw = bytes(reply.reader)?;
                let code = strict::parse(&raw).and_then(|v| v["error"]["code"].as_i64());
                if let Some(reserved @ -32099..=-32020) = code {
                    return Err(issue(if reserved == -32022 {
                        "version"
                    } else {
                        "protocol"
                    }));
                }
                return Err(issue("legacy"));
            }
            200..=299 => {}
            _ => return Err(issue("remote")),
        }
        if method == "initialize" {
            if let Some(value) = reply.headers.get("mcp-session-id") {
                let sid = value.to_str().map_err(|_| issue("protocol"))?;
                if !re!(r"^[!-~]{1,512}$").is_match(sid) {
                    return Err(issue("protocol"));
                }
                self.sid = Some(sid.to_owned());
            }
        }
        if notification {
            return Ok(Value::Null);
        }
        if reply
            .headers
            .get("content-encoding")
            .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(issue("protocol"));
        }
        let media = reply
            .headers
            .get("content-type")
            .and_then(|s| s.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let mut obj = if media == "text/event-stream" {
            event(reply.reader, self.seq, self.deadline)?
        } else if media == "application/json" || media.ends_with("+json") {
            strict::parse(&bytes(reply.reader)?).ok_or_else(|| issue("protocol"))?
        } else {
            return Err(issue("protocol"));
        };
        if obj["jsonrpc"] != "2.0"
            || obj["id"].as_u64() != Some(self.seq)
            || obj.get("method").is_some()
        {
            return Err(issue("protocol"));
        }
        if let Some(error) = obj.get("error") {
            if obj.get("result").is_some() {
                return Err(issue("protocol"));
            }
            let code = error["code"].as_i64();
            if matches!(code, Some(-32022 | -32020)) {
                return Err(issue("version"));
            }
            let message = clip(error["message"].as_str().unwrap_or(""), 800);
            if code == Some(429)
                || re!(r"(?i)rate[ _-]?limit|quota|too many requests").is_match(message)
            {
                return Err(quota(0));
            }
            return Err(issue(if code == Some(-32602) {
                "schema"
            } else {
                "remote"
            }));
        }
        let result = obj["result"].take();
        if !result.is_object() || result["resultType"] == "input_required" {
            return Err(issue("protocol"));
        }
        Ok(result)
    }

    pub(crate) fn tools(&mut self, legacy: bool) -> Result<Vec<Value>> {
        let first = if legacy {
            None
        } else {
            match self.rpc("tools/list", json!({}), true) {
                Ok(page) => Some(page),
                Err(e) if e.code == "legacy" => None,
                Err(e) => return Err(e),
            }
        };
        let mut page = if let Some(page) = first {
            page
        } else {
            self.version = LEGACY[0];
            let hello = self.rpc(
                "initialize",
                json!({
                    "protocolVersion":self.version,"capabilities":{},"clientInfo":info()
                }),
                false,
            )?;
            self.version = LEGACY
                .into_iter()
                .find(|s| hello["protocolVersion"] == *s)
                .ok_or_else(|| issue("version"))?;
            self.rpc("notifications/initialized", json!({}), false)?;
            self.rpc("tools/list", json!({}), false)?
        };
        let mut tools = Vec::new();
        let mut seen = HashSet::new();
        for index in 0..6 {
            let rows = page["tools"].take();
            let Value::Array(rows) = rows else {
                return Err(issue("protocol"));
            };
            if rows.len() > 256 {
                return Err(issue("protocol"));
            }
            tools.extend(rows.into_iter().filter(Value::is_object));
            let cursor = &page["nextCursor"];
            if cursor.is_null() || cursor == "" {
                return Ok(tools);
            }
            let cursor = cursor.as_str().ok_or_else(|| issue("protocol"))?;
            if cursor.chars().count() > 1024 || !seen.insert(cursor.to_owned()) || index == 5 {
                return Err(issue("protocol"));
            }
            page = self.rpc("tools/list", json!({"cursor":cursor}), false)?;
        }
        Err(issue("protocol"))
    }

    pub(crate) fn call(&mut self, name: &str, args: Value) -> Result<Value> {
        self.rpc("tools/call", json!({"name":name,"arguments":args}), false)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(sid) = self.sid.take() {
            let now = Instant::now();
            if self.deadline.saturating_duration_since(now) > Duration::from_millis(300) {
                let mut h = self.headers.clone();
                if send_header(&mut h, "mcp-session-id", &sid, true).is_ok()
                    && send_header(&mut h, "mcp-protocol-version", self.version, false).is_ok()
                {
                    let deadline = (now + Duration::from_secs(1))
                        .min(self.deadline - Duration::from_millis(200));
                    let _ = self.wire.exchange(h, None, deadline);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;
    use std::{io::Cursor, sync::Mutex};
    const END: &str = "https://mcp.exa.ai/mcp";
    fn fixture(
        f: impl Fn(&str, &HeaderMap, &Value) -> Result<Reply> + Send + Sync + 'static,
    ) -> Session {
        let end = Instant::now() + Duration::from_secs(3);
        Session::new(connector(f)(END, end).unwrap(), HeaderMap::new(), end)
    }
    #[test]
    fn strict_session_and_legacy_sse_cleanup() {
        let _guard = gate();
        let events = Arc::new(Mutex::new(Vec::new()));
        let log = events.clone();
        let service = search("exa", move |url, h, msg| {
            let method = msg["method"].as_str().unwrap();
            log.lock().unwrap().push(method.to_owned());
            if msg["params"].get("_meta").is_some() {
                assert_eq!(method, "tools/list");
                assert_eq!(h["mcp-method"], "tools/list");
                return Ok(raw(400, "application/json", r#"{"error":{"code":-32000}}"#));
            }
            if method == "initialize" {
                assert!(h.get("mcp-session-id").is_none());
                let mut hello = reply(msg, json!({"protocolVersion":"2025-11-25"}));
                hello
                    .headers
                    .insert("mcp-session-id", HeaderValue::from_static("test-session"));
                return Ok(hello);
            }
            assert_eq!(h["mcp-session-id"], "test-session");
            assert_eq!(h["mcp-protocol-version"], "2025-11-25");
            assert!(h["mcp-session-id"].is_sensitive());
            if method == "notifications/initialized" {
                assert!(msg.get("id").is_none());
                return Ok(raw(202, "text/plain", ""));
            }
            if method == "DELETE" {
                return Ok(raw(405, "text/plain", ""));
            }
            let result = if method == "tools/list" {
                json!({"tools":[default_tool(url)]})
            } else {
                proof()
            };
            let wrapper = json!({"jsonrpc":"2.0","id":msg["id"],"result":result})
                .to_string()
                .replacen("\"result\":", "\"result\":\r\ndata: ", 1);
            let event=format!(": keepalive\r\n\r\ndata: {{\"method\":\"notifications/progress\"}}\r\n\r\ndata: {{\"id\":999}}\r\n\r\nevent: message\r\ndata: {wrapper}\r\n\r\n");
            Ok(raw(200, "text/event-stream; charset=utf-8", event))
        });
        let result = service.search("공공 데이터", None, &|| false).unwrap();
        assert_eq!(result["protocol"], "2025-11-25");
        assert_eq!(
            *events.lock().unwrap(),
            [
                "tools/list",
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call",
                "DELETE"
            ]
        );
        events.lock().unwrap().clear();
        service.discover(&|| false).unwrap();
        assert_eq!(events.lock().unwrap()[0], "initialize");
    }

    #[test]
    fn no_downgrade_on_reserved_error_and_no_tool_replay() {
        let mut s =
            fixture(|_, _, _| Ok(raw(400, "application/json", r#"{"error":{"code":-32022}}"#)));
        assert_eq!(s.tools(false).unwrap_err().code, "version");
        assert_eq!(s.seq, 1);
        let mut s = fixture(|_, _, _| Ok(raw(400, "application/json", "{}")));
        assert_eq!(
            s.call("tavily_search", json!({"query":"행사"}))
                .unwrap_err()
                .code,
            "remote"
        );
        assert_eq!(s.seq, 1);
        let mut s = fixture(|_, _, m| match m["method"].as_str().unwrap() {
            "initialize" => Ok(reply(m, json!({"protocolVersion":"unsupported"}))),
            _ => Ok(raw(405, "text/plain", "")),
        });
        assert_eq!(s.tools(false).unwrap_err().code, "version");
    }

    #[test]
    fn response_is_bound_to_method_request_id_size_and_media() {
        for (status, media, raw_data, err) in [
            (301, "text/plain", "external", "blocked"),
            (401, "text/plain", "auth", "credentials"),
            (504, "text/plain", "text", "timeout"),
            (500, "text/plain", "error", "remote"),
            (200, "text/html", "<html>", "protocol"),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
                "protocol",
            ),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":true,"result":{}}"#,
                "protocol",
            ),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","result":{}}"#,
                "protocol",
            ),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"input_required"}}"#,
                "protocol",
            ),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32602,"message":"private"}}"#,
                "schema",
            ),
            (
                200,
                "application/json",
                r#"{"jsonrpc":"2.0","id":1,"error":{"code":429,"message":"private"}}"#,
                "quota",
            ),
        ] {
            let mut s = fixture(move |_, _, _| Ok(raw(status, media, raw_data)));
            let error = s.tools(false).unwrap_err();
            assert_eq!(error.code, err);
            assert!(!error.label().contains("private"));
        }
        let mut s =
            fixture(|_, _, _| Ok(raw(200, "application/json", vec![b'x'; MAX as usize + 1])));
        assert_eq!(s.tools(false).unwrap_err().code, "oversize");
        let mut s = fixture(|_, _, msg| {
            let mut r = reply(msg, json!({"tools":[]}));
            r.headers
                .insert("content-encoding", HeaderValue::from_static("gzip"));
            Ok(r)
        });
        assert_eq!(s.tools(false).unwrap_err().code, "protocol");
    }

    #[test]
    fn final_unterminated_sse_event_deadline_and_cap() {
        let deadline = Instant::now() + Duration::from_secs(1);
        assert_eq!(
            event(Cursor::new(b"data: {\"id\":1}"), 1, deadline).unwrap()["id"],
            1
        );
        assert_eq!(
            event(Cursor::new(b""), 1, Instant::now() - Duration::from_secs(2))
                .unwrap_err()
                .code,
            "timeout"
        );
        assert_eq!(
            event(Cursor::new(vec![b'x'; MAX as usize + 1]), 1, deadline)
                .unwrap_err()
                .code,
            "oversize"
        );
    }

    #[test]
    fn pagination_follows_cursor_once_and_detects_loops() {
        let mut s = fixture(|_, _, msg| {
            let v = if msg["params"]["cursor"] == "two" {
                json!({"tools":[declaration("second")]})
            } else {
                json!({"tools":[declaration("first")],"nextCursor":"two"})
            };
            Ok(reply(msg, v))
        });
        assert_eq!(s.tools(false).unwrap().len(), 2);
        let mut s = fixture(|_, _, msg| Ok(reply(msg, json!({"tools":[],"nextCursor":"loop"}))));
        assert_eq!(s.tools(false).unwrap_err().code, "protocol");
        assert_eq!(s.seq, 2);
        let mut s = fixture(|_, _, msg| {
            Ok(reply(
                msg,
                json!({"tools":[],"nextCursor":msg["id"].to_string()}),
            ))
        });
        assert_eq!(s.tools(false).unwrap_err().code, "protocol");
        assert_eq!(s.seq, 6);
    }
}
