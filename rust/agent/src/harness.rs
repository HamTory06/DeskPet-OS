//! Local integration fixtures. The host uses the real Rust planner in an isolated
//! profile. The model and MCP peers here cannot initiate an Internet request.
use crate::{
    clock::now,
    fixtures::{default_response, reply, search},
    search::Search,
    Agent, ChatEndpoint, Host, Input,
};
use chrono::Duration;
use deskpet_planner::Planner;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
        Mutex,
    },
};
use tempfile::TempDir;

pub(crate) fn tomorrow() -> String {
    (now().date_naive() + Duration::days(1)).to_string()
}
pub(crate) fn today() -> String {
    now().date_naive().to_string()
}

pub(crate) struct Rig {
    pub agent: Agent,
    pub planner: Planner,
    pub events: Mutex<Vec<Value>>,
    pub approvals: Mutex<Vec<Value>>,
    pub accept: AtomicBool,
    pub stop: AtomicBool,
    pub continue_once: AtomicBool,
    pub output: Mutex<Option<SyncSender<Input>>>,
    pub home: TempDir,
}
impl Rig {
    pub fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let planner = Planner::open(&home.path().join("notebook.sqlite3")).unwrap();
        let agent = Agent::open(home.path()).unwrap();
        Self {
            agent,
            planner,
            events: Mutex::default(),
            approvals: Mutex::default(),
            accept: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            continue_once: AtomicBool::new(false),
            output: Mutex::default(),
            home,
        }
    }
    pub fn approve_all(&self, allow: bool) {
        self.accept.store(allow, Ordering::Release);
    }
    pub fn selected(&self, kind: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == kind)
            .cloned()
            .collect()
    }
    pub fn decisions(&self) -> Vec<Value> {
        self.approvals.lock().unwrap().clone()
    }
    pub fn kinds(&self) -> Vec<String> {
        self.decisions()
            .iter()
            .map(|v| v["kind"].as_str().unwrap().into())
            .collect()
    }
    pub fn use_channel(&self, s: SyncSender<Input>) {
        *self.output.lock().unwrap() = Some(s);
    }
    pub fn chat(&self, config: &Value, question: &str, peer: &Peer) -> Result<(), String> {
        self.agent
            .run_chat(self, config, &json!({}), question, peer)
    }
    pub fn chat_with_search(
        &self,
        config: &Value,
        q: &str,
        peer: &Peer,
        search: &Search,
    ) -> Result<(), String> {
        crate::chat::complete(&self.agent, self, config, &json!({}), q, peer, search)
    }
}
impl Host for Rig {
    fn emit(&self, event: Value) {
        if let Some(tx) = self.output.lock().unwrap().as_ref() {
            match event["type"].as_str() {
                Some("interrupt") => {
                    tx.try_send(Input::Played(82)).unwrap();
                }
                Some("done") if !self.continue_once.swap(false, Ordering::AcqRel) => {
                    let _ = tx.try_send(Input::Stop);
                }
                Some("input_hold") if event["active"] == true => {
                    tx.try_send(Input::Pcm(vec![0; 7680])).unwrap();
                }
                _ => {}
            }
        }
        self.events.lock().unwrap().push(event);
    }
    fn approve(&self, title: &str, detail: &str, kind: &str) -> bool {
        self.approvals
            .lock()
            .unwrap()
            .push(json!({"title":title,"detail":detail,"kind":kind}));
        self.accept.load(Ordering::Acquire)
    }
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    fn bind(&self, name: &str, args: &Value) -> Result<(Value, String), String> {
        self.planner.bind(name, args)
    }
    fn execute(&self, name: &str, args: &Value) -> Result<Value, String> {
        self.planner.execute(name, args)
    }
    fn tools(&self) -> Value {
        deskpet_planner::tools()
    }
}
pub(crate) fn cfg(provider: &str, lang: &str) -> Value {
    json!({"ai":{"provider":provider,"model":"test-model","base_url":"test-origin"},
           "provider":"tavily","language":lang,"share":true,"mic":true,"audio":false,"servers":[]})
}
pub(crate) fn approved_search() -> Search {
    search("tavily", |url, _, msg| {
        if msg["method"] != "tools/call" {
            return default_response(url, msg);
        }
        let q = msg["params"]["arguments"]["query"]
            .as_str()
            .unwrap_or_default();
        let date = tomorrow();
        let content = if q.contains("성남") {
            format!("{date} 성남시 비 예보")
        } else {
            "공개 시험 뉴스 요약".to_owned()
        };
        Ok(reply(
            msg,
            json!({"structuredContent":{"results":[
                {"url":"https://alpha.example/weather","text":content,"published":today()},
                {"url":"https://beta.example/report","text":format!("자료 · {content}"),"published":today()}
            ]}}),
        ))
    })
}
pub(crate) fn answer(s: &str) -> Value {
    json!({"role":"assistant","content":s})
}
pub(crate) fn call(id: &str, name: &str, args: Value) -> Value {
    json!({"id":id,"type":"function","function":{"name":name,"arguments":args.to_string()}})
}
pub(crate) fn request(id: &str, name: &str, args: Value) -> Value {
    json!({"role":"assistant","content":null,"tool_calls":[call(id,name,args)]})
}

pub(crate) struct Peer {
    pub history: Mutex<Vec<Value>>,
    pending: Mutex<VecDeque<Value>>,
}
impl Peer {
    pub fn new(rows: Vec<Value>) -> Self {
        Self {
            history: Mutex::default(),
            pending: Mutex::new(rows.into()),
        }
    }
    pub fn seen(&self) -> Vec<Value> {
        self.history.lock().unwrap().clone()
    }
}
impl ChatEndpoint for Peer {
    fn complete(&self, messages: &[Value], tools: &[Value]) -> Result<Value, String> {
        self.history
            .lock()
            .unwrap()
            .push(json!({"messages":messages,"tools":tools}));
        self.pending
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "Unexpected call".to_string())
    }
}
