//! Closed server, tool, and input permission envelope. Provider-supplied
//! regular expressions, defaults, descriptions, callbacks and references are never run.
use crate::network::{host_allowed, issue, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use url::Url;

pub(crate) const TAVILY: [&str; 2] = ["tavily_search", "tavily-search"];
const QUERIES: [&str; 6] = [
    "query",
    "q",
    "search_query",
    "searchQuery",
    "term",
    "keywords",
];
const COUNTS: [&str; 4] = ["max_results", "numResults", "limit", "count"];
const RESERVED: [&str; 23] = [
    "buy", "cancel", "charge", "checkout", "create", "delete", "edit", "execute", "insert",
    "mutate", "pay", "payment", "publish", "purchase", "remove", "run", "send", "transfer",
    "update", "upload", "write", "post", "submit",
];
const META: [&str; 7] = [
    "title",
    "description",
    "default",
    "examples",
    "$schema",
    "deprecated",
    "$comment",
];

#[derive(Clone)]
pub(crate) struct Server {
    pub name: String,
    pub url: String,
    pub tools: Vec<String>,
    pub field: String,
}
impl Server {
    fn built_in(name: &str, url: &str, tools: &[&str]) -> Self {
        Self {
            name: name.into(),
            url: url.into(),
            tools: tools.iter().map(|s| (*s).to_owned()).collect(),
            field: "query".into(),
        }
    }
    fn custom(spec: &Value) -> Result<Self> {
        let err = || issue("settings");
        let map = spec.as_object().ok_or_else(err)?;
        if !map
            .keys()
            .all(|k| matches!(k.as_str(), "name" | "url" | "tools" | "field"))
        {
            return Err(err());
        }
        let name = spec["name"].as_str().ok_or_else(err)?;
        let url = spec["url"].as_str().ok_or_else(err)?;
        let tools = spec["tools"].as_array().ok_or_else(err)?;
        let field = match spec.get("field") {
            None => "",
            Some(v) => v.as_str().ok_or_else(err)?,
        };
        if !re!(r"^[a-z][a-z0-9_-]{0,31}$").is_match(name)
            || matches!(name, "auto" | "openai" | "tavily" | "exa" | "firecrawl")
            || !(1..=8).contains(&tools.len())
            || (!field.is_empty() && !tool_name(field))
            || matches!(field, "objective" | "include_published_date")
            || COUNTS.contains(&field)
            || url.len() > 512
            || !re!(r"^https://[a-zA-Z0-9.-]+(?::443)?(?:/[-a-zA-Z0-9_./~]*)?$").is_match(url)
            || url.split('/').any(|part| part == "..")
            || re!(r"(?i)(?:sk-|tvly-|exa-)[a-z0-9_-]{6,}").is_match(url)
        {
            return Err(err());
        }
        let parsed = Url::parse(url).map_err(|_| err())?;
        let host = parsed.host_str().ok_or_else(err)?;
        if !host_allowed(host)
            || matches!(
                host,
                "mcp.tavily.com" | "mcp.exa.ai" | "mcp.firecrawl.dev" | "api.openai.com"
            )
        {
            return Err(err());
        }
        let mut allowed = Vec::new();
        for t in tools {
            let t = t.as_str().ok_or_else(err)?;
            if !tool_name(t) || allowed.iter().any(|k| k == t) {
                return Err(err());
            }
            let spaced = re!(r"([a-z0-9])([A-Z])")
                .replace_all(t, "$1 $2")
                .to_ascii_lowercase();
            if spaced
                .split(['-', '_', '.', ' '])
                .any(|word| RESERVED.contains(&word))
            {
                return Err(issue("permission"));
            }
            allowed.push(t.to_owned());
        }
        Ok(Self {
            name: name.into(),
            url: url.into(),
            tools: allowed,
            field: field.into(),
        })
    }
}

pub(crate) fn registered(servers: &Value) -> Result<Vec<Server>> {
    let mut all = vec![
        Server::built_in("tavily", "https://mcp.tavily.com/mcp/", &TAVILY),
        Server::built_in("exa", "https://mcp.exa.ai/mcp", &["web_search_exa"]),
        Server::built_in(
            "firecrawl",
            "https://mcp.firecrawl.dev/v2/mcp",
            &["firecrawl_search"],
        ),
    ];
    let rows = servers
        .as_array()
        .filter(|v| v.len() <= 5)
        .ok_or_else(|| issue("settings"))?;
    for row in rows {
        let endpoint = Server::custom(row)?;
        if all.iter().any(|s| s.name == endpoint.name) {
            return Err(issue("settings"));
        }
        all.push(endpoint);
    }
    Ok(all)
}

pub(crate) fn tool_name(s: &str) -> bool {
    re!(r"^[a-zA-Z][a-zA-Z0-9_.-]{0,63}$").is_match(s)
}

fn compatible(spec: &Value, value: &Value, depth: u8) -> bool {
    let Some(map) = spec.as_object() else {
        return false;
    };
    if depth > 3
        || map.keys().any(|k| {
            !META.contains(&k.as_str())
                && !matches!(
                    k.as_str(),
                    "type"
                        | "enum"
                        | "const"
                        | "minLength"
                        | "maxLength"
                        | "minimum"
                        | "maximum"
                        | "anyOf"
                        | "oneOf"
                )
        })
    {
        return false;
    }
    if let Some(options) = map.get("enum") {
        if !options
            .as_array()
            .is_some_and(|v| v.len() <= 64 && v.contains(value))
        {
            return false;
        }
    }
    if map.get("const").is_some_and(|v| v != value) {
        return false;
    }
    let type_ok = |kind: &Value| match kind.as_str() {
        Some("integer" | "number") => value.is_i64() || value.is_u64(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        _ => false,
    };
    if let Some(kind) = map.get("type") {
        if !type_ok(kind) && !kind.as_array().is_some_and(|v| v.iter().any(type_ok)) {
            return false;
        }
    } else if !["oneOf", "anyOf", "enum", "const"]
        .iter()
        .any(|n| map.contains_key(*n))
    {
        return false;
    }
    for k in ["oneOf", "anyOf"] {
        if let Some(schema) = map.get(k) {
            let Some(arr) = schema.as_array().filter(|v| (1..=8).contains(&v.len())) else {
                return false;
            };
            let count = arr
                .iter()
                .filter(|s| compatible(s, value, depth + 1))
                .count();
            if count == 0 || (k == "oneOf" && count != 1) {
                return false;
            }
        }
    }
    let (low, high, amount) = if let Some(s) = value.as_str() {
        ("minLength", "maxLength", s.chars().count() as f64)
    } else if let Some(n) = value.as_i64() {
        ("minimum", "maximum", n as f64)
    } else {
        return value.is_boolean();
    };
    map.get(low)
        .is_none_or(|v| v.as_f64().is_some_and(|n| n <= amount))
        && map
            .get(high)
            .is_none_or(|v| v.as_f64().is_some_and(|n| n >= amount))
}

pub(crate) struct Binding {
    pub public: Value,
    pub arguments: Value,
}
fn bind(server: &Server, item: &Value, query: &str) -> Result<Binding> {
    let default = matches!(server.name.as_str(), "tavily" | "exa");
    if item.get("annotations").is_some_and(|v| !v.is_object())
        || item["annotations"]
            .get("destructiveHint")
            .is_some_and(|v| v != false)
        || !item["annotations"]
            .get("readOnlyHint")
            .map_or(default, |v| v == true)
    {
        return Err(issue("permission"));
    }
    let err = || issue("schema");
    let schema = &item["inputSchema"];
    if schema["type"] != "object"
        || schema.as_object().ok_or_else(err)?.keys().any(|k| {
            !META.contains(&k.as_str())
                && !matches!(
                    k.as_str(),
                    "type" | "properties" | "required" | "additionalProperties" | "$defs"
                )
        })
    {
        return Err(err());
    }
    let fields = schema["properties"]
        .as_object()
        .filter(|m| m.len() <= 96)
        .ok_or_else(err)?;
    let required: &[Value] = match schema.get("required") {
        Some(v) => v
            .as_array()
            .filter(|a| a.len() <= 12 && a.iter().all(Value::is_string))
            .ok_or_else(err)?,
        None => &[],
    };
    let field = if server.field.is_empty() {
        QUERIES
            .iter()
            .copied()
            .find(|n| fields.contains_key(*n))
            .ok_or_else(err)?
    } else {
        server.field.as_str()
    };
    if !fields.contains_key(field) {
        return Err(err());
    }
    let mut args = json!({});
    args[field] = query.into();
    if fields.contains_key("objective") {
        args["objective"]=format!("Find reliable primary sources that answer this public query: {query}. Prioritize the requested place, date, facts and units. Exclude ads and unrelated pages.").into();
    }
    if let Some(count) = COUNTS.iter().copied().find(|n| fields.contains_key(*n)) {
        for n in [4, 3, 2, 1] {
            if compatible(&fields[count], &n.into(), 0) {
                args[count] = n.into();
                break;
            }
        }
    }
    if fields
        .get("include_published_date")
        .is_some_and(|v| compatible(v, &Value::Bool(true), 0))
    {
        args["include_published_date"] = true.into();
    }
    let mut keys = HashSet::new();
    for key in required.iter().filter_map(Value::as_str) {
        if args.get(key).is_none() || !keys.insert(key) {
            return Err(err());
        }
    }
    let mut projection = json!({});
    for (key, value) in args.as_object().ok_or_else(err)? {
        let spec = &fields[key];
        if !compatible(spec, value, 0) {
            return Err(err());
        }
        let kind = if value.is_string() {
            "string"
        } else if value.is_boolean() {
            "boolean"
        } else {
            "integer"
        };
        let mut field = json!({"type":kind});
        for n in ["minLength", "maxLength", "minimum", "maximum"] {
            if spec[n].is_i64() {
                field[n] = spec[n].clone();
            }
        }
        projection[key] = field;
    }
    let public = json!({
        "provider":server.name, "name":item["name"], "query_field":field,
        "description":format!("{} 공개 자료 검색. 검색어만 지정하세요.",server.name),
        "inputSchema":{"type":"object","properties":projection,"required":required,"additionalProperties":false}
    });
    Ok(Binding {
        public,
        arguments: args,
    })
}

pub(crate) fn allowed(
    server: &Server,
    items: &[Value],
    preferred: Option<&str>,
    query: &str,
) -> Result<Vec<Binding>> {
    let mut names: Vec<_> = server.tools.iter().map(String::as_str).collect();
    if let Some(tool) = preferred {
        if !names.contains(&tool) {
            return Err(issue("permission"));
        }
        if server.name == "tavily" && TAVILY.contains(&tool) {
            names.sort_by_key(|s| *s != tool);
        } else {
            names = vec![tool];
        }
    }
    let mut result = Vec::new();
    let mut failure = issue("tool");
    for name in names {
        let mut selected = items.iter().filter(|v| v["name"] == name);
        if let Some(row) = selected.next() {
            if selected.next().is_some() {
                return Err(issue("protocol"));
            }
            match bind(server, row, query) {
                Ok(binding) => result.push(binding),
                Err(err) => failure = err,
            }
        }
    }
    if result.is_empty() {
        Err(failure)
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::declaration;

    #[test]
    fn registration_uses_public_origins_and_read_only_names() {
        for url in [
            "http://example.org",
            "https://localhost",
            "https://127.0.0.1",
            "https://192.168.0.1:443",
            "https://domain.local",
            "https://[::1]",
            "https://x.example.org:8080",
            "https://docs.example.org/mcp?token=x",
            "https://user:pw@docs.example.org/mcp",
            "https://docs.example.org/#frag",
            "https://docs.example.org/a/../b",
            "https://docs.example.org/a b",
            "https://docs.example.org/%2f",
            "https://docs.example.org/\\evil",
            "https://mcp.exa.ai/mcp",
            "https://mcp.tavily.com/mcp/",
            "https://api.openai.com",
        ] {
            assert!(
                registered(&json!([{"url":url,"name":"docs","tools":["find"]}])).is_err(),
                "{url}"
            );
        }
        for name in [
            "auto",
            "tavily",
            "exa",
            "firecrawl",
            "openai",
            "Bad",
            "x\ny",
        ] {
            assert!(
                registered(&json!([{"url":"https://a.example","name":name,"tools":["find"]}]))
                    .is_err()
            );
        }
        for tool in [
            "delete_task",
            "payments.send",
            "agent_run",
            "sendMessage",
            "create-profile",
            "updateNote",
        ] {
            assert!(
                registered(&json!([{"url":"https://a.example","name":"docs","tools":[tool]}]))
                    .is_err()
            );
        }
        let mut items: Vec<_> = (0..5)
            .map(|i| {
                json!({"url":format!("https://d{i}.example.org/mcp"),
            "name":format!("docs{i}"),"tools":["find"]})
            })
            .collect();
        assert_eq!(registered(&json!(items)).unwrap().len(), 8);
        items.push(items[0].clone());
        assert!(registered(&json!(items)).is_err());
    }

    #[test]
    fn schema_subset_handles_enum_anyof_and_exclusive_oneof() {
        let value = Value::from(3);
        for ok in [
            json!({"type":"integer","minimum":2,"maximum":4}),
            json!({"enum":[1,3]}),
            json!({"oneOf":[{"const":3},{"type":"boolean"}]}),
            json!({"anyOf":[{"type":"number"},{"const":3}]}),
        ] {
            assert!(compatible(&ok, &value, 0));
        }
        for bad in [
            json!({"type":"boolean"}),
            json!({"enum":[true,1]}),
            json!({"const":2}),
            json!({"type":"integer","maximum":"100"}),
            json!({"type":"integer","maximum":2}),
            json!({"oneOf":[{"type":"integer"},{"type":"number"}]}),
            json!({"anyOf":[]}),
        ] {
            assert!(!compatible(&bad, &value, 0));
        }
        assert!(compatible(
            &json!({"type":["string","null"],"maxLength":2}),
            &json!("가나"),
            0
        ));
        assert!(!compatible(
            &json!({"type":"string","maxLength":2}),
            &json!("가나다"),
            0
        ));
    }

    #[test]
    fn unsafe_schema_or_write_annotation_never_authorizes_calls() {
        let tavily = &registered(&json!([])).unwrap()[0];
        let entry = declaration("tavily_search");
        for spec in [
            json!({"type":"number"}),
            json!({"type":"string","pattern":"(a+)+"}),
            json!({"type":"string","x-mcp-header":"X-Secret"}),
            json!({"$ref":"https://example.net/"}),
            json!({"type":"string","maxLength":1}),
        ] {
            let mut bad = entry.clone();
            bad["inputSchema"]["properties"]["query"] = spec;
            assert_eq!(bind(tavily, &bad, "검색어").err().unwrap().code, "schema");
        }
        for required in [
            json!(["query", "password"]),
            json!([7]),
            json!(["query", "query"]),
        ] {
            let mut bad = entry.clone();
            bad["inputSchema"]["required"] = required;
            assert_eq!(bind(tavily, &bad, "검색어").err().unwrap().code, "schema");
        }
        let mut bad = entry.clone();
        bad["annotations"]["destructiveHint"] = true.into();
        assert_eq!(
            bind(tavily, &bad, "검색어").err().unwrap().code,
            "permission"
        );
        assert_eq!(
            allowed(tavily, &[entry.clone(), entry.clone()], None, "검색")
                .err()
                .unwrap()
                .code,
            "protocol"
        );
        assert_eq!(
            allowed(tavily, &[declaration("tavily_extract")], None, "검색")
                .err()
                .unwrap()
                .code,
            "tool"
        );
    }
}
