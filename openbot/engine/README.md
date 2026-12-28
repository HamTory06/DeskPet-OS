# 모모 전용 OpenBot 엔진

모모는 [CopilotKit OpenBot 3fb50d6](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a)의 TypeScript LangGraph와 공유 모듈을 사용한다. 이 폴더는 독립 실행용 워커와 재현 도구다. 포터블 파일로 처음 시작하려면 [시작 안내](START.md)를 참고한다.

## 실행 방식

| 구분 | PC 또는 Linux 독립 실행 | DeskPet OS 내장 실행 |
|---|---|---|
| 호출 | 사용자 실행 파일 또는 `node server.mjs` | 설정된 systemd 소켓에 Rust 클라이언트가 접속할 때 |
| 엔진 | 127.0.0.1 전용 HTTP, 기본 4215 | systemd가 넘긴 fd 3, `/run/deskpet-openbot.sock` |
| 모델 | 같은 컴퓨터의 LM Studio, llama.cpp, Ollama 중 서버 설정에 지정된 한 모델 | `/run/deskpet-model/model.sock`의 `qwen3-momo` |
| 인증 | 개인 토큰 파일, 또는 서비스 실행 환경 | systemd가 제공한 사용자 전용 `engine.token` 파일 |
| 종료 | 실행 창에서 Ctrl+C | 진행 중 요청이 없고 마지막 요청 후 180초가 지나면 종료 |

독립 실행용 묶음은 모델이나 systemd 설정을 설치하지 않는다. 내장 모드에서 소켓과 모델은 DeskPet OS 설치 프로그램이 관리한다. Windows에서 시작한 독립 엔진에 Pi가 원격으로 접속할 수 없다.

### 독립 워커 설정

대화형 실행기는 처음 선택한 로컬 서버와 모델만 개인 폴더의 `model.json`에 보관한다. 최초 연결 코드는 안전한 난수 32바이트로 만든다. Windows에서는 현재 계정의 `%LOCALAPPDATA%\DeskPet-OpenBot\engine.token`, Linux에서는 `$XDG_STATE_HOME/deskpet-openbot/engine.token` 또는 `~/.local/state/deskpet-openbot/engine.token`을 쓴다. 별도 코드 표시기는 대화형 터미널에서만 동작한다. 사용자가 Enter를 누르거나 30초가 지나면 대체 화면을 닫는다. 이 동작이 화면 녹화와 외부 캡처를 차단하지는 않는다.

직접 워커를 실행하는 경우 아래 환경을 사용할 수 있다. 명령행 인수나 URL로 토큰을 보내지 않는다.

| 환경 변수 | 의미 |
|---|---|
| `DESKPET_OPENBOT_MODEL` | 실제 서버의 모델 ID. 1~128자. 요청용 `auto`는 등록하지 않는다. |
| `DESKPET_OPENBOT_BASE_URL` | 기본 `http://127.0.0.1:1234/v1`. 루프백 주소와 1024~65535 포트만 허용하고 엔진 자신의 포트는 거절한다. |
| `DESKPET_OPENBOT_PORT` | 독립 워커가 사용할 루프백 포트. 1024~65535. |
| `DESKPET_OPENBOT_TOKEN_FILE` | 토큰 한 줄을 담은 절대 경로. Linux에서는 현재 UID 소유이고 다른 사용자에게 권한이 없어야 한다. |
| `DESKPET_OPENBOT_TOKEN` | 토큰 파일을 쓰지 않는 전용 실행 환경에서만 지정한다. 24~256자의 영문자, 숫자, `-._~`만 허용한다. |
| `DESKPET_OPENBOT_API_KEY_FILE` | 모델 서버의 인증 키가 필요한 경우 전용 파일을 지정한다. 환경에서 키를 직접 주는 `DESKPET_OPENBOT_API_KEY`와 동시에 지정할 수 없다. |
| `DESKPET_OPENBOT_ALLOW_EXTERNAL` | 독립 워커에만 적용한다. 값이 `1`이고 주소가 정확히 `https://api.openai.com/v1`이며 모델 서버 키가 따로 지정된 경우에만 외부 호출이 가능하다. 이 경우 대화와 도구 설명이 외부로 전송되고 과금될 수 있다. 대화형 실행기는 로컬 모델만 사용한다. |

### 내장 워커 설정

