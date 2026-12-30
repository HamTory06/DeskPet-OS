# DeskPet OS 1.0 구조

모모는 Raspberry Pi OS Lite 64비트에 전용 부팅 대상과 Rust 비서·화면·제어 프로그램을 올린 배포판입니다. 사용자가 화면을 열거나 다른 AI 연결을 선택해도 수첩과 기기 제어는 로컬 서비스가 담당합니다.

## 부팅과 복구

~~~text
Pi 펌웨어 → kernel_2712.img → 원본 initramfs와 Plymouth → systemd
  deskpet.target
    ├─ deskpet-radio.service       내장 무선과 기존 프로필
    ├─ deskpet-recover.service     미완료 앱 전환 정리
    ├─ deskpet-control.socket      제한된 관리자 요청
    ├─ deskpet-openbot.socket      내장 에이전트 사용 시 두 서비스 기동
    ├─ deskpet.service             Rust 비서와 영구 저장소
    └─ deskpet-kiosk.service       전용 Wayland 세션과 Rust 패널
~~~

`/boot/firmware/cmdline.txt`의 부팅 대상이 `deskpet.target`입니다. 전용 앱의 실행 경로는 `/opt/deskpet/current` 심볼릭 링크로 정합니다. 비서 종료 시 기본 재시도 간격은 2초, 패널은 3초입니다. 실제 복구 시간에는 시작과 화면 연결 시간이 추가됩니다. 패널 준비는 프레임을 표시한 뒤 보고합니다. 버전 변경에 따른 비서 재시작은 화면 세션도 갱신합니다.

[업데이트](docs/OTA.md)는 고정된 로컬 배치 파일의 서명·경로·파일별 명세·버전·공간·이전 정상 앱을 확인합니다. 사용자 확인 시점에 검증한 명세 해시 또는 복귀 버전을 systemd 인스턴스에 전달합니다. 도구가 독점 잠금 안에서 다시 대조하고 전환 예정 기록을 쓴 뒤 링크를 바꿉니다. 새 인스턴스의 버전과 패널 준비를 확인한 뒤에만 전환을 확정합니다. 미완료 상태로 꺼지면 다음 부팅에서 이전 정상 앱을 복원합니다.

## 사용자 요청과 AI 도구

~~~text
터치·글 입력·음성 → 패널 → 비서
                           ├─ 명확한 기기 요청 → 기기 도구
                           ├─ 일정·수첩 요청 → SQLite
                           └─ 동의한 대화 → 선택한 AI → 작업 제안
                                                   ↓
등록된 도구와 현재 발화 대조 → 필요한 승인 → 실행 → 상태 재확인 → 화면 응답
~~~

| 구성 | 구현 | 처리 범위 |
|---|---|---|
| 화면 | [panel](rust/panel/src/lib.rs) | 얼굴·효과·창·자판·제어 센터, 입력과 렌더링 |
| 비서 | [runtime](rust/runtime/src/app.rs) | 상태와 작업 수명, 데이터 저장, 사용자 승인, 취소와 서비스 연결 |
| 기기 기능 | [system](rust/system/src/lib.rs)과 [실행부](rust/runtime/src/app/system.rs) | 명령 인식, 기능 목록과 인자 검증, 상태 읽기와 사용자 전용 설정 분리, 화면 이동과 업데이트 |
| 개인 비서 | [planner](rust/planner/src/lib.rs) | DPLN 수첩, 변경 번호, 예약, 반복·선알림, 장기 기억과 알림 확인 |
| AI | [agent](rust/agent/src/lib.rs) | Realtime, 다단계 도구 처리, 검색 근거, 전송 승인과 문맥 |
| 연결 | [providers](rust/providers/src/lib.rs) | 고정 API와 사용자 게이트웨이, 연결별 인증, 기기 로그인과 모델 선택 |
| 하드웨어 | [device](rust/device/src/lib.rs) | Linux·Windows 오디오, GPIO, 카메라, 전원·밝기와 네트워크 |
| 업데이트 | [update](rust/update/src/main.rs) | 서명·파일·버전 검사, 앱의 원자적 전환과 복구 기록 |

일반 대화의 최근 문맥은 메모리에 둡니다. 장기 기억은 사용자가 저장한 수첩 데이터입니다. 수첩에 기록하는 명령은 입력 검증과 대상을 먼저 확인합니다. 이미 확인한 항목이 다른 창에서 바뀌면 변경 번호가 맞지 않는 요청을 거부합니다. 체크포인트 중단 복구를 위해 SQLite WAL과 전체 동기화를 사용합니다.

