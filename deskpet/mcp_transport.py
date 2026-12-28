"""A read-only MCP Streamable HTTP client for a fixed HTTPS origin.

The request id, version negotiation, SSE framing and bounds extend DeskPet PC
0.4.0. Neither response bodies nor remote exception strings are logged.
"""
from __future__ import annotations

import http.client
import ipaddress
import json
import queue
import re
import socket
import ssl
import threading
import time
from contextlib import suppress
from urllib.parse import urlsplit


MODERN = "2026-07-28"
LEGACY = ("2025-11-25", "2025-06-18", "2025-03-26")
INFO = {"name": "deskpet", "version": "1.0"}
MAX_RESPONSE = 524288
_SLOTS = threading.BoundedSemaphore(6)
_LABEL = re.compile(r"[a-z0-9](?:[-a-z0-9]{0,61}[a-z0-9])?")
_ERRORS = {
    "settings": "검색 서버 설정이나 전용 키를 확인해 주세요.",
    "permission": "허용되지 않은 검색 도구 또는 서버예요.",
    "credentials": "검색 인증이나 접근 권한을 확인해 주세요.",
    "quota": "검색 한도 초과로 지금은 이 서비스를 사용할 수 없어요.",
    "timeout": "검색 시간이 초과됐어요.",
    "network": "검색 서버에 연결할 수 없어요.",
    "dns": "검색 서버 주소를 찾지 못했어요.",
    "tls": "검색 서버의 보안 연결을 확인할 수 없어요.",
    "blocked": "안전하지 않은 검색 주소나 리디렉션을 차단했어요.",
    "protocol": "검색 서버의 응답 형식을 확인할 수 없어요.",
    "version": "호환되는 MCP 버전이 없어요.",
    "busy": "진행 중인 검색이 많아요. 잠시 후 다시 시도해 주세요.",
    "oversize": "검색 서버의 응답이 너무 커요.",
    "tool": "사용 가능한 검색 도구를 찾지 못했어요.",
    "schema": "지원하지 않는 검색 입력 형식이에요.",
    "query": "개인정보, 주소, 인증 값을 제외하고 180자 이내로 검색해 주세요.",
    "empty": "출처 URL과 본문을 함께 확인할 수 없어요.",
    "no_results": "검색 결과가 0건이에요.",
    "unsafe": "안전하게 인용할 수 있는 출처가 없어요.",
    "remote": "검색 서비스가 요청을 처리하지 못했어요.",
}


class SearchError(Exception):
    """Only locally defined messages can cross the UI boundary."""

    def __init__(self, code: str, diagnostics=(), retry_after=0):
        self.code = code if code in _ERRORS else "protocol"
        self.diagnostics = list(diagnostics)
        self.retry_after = min(86400, max(0, retry_after)) if type(retry_after) is int else 0
        retry = f" {self.retry_after}초 후에 다시 시도해 주세요." if self.retry_after else ""
        super().__init__(_ERRORS[self.code] + retry)


def valid_host(host):
    """Public DNS name syntax only. Actual destinations are checked at connect."""
    if not host or len(host) > 253 or not host.isascii():
        return False
    labels = host.lower().split(".")
    return (len(labels) >= 2 and all(_LABEL.fullmatch(s) for s in labels)
            and labels[-1] not in {"local", "localhost", "lan", "home", "internal", "onion"}
            and bool(re.fullmatch(r"[a-z]{2,63}|xn--[a-z0-9-]{2,59}", labels[-1])))


def _public_ip(address):
    ip = ipaddress.ip_address(address)
    if (not ip.is_global or ip.is_multicast or ip.is_loopback or ip.is_link_local
            or ip.is_reserved or ip.is_unspecified):
        return False
    if ip.version == 6:
        if ip.ipv4_mapped or ip.sixtofour or ip.teredo:
            return False
        if ip in ipaddress.ip_network("64:ff9b::/96") or ip in ipaddress.ip_network("64:ff9b:1::/48"):
            return False
    return True


def remaining(deadline):
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError
    return left


