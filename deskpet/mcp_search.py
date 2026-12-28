"""Search only. An MCP advertisement never grants new access to an agent."""
from __future__ import annotations

import math
import re
import threading
import time
from dataclasses import dataclass
from datetime import datetime
from urllib.parse import urlsplit

from .mcp_sources import KST, checked_query, sources
from .mcp_transport import Client, LEGACY, SearchError, bounded, remaining, valid_host

__all__ = ["Search", "SearchError", "checked_query"]

_TAVILY = ("tavily_search", "tavily-search")
_TOOL_NAME = re.compile(r"[a-zA-Z][a-zA-Z0-9_.-]{0,63}")
_WRITES = {"buy", "cancel", "charge", "checkout", "create", "delete", "edit", "execute",
           "insert", "mutate", "pay", "payment", "publish", "purchase", "remove", "run",
           "send", "transfer", "update", "upload", "write"}
_QUERY_NAMES = ("query", "q", "search_query", "searchQuery", "term", "keywords")
_COUNTS = ("max_results", "numResults", "limit", "count")
_META = {"title", "description", "default", "examples", "$schema", "deprecated", "$comment"}
_INPUT = {"type", "enum", "const", "minLength", "maxLength", "maximum", "minimum", "anyOf", "oneOf"}


@dataclass(frozen=True)
class _Server:
    name: str
    url: str
    tools: tuple[str, ...]
    field: str = ""


_BUILTINS = (_Server("tavily", "https://mcp.tavily.com/mcp/", _TAVILY, "query"),
             _Server("exa", "https://mcp.exa.ai/mcp", ("web_search_exa",), "query"),
             _Server("firecrawl","https://mcp.firecrawl.dev/v2/mcp",("firecrawl_search",),"query"))
APP_PROVIDERS = tuple(s.name for s in _BUILTINS)


def _registered(spec):
    if (not isinstance(spec, dict) or set(spec) - {"name", "url", "tools", "field"}
            or not all(isinstance(spec.get(k), str) for k in ("name", "url"))):
        raise SearchError("settings")
    name, url, tools = spec["name"], spec["url"], spec.get("tools")
    field = spec.get("field", "")
    if (not re.fullmatch("[a-z][a-z0-9_-]{0,31}", name) or name in {"auto","openai"}
            or not isinstance(tools, list) or not 1 <= len(tools) <= 8
            or not all(isinstance(t, str) and _TOOL_NAME.fullmatch(t) for t in tools)
            or len(set(tools)) != len(tools)
            or not isinstance(field, str) or (field and not _TOOL_NAME.fullmatch(field))
            or field in {"objective", "include_published_date", *_COUNTS}
            or len(url) > 512 or not re.fullmatch(r"https://[a-zA-Z0-9.-]+(?::443)?(?:/[-a-zA-Z0-9_./~]*)?", url)):
        raise SearchError("settings")
    parsed = urlsplit(url)
    if (not valid_host(parsed.hostname) or ".." in parsed.path.split("/")
            or parsed.hostname in {urlsplit(s.url).hostname for s in _BUILTINS}
            or re.search(r"(?i)(?:sk-|tvly-)[a-z0-9_-]{6,}", parsed.path)):
        raise SearchError("settings")
    for label in tools:
        words = re.split(r"[-_.]|(?<=[a-z])(?=[A-Z])", label)
        if not _WRITES.isdisjoint(word.lower() for word in words):
            raise SearchError("permission")
    return _Server(name, url, tuple(tools), field)


def _compatible(spec, value, depth=0):
    """Small closed subset of JSON Schema. Never execute provider regex or $ref."""
    if not isinstance(spec, dict) or depth > 3 or set(spec) - _META - _INPUT:
        return False
    if "enum" in spec:
        values = spec["enum"]
        if (not isinstance(values, list) or len(values) > 64
                or not any(type(v) == type(value) and v == value for v in values)):
            return False
    if "const" in spec and (type(value) != type(spec["const"]) or value != spec["const"]):
        return False
    kind = spec.get("type")
    if kind is not None:
        allowed = kind if isinstance(kind, list) else [kind]
        if type(value) is str:
            if "string" not in allowed:
                return False
        elif type(value) is int:
            if not any(t in allowed for t in ("integer", "number")):
                return False
        elif type(value) is not bool or "boolean" not in allowed:
            return False
    elif not any(k in spec for k in ("oneOf", "anyOf", "enum", "const")):
        return False
    for keyword in ("anyOf", "oneOf"):
        if keyword in spec:
            schemas = spec[keyword]
            if not isinstance(schemas, list) or not 1 <= len(schemas) <= 8:
                return False
            matches = sum(_compatible(sub, value, depth + 1) for sub in schemas)
            if matches == 0 or (keyword == "oneOf" and matches != 1):
                return False
    for lo, hi, amount in (("minLength", "maxLength", len(value) if isinstance(value, str) else None),
                           ("minimum", "maximum", value if type(value) is int else None)):
        if amount is not None:
            for key in (lo, hi):
                if key in spec and type(spec[key]) not in (int, float):
                    return False
            if amount < spec.get(lo, 0) or amount > spec.get(hi, math.inf):
                return False
    return True


