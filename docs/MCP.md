# 모모의 MCP 검색

모모는 사용자가 승인한 공개 검색어를 MCP 서버의 읽기 도구에 전달한다. 주제별 날씨·뉴스·주가 API를 따로 선택하는 분기문은 없다. 앱은 승인 전에 검색어와 수신 가능한 공급자를 보여 줘야 한다. 더 좁은 전달 범위를 원할 때는 단일 공급자를 지정한다.

## 기본 전송 순서

1. `Search().discover()`는 각 서버의 `tools/list`를 읽는다. 선언된 인자 중 클라이언트가 지원하는 부분과 허용된 도구만 반환한다. 검색 전에도 스키마를 다시 조회한다. 서버가 쓴 설명, 지시, 예시와 기본값을 AI에 넘기지 않는다.
2. 앱의 `auto`는 Tavily → Exa → Firecrawl 순서다. 전송 전에 세 곳을 모두 표시한다. Python 라이브러리의 `Search()`만 단독 생성하는 경우 이전 호환을 위해 두 곳을 사용한다. 앱은 `APP_PROVIDERS`로 세 곳을 명시한다. `tool`을 지정하면 해당 도구를 먼저 조회한다. 사용자가 한 공급자를 직접 지정하면 그곳에서 끝낸다. 허용하지 않은 서버나 도구는 통신 전에 차단한다.
3. Tavily는 `tavily_search`와 `tavily-search` 중 실제 공개한 표기를 쓴다. Exa의 `web_search_exa`가 `objective`를 선언하면 검증된 검색어에 출처 선택 기준을 덧붙인다. 해당 필드가 없는 스키마에는 보내지 않는다. 지원하지 않는 필수 인자, 참조·임의 정규식 등 해석하지 못하는 입력 제약은 실행 전 거절한다.
4. 응답은 구조화 JSON, 텍스트 속 JSON, 문서 검색의 `hits`·`contentUrl`, 리소스, 제목·주소·본문이 있는 일반 텍스트 및 Markdown을 처리한다. 한 출처의 제목만으로 본문을 채우지 않는다. 같은 문서 내 앵커 중복을 제거하고 출처 4건, 본문 각 700자로 제한한다.
5. 네트워크·한도·입력 규격·안전성·근거 부족으로 실패하면 허용 범위 안의 다음 공급자를 시도한다. 동일한 `tools/call`을 자동 재전송하지 않는다. 최종 실패는 `SearchError`다. 실패만 받은 경우 모델에 임의로 답을 만들도록 요청하지 않는다. `.diagnostics`에 공급자별 실패 사유가 남는다.

## 추가 서버 등록

기본 제공사 외의 추가 서버는 운영자가 검토한 HTTPS 검색 서버를 최대 5곳까지 허용한다. 등록 목록과 전송 허용 목록을 분리한다. `enabled`에서 제외한 서버에는 도구 목록 요청도 보내지 않는다. 아래 예시는 로컬 Python 호출이며 화면 설정의 저장 경로를 직접 수정할 필요가 없다.

```python
from deskpet.mcp_search import Search, SearchError

servers = [{
    "name": "docs",
    "url": "https://developers.openai.com/mcp",
    "tools": ["search_openai_docs"],
}]
client = Search(servers=servers, enabled=["docs"])
allowed = client.discover()
try:
    result = client.search("Realtime server VAD silence_duration_ms", provider="docs")
except SearchError as exc:
    print(exc.code, str(exc))
else:
    print(result["checked_at"], [item["site"] for item in result["sources"]])
```

