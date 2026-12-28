"""Opt-in, keyless checks. No network activity during unittest discovery."""
import argparse
import json
import time


def main():
    from deskpet.mcp_search import Search, SearchError
    parser = argparse.ArgumentParser(description="Send a fixed public query without keys.")
    parser.add_argument("--public", choices=("tavily", "exa", "firecrawl", "auto", "learn", "docs", "fallback"),
                        required=True, help="Choose one endpoint or the three-server fallback trial.")
    provider = parser.parse_args().public
    extra = [
        {"name": "learn", "url": "https://learn.microsoft.com/api/mcp",
         "tools": ["microsoft_docs_search"]},
        {"name": "docs", "url": "https://developers.openai.com/mcp",
         "tools": ["search_openai_docs"]},
    ]
    enabled = ["tavily", "exa", "docs"] if provider == "fallback" else [provider]
    if provider=="auto":
        enabled=["tavily","exa","firecrawl"]
    client = Search(servers=extra, enabled=enabled)
    if provider == "learn":
        query = "WSL 2 Ubuntu Windows command wsl --list --verbose"
    elif provider in ("docs", "fallback"):
        query = "OpenAI Realtime API voice activity detection silence_duration_ms threshold prefix_padding_ms"
    else:
        query = "Raspberry Pi 5 official product specifications processor Broadcom BCM2712"
    started = time.monotonic()
    try:
        result = client.search(query)
    except SearchError as error:
        print(json.dumps({"ok": False, "diagnostics": error.diagnostics}, ensure_ascii=False))
        return 1
    summary = {key: result[key] for key in ("provider", "tool", "protocol", "checked_at", "diagnostics")}
    summary.update(ok=True, elapsed_seconds=round(time.monotonic() - started, 2),
                   sources=[{"site": row["site"], "text_chars": len(row["text"]),
                             "published": row["published"], "freshness": row["freshness"]}
                            for row in result["sources"]])
    print(json.dumps(summary, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    # The source tree is sufficient. No additional packages or credentials.
    import sys
    from pathlib import Path
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    raise SystemExit(main())