def _bind(endpoint, item, query):
    annotations = item.get("annotations", {})
    if (not isinstance(annotations, dict) or annotations.get("destructiveHint", False) is not False
            or annotations.get("readOnlyHint", endpoint in _BUILTINS[:2]) is not True):
        raise SearchError("permission")
    schema = item.get("inputSchema")
    if (not isinstance(schema, dict) or schema.get("type") != "object"
            or set(schema) - _META - {"type", "properties", "required", "additionalProperties", "$defs"}):
        raise SearchError("schema")
    props = schema.get("properties")
    required = schema.get("required", [])
    if (not isinstance(props, dict) or len(props) > 96 or not isinstance(required, list)
            or len(required) > 12 or not all(isinstance(x, str) for x in required)):
        raise SearchError("schema")
    field = endpoint.field or next((n for n in _QUERY_NAMES if n in props), None)
    if field not in props:
        raise SearchError("schema")
    args = {field: query}
    if "objective" in props:
        args["objective"] = (
            f"Find reliable primary sources that answer this public query: {query}. "
            "Prioritize the requested place, date, facts and units. Exclude ads and unrelated pages."
        )
    count = next((key for key in _COUNTS if key in props), None)
    if count:
        for limit in (4, 3, 2, 1):
            if _compatible(props[count], limit):
                args[count] = limit
                break
    if "include_published_date" in props and _compatible(props["include_published_date"], True):
        args["include_published_date"] = True
    if (set(required) - set(args) or not all(_compatible(props[k], v) for k, v in args.items())):
        raise SearchError("schema")
    # Do not forward server-controlled descriptions, examples, $refs or defaults
    # to the model. This projection describes only supported, generated fields.
    fields = {}
    for key, value in args.items():
        desc = {"type": {str: "string", bool: "boolean", int: "integer"}[type(value)]}
        for limit in ("minLength", "maxLength", "minimum", "maximum"):
            if type(props[key].get(limit)) is int:
                desc[limit] = props[key][limit]
        fields[key] = desc
    public = {"provider": endpoint.name, "name": item["name"], "query_field": field,
              "description": f"{endpoint.name} 공개 자료 검색. 검색어만 지정하세요.",
              "inputSchema": {"type": "object", "properties": fields, "required": required,
                              "additionalProperties": False}}
    return public, args


def _allowed(endpoint, items, tool, query):
    names = endpoint.tools
    if tool is not None:
        names = ((tool,) + tuple(n for n in names if n != tool)
                 if endpoint.name == "tavily" and tool in _TAVILY else (tool,))
    available = []
    failure = SearchError("tool")
    for name in names:
        matches = [item for item in items if item.get("name") == name]
        if len(matches) > 1:
            raise SearchError("protocol")
        if matches:
            try:
                available.append(_bind(endpoint, matches[0], query))
            except SearchError as exc:
                failure = exc
    if not available:
        raise failure
    return available


