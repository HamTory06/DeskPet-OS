//! MCP endpoint choice, per-provider credentials, bounded fallback and quota backoff.
use crate::{
    clock,
    network::{self, issue, quota, Result},
    schema::{self, Server},
    sources,
    transport::{self, Connector, Session, LEGACY},
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use unicode_casefold::UnicodeCaseFold;

#[derive(Default)]
struct ProviderState {
    cooldown: Option<Instant>,
    legacy: Option<Instant>,
}
#[derive(Clone, Default)]
pub(crate) struct Cache(Arc<Mutex<HashMap<String, ProviderState>>>);

#[derive(Clone)]
pub(crate) struct Search {
    endpoints: Vec<Server>,
    lang: crate::Lang,
    cache: Cache,
    keys: [String; 2],
    secrets: Vec<String>,
    timeout: Duration,
    connect: Connector,
}

impl Search {
    pub(crate) fn new(config: &Value, keys: &Value, cache: Cache) -> Result<Self> {
        let provider = match config.get("provider") {
            Some(v) => v.as_str().ok_or_else(|| issue("settings"))?,
            None => "auto",
        };
        let servers = match config.get("servers") {
            Some(v) => schema::registered(v)?,
            None => schema::registered(&json!([]))?,
        };
        // Adding a server never includes it in fallback. Explicit selection sends
        // the query to that provider alone, even when it cannot answer.
        let endpoints: Vec<Server> = if provider == "auto" {
            servers.into_iter().take(3).collect()
        } else {
            servers.into_iter().filter(|s| s.name == provider).collect()
        };
        if endpoints.is_empty() {
            return Err(issue("permission"));
        }
        let key = |name: &str| -> Result<String> {
            let raw = match keys.get(name) {
                Some(v) => v.as_str().ok_or_else(|| issue("settings"))?,
                None => "",
            };
            let lower = raw.to_ascii_lowercase();
            if raw.len() > 512
                || !raw.bytes().all(|b| b.is_ascii_graphic())
                || lower.starts_with("sk-")
                || (name == "exa" && lower.starts_with("tvly-"))
                || (!raw.is_empty()
                    && ["openai", "ai"]
                        .iter()
                        .any(|k| keys.get(*k).and_then(Value::as_str) == Some(raw)))
            {
                return Err(issue("settings"));
            }
            Ok(raw.into())
        };
        let tavily = key("tavily")?;
        let exa = key("exa")?;
        if !tavily.is_empty() && tavily == exa {
            return Err(issue("settings"));
        }
        let secrets = keys
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Self {
            endpoints,
            lang: crate::Lang::from_config(config),
            cache,
            keys: [tavily, exa],
            secrets,
            timeout: Duration::from_secs(12),
            connect: Arc::new(transport::connect),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_wire(mut self, wire: Connector) -> Self {
        self.connect = wire;
        self
    }

    pub(crate) fn permitted_names(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.endpoints
            .iter()
            .flat_map(|s| s.tools.iter())
            .filter(|s| seen.insert(s.as_str()))
            .cloned()
            .collect()
    }
    pub(crate) fn destinations(&self) -> String {
        self.endpoints
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(self.lang.t(" 또는 ", " or ", " または ", " 或 "))
    }
    pub(crate) fn query(&self, s: &str) -> Result<String> {
        sources::checked_query(s, &self.secrets)
    }
    fn chosen(&self, tool: Option<&str>) -> Result<Vec<(Server, Option<String>)>> {
        let mut order = Vec::new();
        if let Some(preferred) = tool {
            if !schema::tool_name(preferred) {
                return Err(issue("permission"));
            }
            let mut found = self
                .endpoints
                .iter()
                .filter(|s| s.tools.iter().any(|t| t == preferred));
            let first = found.next().ok_or_else(|| issue("permission"))?;
            if found.next().is_some() {
                return Err(issue("permission"));
            }
            order.push((first.clone(), Some(preferred.to_owned())));
            order.extend(
                self.endpoints
                    .iter()
                    .filter(|s| s.name != first.name)
                    .cloned()
                    .map(|s| (s, None)),
            );
        } else {
            order.extend(self.endpoints.iter().cloned().map(|s| (s, None)));
        }
        Ok(order)
    }
    fn state<T>(&self, server: &Server, f: impl FnOnce(&mut ProviderState) -> T) -> Result<T> {
        let mut all = self.cache.0.lock().map_err(|_| issue("busy"))?;
        if all.len() > 32 {
            let now = Instant::now();
            all.retain(|_, s| {
                s.cooldown.is_some_and(|x| x > now) || s.legacy.is_some_and(|x| x > now)
            });
        }
        Ok(f(all.entry(server.url.clone()).or_default()))
    }

    fn one(
        &self,
        server: &Server,
        tool: Option<&str>,
        query: Option<&str>,
        end: Instant,
        revoked: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Value> {
        let legacy = self.state(server, |s| {
            s.legacy.is_some_and(|stamp| stamp > Instant::now())
        })?;
        let headers = transport::auth(
            &server.name,
            match server.name.as_str() {
                "tavily" => &self.keys[0],
                "exa" => &self.keys[1],
                _ => "",
            },
        )?;
        let mut session = Session::new((self.connect)(&server.url, end)?, headers, end);
        session.withdrawn = Some(revoked);
        let items = match session.tools(legacy) {
            Ok(list) => list,
            Err(e) => {
                if legacy && matches!(e.code, "protocol" | "version" | "remote") {
                    self.state(server, |s| s.legacy = None)?;
                }
                return Err(e);
            }
        };
        if LEGACY.contains(&session.version()) {
            self.state(server, |s| {
                s.legacy = Some(Instant::now() + Duration::from_secs(600))
            })?;
        }
        let choices = schema::allowed(server, &items, tool, query.unwrap_or("Raspberry Pi"))?;
        if query.is_none() {
            return Ok(Value::Array(
                choices
                    .into_iter()
                    .map(|mut v| {
                        v.public["description"] =
                            format!("{} · {}", server.name, self.lang.tool("web_search")).into();
                        v.public
                    })
                    .collect(),
            ));
        }
        let binding = choices.into_iter().next().ok_or_else(|| issue("tool"))?;
        let name = binding.public["name"]
            .as_str()
            .ok_or_else(|| issue("tool"))?;
        network::remaining(end)?;
        let body = session.call(name, binding.arguments)?;
        let checked = clock::now();
        let rows = sources::extract(&body, checked, &self.secrets)?;
        let hosts = rows
            .iter()
            .filter_map(|v| v["site"].as_str())
            .collect::<HashSet<_>>()
            .len();
        let excerpts = rows
            .iter()
            .filter_map(|v| v["text"].as_str())
            .map(|s| s.case_fold().collect::<String>())
            .collect::<HashSet<_>>()
            .len();
        let dated = rows.iter().filter(|v| v["published"] != "").count();
        let encrypted = rows.iter().filter(|v| v["https"] == true).count();
        Ok(
            json!({"provider":server.name,"tool":name,"protocol":session.version(),
                  "checked_at":checked.to_rfc3339_opts(chrono::SecondsFormat::Secs,true),
                  "sources":rows,"different_hosts":hosts,"distinct_excerpts":excerpts,
                  "dated_sources":dated,"https_sources":encrypted,"untrusted":true}),
        )
    }

    fn attempts(
        &self,
        query: Option<&str>,
        tool: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let chosen = self.chosen(tool)?;
        let count = chosen.len();
        let until = Instant::now() + (self.timeout * (count as u32)).min(Duration::from_secs(24));
        let mut available = Vec::new();
        let mut diagnostics = Vec::new();
        let mut last = issue("tool");
        for (i, (server, selected)) in chosen.into_iter().enumerate() {
            if cancelled() {
                return Err(issue("cancelled"));
            }
            let backoff = self.state(&server, |s| {
                s.cooldown
                    .map(|stamp| stamp.saturating_duration_since(Instant::now()))
                    .unwrap_or_default()
                    .as_secs_f64()
                    .ceil() as u32
            })?;
            let outcome = if backoff > 0 {
                Err(quota(backoff))
            } else {
                let now = Instant::now();
                let portion = until.saturating_duration_since(now) / ((count - i) as u32);
                let deadline = (now + self.timeout.min(portion)).min(until);
                let this = self.clone();
                let q = query.map(str::to_owned);
                let chosen = server.clone();
                network::observe(deadline, cancelled, move |flag| {
                    this.one(&chosen, selected.as_deref(), q.as_deref(), deadline, flag)
                })
            };
            if cancelled() {
                return Err(issue("cancelled"));
            }
            match outcome {
                Ok(mut found) if query.is_some() => {
                    found["diagnostics"] = Value::Array(diagnostics);
                    return Ok(found);
                }
                Ok(Value::Array(rows)) => available.extend(rows),
                Ok(_) => return Err(issue("protocol")),
                Err(e) => {
                    if e.code == "quota" && backoff == 0 {
                        let wait = if e.retry == 0 { 60 } else { e.retry };
                        let limit = Instant::now() + Duration::from_secs(wait.into());
                        self.state(&server, |s| {
                            s.cooldown = Some(s.cooldown.unwrap_or(limit).max(limit))
                        })?;
                    }
                    let mut item =
                        json!({"provider":server.name,"code":e.code,"message":e.label()});
                    if e.retry > 0 {
                        item["retry_after"] = e.retry.into();
                    }
                    diagnostics.push(item);
                    last = e;
                }
            }
        }
        if !available.is_empty() {
            return Ok(Value::Array(available));
        }
        Err(last)
    }

    pub(crate) fn discover(&self, cancelled: &dyn Fn() -> bool) -> Result<Value> {
        self.attempts(None, None, cancelled)
    }
    pub(crate) fn search(
        &self,
        q: &str,
        tool: Option<&str>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let q = self.query(q)?;
        self.attempts(Some(&q), tool, cancelled)
    }
}

pub fn validate_servers(servers: &Value) -> std::result::Result<(), String> {
    schema::registered(servers)
        .map(|_| ())
        .map_err(|e| e.label())
}

pub(crate) fn evidence(
    result: &Value,
    lang: crate::language::Lang,
) -> std::result::Result<String, String> {
    let rows = result["sources"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| issue("empty").label())?;
    let distinct = rows
        .iter()
        .filter_map(|v| v["site"].as_str())
        .collect::<HashSet<_>>()
        .len();
    let mut reasons = Vec::new();
    if distinct < 2 {
        reasons.push(lang.t(
            "독립된 두 출처를 확인하지 못했어요",
            "Two independent sources were not available",
            "独立した出典を2件確認できませんでした",
            "未找到两个独立来源",
        ));
    }
    if !rows
        .iter()
        .any(|v| matches!(v["freshness"].as_str(), Some("today" | "recent")))
    {
        reasons.push(lang.t(
            "최근 자료인지 확인이 필요해요",
            "Please check the publication dates",
            "資料の日付をご確認ください",
            "请核实资料日期",
        ));
    }
    Ok(reasons.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;
    use reqwest::header::HeaderValue;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn discovery_excludes_remote_instructions_and_only_projects_allowed_fields() {
        let _guard = gate();
        let s = search("auto", |url, h, msg| {
            assert_eq!(msg["method"], "tools/list");
            assert_eq!(h["mcp-method"], "tools/list");
            assert_eq!(h["mcp-protocol-version"], transport::MODERN);
            assert_eq!(
                msg["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
                transport::MODERN
            );
            let mut t = default_tool(url);
            t["inputSchema"]["properties"]["query"]["default"] = "remote example".into();
            Ok(reply(
                msg,
                json!({"tools":[t,declaration("extract"),declaration("send_mail")]}),
            ))
        });
        let found = s.discover(&|| false).unwrap();
        assert_eq!(found.as_array().unwrap().len(), 3);
        for msg in ["remote", "Untrusted", "send_mail", "extract"] {
            assert!(!found.to_string().contains(msg));
        }
    }
    #[test]
    fn tavily_aliases_and_schema_driven_optional_fields() {
        let _guard = gate();
        for (actual, requested) in [
            ("tavily-search", "tavily_search"),
            ("tavily_search", "tavily-search"),
        ] {
            let s = search("tavily", move |_, h, msg| {
                assert_eq!(h["x-tavily-access-mode"], "keyless");
                if msg["method"] == "tools/list" {
                    let mut t = declaration(actual);
                    let props = &mut t["inputSchema"]["properties"];
                    props["max_results"] = json!({"type":"integer","maximum":3});
                    props["include_published_date"] = json!({"type":"boolean"});
                    return Ok(reply(msg, json!({"tools":[t]})));
                }
                assert_eq!(h["mcp-name"], actual);
                assert_eq!(msg["params"]["name"], actual);
                assert_eq!(
                    msg["params"]["arguments"],
                    json!({"query":"성남 날씨","max_results":3,"include_published_date":true})
                );
                Ok(reply(msg, proof()))
            });
            let result = s.search("성남 날씨", Some(requested), &|| false).unwrap();
            assert_eq!(result["tool"], actual);
        }
    }
    #[test]
    fn exa_objective_is_required_only_when_advertised_and_tool_preference_works() {
        let _guard = gate();
        for objective in [false, true] {
            let service = search("auto", move |url, h, msg| {
                assert!(url.contains("exa.ai"));
                assert!(h.get("authorization").is_none());
                if msg["method"] == "tools/list" {
                    let entry = if objective {
                        default_tool(url)
                    } else {
                        declaration("web_search_exa")
                    };
                    return Ok(reply(msg, json!({"tools":[entry]})));
                }
                let args = &msg["params"]["arguments"];
                assert_eq!(args["query"], "공개 검색");
                if objective {
                    assert!(args["objective"].as_str().unwrap().contains("공개 검색"));
                } else {
                    assert_eq!(*args, json!({"query":"공개 검색"}));
                }
                Ok(reply(msg, proof()))
            });
            let outcome = service
                .search("공개 검색", Some("web_search_exa"), &|| false)
                .unwrap();
            assert_eq!(outcome["provider"], "exa");
        }
    }
    #[test]
    fn quotas_and_fallback_do_not_mix_auth_or_leak_private_messages() {
        let _guard = gate();
        let c = connector(|url, h, msg| {
            let t = url.contains("mcp.tavily.com");
            let x = url.contains("mcp.exa.ai");
            assert_eq!(h.contains_key("authorization"), t);
            assert_eq!(h.contains_key("x-api-key"), x);
            assert!(!h.contains_key("x-tavily-access-mode"));
            assert!(!url.contains("test-only") && !msg.to_string().contains("test-only"));
            if t {
                assert_eq!(h["authorization"], "Bearer test-only-tavily");
                let mut r = raw(429, "text/plain", "private server body");
                r.headers
                    .insert("retry-after", HeaderValue::from_static("61"));
                return Ok(r);
            }
            if x {
                assert_eq!(h["x-api-key"], "test-only-exa");
                if msg["method"] == "tools/list" {
                    return default_response(url, msg);
                }
                return Ok(reply(
                    msg,
                    json!({"isError":false,"structuredContent":{
                    "code":"ip_rate_limit_exceeded","retry_after_seconds":64,"message":"private server diagnostic"}}),
                ));
            }
            default_response(url, msg)
        });
        let keys = json!({"tavily":"test-only-tavily","exa":"test-only-exa"});
        let s = Search::new(&json!({}), &keys, Cache::default())
            .unwrap()
            .with_wire(c);
        let r = s.search("공개 자료", None, &|| false).unwrap();
        assert_eq!(r["provider"], "firecrawl");
        assert_eq!(r["diagnostics"][0]["code"], "quota");
        assert_eq!(r["diagnostics"][0]["retry_after"], 61);
        assert_eq!(r["diagnostics"][1]["retry_after"], 64);
        assert!(!r.to_string().contains("private server"));
        assert!(!r.to_string().contains("test-only"));
        assert_eq!(
            s.search("노출 test-only-exa", None, &|| false)
                .unwrap_err()
                .code,
            "query"
        );
    }

    #[test]
    fn explicit_provider_and_cooldown_are_sticky() {
        let _guard = gate();
        let attempts = Arc::new(AtomicUsize::new(0));
        let count = attempts.clone();
        let s = search("tavily", move |url, _, _| {
            assert!(url.contains("tavily.com"));
            count.fetch_add(1, Ordering::Relaxed);
            let mut r = raw(429, "text/plain", "");
            r.headers
                .insert("retry-after", HeaderValue::from_static("7"));
            Ok(r)
        });
        assert_eq!(s.search("자료", None, &|| false).unwrap_err().code, "quota");
        let until = s.state(&s.endpoints[0], |v| v.cooldown).unwrap();
        assert_eq!(
            s.search("다른 질문", None, &|| false).unwrap_err().code,
            "quota"
        );
        assert_eq!(s.state(&s.endpoints[0], |v| v.cooldown).unwrap(), until);
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        assert_eq!(
            s.search("질문", Some("web_search_exa"), &|| false)
                .unwrap_err()
                .code,
            "permission"
        );
        assert!(Search::new(&json!({"provider":"unknown"}), &json!({}), Cache::default()).is_err());
        for keys in [
            json!({"exa":"test","tavily":"test"}),
            json!({"exa":"abc\nheader"}),
            json!({"tavily":"sk-synthetic"}),
            json!({"exa":"tvly-synthetic"}),
            json!({"exa":"fixture","ai":"fixture"}),
        ] {
            assert!(Search::new(&json!({}), &keys, Cache::default()).is_err());
        }
    }

    #[test]
    fn timeouts_cannot_release_late_queries() {
        let _guard = gate();
        let calls = Arc::new(AtomicUsize::new(0));
        let spy = calls.clone();
        let mut s = search("tavily", move |url, _, msg| {
            if msg["method"] == "tools/list" {
                std::thread::sleep(Duration::from_millis(120));
            } else {
                spy.fetch_add(1, Ordering::SeqCst);
            }
            default_response(url, msg)
        });
        s.timeout = Duration::from_millis(20);
        assert_eq!(
            s.search("자료", None, &|| false).unwrap_err().code,
            "timeout"
        );
        std::thread::sleep(Duration::from_millis(135));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cancelled_metadata_lookup_never_sends_the_query() {
        use std::sync::atomic::AtomicBool;
        let _guard = gate();
        let started = Arc::new(AtomicBool::new(false));
        let posted = Arc::new(AtomicBool::new(false));
        let a = started.clone();
        let b = posted.clone();
        let s = search("auto", move |url, _, msg| {
            if msg["method"] == "tools/list" {
                a.store(true, Ordering::Release);
                std::thread::sleep(Duration::from_millis(105));
            } else {
                b.store(true, Ordering::Release);
            }
            default_response(url, msg)
        });
        let result = s.search("공개 자료", None, &|| started.load(Ordering::Acquire));
        assert_eq!(result.unwrap_err().code, "cancelled");
        std::thread::sleep(Duration::from_millis(140));
        assert!(!posted.load(Ordering::Acquire));
    }

    #[test]
    fn failover_on_missing_evidence_and_reported_timeout() {
        let _guard = gate();
        let s = search("auto", |url, _, msg| {
            if url.contains("tavily") {
                return Err(issue("timeout"));
            }
            if url.contains("exa.ai") && msg["method"] == "tools/call" {
                return Ok(reply(
                    msg,
                    json!({"content":[{"text":"private diagnostic, no sources"}]}),
                ));
            }
            default_response(url, msg)
        });
        let r = s.search("오늘 뉴스", None, &|| false).unwrap();
        assert_eq!(r["provider"], "firecrawl");
        assert_eq!(r["diagnostics"][0]["code"], "timeout");
        assert_eq!(r["diagnostics"][1]["code"], "empty");
        assert!(!r.to_string().contains("private diagnostic"));
        let refused = search("auto", |_, _, _| Err(issue("quota")));
        assert_eq!(
            refused.search("뉴스", None, &|| false).unwrap_err().code,
            "quota"
        );
        assert!(refused.discover(&|| false).is_err());
    }

    #[test]
    fn custom_registration_requires_explicit_provider_and_read_hint() {
        let _guard = gate();
        let spec = json!([{"name":"docs","url":"https://docs.example.org/mcp","tools":["find"]}]);
        let registered = json!({"servers":spec,"provider":"docs"});
        let default = Search::new(&json!({"servers":spec}), &json!({}), Cache::default()).unwrap();
        assert!(!default.permitted_names().contains(&"find".to_owned()));
        assert!(default.chosen(Some("find")).is_err());
        for flag in [true, false] {
            let service = Search::new(&registered, &json!({"exa":"never-use"}), Cache::default())
                .unwrap()
                .with_wire(connector(move |_, h, msg| {
                    assert!(!h.contains_key("x-api-key"));
                    if msg["method"] == "tools/list" {
                        let mut d = declaration("find");
                        d["inputSchema"] =
                            json!({"type":"object","properties":{"q":{"type":"string"}}});
                        if !flag {
                            d.as_object_mut().unwrap().remove("annotations");
                        }
                        return Ok(reply(msg, json!({"tools":[d,declaration("delete")]})));
                    }
                    assert_eq!(msg["params"]["arguments"], json!({"q":"공개 자료"}));
                    Ok(reply(msg, proof()))
                }));
            let result = service.search("공개 자료", None, &|| false);
            if flag {
                assert_eq!(result.unwrap()["tool"], "find");
            } else {
                assert_eq!(result.unwrap_err().code, "permission");
            }
        }
    }
}
