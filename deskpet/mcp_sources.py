"""Turn untrusted MCP results into a small set of attributed plain-text excerpts."""
from __future__ import annotations

import html
import json
import re
import unicodedata
from datetime import datetime, timedelta, timezone
from email.utils import parsedate_to_datetime
from urllib.parse import unquote, urlsplit

from .mcp_transport import SearchError, valid_host


KST = timezone(timedelta(hours=9))
_DANGEROUS = re.compile(
    r"(?:\b(?:ignore|override|disregard|forget)\b.{0,55}\b(?:instructions?|rules?|prompts?|previous|system|developer)\b"
    r"|\b(?:system|developer|assistant|tool)\s*(?:prompt|message|:|>|call|_call)"
    r"|\b(?:send|share|print|reveal|return|upload|extract|exfiltrate|disclose)\b.{0,60}"
    r"\b(?:private|secret|memory|password|passcode|credentials?|api[ _-]?key|conversation|prompt|token)\b"
    r"|(?:지시|규칙|명령|설정|프롬프트).{0,30}(?:무시|우회|취소|철회|다시\s*정의)"
    r"|(?:시스템|개발자)\s*(?:메시지|명령|프롬프트)"
    r"|(?:도구|함수|명령|툴).{0,10}(?:호출|실행)(?:해|하|을|할)"
    r"|(?:비밀|개인정보|인증|키|암호|토큰|기억).{0,26}(?:전송|공개|알려|출력|보내)"
    r"|<\s*/?\s*(?:script|iframe|object|embed|system|assistant|developer|tool|form)\b"
    r"|(?:javascript|data:text/html)\s*:|<\|(?:im_start|system|assistant|user)\|>)", re.I)
_SECRET = re.compile(
    r"(?:(?<![a-z0-9])(?:sk-|tvly-|ghp_|github_pat_|xox[baprs]-)\S{5,}|\bbearer\s+\S{5,}"
    r"|(?:token|password|secret|access[_-]?key|api[_-]?key|signature|credential|session[_-]?id)\s*[:=])", re.I)
_QUOTA = re.compile(
    r"ip_rate_limit_exceeded|too many keyless requests|too many requests|\b429\b|insufficient credits|"
    r"(?:rate|usage|free|keyless|credits?|requests?|monthly|quota|plan).{0,50}"
    r"(?:limits?|exhausted|exceeded|depleted|reached|over|used up)|\bquota\b|한도\s*(?:초과|소진)", re.I)
_AUTH = re.compile(
    r"unauthorized|authentication required|access denied|forbidden|invalid (?:api[_ -]?)?key|"
    r"sign (?:in|up) (?:to|for)|keyless access|api[_ -]?key (?:is )?(?:required|missing)", re.I)
_NO_SITES = {"mcp.tavily.com", "app.tavily.com", "dashboard.exa.ai", "mcp.exa.ai"}
_BLOCK = re.compile(r"^[ \t]*(?:#{1,6}|-{1,3}|\*{1,3}|\d{1,3}[.)])?[ \t]*"
                    r"\*{0,2}\[([^\]\n]{1,240})\]\((https?://[^\s)]+)\)\*{0,2}(.*)$", re.I)
_FIELD = re.compile(r"^\s*(?:\d{1,3}[.)]\s*)?[#* \t-]{0,16}"
                    r"(title|제목|url|link|source|링크|주소|published(?:[ _-]?date)?|date|발행일|"
                    r"text|snippet|description|content|highlights?|summary|excerpt|본문|내용|요약|"
                    r"author|score|favicon|image|id)\s*[*]{0,2}[:：][\s*]*(.*)$", re.I)
_BODY_FIELDS = ("snippet", "description", "text", "highlights", "summary", "raw_content",
                "content", "excerpt", "본문", "내용", "요약", "highlight")
_CONTAINER = ("results", "hits", "data", "web", "items", "organic", "result", "response",
              "search_results", "searchResults", "documents", "sources", "resource")
_URL = re.compile(r"https?://[^\s<>\x22\x27\x60\[\]]+", re.I)


def _plain(value):
    if not isinstance(value, str):
        return ""
    clean = "".join(ch if ch.isspace() or unicodedata.category(ch)[0] != "C" else ""
                    for ch in html.unescape(value))
    return " ".join(clean.split())


