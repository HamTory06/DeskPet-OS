//! One opt-in keyless query with a fixed public phrase and no fallback.
//! This is never run by cargo test unless the ignored test is selected explicitly.
use deskpet_agent::{Agent, Host, Job};
use serde_json::{json, Value};
use std::{
    sync::{mpsc::sync_channel, Mutex},
    time::Instant,
};

const QUERY: &str =
    "OpenAI Realtime API voice activity detection silence_duration_ms threshold prefix_padding_ms";
#[derive(Default)]
struct Probe {
    result: Mutex<Option<Value>>,
}
impl Host for Probe {
    fn emit(&self, event: Value) {
        if event["type"] == "done" {
            *self.result.lock().unwrap() = Some(event);
        }
    }
    fn approve(&self, _: &str, detail: &str, kind: &str) -> bool {
        kind == "search" && detail.lines().nth(1) == Some(QUERY) && detail.starts_with("docs MCP\n")
    }
    fn cancelled(&self) -> bool {
        false
    }
    fn bind(&self, _: &str, _: &Value) -> Result<(Value, String), String> {
        Err("no writes in this test".into())
    }
    fn execute(&self, _: &str, _: &Value) -> Result<Value, String> {
        Err("no local notebook in this test".into())
    }
    fn tools(&self) -> Value {
        json!([])
    }
}

#[test]
#[ignore = "opt-in public documentation query, no OpenAI model requests"]
fn fixed_public_documentation_query() {
    let probe = Probe::default();
    let agent = Agent::open(std::path::Path::new(".")).unwrap();
    let (_, rx) = sync_channel(22);
    let config = json!({"language":"ko","provider":"docs","servers":[
        {"name":"docs","url":"https://developers.openai.com/mcp","tools":["search_openai_docs"]}
    ]});
    let started = Instant::now();
    agent
        .run(&probe, &config, &json!({}), Job::Search(QUERY.into()), rx)
        .unwrap();
    let response = probe.result.lock().unwrap().take().unwrap();
    let sources = response["sources"].as_array().unwrap();
    assert!(!sources.is_empty());
    assert!(sources.iter().any(|r| r["site"] == "developers.openai.com"
        && r["https"] == true
        && r["text"].as_str().is_some_and(|s| !s.trim().is_empty())));
    let measurements = sources
        .iter()
        .map(|r| {
            json!({"host":r["site"],"https":r["https"],
        "characters":r["text"].as_str().unwrap().chars().count(),"date":r["published"],
        "freshness":r["freshness"]})
        })
        .collect::<Vec<_>>();
    println!(
        "PUBLIC_MCP_OK {}",
        json!({
            "provider":"docs","tool":"search_openai_docs","one_fixed_query":true,"model_called":false,
            "elapsed_ms":started.elapsed().as_millis(),"observed_utc":chrono::Utc::now().to_rfc3339(),
            "sources":measurements
        })
    );
}
