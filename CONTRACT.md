# 모모의 네이티브 통신 규약

Pi의 Qt 패널은 **/run/deskpet-session/momo.sock**의 AF_UNIX 스트림을 사용한다. deskpet 계정이 실행하는 비서 서비스가 소켓을 만들고 디렉터리는 0750, 소켓은 0660으로 제한한다. 커널이 알려 주는 SO_PEERCRED의 UID를 검사해 같은 서비스 계정, 전용 표시 계정과 관리자만 받는다. 제어 명령은 접속마다 하나를 받아 답하고 닫는다. 별도의 이벤트 연결은 화면을 켜 놓은 동안 유지한다. Windows는 동일한 앱의 Direct 인스턴스를 호출한다.

한 줄에 UTF-8 JSON 객체 하나를 보내며 끝에 줄바꿈이 필요하다. 중복 필드, 비정상 숫자, 잘못된 문자열, 65,536바이트를 초과한 요청을 거부한다. 상태와 작업 응답은 최대 12MiB, 이벤트는 최대 3MiB다. 실제 권한은 비서 서비스가 검사한다. 화면이나 외부 응답에서 권한을 스스로 부여할 수 없다.

| op | 요청과 응답 |
| --- | --- |
| health | ok, version, instance, display, rotation. 전용 표시 계정이 준비 신호를 보낸 뒤 125초 이내 갱신하며 마지막 표시 연결을 잃으면 준비 상태를 해제한다. |
| state | simulator, setup, online, simulatedOffline, phase, voice, busy, cameraActive, wifi, ip, config, health, budget, items, alerts, pending, history, warning, notebookAvailable |
| events | refresh로 시작한다. 새 이벤트가 없을 때 ping을 보낸다. 연결을 복구하면 다시 상태를 읽는다. |
| ready | 첫 화면 표시 확인이다. Pi에서는 전용 표시 계정만 보낼 수 있다. |
| action | body에 action 이름과 입력 값을 넣는다. 응답은 ok와 필요한 필드만 담는다. 비동기 작업은 후속 이벤트나 state에서 완료 여부를 확인한다. |

예를 들어 {"op":"action","body":{"action":"planner","name":"desk_list","arguments":{}}}는 수첩을 읽는 요청이다. 실제 전원과 무선 연결은 별도 시스템 소켓이 담당한다.

pending이 있으면 승인 대상 작업을 아직 실행하지 않은 상태다. 유효한 id를 한 번만 사용한다. 요청 실패 시 공개용 안내를 보내며 자격증명과 원래 예외 내용은 보내지 않는다.


## 작업

| action | 주요 인자와 동작 |
| --- | --- |
| setup | 초기 설정 마침. 네트워크·키 생략 가능 |
| settings | values에 mic, camera, audio, volume(0–100), brightness(10–100), rotation(90·270), alerts, share, reduceMotion, reduceTransparency, provider 중 변경할 키만 전달 |
| key | provider=openai·tavily·exa, value. 기존 키 변경·삭제는 승인 필요 |
| wifi_scan · wifi | networks 배열 또는 ssid와 password. PC에서는 시뮬레이션 |
| test_api | OpenAI 모델 메타데이터 조회 |
| mcp_add · mcp_remove | name, url, tools 목록, 선택적 field. 삭제는 name만 필요 |
| discover · search | 허용한 도구 목록 조회 또는 query로 직접 검색. 검색어 전송 전 승인, 직접 검색은 AI 응답 생성 없음 |
| chat · clear | text로 비서 요청 또는 현재 대화·참조 삭제 제안 |
| voice_start · voice_stop · stop | 음성 세션 시작·종료 또는 현재 답변 중단. 대기 중인 동작도 취소 가능 |
| pcm · played | pcm은 Base64 PCM16LE 모노 24kHz. ms는 중단 시 실제 재생한 길이 |
| planner | name과 arguments를 수첩 모듈로 전달. desk_add, desk_edit, desk_action, desk_list, briefing, timer 지원 |
| confirm | id와 allow 불리언. 유효 시간 90초, 일회성 |
| ack | 미확인 알림 id를 전달. 원본 수첩 항목 번호와 구분 |
| photo · power | 별도 승인 후 한 장 미리 보기 또는 mode=reboot·poweroff |
| backup · restore | 설정 백업 반환 또는 backup을 승인 후 복원. Pi에서는 저장한 장치 사본 사용 가능 |
| touch · simulate_network | 센서 입력 시험. offline 불리언으로 네트워크를 모의하는 기능은 PC에만 제공 |

공급자는 auto, tavily, exa, firecrawl 또는 명시적으로 등록한 추가 이름이다. config.openai, config.tavily, config.exa는 등록 여부만 표시한다. 수첩은 id, rev, kind, title, at, starts_at, lead, repeat, done, notify_at을 포함한다. at은 YYYY-MM-DDTHH:MM 한국 시각 또는 날짜만 있는 종일 일정일 수 있다. 필드별 조건은 [수첩 문서](docs/PLANNER.md)를 따른다.

## 이벤트

- refresh 후 최신 상태를 읽고 편집 중인 입력은 유지한다. phase는 화면 상태를 전달한다.
- voice.active는 음성 세션, input_hold.active는 도구 처리 중 입력 보류를 가리킨다. 승인창이 열려 있는 동안에는 별도로 입력을 멈춘다.
- transcript.text는 음성 인식 결과, audio.pcm은 음성 출력이다. interrupt를 받으면 출력 큐를 비우고 played를 보낸다. done은 검증한 text와 sources를 함께 전달한다.
- alert.alert, confirm.pending, camera.active, photo.jpeg, touch와 error.message를 구분한다. 사진 미리 보기는 이력과 영구 저장소에 넣지 않는다.
