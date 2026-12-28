//! OpenBot is a managed AG-UI engine. The panel edits one engine profile,
//! never a model provider credential, and never connects directly.
use super::Connection;
use crate::model::Json;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

pub(crate) const HEADER: &str = "x-openbot-agent-token";
pub(crate) const LOCAL: &str = "http://127.0.0.1:4215";
pub(super) const TOKEN_MISSING: &str = "엔진 토큰을 입력해 주세요.";
pub(super) const TOKEN_FORMAT: &str = "엔진 토큰 형식을 확인해 주세요.";
pub(super) const ADDRESS: &str = "이 기기 밖의 엔진에는 HTTPS 주소를 사용하세요.";
pub(super) const MODEL: &str = "모델 ID를 확인해 주세요.";

impl Connection {
    pub(crate) fn includes_engine_token(&self, value: &str) -> bool {
        self.openbot() && valid_token(&self.secret) && value.contains(&self.secret)
    }
    pub(crate) fn guarded_message<'a>(&self, message: &'a str) -> &'a str {
        if self.includes_engine_token(message) {
            "처리 결과를 다시 확인해 주세요."
        } else {
            message
        }
    }
    pub(super) fn can_pair(&self) -> bool {
        let url = self.profile.txt("base_url");
        self.openbot() && url.strip_suffix('/').unwrap_or(url) == LOCAL
    }
}

/// Early input feedback. The service rechecks the destination before any use.
pub(super) fn valid_address(s: &str) -> bool {
    if s.len() > 768
        || s.contains(['?', '#', '@', '\\', '%'])
        || s.split('/').any(|v| matches!(v, "." | ".."))
        || s.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    let (host, port) = if let Some(literal) = authority.strip_prefix('[') {
        let Some((ip, suffix)) = literal.split_once(']') else {
            return false;
        };
        if ip.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        (ip, suffix)
    } else {
        let (name, suffix) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        if name.is_empty() || name.contains(['[', ']', '%']) {
            return false;
        }
        (name, suffix)
    };
    if !port.is_empty()
        && !port.strip_prefix(':').is_some_and(|p| {
            p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|v| v != 0)
        })
    {
        return false;
    }
    scheme.eq_ignore_ascii_case("https")
        || (scheme.eq_ignore_ascii_case("http")
            && (host.eq_ignore_ascii_case("localhost") || matches!(host, "127.0.0.1" | "::1")))
}

pub(super) fn valid_id(s: &str) -> bool {
    deskpet_system::public_model_id(s)
}

/// A capabilities result may contain only auto and one concrete model.
pub(crate) fn valid_choices(rows: &[Value]) -> bool {
    matches!(rows.len(), 1 | 2)
        && rows.iter().filter(|v| *v == "auto").count() == 1
        && rows.iter().all(|v| v.as_str().is_some_and(valid_id))
}

