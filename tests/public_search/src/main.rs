//! A single fixed keyless public hardware query through the unmodified agent.
//! No home directory or application credentials are read. The output is metadata only.
use deskpet_agent::{Agent, Host, Job};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{mpsc::sync_channel, Mutex},
    time::Instant,
};
const QUERY: &str = "Raspberry Pi 5 official product specifications processor Broadcom BCM2712";
#[derive(Default)]
struct Public {
    result: Mutex<Option<Value>>,
    approvals: Mutex<usize>,
}
impl Host for Public {
    fn emit(&self, event: Value) {
        if event["type"] == "done" {
            *self.result.lock().unwrap() = Some(event);
        }
    }
    fn approve(&self, _: &str, detail: &str, kind: &str) -> bool {
        let mut n = self.approvals.lock().unwrap();
        *n += 1;
        *n == 1
            && kind == "search"
            && detail.lines().nth(1) == Some(QUERY)
            && detail.starts_with("tavily 또는 exa 또는 firecrawl MCP\n")
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn bind(&self, _: &str, _: &Value) -> Result<(Value, String), String> {
        Err("No binding".into())
    }
    fn execute(&self, _: &str, _: &Value) -> Result<Value, String> {
        Err("No local data".into())
    }
    fn tools(&self) -> Value {
        json!([])
    }
}
fn main() -> Result<(), String> {
    if !std::env::args().skip(1).eq(["--public-query"]) {
        return Err(
            "Pass --public-query to send one fixed hardware search to public MCP providers.".into(),
        );
    }
    let host = Public::default();
    let agent = Agent::open(Path::new("."))?;
    let cfg = json!({"provider":"auto","servers":[],"language":"ko","share":false,"openai":false});
    let started = chrono::Utc::now().to_rfc3339();
    let t = Instant::now();
    let discovery = agent.discover(&cfg, &json!({}));
    let discovery_time = t.elapsed().as_millis();
    let tools =
        discovery
            .as_ref()
            .ok()
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter().map(|r|json!({
     "provider":r["provider"],"tool":r["name"],"query_field":r["query_field"],
     "required":r["inputSchema"]["required"]
 })).collect::<Vec<_>>()
            })
            .unwrap_or_default();
    let (_, rx) = sync_channel(22);
    let t = Instant::now();
    let outcome = agent.run(&host, &cfg, &json!({}), Job::Search(QUERY.to_owned()), rx);
    let elapsed = t.elapsed().as_millis();
    let done = host.result.lock().unwrap().take().unwrap_or(Value::Null);
    let rows=done["sources"].as_array().map(|rows|rows.iter().map(|r|{
    let text=r["text"].as_str().unwrap_or("");
    json!({"host":r["site"],"https":r["https"],"characters":text.chars().count(),
           "contains_bcm2712":text.to_ascii_lowercase().contains("bcm2712"),"published":r["published"],
           "freshness":r["freshness"],"attributed":r["url"].as_str().is_some_and(|u|!u.is_empty()) && !text.is_empty()})
 }).collect::<Vec<_>>()).unwrap_or_default();
    let report = json!({"started_utc":started,"finished_utc":chrono::Utc::now().to_rfc3339(),
  "query":QUERY, "approvals":*host.approvals.lock().unwrap(), "supplied_keys":0, "model_called":false,
  "tools":tools,"discover_error":discovery.err(),"discover_ms":discovery_time,
  "success":outcome.is_ok()&&!rows.is_empty(),"elapsed_ms":elapsed,"error":outcome.err(),
  "status":done["text"],"sources":rows});
    println!("{report}");
    if report["success"] != true || report["approvals"] != 1 {
        return Err("Public results unavailable. Review provider status before retrying.".into());
    }
    Ok(())
}
