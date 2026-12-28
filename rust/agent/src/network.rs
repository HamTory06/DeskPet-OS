//! Outbound HTTPS is restricted to one screened origin per client. No proxies,
//! redirects, retry middleware or second DNS lookup after address validation.
use crate::clip;
use reqwest::blocking::Client;
use std::{
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) type Result<T> = std::result::Result<T, Issue>;
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Issue {
    pub code: &'static str,
    pub retry: u32,
}

pub(crate) fn issue(code: &'static str) -> Issue {
    Issue { code, retry: 0 }
}
pub(crate) fn quota(wait: u32) -> Issue {
    Issue {
        code: "quota",
        retry: wait.min(86_400),
    }
}
impl Issue {
    /// Only locally generated labels leave the transport. Never use server messages in prompts or logs.
    pub(crate) fn label(&self) -> String {
        let reason = match self.code {
            "settings" => "검색 서버 설정이나 전용 키를 확인해 주세요.",
            "permission" => "허용되지 않은 검색 도구 또는 서버예요.",
            "credentials" => "검색 인증이나 접근 권한을 확인해 주세요.",
            "quota" => "검색 한도 초과로 지금은 이 서비스를 사용할 수 없어요.",
            "timeout" => "검색 시간이 초과됐어요.",
            "network" => "검색 서버에 연결할 수 없어요.",
            "dns" => "검색 서버 주소를 찾지 못했어요.",
            "tls" => "검색 서버의 보안 연결을 확인할 수 없어요.",
            "blocked" => "안전하지 않은 검색 주소나 리디렉션을 차단했어요.",
            "version" => "호환되는 MCP 버전이 없어요.",
            "busy" => "진행 중인 검색이 많아요. 잠시 후 다시 시도해 주세요.",
            "oversize" => "검색 서버의 응답이 너무 커요.",
            "tool" => "사용 가능한 검색 도구를 찾지 못했어요.",
            "schema" => "지원하지 않는 검색 입력 형식이에요.",
            "query" => "개인정보, 주소, 인증 값을 제외하고 180자 이내로 검색해 주세요.",
            "empty" => "출처 URL과 본문을 함께 확인할 수 없어요.",
            "no_results" => "검색 결과가 0건이에요.",
            "unsafe" => "안전하게 인용할 수 있는 출처가 없어요.",
            "remote" => "검색 서비스가 요청을 처리하지 못했어요.",
            "cancelled" => "요청을 중지했어요.",
            _ => "검색 서버의 응답 형식을 확인할 수 없어요.",
        };
        if self.retry > 0 {
            format!("{reason} {}초 후에 다시 시도해 주세요.", self.retry)
        } else {
            reason.to_owned()
        }
    }
}

pub(crate) fn host_allowed(host: &str) -> bool {
    if host.len() > 253 || !host.is_ascii() {
        return false;
    }
    let host = host.to_ascii_lowercase();
    let mut labels = host.split('.').rev();
    let tld = labels.next().unwrap_or("");
    !matches!(
        tld,
        "local" | "localhost" | "lan" | "home" | "internal" | "onion" | "localdomain" | "arpa"
    ) && re!(r"^(?:[a-z]{2,63}|xn--[a-z0-9-]{2,59})$").is_match(tld)
        && host.contains('.')
        && host
            .split('.')
            .all(|s| re!(r"^[a-z0-9](?:[-a-z0-9]{0,61}[a-z0-9])?$").is_match(s))
}

/// Conservative global unicast subset. In particular, do not permit private,
/// shared, benchmark, documentation, link-local or IPv4 tunnel addresses.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            a != 0
                && a != 10
                && a != 127
                && a < 224
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _)
                        | (169, 254, _)
                        | (172, 16..=31, _)
                        | (192, 0, 0 | 2)
                        | (192, 88, 99)
                        | (192, 168, _)
                        | (198, 18 | 19, _)
                        | (198, 51, 100)
                        | (203, 0, 113)
                )
        }
        IpAddr::V6(v6) => {
            let [a, b, ..] = v6.segments();
            (0x2000..=0x3fff).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b <= 0x1ff || b == 0xdb8))
                && !(a == 0x3fff && b <= 0x0fff)
        }
    }
}

fn screened(mut addresses: Vec<SocketAddr>) -> Result<Vec<SocketAddr>> {
    if addresses.is_empty() {
        return Err(issue("dns"));
    }
    if addresses.iter().any(|a| a.port() != 443 || !public(a.ip())) {
        return Err(issue("blocked"));
    }
    addresses.sort_by_key(|addr| !addr.is_ipv4());
    addresses.dedup();
    addresses.truncate(4);
    Ok(addresses)
}
pub(crate) fn resolve(host: &str) -> Result<Vec<SocketAddr>> {
    if !host_allowed(host) {
        return Err(issue("blocked"));
    }
    let addresses = (host, 443)
        .to_socket_addrs()
        .map_err(|_| issue("dns"))?
        .collect();
    screened(addresses)
}