fn valid_token(s: &str) -> bool {
    (24..=256).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

pub(super) fn verify(connection: &Connection, command: &str) -> Result<(), &'static str> {
    let p = &connection.profile;
    if p.txt("auth") != "api_key" || p.txt("header") != HEADER || !connection.headers.is_empty() {
        return Err("AI 연결 설정을 먼저 확인하세요.");
    }
    if !valid_address(p.txt("base_url")) {
        return Err(ADDRESS);
    }
    if !valid_id(p.txt("model")) {
        return Err(MODEL);
    }
    if connection.local_pair {
        if connection.can_pair()
            && connection.secret.is_empty()
            && !connection.forget
            && matches!(command, "ai_apply" | "ai_models" | "ai_test")
        {
            return Ok(());
        }
        return Err("AI 연결 설정을 먼저 확인하세요.");
    }
    if connection.forget {
        if command == "ai_apply" && p.yes("key_set") && connection.secret.is_empty() {
            return Ok(());
        }
        return Err(TOKEN_MISSING);
    }
    if connection.secret.is_empty() {
        if !p.yes("key_set") {
            return Err(TOKEN_MISSING);
        }
    } else if !valid_token(&connection.secret) {
        return Err(TOKEN_FORMAT);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Connection {
        let mut ai = Connection::default();
        ai.set(
            &json!({"provider":"openbot","base_url":"http://127.0.0.1:4215",
            "auth":"api_key","header":HEADER,"model":"auto","key_set":false}),
        );
        ai
    }

    #[test]
    fn openbot_accepts_loopback_or_tls_but_never_credentials_in_a_url() {
        for value in [
            "http://localhost:4215",
            "HTTP://LOCALHOST/managed",
            "http://127.0.0.1:4215/path",
            "http://[::1]:4215",
            "https://engine.example/prefix",
            "https://192.0.2.1:9443/agent",
            "https://[2001:db8::1]/v1",
        ] {
            assert!(valid_address(value), "{value}");
        }
        for value in [
            "",
            "http://",
            "http:localhost",
            "http://localhost.invalid:4215",
            "http://127.0.0.1.example:4215",
            "http://[::1]x",
            "http://[::2]:4215",
            "http://localhost:99999",
            "http://localhost:",
            "http://localhost:+80",
            "http://localhost@server.example",
            "http://127.0.0.1%2F.example",
            "http://127.0.0.1:0",
            "http://host.example/prefix",
            "https:///",
            "file:///dev/null",
            "https://:443",
            "https://user@engine.example",
            "https://engine.example?token=example",
            "https://engine.example/agent#test",
            "https://engine.example/a b",
            "https://engine.example\nnext",
            "http://localhost\\forward",
            "https://[not-an-ip]/",
        ] {
            assert!(!valid_address(value), "{value}");
        }
    }

    #[test]
    fn openbot_rechecks_the_profile_for_every_explicit_request() {
        let mut ai = fixture();
        for operation in ["ai_models", "ai_test", "ai_apply"] {
            for bad in [
                String::new(),
                "a".repeat(23),
                "b".repeat(257),
                "a".repeat(24) + " ",
                "a".repeat(24) + "/",
                "a".repeat(24) + "=",
                "z".repeat(23) + "가",
                "z".repeat(23) + "\n",
            ] {
                ai.secret = bad;
                assert_eq!(
                    ai.body(operation).unwrap_err(),
                    if ai.secret.is_empty() {
                        TOKEN_MISSING
                    } else {
                        TOKEN_FORMAT
                    }
                );
            }
            for value in ["A0-._~".repeat(4), "b".repeat(256)] {
                ai.secret = value;
                let prepared = ai.body(operation).unwrap();
                assert_eq!(prepared["header"], HEADER);
                assert_eq!(prepared["auth"], "api_key");
                assert_eq!(prepared["headers"], json!([]));
                assert!(prepared["secret"] == ai.secret);
            }
            ai.profile["base_url"] = json!("http://untrusted.example");
            assert_eq!(ai.body(operation).unwrap_err(), ADDRESS);
            ai.profile["base_url"] = json!("https://trusted.example/managed");
            ai.profile["header"] = json!("bearer");
            assert!(ai.body(operation).is_err());
            ai.profile["header"] = json!(HEADER);
            ai.profile["auth"] = json!("none");
            assert!(ai.body(operation).is_err());
            ai.profile["auth"] = json!("api_key");
            ai.profile["model"] = json!("bad id");
            assert_eq!(ai.body(operation).unwrap_err(), MODEL);
            ai.profile["model"] = json!("auto");
        }
        ai.secret.clear();
        ai.forget = true;
        assert!(ai.body("ai_apply").is_err());
        ai.profile["key_set"] = json!(true);
        assert!(ai.body("ai_apply").unwrap().yes("forget"));
        assert!(ai.body("ai_models").is_err());
        assert!(ai.body("ai_test").is_err());
    }

    #[test]
    fn openbot_profile_does_not_copy_other_authentication_fields_or_headers() {
        let mut ai = fixture();
        let mut profile = ai.profile.clone();
        profile["auth"] = json!("oauth");
        profile["header"] = json!("bearer");
        profile["oauth_connected"] = json!(true);
        profile["client_id"] = json!("wrong-client");
        profile["token_url"] = json!("https://example.invalid/signin");
        profile["headers"] = json!([{"name":"x-extra","saved":true}]);
        profile["secret"] = json!("never-render-this-field");
        profile["key_set"] = json!(true);
        ai.set(&profile);
        assert!(ai.secret.is_empty() && ai.headers.is_empty());
        assert_eq!(ai.profile["header"], HEADER);
        assert_eq!(ai.profile["auth"], "api_key");
        assert!(!ai.profile.yes("oauth_connected") && !ai.profile.yes("key_set"));
        assert!(ai.profile.get("secret").is_none());
        assert!(ai.profile.txt("client_id").is_empty() && ai.profile.txt("token_url").is_empty());
        assert!(ai.body("ai_test").is_err());
    }
}
