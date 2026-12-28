//! RFC 8628 public-device sign-in. Only a user code and a verification URI
//! reach the display. Device codes, access and refresh tokens remain private.
use super::*;
use std::time::Instant;

pub(super) struct Flow {
    pub id: String,
    profile: Profile,
    device_code: String,
    deadline: Instant,
    next: Instant,
    interval: u64,
    grant: Option<Token>,
}

fn exchange(url: &str, fields: &[(&str, &str)]) -> Result<Value> {
    checked_url(url, true, true)?;
    let response = http(12)?
        .post(url)
        .header("accept", "application/json")
        .form(fields)
        .send()
        .map_err(|_| FAILED)?;
    let status = response.status();
    if !status.is_success() && !matches!(status.as_u16(), 400 | 401 | 403 | 429) {
        return Err(FAILED.into());
    }
    let data = read_json(response, 65536)?;
    if !status.is_success() && !data["error"].is_string() {
        return Err(AUTH.into());
    }
    Ok(data)
}

fn parse_token(reply: &Value, previous: &str) -> Result<Token> {
    if !reply["token_type"]
        .as_str()
        .unwrap_or("bearer")
        .eq_ignore_ascii_case("bearer")
    {
        return Err(AUTH.into());
    }
    let access = value(reply, "access_token", "", 8192)?;
    let refresh = value(reply, "refresh_token", previous, 8192)?;
    if !valid_secret(&access, 8192) || (!refresh.is_empty() && !valid_secret(&refresh, 8192)) {
        return Err(AUTH.into());
    }
    let seconds = reply["expires_in"].as_u64().unwrap_or(3600);
    if seconds == 0 {
        return Err(AUTH.into());
    }
    Ok(Token {
        access,
        refresh,
        until: epoch() + seconds.min(86400 * 366),
    })
}
pub(super) fn refresh(p: &Profile, old: &Token) -> Result<Token> {
    if old.refresh.is_empty() {
        return Err("로그인이 만료됐어요. 다시 시작해 주세요.".into());
    }
    let reply = exchange(
        &p.token_url,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &old.refresh),
            ("client_id", &p.client_id),
        ],
    )?;
    if reply["error"].is_string() {
        return Err("다시 로그인해 주세요.".into());
    }
    parse_token(&reply, &old.refresh)
}

impl Flow {
    pub fn begin(profile: Profile) -> Result<(Self, Value)> {
        if profile.auth != "oauth" {
            return Err(AUTH.into());
        }
        checked_url(&profile.base_url, true, true)?;
        checked_url(&profile.device_url, true, true)?;
        checked_url(&profile.token_url, true, true)?;
        let mut fields = vec![("client_id", profile.client_id.as_str())];
        if !profile.scope.is_empty() {
            fields.push(("scope", &profile.scope));
        }
        let reply = exchange(&profile.device_url, &fields)?;
        let code = value(&reply, "device_code", "", 4096)?;
        let user = value(&reply, "user_code", "", 70)?;
        let uri = value(
            &reply,
            "verification_uri",
            reply["verification_url"].as_str().unwrap_or(""),
            512,
        )?;
        checked_url(&uri, true, true)?;
        if code.is_empty() || user.is_empty() || code == user {
            return Err("기기 인증을 시작하지 못했어요.".into());
        }
        let lifetime = reply["expires_in"]
            .as_u64()
            .filter(|v| *v > 0)
            .ok_or(AUTH)?
            .min(1800);
        let interval = reply["interval"].as_u64().unwrap_or(5).max(1);
        if interval > 120 {
            return Err(AUTH.into());
        }
        let id = deskpet_device::settings::nonce()?;
        let challenge = json!({"id":id,"user_code":user,"verification_uri":uri,"interval":interval,"expires_in":lifetime});
        let now = Instant::now();
        Ok((
            Self {
                id,
                device_code: code,
                profile,
                deadline: now + Duration::from_secs(lifetime),
                next: now + Duration::from_secs(interval),
                interval,
                grant: None,
            },
            challenge,
        ))
    }
    fn status(&self, status: &str) -> Value {
        json!({"status":status,"interval":self.interval,"message":match status{
              "authorized"=>"로그인 완료","expired"=>"로그인이 만료됐어요. 다시 시작해 주세요.",
              "denied"=>"인증이 거부됐어요.",_=>"승인 대기 중"}})
    }
    pub fn claim(&self, p: &Profile) -> Option<Token> {
        if Instant::now() < self.deadline && self.profile.bound(p) {
            self.grant.clone()
        } else {
            None
        }
    }
    pub fn poll(&mut self, id: &str) -> Result<Value> {
        if id != self.id {
            return Err(AUTH.into());
        }
        if Instant::now() >= self.deadline {
            return Ok(self.status("expired"));
        }
        if self.grant.is_some() {
            return Ok(self.status("authorized"));
        }
        if Instant::now() < self.next {
            return Ok(self.status("pending"));
        }
        let reply = exchange(
            &self.profile.token_url,
            &[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", &self.device_code),
                ("client_id", &self.profile.client_id),
            ],
        );
        let status = match reply {
            Ok(v) => match v["error"].as_str() {
                Some("authorization_pending") => "pending",
                Some("slow_down") => {
                    self.interval = self.interval.saturating_add(5);
                    "pending"
                }
                Some("expired_token") => "expired",
                Some(_) => "denied",
                None => {
                    self.grant = Some(parse_token(&v, "")?);
                    self.device_code.clear();
                    self.deadline = Instant::now() + Duration::from_secs(300);
                    "authorized"
                }
            },
            Err(_) => {
                self.interval = self.interval.saturating_mul(2).min(300);
                "pending"
            }
        };
        self.next = Instant::now() + Duration::from_secs(self.interval);
        Ok(self.status(status))
    }
}

#[cfg(test)]
impl Flow {
    pub(super) fn allow_poll_for_test(&mut self) {
        self.next = Instant::now();
    }
}