`DESKPET_OPENBOT_APPLIANCE=1`과 `DESKPET_OPENBOT_TOKEN_FILE=%d/engine.token`을 systemd 서비스에 지정한다. `%d`는 서비스 자격증명 디렉터리이며 `LoadCredential`로 파일을 제공한다. `LISTEN_PID`가 현재 프로세스와 같고 `LISTEN_FDS=1`이어야 한다. 커널의 `/proc/self/fd/3`과 `/proc/self/net/unix`에서 실제 파일 디스크립터가 예상한 Unix 스트림 리스너인지 대조한다. 잘못된 상태에서는 시작을 거절한다.

개인용 토큰은 현재 사용자 소유의 전용 파일이어야 한다. 내장 워커는 systemd가 서비스 계정의 읽기 ACL을 부여하고 소유권을 유지한 경우도 처리한다. 이 예외는 fd 3 리스너 검증 후 `CREDENTIALS_DIRECTORY=/run/credentials/deskpet-openbot.service`의 정확한 `engine.token`에만 적용한다. 경로의 각 디렉터리는 루트만 쓸 수 있어야 한다. 파일은 루트 사용자와 루트 그룹 소유, 권한 0440 또는 0400, 링크 수 1이어야 하고 실제 서비스 계정에서 열 수 있어야 한다. 심볼릭 링크와 루트 그룹을 통한 접근은 거절한다.

내장 모드에서 TCP 포트, 모델 주소, 별도 API 키와 외부 호출 설정을 거절한다. 인증된 기능 확인만으로 모델을 시작하지 않는다. 대화가 들어오면 고정 모델 소켓의 `GET /health`가 200을 반환하기까지 최대 85초 기다린 뒤 `POST /v1/chat/completions`를 한 번 보낸다. 전체 처리 제한은 210초다. 독립 실행은 90초다.

## AG-UI 계약

- 두 경로 모두 `x-openbot-agent-token` 헤더가 필요하다. 브라우저 출처, 인증 실패, 임의 경로와 교차 출처 호출을 거절한다. 엔진 자체의 공개 상태 확인, 모델 목록, 셸, 파일, 도구 실행 인터페이스는 없다.
- `GET /capabilities`는 원본 `custom["openbot.clientExecutedTools"].version=1` 등과 `momo.version=1`, 실제 `momo.model`을 돌려준다.
- `POST /`는 `application/json` 형식의 AG-UI RunAgentInput을 받는다. 요청 본문은 최대 512 KiB이고 동시에 하나만 처리한다. 요청마다 고유한 `runId`와 대화의 `threadId`, 빈 `state` 객체와 빈 `context` 배열, 메시지와 도구 목록을 전달한다. 요청의 URL, 제공자 경로, 환경 값은 허용하지 않는다. `forwardedProps`에는 `language`와 선택적 `openbotModel.model`만 허용한다. 언어는 `ko`, `en`, `ja`, `zh-CN`이다. 모델 선택은 `auto` 또는 지정된 모델 ID여야 한다.
- 시스템 지침은 첫 `standing-role:momo` 행에서만 받는다. 워커는 해당 언어의 모모 역할을 넣는다. 메시지는 텍스트와 표준 `assistant.toolCalls`, 뒤이어 오는 `tool.toolCallId` 영수증만 사용한다. 호출 이름과 ID, 영수증 짝을 확인한다.
- 도구는 `desk_list`, `desk_add`, `desk_edit`, `desk_action`, `briefing`, `timer`, `os_status`, `os_control`, `web_search`, `clock`, `search_tools` 중 클라이언트가 실제로 제공한 항목만 제안한다. API 요청 하나에서 모델 호출을 자동 재시도하지 않는다.
- 성공 응답은 SSE다. 원본 그래프의 완전한 종료를 확인한 뒤 공개 가능한 프레임을 전송한다. 토큰 단위 실시간 중계는 하지 않는다. 도구를 제안한 경우 이름과 인수를 확인하고 원본 `RUN_FINISHED.outcome.pendingToolCallIds`와 순서까지 일치해야 넘긴다. 제안과 함께 나온 미확인 성공 문구는 버린다. 실행과 승인은 Rust 클라이언트가 처리하며 다음 요청의 영수증으로 이어 간다. 잘린 스트림, 검증 실패, 모델 오류는 `RUN_ERROR` 한 건으로 끝낸다.
- 워커는 세션 이력이나 모델 활동 장부를 저장하지 않는다. 모델 응답의 부가 정보와 추론 이벤트를 응답에 싣지 않는다. 민감한 입력의 전송 여부와 실행 권한 판단, 자료 검증은 Rust 서비스의 책임이다.

## 원본과 재현