class _HTTPS(http.client.HTTPSConnection):
    """Connect to the screened address while TLS still checks the DNS name."""

    def __init__(self, host, deadline):
        self.deadline = deadline
        super().__init__(host, 443, timeout=remaining(deadline), context=ssl.create_default_context())
        self._create_connection = self._dial

    def _dial(self, address, *_args):
        host, port = address
        records = socket.getaddrinfo(host, port, 0, socket.SOCK_STREAM)
        if not records:
            raise socket.gaierror
        if any(not _public_ip(rec[4][0]) for rec in records):
            raise SearchError("blocked")
        # Exa keyless requires a direct IPv4 path. IPv6-only networks still try IPv6.
        records.sort(key=lambda r: r[0] != socket.AF_INET)
        last = OSError()
        for family, kind, proto, _, sockaddr in records[:4]:
            sock = socket.socket(family, kind, proto)
            try:
                sock.settimeout(min(3, remaining(self.deadline)))
                sock.connect(sockaddr)
                sock.settimeout(remaining(self.deadline))
                return sock
            except OSError as exc:
                sock.close()
                last = exc
        raise last


def bounded(action, deadline):
    """Bound caller latency even during OS DNS stalls or trickled HTTP headers."""
    if not _SLOTS.acquire(blocking=False):
        raise SearchError("busy")
    results = queue.Queue(maxsize=1)

    def worker():
        try:
            results.put(action())
        except SearchError as exc:
            results.put(SearchError(exc.code, exc.diagnostics, exc.retry_after))
        except TimeoutError:
            results.put(SearchError("timeout"))
        except socket.gaierror:
            results.put(SearchError("dns"))
        except ssl.SSLError:
            results.put(SearchError("tls"))
        except (OSError, http.client.HTTPException):
            results.put(SearchError("network"))
        except Exception:
            results.put(SearchError("protocol"))
        finally:
            _SLOTS.release()

    try:
        threading.Thread(name="mcp-read", target=worker, daemon=True).start()
    except RuntimeError:
        _SLOTS.release()
        raise SearchError("busy") from None
    try:
        outcome = results.get(timeout=remaining(deadline))
    except (queue.Empty, TimeoutError):
        raise SearchError("timeout") from None
    if isinstance(outcome, SearchError):
        raise outcome
    return outcome


def _json(raw):
    def invalid(_):
        raise ValueError

    def unique(entries):
        values = {}
        for key, value in entries:
            if key in values:
                raise ValueError
            values[key] = value
        return values

    try:
        return json.loads(raw.decode("utf-8-sig"), parse_constant=invalid, object_pairs_hook=unique)
    except (ValueError, RecursionError):
        raise SearchError("protocol") from None


def _event(stream, seq, deadline):
    total = 0
    block = []
    while True:
        remaining(deadline)
        line = stream.readline(MAX_RESPONSE - total + 1)
        total += len(line)
        if total > MAX_RESPONSE:
            raise SearchError("oversize")
        if line.startswith(b"data:"):
            block.append(line[5:].lstrip(b" ").rstrip(b"\r\n"))
        if not line.strip() and block:
            data = b"\n".join(block)
            block.clear()
            if data.strip() and data.strip() != b"[DONE]":
                obj = _json(data)
                if isinstance(obj, dict) and obj.get("id") == seq and "method" not in obj:
                    return obj
        if not line:
            raise SearchError("protocol")


def _read(stream):
    data = stream.read(MAX_RESPONSE + 1)
    if len(data) > MAX_RESPONSE:
        raise SearchError("oversize")
    return data


def _error_code(obj):
    error = obj.get("error") if isinstance(obj, dict) else None
    return error.get("code") if isinstance(error, dict) else None


class _LegacyRequired(Exception):
    pass


