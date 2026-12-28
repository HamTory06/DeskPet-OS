# 모모의 OpenBot 이식 범위

[CopilotKit/OpenBot 원본](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a)의 개인 비서 지침과 모델 선택·응답 분리 로직을 Rust로 옮겼다. 원본의 저작권은 Copyright (c) 2026 CopilotKit이다. [MIT 라이선스 전문](OPENBOT-LICENSE.txt)을 함께 배포한다.

## 요청을 처리하는 방식

| 원본의 근거 | 모모에서의 동작 |
|---|---|
| [개인 비서 정의](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/examples/personal/agents.yaml) | 한 사람의 일정, 수첩, 알림, 공개 정보와 기기 조작에 집중한다. 결과부터 말하고 확인할 수 없는 부분은 구분한다. 실제 제공하지 않는 메일 발송, 결제와 계정 대행은 역할에 넣지 않았다. |
| [질문과 답변](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/bot-prompt/replies.ts), [작업 범위](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/bot-prompt/how-to-work.ts) | “수첩에 메모를 추가할 수 있어?”처럼 기능을 묻는 표현을 인식하면 지원하는 기능 이름은 알려 주되 그 차례에는 호출 가능한 도구를 비운다. “오늘 뉴스 알려 줄 수 있어?”처럼 실제 자료를 요청하면 통상적인 승인과 출처 확인을 거친다. |
| [확인 기준](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/bot-prompt/asking.ts), [근거](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/bot-prompt/grounding.ts) | 결과를 바꾸는 정보가 부족할 때만 짧게 묻는다. 기기가 확인한 수첩 변경 내역과 시스템의 처리 결과를 우선한다. 승인은 기기 화면에서 사용자가 직접 한다. 검색 결과나 대화 모델에는 승인 권한이 없다. |
| [모델 계열](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/model-call-policy.json), [모델별 작업 지침](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a/shared/harness-profile) | 라우터 이름이 붙은 모델도 식별한다. GPT 계열은 이미 확보한 근거를 재사용하고 Claude 계열은 결과나 진행을 가로막는 이유를 간결하게 설명한다. 나머지는 공통 역할을 사용한다. |

[역할과 질문 분류](src/openbot.rs)는 한국어·영어·일본어·간체 중국어를 지원한다. [텍스트 처리](src/chat.rs)와 [Realtime 연결](src/realtime.rs) 모두 모모의 역할을 전달한다. 기능 문의를 감지해 도구를 제한하는 로직은 일반 텍스트 연결에만 적용한다. 질문 형태가 모두 같은 의도는 아니므로 이 판정은 권한을 부여하는 근거로 사용하지 않는다.

## 대화 응답과 기록 보호

[원본 모델 표](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/reasoning-tags.json)와 [원본 분리기](https://github.com/CopilotKit/OpenBot/blob/3fb50d6596a6653005b478826d34a9babacee55a/shared/reasoning-tags.ts)를 기반으로 [응답 앞부분을 분리하는 코드](src/openbot/tags.rs)를 작성했다. 본문 전체가 들어오는 `ChatEndpoint` 경계에서 다음 규칙을 적용한다.

- Gemma 4는 `thought`, DeepSeek R1·QwQ·Qwen3·GLM 4.5~4.9·MiniMax M2는 `think` 블록을 처리한다. 모델 이름에서 마지막 슬래시 뒤를 확인한다. OpenBot의 `auto`는 내부 모델을 특정할 수 없어 두 종류를 함께 확인한다.
- 답변 맨 앞의 해당 블록을 건너뛴다. 연속 블록과 빈 블록도 처리한다. 닫히지 않은 블록, 잘못 닫힌 중첩 블록, 표시할 문장이 남지 않은 응답은 사용자에게 원문을 전달하지 않는다. 답변의 일부로 사용자가 읽어야 할 예문과 사용자 입력에 있는 문자 그대로의 태그는 유지한다.
- [원본의 Gemma 4 녹화 자료](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a/shared/fixtures/reasoning-tags) 중 도구 결과에 대한 한 응답에는 정상 본문 뒤에 닫기 태그가 한 번 더 붙어 있었다. 모모는 앞 블록을 제거한 경우에만 같은 종류의 불필요한 끝 태그를 한 번 제거한다. 인용 예시와 코드 블록은 보존한다.
- 모델의 일반 답변만 분리한다. 도구가 반환한 원문과 기기에서 확인한 결과는 기존 경로를 유지한다. 도구 요청에 딸린 모델 설명과 별도의 추론 필드는 다음 요청으로 되돌려 보내지 않는다. 비밀 값 점검은 분리 전에 수행한다.
- 기기 작업을 요청했는데 모델이 실제 도구를 호출하지 않고 JSON, 마크다운이나 \`<tool_call>\`을 평문으로 적었다면 실행 여부를 확인하지 못했다고 안내한다. 이 문장을 도구 호출로 변환하거나 재시도하지 않는다. 코드 예시를 요청한 경우 예문은 일반 텍스트로 유지한다.
- 검증된 최종 문장만 화면과 최근 대화에 남긴다. 텍스트 연결은 음성 패킷을 만들지 않는다. OpenAI Realtime은 기존 마이크 동의, PCM 재생·중단, 전사와 도구 승인 처리를 유지한다.
- 전송 동의는 로컬 서버에서도 필요하다. 제공자·주소·모델·언어·연결 종류가 바뀌면 이전 대화 문맥은 분리된다. OpenBot 인증 헤더 `x-openbot-agent-token`은 서비스가 관리하며 대화창에 직접 입력하지 않는다.

## 다시 확인하기

저장소 루트에서 다음 명령으로 [전용 시험](src/openbot/tests.rs)과 기존 회귀 시험을 실행한다. 임시 SQLite 수첩과 시험용 모델·검색 응답, 로컬 WebSocket을 사용한다. 실계정 키나 음성 장치를 요구하지 않는다.

~~~text
cargo test --manifest-path rust/agent/Cargo.toml --locked --lib openbot -- --test-threads=1
cargo test --manifest-path rust/agent/Cargo.toml --locked --lib -- --test-threads=1
~~~