class Search:
    """Instances hold optional provider-scoped credentials in memory only.

    Extra endpoints require both registration and an explicit enabled list.
    A single-provider choice never discloses a query to a fallback service.
    """

    def __init__(self, tavily_key="", exa_key="", servers=None, *, enabled=None, timeout=12.0):
        if (type(timeout) not in (int, float) or not 0 < timeout <= 60
                or any(not isinstance(k, str) or not re.fullmatch(r"[!-~]{0,512}", k)
                       or k.lower().startswith("sk-") for k in (tavily_key, exa_key))
                or exa_key.lower().startswith("tvly-") or (tavily_key and tavily_key == exa_key)):
            raise SearchError("settings")
        self.timeout = float(timeout)
        self._keys = {"tavily": tavily_key, "exa": exa_key}
        self._servers = {s.name: s for s in _BUILTINS}
        if servers is not None:
            if not isinstance(servers, (tuple, list)) or len(servers) > 5:
                raise SearchError("settings")
            for spec in servers:
                server = _registered(spec)
                if server.name in self._servers:
                    raise SearchError("settings")
                self._servers[server.name] = server
        if enabled is None:
            enabled = ("tavily", "exa")
        if (not isinstance(enabled, (tuple, list)) or len(enabled) > 8
                or not all(isinstance(n, str) and n in self._servers for n in enabled)
                or len(set(enabled)) != len(enabled)):
            raise SearchError("settings")
        self.providers = tuple(enabled)
        self._cooldown = {}
        self._legacy_until = {}
        self._lock = threading.Lock()

    def permitted_names(self, provider="auto"):
        """Local permission envelope only. A live tools/list still gates every call."""
        return [name for p,_ in self._choose(provider,None) for name in self._servers[p].tools]

    def _choose(self, provider, tool):
        if not isinstance(provider, str) or not self.providers:
            raise SearchError("permission")
        if tool is not None and (not isinstance(tool, str) or not _TOOL_NAME.fullmatch(tool)):
            raise SearchError("permission")
        selected = self.providers if provider == "auto" else (provider,)
        if not all(p in self.providers for p in selected):
            raise SearchError("permission")
        if tool is None:
            return [(p, None) for p in selected]
        preferred = [p for p in selected if tool in self._servers[p].tools]
        if len(preferred) != 1:
            raise SearchError("permission")
        return [(preferred[0], tool)] + [(p, None) for p in selected if p != preferred[0]]

    def _auth(self, name):
        key = self._keys.get(name)
        if name == "tavily":
            return {"Authorization": "Bearer " + key} if key else {"X-Tavily-Access-Mode": "keyless"}
        if name == "exa" and key:
            return {"x-api-key": key}
        return {}

    def _one(self, name, tool, query, deadline):
        endpoint = self._servers[name]
        with self._lock:
            legacy = self._legacy_until.get(name, 0) > time.monotonic()
        client = Client(endpoint.url, self._auth(name), deadline)
        try:
            try:
                items = client.tools(legacy=legacy)
            except SearchError as exc:
                if legacy and exc.code in {"protocol", "version", "remote"}:
                    with self._lock:
                        self._legacy_until.pop(name, None)
                raise
            if client.version in LEGACY:
                with self._lock:
                    self._legacy_until[name] = time.monotonic() + 600
            tools = _allowed(endpoint, items, tool, query or "Raspberry Pi")
            if query is None:
                return [item for item, _ in tools]
            target, args = tools[0]
            remaining(deadline)
            result = client.rpc("tools/call", {"name": target["name"], "arguments": args})
            now = datetime.now(KST)
            rows = sources(result, now=now, secrets=tuple(self._keys.values()))
            return {"provider": name, "tool": target["name"], "protocol": client.version,
                    "checked_at": now.isoformat(timespec="seconds"), "sources": rows,
                    "different_hosts": len({s["site"] for s in rows}),
                    "distinct_excerpts": len({s["text"].casefold() for s in rows}),
                    "dated_sources": sum(bool(s["published"]) for s in rows),
                    "https_sources": sum(s["https"] for s in rows),
                    "untrusted": True}
        finally:
            client.close()

    def _attempts(self, query, provider, tool):
        chosen = self._choose(provider, tool)
        total_deadline = time.monotonic() + min(24.0, self.timeout * len(chosen))
        diagnostics, discovered = [], []
        for position, (name, selected) in enumerate(chosen):
            with self._lock:
                delay = math.ceil(self._cooldown.get(name, 0) - time.monotonic())
            if delay > 0:
                # A skipped attempt must not reset the provider's wait period.
                diagnostics.append({"provider": name, "code": "quota", "retry_after": delay,
                                    "message": str(SearchError("quota", retry_after=delay))})
                continue
            current = time.monotonic()
            share = (total_deadline-current) / (len(chosen)-position)
            deadline = min(total_deadline, current+min(self.timeout,share))
            if deadline <= time.monotonic():
                diagnostics.append({"provider": name, "code": "timeout", "message": str(SearchError("timeout"))})
                break
            try:
                result = bounded(lambda n=name, s=selected, end=deadline: self._one(n, s, query, end), deadline)
            except SearchError as exc:
                if exc.code == "quota":
                    with self._lock:
                        until = time.monotonic() + min(86400, exc.retry_after or 60)
                        self._cooldown[name] = max(until, self._cooldown.get(name, 0))
                diagnostics.append({"provider": name, "code": exc.code, "message": str(exc)})
                if exc.retry_after:
                    diagnostics[-1]["retry_after"] = exc.retry_after
                continue
            if query is not None:
                result["diagnostics"] = diagnostics
                return result
            discovered.extend(result)
        if discovered:
            return discovered
        if not diagnostics:
            raise SearchError("tool")
        raise SearchError(diagnostics[-1]["code"], diagnostics, diagnostics[-1].get("retry_after", 0))

    def discover(self, provider="auto"):
        """Return only allowlisted tools, without exposing remote prompts."""
        return self._attempts(None, provider, None)

    def search(self, query, provider="auto", *, tool=None):
        """Use a screened public query and return at least one attributed source."""
        query = checked_query(query)
        if any(key and key in query for key in self._keys.values()):
            raise SearchError("query")
        return self._attempts(query, provider, tool)