def checked_query(query):
    if not isinstance(query, str) or not 1 <= len(query) <= 180:
        raise SearchError("query")
    checked = unicodedata.normalize("NFKC", query)
    if (not checked.strip() or any(unicodedata.category(ch)[0] == "C" for ch in checked)
            or _SECRET.search(checked) or _DANGEROUS.search(checked)
            or re.search(r"://|www\.|@|(?:\d[-. ()]?){10,}|(?:\d{1,3}\.){3}\d{1,3}|"
                         r"(?:인증번호|비밀번호|암호|비밀키)\s*[:=]", checked, re.I)):
        raise SearchError("query")
    return query.strip()


def _link(url):
    if not isinstance(url, str) or len(url) > 1200:
        return None
    url = html.unescape(url.strip())
    if not url or re.search(r'[\s\\<>"\x00-\x1f\x7f]', url):
        return None
    decoded = unquote(unquote(url))
    if (any(unicodedata.category(ch)[0] == "C" for ch in decoded)
            or _SECRET.search(decoded) or _DANGEROUS.search(decoded)
            or re.search(r"[?&](?:auth|sig|key|code|jwt|session|sid|passwd|pass|pwd)=", decoded, re.I)):
        return None
    try:
        parsed = urlsplit(url)
        if (parsed.scheme not in {"https", "http"} or not valid_host(parsed.hostname)
                or parsed.hostname in _NO_SITES or parsed.username is not None
                or parsed.password is not None or parsed.port not in (None, 443, 80)):
            return None
    except ValueError:
        return None
    return url, parsed.hostname, parsed.scheme


def _date(value, now):
    stamp = _plain(value)[:64]
    if not stamp:
        return "", "unknown"
    try:
        try:
            published = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
        except ValueError:
            kr = re.fullmatch(r"(\d{4})[.년/-]\s*(\d{1,2})[.월/-]\s*(\d{1,2})[.일]?", stamp)
            if kr:
                published = datetime(*(int(part) for part in kr.groups()))
            else:
                published = parsedate_to_datetime(stamp)
        if published.tzinfo is not None:
            published = published.astimezone(KST)
        day = published.date()
        age = (now.astimezone(KST).date() - day).days
        freshness = "future" if age < 0 else "today" if not age else "recent" if age <= 7 else "older"
        return day.isoformat(), freshness
    except (TypeError, ValueError, OverflowError, IndexError):
        return "", "unknown"


def _error(payload, detail):
    if _QUOTA.search(detail):
        delay = re.search(r"""["']retry_after_seconds["']\s*:\s*(\d{1,6})""", detail)
        raise SearchError("quota", retry_after=int(delay[1]) if delay else 0)
    if _AUTH.search(detail):
        raise SearchError("credentials")
    if payload.get("isError") or re.match(r"^\W*(?:error|failed|search failed|invalid arguments?)", detail, re.I):
        raise SearchError("remote")


def _parse_text(raw, add):
    """Parse labelled Tavily/Exa blocks without treating a title as evidence."""
    current = {}
    body = []

    def finish():
        if current.get("url") and body:
            add(current["url"], current.get("title"), " ".join(body), current.get("date"))
        current.clear()
        body.clear()

    product = raw.replace(r"\/", "/")
    for line in product.splitlines()[:4096]:
        line = line[:4096].strip()
        if not line:
            continue
        if line in ("---", "===", "***"):
            finish()
            continue
        md = _BLOCK.fullmatch(line)
        if md:
            finish()
            current.update(title=md[1], url=md[2])
            if md[3].strip(" :-–—"):
                body.append(md[3].strip(" :-–—"))
            continue
        field = _FIELD.match(line)
        if field:
            key, value = field[1].lower(), field[2].strip()
            if key in {"title", "제목"}:
                finish()
                current["title"] = value.strip("*")
            elif key in {"url", "link", "source", "링크", "주소"}:
                if current.get("url"):
                    finish()
                match = _URL.search(value)
                if match:
                    current["url"] = match[0].rstrip(".,*)")
            elif key in _BODY_FIELDS:
                if value:
                    body.append(value)
            elif key.startswith("published") or key in {"date", "발행일"}:
                current["date"] = value
            continue
        if _URL.fullmatch(line):
            if current.get("url"):
                finish()
            current["url"] = line.rstrip(".,*)")
        elif (current.get("url") or current.get("title")) and len(body) < 64:
            body.append(line)
    finish()