- 서버 이름은 소문자 영문으로 시작하는 1~32자 영문 소문자·숫자·`_`·`-` 형식이다. `auto`, `openai`, `tavily`, `exa`, `firecrawl`은 예약어다. `tools`에는 서버가 제공하는 정확한 이름을 최대 8개 넣는다. 표준 검색어 필드가 아니면 `field`에 이름을 명시한다. 예를 들어 `"field": "term"`을 지정할 수 있다.
- 추가 서버는 `readOnlyHint=true` 선언이 필요하다. 파괴적 동작 표시, 명백한 변경·결제·전송 도구, 잘못된 입력 제약은 거부한다. 원격 선언만으로 안전성을 입증할 수 없어 운영자가 서버의 실제 동작도 확인해야 한다.
- 추가 서버에는 일반 공개 HTTPS의 443 포트만 허용한다. 계정이 필요한 사설망, 리디렉션, 임의 포트, URL의 인증값·쿼리·조각 식별자, 프록시, OAuth·대화형 인증, 표준입출력 서버는 지원하지 않는다. 별도 자격 증명이 없는 공개 서버만 등록한다.
- Tavily·Exa 전용 키는 제공한 경우 해당 서버의 HTTPS 헤더로만 보낸다. 키를 URL에 넣지 않는다. Firecrawl은 [공개 MCP 경로](https://docs.firecrawl.dev/mcp-server/oauth)에서 읽기 전용 `firecrawl_search`만 허용하고 키를 보내지 않는다. 검색 회사의 요금·쿼터는 OpenAI 월 예산과 별도다. 키 없는 접근도 서비스별 한도에 따라 제한될 수 있다.

## 출처 확인과 오작동 방지

- `checked_at`은 한국 시각 기준 조회 시점이다. `published`는 자료에 명시된 게시일을 한국 날짜로 정리한다. 날짜 정보가 없으면 빈 값이다. `freshness`는 `today`, `recent`(1~7일 전), `older`(8일 이상 전), `future`(미래 표기), `unknown` 중 하나다. 예보의 대상 날짜와 게시일은 따로 대조한다.
- `site`·`domain_type`·`https`는 호스트와 전송 형식에 관한 신호다. `different_hosts`·`distinct_excerpts`·`dated_sources`·`https_sources`로 같은 내용의 재인용이나 날짜가 없는 결과를 확인할 수 있다. 복수 호스트, HTTPS, 공공·교육 도메인만으로 본문이 사실이라고 단정하지 않는다. 날짜·대상·단위·공식 원문을 대조하고 상충하면 불일치를 알려야 한다. 검색 모듈 자체는 결과 링크를 추가로 열거나 원문 내용을 독립 검증하지 않는다.
- URL·출처·설명은 외부에서 온 비신뢰 데이터다. 숨은 문자, 접근 키 형태, 명시적인 지시 무시·정보 유출 유도 표현, 로컬 주소, 실행 가능한 URL, 인증값이 든 링크를 걸러 낸다. 필터에는 오탐과 누락 가능성이 있다. 모델이 검색 근거를 지시로 취급하거나 후속 작업 권한으로 사용할 수 없도록 실행 계층의 확인 절차도 유지해야 한다.
- `MCP 2026-07-28`의 전송 헤더와 요청별 메타데이터를 먼저 사용한다. 기존 서버가 최신 방식에 호환되지 않는 HTTP 응답을 보내면 검색어를 보내기 전 `initialize`, `notifications/initialized`로 2025년 버전을 협상한다. 응답의 요청 ID, 페이지 커서, 세션 ID를 검사하고 서버가 먼저 요청한 작업은 수행하지 않는다.
- DNS 질의 결과에 사설·루프백·예약 주소가 포함되면 차단한다. 확인한 주소에 직접 연결하고 TLS는 원래 호스트 이름으로 검증한다. 응답 하나에 512 KiB, 도구 목록 6페이지, 서버당 기본 12초, 전체 최대 24초로 제한한다. DNS 지연 등으로 운영체제 내부 처리가 늦어지더라도 호출자 대기를 제한한다. 검색용 작업 스레드는 최대 6개다.
- 한도 초과 시 같은 `Search` 인스턴스에서 지정된 재시도 지연 또는 기본 60초를 적용한다. 앱 재시작까지 보존되는 공급자 계정 한도 추적 기능은 없다.

## 확인 결과

Windows에서 2026-12-28 KST에 키·비밀번호 없이 공개 문서나 공개 제품 사양만 질의했다. 원본 응답과 사용자 식별자는 저장하지 않았다.

| 시각 | 경로 | 관측 |
|---|---|---|
| 11:33~11:36 | Tavily 도구 발견 | `2026-07-28` 요청에서 `tavily_search`, 필수 `query` 확인 |
| 11:33~11:36 | Exa 도구 발견 | `400 / -32000` 이후 `2025-11-25` 세션에서 `web_search_exa`, 필수 `query`·`objective` 확인 |
| 11:38:58 이후 | Raspberry Pi 5 사양 검색 | Tavily는 `isError=false` 안의 `ip_rate_limit_exceeded`와 60초 대기 안내, Exa는 무료 MCP 한도 응답. 두 곳 모두 유효한 검색 결과 획득 실패 |
| 11:40:36 | 명시적으로 추가 허용한 세 번째 공급자까지 전환 | Tavily와 Exa 한도 초과 이후 [OpenAI 문서의 VAD 항목](https://developers.openai.com/api/docs/guides/realtime-vad#server-vad)에서 URL과 700자 발췌문 1건, `silence_duration_ms` 포함 확인. 총 3.09초 |
| 11:48:25 | Microsoft Learn 문서 MCP | WSL 목록 명령 질의에서 URL·본문 4건, 각 700자, 4.62초 |
| 11:48:26 | OpenAI 개발 문서 MCP | Realtime VAD 질의에서 URL·본문 1건, 700자, 0.61초 |
| 12:43~12:45 | 기본 두 공급자와 추가 범용 검색 교차 검증 | Tavily와 Exa에서 다시 한도가 확인됐다. Firecrawl 공개 MCP 도구 호출은 2.80초에 URL·본문 4건을 반환했고 [공식 Pi 5 제품 설명 PDF](https://pip.raspberrypi.com/documents/RP-008348-DS-raspberry-pi-5-product-brief.pdf) 발췌에서 BCM2712를 확인했다. 게시일은 미확인이다. |
| 12:46:30 | 실제 앱에서 성남 다음 날 예보 검색 | 사용자 확인 절차를 거쳐 Tavily와 Exa의 한도 오류 후 Firecrawl로 전환했다. 5.57초에 기상청 관련 4건의 URL과 본문을 받았다. 제목·발췌에 성남이 없고 발표일도 없어 실제 예보 판정은 보류했다. OpenAI 생성 토큰 0, 수첩 등록 0이다. |

문서 전용 MCP 두 곳은 검증 중에만 추가 허용했다. 두 곳에서 얻은 문서에는 게시일이 없어 `unknown`으로 처리했다. 이 검사는 OpenAI Realtime 세션이나 유료 API 응답을 검증하지 않는다.

```sh
python -B -m unittest discover -s tests -p "test_mcp*.py"
python -B tests/test_mcp_live.py --public learn
python -B tests/test_mcp_live.py --public docs
```

첫 명령은 인터넷 연결 없이 테스트한다. 아래 두 명령은 실제 외부 요청을 보낸다. `--public tavily` 또는 `--public exa`는 선택한 한 곳에 공개 자료를 질의한다. `--public auto`는 앱과 같은 세 공급자를 순서대로 사용한다. `--public firecrawl`은 공개 검색만 단독 확인한다. `--public fallback`은 Tavily, Exa, OpenAI 공개 개발 문서 순으로 같은 VAD 질의를 시도한다. 공급자 응답이나 한도에 따라 결과가 달라진다.

## 공식 자료

전송 규격은 [MCP Streamable HTTP](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http) 및 [버전 호환성](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning)을 사용했다. 제공사별 접속 방식은 [Tavily MCP](https://docs.tavily.com/documentation/mcp)와 [Exa MCP](https://exa.ai/docs/get-started/exa-mcp)에서 확인했다. 별도 등록에 사용한 문서 서버의 공개 기준은 [Microsoft Learn](https://learn.microsoft.com/en-us/training/support/mcp) 및 [OpenAI Docs MCP](https://developers.openai.com/learn/docs-mcp)를 참고한다.
