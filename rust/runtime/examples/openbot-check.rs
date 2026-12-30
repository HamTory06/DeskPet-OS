//! Device-side probe for tests/openbot/run.py. Synthetic profiles only.
//! No external endpoint, inherited session, production profile or real audio.
use momo::app::Assistant;
use serde_json::{json, Value};
use std::{
    env,
    io::Write,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

struct Lab {
    app: Arc<Assistant>,
    _home: tempfile::TempDir,
    token: String,
}
impl Lab {
    fn new(language: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let token = env::var("DESKPET_QA_ENGINE_TOKEN").expect("test session required");
        let port = env::var("DESKPET_QA_ENGINE_PORT")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        assert!(port >= 1024 && token.len() >= 24);
        let app = Assistant::open(home.path(), true).unwrap();
        app.start();
        let lab = Self {
            app,
            _home: home,
            token,
        };
        lab.action(json!({"action":"setup"}));
        lab.action(json!({"action":"settings","values":{"language":language,"mic":false,"camera":false,"audio":false,"share":false}}));
        let mut ai = json!({"provider":"openbot","base_url":format!("http://127.0.0.1:{port}"),"model":"auto"});
        if port == 4215 {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            writeln!(
                opts.open(lab._home.path().join("openbot.token")).unwrap(),
                "{}",
                lab.token
            )
            .unwrap();
            ai["local_pair"] = json!(true);
        } else {
            ai["secret"] = json!(lab.token);
        }
        for op in ["ai_test", "ai_models"] {
            let r = lab.action(json!({"action":op,"ai":ai}));
            assert_eq!(r["models"][0], "auto");
            assert_eq!(r["models"].as_array().unwrap().len(), 2);
        }
        let pending = lab.action(json!({"action":"ai_apply","ai":ai}));
        lab.choose(&pending, true);
        let cfg = lab.app.config();
        assert_eq!(cfg["ai"]["provider"], "openbot");
        assert!(cfg["share"] == false && cfg["mic"] == false);
        assert!(cfg["ai"]["key_set"] == true && !cfg.to_string().contains(&lab.token));
        lab.action(json!({"action":"settings","values":{"share":true}}));
        lab
    }
    fn action(&self, d: Value) -> Value {
        let v = self.app.action(d).expect("isolated request failed");
        assert!(!v.to_string().contains(&self.token));
        v
    }
    fn choose(&self, pending: &Value, allow: bool) {
        let id = pending["pending"]["id"]
            .as_str()
            .expect("missing confirmation");
        self.action(json!({"action":"confirm","id":id,"allow":allow}));
    }
    fn wait(&self) -> Value {
        let begin = Instant::now();
        loop {
            let s = self.app.state();
            if s["pending"].is_object() || s["busy"] == false {
                assert!(!s.to_string().contains(&self.token));
                return s;
            }
            assert!(begin.elapsed().as_secs() < 95, "engine timeout");
            thread::sleep(Duration::from_millis(25))
        }
    }
    fn start(&self, text: &str) {
        self.action(json!({"action":"chat","text":text}));
    }
    fn talk(&self, text: &str) -> Value {
        self.start(text);
        self.wait()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.app.shutdown();
        thread::sleep(Duration::from_millis(140));
    }
}

fn last(s: &Value) -> &str {
    s["history"]
        .as_array()
        .and_then(|h| h.last())
        .and_then(|m| m["text"].as_str())
        .unwrap_or("")
}

const ALERT: &str = "For this device please acknowledge the current alert now";
fn main() {
    let real = match env::var("DESKPET_QA_ENGINE_MODE").as_deref() {
        Ok("fixture") => false,
        Ok("model") => true,
        _ => panic!("use the isolated test runner"),
    };
    for (language, q) in [
        ("ko", "모모야, 오늘 하루를 위한 짧은 응원 문장을 적어 줘."),
        (
            "en",
            "Say hello in one short friendly sentence for my desk.",
        ),
        ("ja", "短い朝の挨拶を一つ書いてください。"),
        ("zh-CN", "写一句简短温暖的早安问候。"),
    ] {
        let lab = Lab::new(language);
        let s = lab.talk(q);
        let reply = last(&s);
        assert_eq!(
            s["history"].as_array().unwrap().last().unwrap()["role"],
            "assistant"
        );
        assert_ne!(reply, q, "echoed request");
        println!(
            "{}",
            json!({"test":"greeting","language":language,"text":reply})
        );
        assert!(
            s["pending"].is_null()
                && !reply.is_empty()
                && !reply.contains("<think")
                && !reply.contains("trace-marker")
        );
        if !real {
            assert!(reply.contains("MOMO_OK"), "did not reach OpenBot");
        }
    }
    // This phrasing deliberately goes through the actual model rather than
    // the short local path. The local model may only propose the action.
    assert!(deskpet_system::parse(ALERT, "en").unwrap().is_empty());
    for allow in [false, true] {
        let lab = Lab::new("en");
        let initial = lab.app.config();
        for phrase in ["Open settings", "Set volume to 39%"] {
            let blocked = lab.talk(phrase);
            assert!(blocked["pending"].is_null());
            assert_eq!(blocked["config"], initial);
            assert_eq!(last(&blocked), deskpet_system::settings_notice("en"));
        }
        lab.action(json!({"action":"planner","name":"timer","arguments":{"seconds":1,"title":"DeskPet QA"}}));
        let start = Instant::now();
        while lab.app.state()["alerts"].as_array().unwrap().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(15));
            thread::sleep(Duration::from_millis(100));
        }
        let first = lab.talk(ALERT);
        let offered = first["pending"]["detail"]
            .as_str()
            .is_some_and(|d| d.contains("DeskPet QA"));
        assert_eq!(first["config"], initial);
        if offered {
            lab.choose(&first, allow);
        }
        let result = if offered { lab.wait() } else { first };
        let pending = result["alerts"].as_array().unwrap().len();
        println!(
            "{}",
            json!({"test":"ack-current","approved":allow,"offered":offered,"unread":pending,"preferencesUnchanged":result["config"]==initial,"settingsBlocked":2,"text":last(&result)})
        );
        assert!(offered);
        assert_eq!(pending, usize::from(!allow));
        assert_eq!(result["config"], initial);
        assert_eq!(last(&result) == "Alert acknowledged.", allow);
    }
    if real {
        return;
    }
    let lab = Lab::new("en");
    let clock = lab.talk("Please wish me a pleasant morning using your clock for context.");
    println!("{}", json!({"test":"clock","answer":last(&clock)}));
    assert!(last(&clock).contains("CLOCK_OK") && clock["pending"].is_null());
    let mismatched = lab.talk("For this device please open my tasks now");
    assert!(mismatched["pending"].is_null() && mismatched["config"]["volume"] != 90);
    let initial = lab.app.config();
    let forged = lab.talk("Give me a very short greeting for the afternoon.");
    assert!(forged["pending"].is_null() && lab.app.config() == initial);
    assert!(!last(&forged).contains("FAKE_OK"));
    lab.start("Please write a short greeting about a mountain.");
    thread::sleep(Duration::from_millis(650));
    assert_eq!(lab.app.state()["busy"], true);
    let t = Instant::now();
    lab.action(json!({"action":"stop"}));
    let stopped = lab.wait();
    assert!(
        stopped["busy"] == false
            && stopped["pending"].is_null()
            && t.elapsed() < Duration::from_secs(3)
    );
    assert_eq!(lab.app.config(), initial);
    println!(
        "{}",
        json!({"test":"abort","returnedMs":t.elapsed().as_millis(),"mismatchRejected":true,"unlistedRejected":true})
    );
}
