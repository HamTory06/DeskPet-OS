# deskpet-agent

DeskPet의 네이티브 Rust 에이전트다. 모모와 나눈 대화, 수첩 도구 제안, 사용자 승인, 공개 자료 검색과 검증된 응답을 연결한다. 기기별 화면, 키 관리, 로컬 저장소와 실제 오디오 입출력은 호출하는 서비스가 관리한다.

## 제공자와 언어

| 호출 방식 | 입력과 연결 | 처리 경로 |
|---|---|---|
| `Agent::run` + `Job::Text` | OpenAI Realtime 텍스트 | 전송을 허용한 대화와 수첩·검색 도구 |
| `Agent::run` + `Job::Voice` | OpenAI Realtime 음성 | 서버 발화 감지, 전사, 연속 대화, 끼어들기와 잘라내기 |
| `Agent::run_chat` | Claude, Gemini, Gateway, LM Studio, Ollama, OpenBot | 호출자가 제공한 `ChatEndpoint`를 통한 텍스트 대화 |
| `Agent::run` + `Job::Search` | 공개 MCP 직접 검색 | 동의한 검색어와 딸린 공개 정보만 검색 서비스에 전송. 대화 모델은 호출하지 않는다. |
| `Agent::discover` | MCP 도구 목록 | 접속과 도구 명세만 확인한다. 본문 검색은 수행하지 않는다. |
| `Agent::check_api` | OpenAI 전용 키 | 해당 모델의 메타데이터를 조회한다. 음성 대화 성공 여부는 별도 시험이 필요하다. |

`config.language`로 한국어 `ko`, 영어 `en`, 일본어 `ja`, 중국어 간체 `zh-CN`를 지정한다. 응답 지침, 도구 설명, 승인창 제목과 전송 대상을 현재 언어에 맞춘다. Realtime 전사 요청에는 각각 `ko`, `en`, `ja`, `zh`를 사용한다. 달력과 검색 날짜의 기준은 한국 표준시다. 제공자·모델·주소·언어 또는 연결 방식이 달라지면 이전 대화 문맥을 넘기지 않는다. 일부 오류와 외부 서비스에서 반환한 본문은 원래 언어로 표시될 수 있다.

## 서비스 연결

모든 대화 연결에는 [OpenBot에서 가져온 모모의 개인 비서 역할과 작업 원칙](OPENBOT.md)을 적용한다. 실제로 선택한 모델 계열에 따라 지침을 조정한다. OpenBot 서버에 접속할 때는 제공자 `openbot`과 모델 `auto` 또는 해당 서버의 모델 ID를 사용한다. OpenBot 서버를 사용하지 않아도 기기 안의 역할 지침은 적용된다.

`Agent::open(home: &Path) -> Result<Agent, String>`으로 프로필마다 인스턴스를 하나씩 만든다. 초기화 과정에서 파일을 열거나 서버에 연결하지 않는다. Send + Sync를 구현하며 한 번에 하나의 대화 또는 검색 작업을 처리한다. 사용자가 계정을 바꾸거나 전송 동의를 취소하면 호출자가 `clear()`로 현재 문맥을 지운다. 승인된 대화의 최근 다섯 쌍만 프로세스 메모리에 둔다.

```rust,ignore
use deskpet_agent::{Agent, Host, Input, Job, validate_text, validate_external, validate_servers};

let agent = Agent::open(&home)?;
validate_servers(&config["servers"])?;
validate_text(&question, &keys)?;
let (tx, rx) = std::sync::mpsc::sync_channel::<Input>(22);
agent.run(&host, &config, &keys, Job::Text(question), rx)?;
```

- `run(&self, host: &dyn Host, config: &Value, keys: &Value, job: Job, input: Receiver<Input>) -> Result<(), String>`을 화면과 분리한 작업 스레드에서 호출한다. 성공 시 이벤트로 결과를 전달하며, 실패 시 반환한 Err 문구를 호스트가 한 번만 표시한다.
- `run_chat(&self, host: &dyn Host, config: &Value, keys: &Value, prompt: &str, endpoint: &dyn ChatEndpoint) -> Result<(), String>`은 같은 도구 검증과 확인 절차를 거친다. `ChatEndpoint::complete(&self, messages: &[Value], tools: &[Value]) -> Result<Value, String>`는 Chat Completions 형식의 메시지·함수 배열을 받아 role이 assistant인 한 개의 표준화된 메시지를 반환한다. 함수 호출에는 id, type=function, function.name과 JSON 문자열 function.arguments가 필요하다. 키·OAuth 연결과 제공자별 형식 변환은 서비스의 `deskpet-providers` 어댑터가 처리한다.
- `config.ai.provider`는 openai, claude, gemini, gateway, lmstudio, ollama, openbot 중 하나다. `config.ai.model`과 `config.ai.base_url`은 전송 대상 분리에 사용한다. 모든 대화는 로컬 제공자까지 `config.share=true`가 필요하다. OpenAI Realtime은 `config.openai=true`와 전용 키가 필요하다. 음성 입력에는 `config.mic` 동의도 필요하며 `config.audio`로 음성 출력을 선택한다.
- `config.provider`는 MCP 검색 제공자, `config.servers`는 추가 서버 배열이다. 키는 별도 객체의 openai, ai, tavily, exa 필드에만 전달한다. ai 필드는 현재 제공자의 비밀 값이 질의나 결과로 새는 것을 막기 위한 검사에 사용한다. 이 모듈은 사용자 홈이나 환경 변수에서 키를 찾지 않는다.