pub(crate) fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|v| !v.is_zero())
        .ok_or_else(|| issue("timeout"))
}

pub(crate) fn https(host: &str, deadline: Instant) -> Result<Client> {
    remaining(deadline)?;
    let addrs = resolve(host)?;
    let time_left = remaining(deadline)?;
    Client::builder()
        .use_rustls_tls()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent("DeskPet/1.0")
        .resolve_to_addrs(host, &addrs)
        .timeout(time_left)
        .connect_timeout(time_left.min(Duration::from_secs(4)))
        .build()
        .map_err(http_error)
}

pub(crate) fn http_error(reason: reqwest::Error) -> Issue {
    if reason.is_timeout() {
        return issue("timeout");
    }
    if reason.is_redirect() {
        return issue("blocked");
    }
    // Classify failures without returning or storing the request URI or remote text.
    let mut current = std::error::Error::source(&reason);
    while let Some(error) = current {
        let note = error.to_string().to_ascii_lowercase();
        if re!(r"certificate|tls handshake|unknown issuer").is_match(clip(&note, 300)) {
            return issue("tls");
        }
        current = error.source();
    }
    issue("network")
}

static OUTSTANDING: AtomicUsize = AtomicUsize::new(0);
const CAP: usize = 6;
struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        OUTSTANDING.fetch_sub(1, Ordering::AcqRel);
    }
}
/// Covers stalled platform DNS and socket setup, as well as HTTP. Workers hold
/// their slot until they actually finish, even after the caller's deadline.
pub(crate) fn bounded<T: Send + 'static>(
    deadline: Instant,
    action: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    observe(deadline, &|| false, move |_| action())
}

/// Withdraw the permission to advance a slow MCP exchange when the owner cancels.
/// An HTTP request that has already left the machine cannot be recalled.
pub(crate) fn observe<T: Send + 'static>(
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
    action: impl FnOnce(Arc<AtomicBool>) -> Result<T> + Send + 'static,
) -> Result<T> {
    if cancelled() {
        return Err(issue("cancelled"));
    }
    remaining(deadline)?;
    let mut current = OUTSTANDING.load(Ordering::Acquire);
    loop {
        if current >= CAP {
            return Err(issue("busy"));
        }
        match OUTSTANDING.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => break,
            Err(new) => current = new,
        }
    }
    let slot = Slot;
    let withdrawn = Arc::new(AtomicBool::new(false));
    let flag = withdrawn.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("deskpet-outbound".into())
        .spawn(move || {
            let _slot = slot;
            let result = remaining(deadline).and_then(|_| action(flag));
            let _ = tx.send(result);
        })
        .map_err(|_| issue("busy"))?;
    loop {
        if cancelled() {
            withdrawn.store(true, Ordering::Release);
            return Err(issue("cancelled"));
        }
        let wait = remaining(deadline)?.min(Duration::from_millis(30));
        match rx.recv_timeout(wait) {
            Ok(out) => return out,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(issue("network")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserved_addresses_and_nonpublic_hostnames_rejected() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "192.0.2.1",
            "::1",
            "ff02::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "fc00::1",
            "2001:db8::1",
            "3fff::1234",
        ] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(public(ip.parse().unwrap()));
        }
        for name in [
            "localhost",
            "a.local",
            "foo..net",
            "192.168.2.4",
            "-edge.test",
            "a.internal",
            "foo.onion",
        ] {
            assert!(!host_allowed(name), "{name}");
        }
    }
    #[test]
    fn mixed_dns_is_denied_before_dial() {
        let addr = |ip: &str| SocketAddr::new(ip.parse().unwrap(), 443);
        let good = addr("1.1.1.1");
        assert_eq!(
            screened(vec![good, addr("10.1.0.2")]).unwrap_err().code,
            "blocked"
        );
        assert_eq!(
            screened(vec![addr("2606:4700:4700::1111"), good]).unwrap()[0],
            good
        );
    }
    #[test]
    fn wall_clock_deadline_also_bounds_setup() {
        let deadline = Instant::now() + Duration::from_millis(20);
        assert_eq!(
            bounded(deadline, || {
                thread::sleep(Duration::from_millis(160));
                Ok(())
            })
            .unwrap_err()
            .code,
            "timeout"
        );
        assert!(remaining(deadline).is_err());
    }
}
