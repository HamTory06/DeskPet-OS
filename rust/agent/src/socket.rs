//! Direct, authenticated OpenAI connections. The only production URL is the
//! documented HTTPS/WSS origin. Request bodies are not retried after failure.
use crate::{clock::MODEL, network, strict};
use serde_json::Value;
use std::{
    io::{ErrorKind, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};
use tungstenite::{
    client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig,
    stream::MaybeTlsStream, Error, HandshakeError, Message, WebSocket,
};

type Result<T> = std::result::Result<T, String>;
const DOMAIN: &str = "api.openai.com";
const BROKEN: &str =
    "AI 연결이 끊겼어요. 이미 보낸 요청은 자동 반복하지 않아요. 수첩은 계속 사용할 수 있어요.";
const INVALID: &str = "음성 서버 응답을 확인할 수 없어요.";
const MODEL_ERROR: &str = "OpenAI 모델 정보를 읽지 못했어요. 연결을 확인해 주세요.";

pub(crate) fn status(code: u16) -> String {
    match code {
        401 => "OpenAI 인증에 실패했어요. 키를 확인해 주세요.",
        403 => "프로젝트의 모델 사용 권한을 확인해 주세요.",
        404 => "선택한 Realtime 모델에 접근할 수 없어요.",
        429 => "OpenAI 사용 한도를 확인해 주세요.",
        _ => "OpenAI 연결 요청이 거절됐어요.",
    }
    .into()
}

fn auth(key: &str) -> Result<HeaderValue> {
    if key.is_empty()
        || key.len() > 512
        || !key.bytes().all(|b| b.is_ascii_graphic())
        || key.to_ascii_lowercase().starts_with("tvly-")
    {
        return Err("설정에서 OpenAI 전용 API 키를 확인해 주세요.".into());
    }
    let mut value = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| status(401))?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn check_api(key: &str) -> Result<String> {
    let token = auth(key)?;
    let deadline = Instant::now() + Duration::from_secs(9);
    network::bounded(deadline, move || {
        let client = network::https(DOMAIN, deadline)?;
        let response = client
            .get(format!("https://{DOMAIN}/v1/models/{MODEL}"))
            .header("authorization", token)
            .timeout(network::remaining(deadline)?)
            .send()
            .map_err(network::http_error)?;
        if !response.status().is_success() {
            return Ok(Err(status(response.status().as_u16())));
        }
        let mut buf = Vec::new();
        response
            .take(16_385)
            .read_to_end(&mut buf)
            .map_err(|_| network::issue("network"))?;
        if buf.len() > 16_384 || !strict::parse(&buf).is_some_and(|v| v["id"] == MODEL) {
            return Ok(Err("모델 접근 여부를 확인할 수 없어요.".to_owned()));
        }
        Ok(Ok(
            "모델 조회 성공 · 음성 생성은 실행하지 않았어요.".to_owned()
        ))
    })
    .map_err(|_| MODEL_ERROR.to_owned())?
}

pub(crate) trait Channel {
    fn send(&mut self, body: Value) -> Result<()>;
    fn receive(&mut self) -> Result<Option<Value>>;
}

pub(crate) struct Live<S: Read + Write> {
    ws: WebSocket<S>,
    last_ping: Instant,
    waiting: bool,
}
impl<S: Read + Write> Live<S> {
    pub(crate) fn new(ws: WebSocket<S>) -> Self {
        Self {
            ws,
            last_ping: Instant::now(),
            waiting: false,
        }
    }
}

impl<S: Read + Write> Channel for Live<S> {
    fn send(&mut self, body: Value) -> Result<()> {
        self.ws
            .send(Message::Text(body.to_string().into()))
            .map_err(|_| BROKEN.into())
    }
    fn receive(&mut self) -> Result<Option<Value>> {
        if self.waiting && self.last_ping.elapsed() > Duration::from_secs(12) {
            return Err(BROKEN.into());
        }
        if !self.waiting && self.last_ping.elapsed() > Duration::from_secs(16) {
            self.ws
                .send(Message::Ping(Vec::new().into()))
                .map_err(|_| BROKEN)?;
            self.waiting = true;
            self.last_ping = Instant::now();
        }
        match self.ws.read() {
            Ok(Message::Text(t)) => strict::parse(t.as_bytes())
                .map(Some)
                .ok_or_else(|| INVALID.into()),
            Ok(Message::Pong(_)) => {
                self.waiting = false;
                Ok(None)
            }
            Ok(Message::Ping(_)) => {
                self.ws.flush().map_err(|_| BROKEN)?;
                Ok(None)
            }
            Err(Error::Io(e))
                if matches!(
                    e.kind(),
                    ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted
                ) =>
            {
                Ok(None)
            }
            _ => Err(BROKEN.into()),
        }
    }
}
impl<S: Read + Write> Drop for Live<S> {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
    }
}

fn dial(token: HeaderValue, voice: bool, end: Instant) -> Result<Live<MaybeTlsStream<TcpStream>>> {
    let addresses = network::resolve(DOMAIN).map_err(|_| BROKEN)?;
    let mut candidate = None;
    for addr in addresses {
        let left = network::remaining(end).map_err(|_| BROKEN)?;
        if let Ok(tcp) = TcpStream::connect_timeout(&addr, left.min(Duration::from_secs(3))) {
            candidate = Some(tcp);
            break;
        }
    }
    let tcp = candidate.ok_or(BROKEN)?;
    let left = network::remaining(end).map_err(|_| BROKEN)?;
    tcp.set_nodelay(true).map_err(|_| BROKEN)?;
    tcp.set_read_timeout(Some(left)).map_err(|_| BROKEN)?;
    tcp.set_write_timeout(Some(left)).map_err(|_| BROKEN)?;
    let url = format!("wss://{DOMAIN}/v1/realtime?model={MODEL}");
    let mut request = url.into_client_request().map_err(|_| BROKEN)?;
    request.headers_mut().insert("authorization", token);
    let config = WebSocketConfig::default()
        .max_message_size(Some(2_000_000))
        .max_frame_size(Some(2_000_000))
        .write_buffer_size(0)
        .max_write_buffer_size(2_100_000);
    let (ws, _) = tungstenite::client_tls_with_config(request, tcp, Some(config), None).map_err(
        |e| match e {
            HandshakeError::Failure(Error::Http(r)) => status(r.status().as_u16()),
            _ => BROKEN.to_owned(),
        },
    )?;
    let MaybeTlsStream::Rustls(tls) = ws.get_ref() else {
        return Err(BROKEN.into());
    };
    tls.sock
        .set_read_timeout(Some(Duration::from_millis(if voice { 60 } else { 180 })))
        .map_err(|_| BROKEN)?;
    tls.sock
        .set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(|_| BROKEN)?;
    Ok(Live::new(ws))
}

pub(crate) fn open(key: &str, voice: bool) -> Result<Live<MaybeTlsStream<TcpStream>>> {
    let token = auth(key)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    network::bounded(deadline, move || Ok(dial(token, voice, deadline)))
        .map_err(|_| BROKEN.to_owned())?
}