기기용 `os_status`는 영역별 허용 필드만 반환하며 `os_control`은 한 번에 한 동작을 제안합니다. 현재 발화와 불일치하는 값, 웹 자료에서 넘어온 제어, 승인 위조, 권한 없는 임의 경로를 거절합니다. 설정과 인증은 사용자의 직접 입력으로만 처리합니다. 화면 전환은 요청별 번호와 실제로 표시한 화면 이름이 일치해야 성공합니다. 승인 시점의 작업이 달라졌거나 시간이 초과되면 다시 확인합니다.

## OpenBot과 기기 안의 모델

[공개 에이전트](openbot/engine/README.md)의 LangGraph 실행 그래프와 [개인 비서 역할](rust/agent/OPENBOT.md)을 모모에 맞췄습니다. 수첩, 상태 조회와 화면 명령은 기기가 먼저 해석합니다. 설정 요청은 기기에서 사용자 전용으로 안내합니다. 연결을 허용한 경우에만 해석하지 못한 대화를 선택한 모델로 보냅니다.

~~~text
momo --service    (deskpet)
    │  AG-UI, 사용자 요청별 threadId와 단계별 runId
    └─ /run/deskpet-openbot.sock
            └─ deskpet-openbot.service    (deskpet-openbot)
                │  원본 OpenBot runAgent → LangGraph → 선택한 모델
                └─ /run/deskpet-model/model.sock
                        └─ deskpet-model.service    (deskpet-model)
                            └─ CPU 전용 llama.cpp → Qwen3 0.6B Q8_0
~~~

[Rust 연결부](rust/providers/src/openbot.rs)는 인증 후 엔진의 기능과 실제 모델을 확인합니다. 사용자 요청 안에서 모델을 고정하고 이전 모델의 대화 문맥을 섞지 않습니다. [이벤트 처리](rust/providers/src/openbot/stream.rs)는 UTF-8 경계에서 잘린 스트림을 모아, 요청과 일치하는 완료 이벤트가 도착했을 때만 제안을 넘깁니다. 모델이 보낸 상태, 가공한 실행 영수증과 권한 부여 메시지는 받아들이지 않습니다. 단순한 기기 명령은 해당 함수의 실제 대상과 허용값으로 설명을 줄입니다. 도구 실행은 원래의 권한 검사를 거칩니다.

처음 **이 기기**를 누르고 연결을 요청하면 전용 토큰을 만듭니다. 시스템 계정과 사용자 전용 소켓을 구분하며 두 추론 서비스에서 허용한 소켓 유형은 AF_UNIX뿐입니다. 유휴 종료 후 다음 요청에서 다시 시작합니다. Windows와 별도 엔진 환경은 [OpenBot 사용법](docs/OPENBOT.md)에 따릅니다.

## 검색·음성 경로

일정과 주요 뉴스처럼 내부 데이터와 외부 검색이 함께 필요한 작업은 각각의 권한을 따릅니다. MCP 클라이언트는 도구 명세를 조회하고 검색 요청에 맞게 인자를 구성합니다. 서버 오류나 한도에 따라 허용된 검색 경로를 순서대로 시도합니다. 공개 자료의 URL·발행일·본문을 확인하고 근거가 부족하면 자료가 없는 상태로 표시합니다. 조건부 알림은 현재 확인한 자료에 한해 승인 후 저장합니다. 더 자세한 동작은 [검색](docs/MCP.md)과 [수첩](docs/PLANNER.md)에 있습니다.

음성 입출력은 전용 패널에서 처리합니다. 녹음 권한과 전송 동의, 현재 세션을 확인한 다음 PCM을 비서에 보냅니다. 승인창에서 입력을 보류하며 끼어들기 시 이전 응답의 미재생 구간을 정리합니다. 스피커의 출력 세기는 입 모양에도 반영합니다. [음성](docs/AUDIO.md)과 [권한과 저장](docs/SECURITY.md)을 참고하세요.

## 설치 및 시험의 분리

호스트 빌더는 고정한 공식 이미지를 일반 파일로 다루고 가상 ARM64 환경에서 설치합니다. 검증용 커널·화면·설정은 일회용 오버레이나 RAM 카드에만 둡니다. 전용 이미지에는 모의 사용자·기기 서명 키·QA 서비스가 남지 않습니다. 운영체제와 설치 파일의 해시, 지원 범위는 [시험 보고서](TEST_REPORT.md)에 기록했습니다.