class Client:
    """One search or discovery. No server-initiated requests or redirects."""

    def __init__(self, url, headers, deadline):
        endpoint = urlsplit(url)
        self.host = endpoint.hostname
        self.path = endpoint.path or "/"
        self.headers = {"User-Agent": "DeskPet/1.0", "Content-Type": "application/json",
                        "Accept": "application/json, text/event-stream", **headers}
        self.deadline = deadline
        self.seq = 0
        self.version = MODERN
        self.sid = None

    def rpc(self, method, params=None, *, probe=False):
        notify = method == "notifications/initialized"
        params = dict(params or {})
        headers = dict(self.headers)
        if self.version == MODERN:
            params["_meta"] = {"io.modelcontextprotocol/protocolVersion": MODERN,
                               "io.modelcontextprotocol/clientInfo": INFO,
                               "io.modelcontextprotocol/clientCapabilities": {}}
            headers["Mcp-Method"] = method
            if method == "tools/call":
                headers["Mcp-Name"] = params["name"]
        if method != "initialize":
            headers["MCP-Protocol-Version"] = self.version
        if self.sid:
            headers["Mcp-Session-Id"] = self.sid
        request = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notify:
            self.seq += 1
            request["id"] = self.seq
        data = json.dumps(request, ensure_ascii=False, allow_nan=False).encode()
        conn = _HTTPS(self.host, self.deadline)
        try:
            conn.connect()
            conn.sock.settimeout(remaining(self.deadline))
            conn.request("POST", self.path, data, headers)
            with conn.getresponse() as response:
                obj = self._decode(response, method, notify, probe)
        finally:
            conn.close()
        if notify:
            return None
        if (not isinstance(obj, dict) or obj.get("jsonrpc") != "2.0"
                or type(obj.get("id")) is not int or obj["id"] != self.seq or "method" in obj):
            raise SearchError("protocol")
        if "error" in obj:
            code = _error_code(obj)
            if code in (-32022, -32020):
                raise SearchError("version")
            error = obj.get("error")
            message = str(error.get("message", ""))[:800] if isinstance(error, dict) else ""
            if code == 429 or re.search(r"(?i)rate[ _-]?limit|quota|too many requests", message):
                raise SearchError("quota")
            raise SearchError("schema" if code == -32602 else "remote")
        result = obj.get("result")
        if not isinstance(result, dict) or result.get("resultType") == "input_required":
            raise SearchError("protocol")
        return result

    def _decode(self, response, method, notify, probe):
        status = response.status
        if status == 429:
            retry = response.headers.get("Retry-After", "")
            seconds = int(retry) if re.fullmatch(r"[0-9]{1,6}", retry) else 0
            raise SearchError("quota", retry_after=seconds)
        if status in (401, 403):
            raise SearchError("credentials")
        if status in (408, 504):
            raise SearchError("timeout")
        if 300 <= status < 400:
            raise SearchError("blocked")
        if probe and status in (400, 404, 405):
            raw = _read(response)
            try:
                code = _error_code(_json(raw))
            except SearchError:
                code = None
            # Do not downgrade on modern reserved protocol errors.
            if type(code) is int and -32099 <= code <= -32020:
                raise SearchError("version" if code == -32022 else "protocol")
            raise _LegacyRequired
        if not 200 <= status < 300:
            raise SearchError("remote")
        if method == "initialize":
            sid = response.headers.get("Mcp-Session-Id")
            if sid is not None:
                if not re.fullmatch(r"[!-~]{1,512}", sid):
                    raise SearchError("protocol")
                self.sid = sid
        if notify:
            return None
        if response.headers.get("Content-Encoding", "identity").lower() != "identity":
            raise SearchError("protocol")
        media = response.headers.get_content_type()
        if media == "text/event-stream":
            return _event(response, self.seq, self.deadline)
        if media == "application/json" or media.endswith("+json"):
            return _json(_read(response))
        raise SearchError("protocol")

    def tools(self, *, legacy=False):
        """Negotiate before sharing a query. Never replay a tools/call."""
        if not legacy:
            try:
                page = self.rpc("tools/list", probe=True)
            except _LegacyRequired:
                legacy = True
        if legacy:
            self.version = LEGACY[0]
            hello = self.rpc("initialize", {"protocolVersion": self.version, "capabilities": {},
                                            "clientInfo": INFO})
            self.version = hello.get("protocolVersion")
            if self.version not in LEGACY:
                raise SearchError("version")
            self.rpc("notifications/initialized")
            page = self.rpc("tools/list")
        seen = set()
        tools = []
        for n in range(6):
            entries = page.get("tools")
            if not isinstance(entries, list) or len(entries) > 256:
                raise SearchError("protocol")
            tools.extend(item for item in entries if isinstance(item, dict))
            cursor = page.get("nextCursor")
            if cursor is None or cursor == "":
                return tools
            if not isinstance(cursor, str) or len(cursor) > 1024 or cursor in seen or n == 5:
                raise SearchError("protocol")
            seen.add(cursor)
            page = self.rpc("tools/list", {"cursor": cursor})
        raise SearchError("protocol")

    def close(self):
        if self.sid and self.deadline - time.monotonic() > 0.3:
            # A server may decline explicit session termination with HTTP 405.
            with suppress(Exception):
                end = min(time.monotonic() + 1, self.deadline - 0.2)
                conn = _HTTPS(self.host, end)
                try:
                    conn.connect()
                    conn.sock.settimeout(remaining(end))
                    conn.request("DELETE", self.path,
                                 headers={**self.headers, "Mcp-Session-Id": self.sid,
                                          "MCP-Protocol-Version": self.version})
                    conn.getresponse().close()
                finally:
                    conn.close()
        self.sid = None