[고정 목록](upstream.lock.json)은 원본의 MIT 라이선스, npm 잠금 파일, 실제 사용한 TypeScript와 공유 모듈 59개의 SHA-256을 기록한다. 원본 저장소가 있으면 아래 명령에 `--source /path/to/checked/OpenBot`을 추가해도 같은 검사를 거친다. 원본을 수정하지 않는다. 원본 메인 서버의 네트워크 리스너, Docker, OpenBot Intelligence, 계정과 브라우저는 필요하지 않다.

개발용으로 Node 24 이상, npm, 패키지 묶음 생성용 Python 3.11 이상을 사용한다. 출력은 이 소스와 겹치지 않는 새 폴더에 둔다.

~~~bash
node tools/build.mjs --out /work/full --compact-out /work/compact --cache /work/cache
node --no-warnings tests/upstream.mjs /work/full
node --no-warnings tests/loopback.mjs /work/compact 14215
node --no-warnings tests/settings.mjs /work/compact
~~~

`npm ci --omit=dev --ignore-scripts --no-bin-links`로 고정 의존성을 설치한다. npm이 Node와 다른 경로에 있으면 `--npm-cli /path/to/npm-cli.js`를 지정한다. 같은 플랫폼의 준비된 캐시가 있으면 `--offline`으로 완전히 오프라인에서 다시 빌드할 수 있다. `--compact-out`은 실행 시 필요한 모든 외부 패키지를 esbuild 0.28.2로 묶는다. 원본의 `runAgent`, LangGraph의 StateGraph와 공유 모듈이 포함되는지 검사하며 Node 내장 모듈 외 외부 참조는 거절한다. 컴파일 시 TS 해석용 후크와 사용하지 않는 제공자 SDK 생성자를 비활성화한다. [라이선스 정보](NOTICE.md)와 배포 폴더의 `ENGINE.json`, `THIRD-PARTY-NOTICES.txt`를 참고한다.

Linux에서 내장 모드를 검사하려면 격리된 사용자·마운트·네트워크 네임스페이스를 만들 수 있는 일반 계정이 필요하다.

~~~bash
sh tests/appliance.sh /path/to/node /work/compact --idle
~~~

검사마다 빈 임시 `/run`에서 새 Unix 소켓을 만들고 테스트 응답을 사용한다. 기존 소켓, 실제 모델, 사용자 자격증명, 외부 모델 서버를 사용하지 않는다. `--idle`은 실제 180초 유휴 종료를 확인한다. 독립 워커 검사는 테스트 전용 루프백 포트가 이미 사용 중이면 중단한다.

### systemd ACL 추가 검사

기본 소켓 검사는 일반 계정으로 실행한다. 별도 권한 검사가 필요할 때만 격리된 Linux 시험 환경에서 아래 명령을 루트로 실행한다. 마지막 두 인수는 시험 계정의 기존 비권한 UID와 GID다. 계정을 생성하거나 호스트의 권한을 바꾸지 않는다.

~~~bash
sh tests/credential-acl.sh /path/to/node /work/compact 1000 1000
~~~

이 검사는 매번 새 마운트 및 네트워크 네임스페이스를 만든다. 마운트 전파가 private인 것을 확인한 뒤 전용 tmpfs로 `/run`을 가리고 열린 디렉터리의 마운트 ID를 대조한다. 합성 토큰과 Unix 리스너를 준비한 뒤 모든 추가 그룹과 권한을 내려 일반 계정에서만 워커를 실행한다. 단일 링크인 54바이트의 root:root 0440 파일에 서비스 사용자 읽기 ACL만 부여한 경우 인증된 기능 조회가 성공해야 한다. 디렉터리·경로 불일치, 일반 워커에서의 재사용, 잘못된 파일 권한·그룹, 읽기 권한 누락, 링크 파일은 거절해야 한다.

### 포터블 묶음 생성

Windows x64와 Linux ARM64 포터블 파일을 만들려면 [Node.js v24.24.0 LTS](https://nodejs.org/en/blog/release/v24.24.0)의 공식 `node-v24.24.0-win-x64.zip`, `node-v24.24.0-linux-arm64.tar.xz`를 한 폴더에 준비한다. 빌더는 [공식 SHA-256 목록](https://nodejs.org/dist/v24.24.0/SHASUMS256.txt)에 대응하는 해시, 실행 파일과 라이선스 원본을 검증한다.

~~~bash
python3 tools/package.py --runtime /work/compact --archives /work/node-archives --out /work/release
~~~

검사 범위는 나누어 판단해야 한다. 로컬 테스트 응답은 실제 OpenBot 그래프와 통신 규약을 확인한다. 언어 모델의 판단 품질, 실물 기기 성능, 외부 계정 연결은 각각 별도 검증이 필요하다.
