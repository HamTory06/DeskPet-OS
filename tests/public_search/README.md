# 공개 MCP 자동 전환을 직접 검사하기

이 시험은 실제 외부 검색 공급자를 이용합니다. 기본 Cargo 시험에서는 실행하지 않습니다. 지정된 검색어는 `Raspberry Pi 5 official product specifications processor Broadcom BCM2712` 한 가지입니다. 개인 수첩, 로그인, API 키, 대화 모델과 음성 장치를 사용하지 않습니다.

소스 루트에서 다음과 같이 실행합니다. 패키지가 이미 있으면 Cargo에 `--offline`을 추가할 수 있습니다. 이 옵션은 패키지를 내려받는 과정에만 적용됩니다.

~~~sh
cargo run --manifest-path tests/public_search/Cargo.toml --release --locked -- --public-query
~~~

- 인수를 생략하거나 다른 문자열을 추가하면 외부 호출 전에 종료합니다.
- 실제 모모의 Rust MCP 클라이언트로 도구 목록과 필수 입력을 읽습니다. 한 번의 검색 승인에 고정 검색어와 지정한 세 서버만 허용합니다.
- 공급자 요청이 실패하면 모모의 자동 전환 규칙에 따릅니다. 검색어는 첫 번째 서버 외에 후속 서버도 받을 수 있습니다.
- JSON 표준 출력에는 걸린 시간, 도구 이름, 문서 호스트, 출처 여부, 본문 길이, 발행일과 최신성 구분이 들어갑니다. 결과 본문과 개인 데이터는 기록하지 않습니다. 반환된 근거가 없으면 실패로 종료합니다.

이번 릴리스의 [첫 측정](../../evidence/public-search-1.0.2.json)과 [반복 측정](../../evidence/public-search-repeat.json)에서는 Tavily와 Exa가 각각 한도 초과를 응답한 뒤 Firecrawl에서 출처 4건을 받았습니다. 공개 서버의 정책과 검색 결과에 따라 다음 측정은 달라질 수 있습니다. 정해진 실패 순서와 도구명·스키마 변경에 대한 회귀 검사는 [에이전트 단위 시험](../../rust/agent/README.md)에서 외부 접속 없이 실행합니다.