### 승인과 장치 경계

`validate_text(q, keys)`는 로컬 수첩 작업을 해석하기 전에 호출한다. `validate_external(q)`는 지원하지 않는 예약·연락을 거절하고 개인정보 포함 가능성을 돌려준다. true일 때 대화 전송 전에 에이전트가 직접 승인받는다. `validate_servers(servers)`는 새 서버를 저장하기 전에 호출한다.

`Host::tools()`는 수첩 함수 명세를 제공한다. `bind(name, args)`는 변경할 항목의 버전과 변경 전 요약을 확정한다. `execute(name, args)`가 읽기와 승인된 쓰기를 수행한다. `approve(title, detail, kind)`는 현재 내역 한 건의 선택만 기다리며 취소·만료·창 종료 시 false를 반환한다. kind는 search, share, write, delete 중 하나다. `cancelled()`는 전체 작업 중단을 알린다.

음성 입력은 `Input::Pcm(Vec<u8>)`으로 보낸다. PCM16LE 모노 24 kHz이며 권장 단위는 160 ms, 7,680바이트다. `Input::Interrupt`는 답변을 끊고, `Input::Played(u32)`는 재생한 밀리초를 보고한다. `Input::Stop`으로 세션을 끝낸다. 이미 전송한 대화나 검색 요청은 자동 재전송하지 않는다.

| emit 이벤트 | 호스트 동작 |
|---|---|
| user | text에 음성 질문이나 직접 검색어를 담는다. 일반 텍스트 입력은 서비스가 먼저 기록한다. |
| transcript | text에 음성 전사 결과를 담는다. |
| phase | listening, thinking, searching, speaking을 표시한다. 작업 종료 시 호스트가 대기 상태로 되돌린다. |
| input_hold | active가 true이면 마이크를 닫고 전송을 멈춘다. false가 되고 모든 동의창이 닫혀야 다시 연다. |
| audio | pcm의 Base64 데이터를 PCM16LE 모노 24 kHz로 재생한다. |
| interrupt | 재생 큐를 비우고 Played로 재생 길이를 보고한다. |
| refresh | 로컬 수첩 등 현재 상태를 다시 조회한다. |
| done | text와 검증한 sources를 표시한다. 한 음성 세션에서 여러 번 받을 수 있다. |

## 검색과 작업 검증

- 자동 검색은 Tavily, Exa, Firecrawl 중 허용한 도구를 사용한다. 추가 등록한 서버에는 사용자가 직접 선택한 경우에만 질의를 보낸다. 단일 제공자를 선택하면 다른 제공자로 질의를 넘기지 않는다.
- HTTPS의 공개 주소와 TLS 호스트 이름을 검증한다. DNS에 사설 주소가 섞이거나 다른 주소로 리디렉션되면 중단한다. 도구 목록과 입력 명세를 먼저 확인하고, Tavily의 두 가지 명칭 및 Exa의 objective 요구를 처리한다. 원격 서버가 보낸 임의의 명령과 매개변수 기본값은 사용하지 않는다.
- 검색 본문과 URL을 함께 검증하고 발행일과 조회 시각을 분리한다. 날짜가 불확실하면 unknown으로 남긴다. 독립된 출처 수와 자료 날짜는 판단 보조 정보다. 출처의 모든 주장이 사실임을 보증하지 않는다.
- 변경·삭제 전 조회한 버전과 현재 버전을 비교한다. 검색과 쓰기를 한 번에 제안하거나, 없는 작업 결과·출처를 모델이 꾸며 내거나, 같은 변경을 반복하면 중단한다. 수첩에서 읽은 처리 결과가 생성 답변보다 우선한다. 비 예보 알림은 확인한 날짜·지역·근거와 요청 시각을 대조한다. 추후 자동으로 예보를 다시 조회하지 않는다.
- 개인정보·명령 삽입 검사에는 패턴 기반 보호를 포함한다. 모든 표현을 식별할 수 있는 보안 경계로 간주하지 말고, 동의창에서 수신자와 내용을 확인한다.

## 재현 명령

`rust/agent`에서 실행한다. 오프라인 명령에는 잠금 파일에 맞는 Cargo 캐시와 형제 폴더 `rust/planner`가 필요하다. 마지막 명령은 Linux ARM64용 표준 라이브러리와 크로스 링커가 준비된 환경에서 컴파일만 한다.