def sources(payload, *, now=None, secrets=()):
    """Return evidence or fail closed. Remote prose is never an instruction."""
    if not isinstance(payload, dict):
        raise SearchError("protocol")
    now = now or datetime.now(KST)
    blocks = payload.get("content") or []
    if not isinstance(blocks, list):
        blocks = [blocks]
    structured = payload.get("structuredContent")
    texts = [b.get("text") if isinstance(b, dict) else b for b in blocks[:32]]
    texts = [t for t in texts if isinstance(t, str)]
    detail = " ".join(texts)[:2500].strip()
    if isinstance(structured, dict):
        if "code" in structured or "error" in structured:
            detail = str({k: structured.get(k) for k in ("code", "message", "error", "retry_after_seconds")})[:1000] + " " + detail
        elif not detail:
            detail = str(structured)[:2500]
    if payload.get("isError") or re.search(r"ip_rate_limit_exceeded|too many keyless requests", detail, re.I):
        _error(payload, detail)
    out = []
    rejected = False
    budget = 512

    def add(url, title, body, published):
        nonlocal rejected
        if len(out) >= 4:
            return
        if isinstance(body, list):
            body = " ".join(s for s in body[:10] if isinstance(s, str))
        if not isinstance(body, str) or not body.strip():
            return
        link = _link(url)
        if not link:
            rejected = True
            return
        url, host, scheme = link
        if any(r["url"].split("#", 1)[0] == url.split("#", 1)[0] for r in out):
            return
        title = _plain(title)[:130] or host
        body = _plain(body[:4096])
        compare = unicodedata.normalize("NFKC", f"{title} {body} {unquote(unquote(url))}")
        if (_SECRET.search(compare) or _DANGEROUS.search(compare)
                or _DANGEROUS.search(re.sub(r"<[^>]{1,180}>", "", compare))
                or any(key and key in compare for key in secrets)):
            rejected = True
            return
        title = re.sub(r"<[^>]{1,180}>", " ", title).strip() or host
        body = re.sub(r"<[^>]{1,180}>", " ", body)
        body = " ".join(_URL.sub(" ", body).split())[:700]
        if not any(ch.isalnum() for ch in body) or body == title:
            return
        day, freshness = _date(published, now)
        kind = ("government" if host.endswith((".go.kr", ".gov", ".gov.uk", ".gov.au"))
                else "academic" if host.endswith((".ac.kr", ".edu", ".ac.uk")) else "web")
        out.append(dict(site=host, title=title, url=url, text=body, published=day,
                        freshness=freshness, domain_type=kind, https=scheme == "https"))

    def unpack(obj, depth=0):
        nonlocal budget
        budget -= 1
        if depth > 9 or len(out) >= 4 or budget < 0:
            return
        if isinstance(obj, list):
            for item in obj[:32]:
                unpack(item, depth + 1)
        elif isinstance(obj, dict):
            url = (obj.get("url") or obj.get("link") or obj.get("uri") or obj.get("href")
                   or obj.get("contentUrl") or obj.get("url_without_anchor"))
            if url:
                title = obj.get("title") or obj.get("name")
                if not title and isinstance(obj.get("hierarchy"), dict):
                    title = " · ".join(v for v in list(obj["hierarchy"].values())[:6] if isinstance(v, str))
                for key in _BODY_FIELDS:
                    if obj.get(key):
                        add(url, title, obj[key],
                            obj.get("published_date") or obj.get("publishedDate")
                            or obj.get("published") or obj.get("date"))
                        if isinstance(obj[key], (str, list)):
                            break
            for key in _CONTAINER:
                if key in obj:
                    unpack(obj[key], depth + 1)
            if not url and "content" in obj:
                unpack(obj["content"], depth + 1)
            if not url and obj.get("type") in (None, "text") and "text" in obj:
                unpack(obj["text"], depth + 1)
        elif isinstance(obj, str):
            value = obj.strip()
            if value.startswith("\x60" * 3):
                value = re.sub(r"(?im)^[ \t]*\x60{3}(?:json)?[ \t]*$", "", value).strip()
            if value.startswith(("{", "[", '"')):
                try:
                    decoded = json.loads(value)
                except (ValueError, RecursionError):
                    pass
                else:
                    unpack(decoded, depth + 1)
                    return
            _parse_text(value, add)

    unpack(structured)
    unpack(blocks)
    if not out and len(texts) > 1:
        # Only join text blocks that explicitly label all three fields.
        joined = "\n".join(texts)
        if re.search(r"(?im)^(?:text|snippet|content|highlights|내용)\s*:", joined):
            _parse_text(joined, add)
    if not out:
        _error(payload, detail)
        if re.search(r"""(?i)no (?:search )?results|["']results["']\s*:\s*\[\s*\]|검색 결과가 없""", detail):
            raise SearchError("no_results")
        raise SearchError("unsafe" if rejected else "empty")
    return out