```sh
cargo fmt --package deskpet-agent --check
cargo clippy --package deskpet-agent --locked --offline --all-targets --no-deps -- -D warnings
cargo test --package deskpet-agent --locked --offline
cargo test --package deskpet-agent --locked --offline --release
cargo test --package deskpet-agent --locked --offline --target aarch64-unknown-linux-gnu --release --no-run
```

기본 시험은 외부 서비스를 사용하지 않는다. 공개 문서 실연결을 다시 측정하려는 경우에만 아래 명령을 실행한다. Cargo의 offline 옵션은 패키지 다운로드에 적용된다. 명시적으로 선택한 이 시험은 공개 문서 MCP에 고정 질의 한 건을 보낸다.

```sh
cargo test --locked --offline --test public_mcp fixed_public_documentation_query -- --ignored --nocapture
```

## 1.0.2의 에이전트 검증 이력

Windows와 ARM64에서 에이전트 단위 시험 90개씩을 통과했습니다. 설치된 내장 모델, OpenBot 실행 그래프, 기기 명령과 권한을 [별도로 검사](../../TEST_REPORT.md)했습니다. 공개 검색은 [고정 질의 재현 도구](../../tests/public_search/README.md)로 시험했습니다.

## 이전 1.0.1 개발 중의 측정 기록 · 2026-12-28

| 구분 | 확인한 범위 |
|---|---|
| 오프라인 소프트웨어 | Windows x64에서 Rust 에이전트 시험 67건 통과. 실제 임시 SQLite 수첩과 모의 AI·MCP로 한국어 요청 4개, 중복 차단, 권한 거절, 날짜와 버전 충돌, 취소 후 추가 요청 방지를 검사했다. |
| WebSocket | 루프백에 띄운 시험 피어와 실제 WebSocket 프레임을 주고받았다. 두 발화, 응답 취소, 82 ms 지점 잘라내기, 마이크 입력 보류와 재개를 확인했다. 음성 패킷과 서버 발화 이벤트는 시험 데이터다. |
| 외부 MCP | 계정 키 없이 [공개 개발자 문서 MCP](https://developers.openai.com/mcp)에 고정 질의 1건을 전송했다. HTTPS 출처와 본문 700자 1건을 624 ms에 받았다. 발행일은 미상이며 대화 모델은 호출하지 않았다. [측정 결과](qa/public-mcp.json)를 참고한다. |
| 로컬 CPU 추론 | Windows CPU 2스레드의 [llama.cpp b13743](https://github.com/ggml-org/llama.cpp/releases/tag/b13743) 및 [Qwen3-0.6B Q8_0](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/23749fefcc72300e3a2ad315e1317431b06b590a)으로 호스트의 LM Studio 호환 연결을 시험했다. 개인 데이터 없이 합성 질문 9건에 모두 응답했다. 단어 대화 4건 중 요청한 단어만 답한 경우는 3건이며 한국어·영어 후속 질문 2건은 모두 문맥을 유지했다. 산술 5건은 요구한 단일 숫자 형식과 정답을 함께 만족한 경우가 없었고, 마지막 숫자만 별도로 비교하면 3건이 맞았다. 모델의 정확도와 지시 준수에는 한계가 있다. 사용한 서버는 호스트 로컬에만 바인딩하고 시험 직후 종료했다. 모델과 실행 파일은 이 크레이트에 포함하지 않는다. |
| 미확인 | 실제 OpenAI Realtime 음성 생성, 외부 AI 계정과 OAuth 로그인, 실제 Claude·Gemini·LM Studio·Ollama 제품, 실물 마이크·스피커와 Pi 5 성능. 가상 ALSA 커널 검사는 실물 음향 시험과 구분한다. |

## 기기 도구 경로

디스플레이와 비서가 [공통 도구 정의](../system/README.md)를 사용한다. 기기 명령으로 확실하게 인식된 글 입력은 서비스가 먼저 처리한다. 모델 경로에 도달한 명확한 요청은 해당 함수만 허용하고, 모델이 제안한 대상·인자가 로컬 해석과 일치하는지 다시 검사한다. 정상 도구 결과가 없는 텍스트나 명령 JSON을 작업 완료로 표시하지 않는다. 검색 결과 또는 수첩을 읽은 차례에는 이어서 기기 제어를 승인할 수 없다. 기기 설정과 모델 전환은 [실행부](../runtime/src/app/system.rs)에서 직접 확인받는다.

한국어·영어·일본어·중국어 간체의 내장 OS 명령 264개를 모의 모델 응답과 대조했다. 1.0.1에서 별도로 CPU에서 실제 소형 모델에 다섯 가지 지시를 전달한 [제한된 도구 실험](../../evidence/rust-llm-os.json)은 3건의 정확한 제안만 기기 역할의 시험 코드에 전달했다. 모델 응답은 로컬 명령 해석기나 기기 소프트웨어의 실행 증명으로 대체하지 않는다.
