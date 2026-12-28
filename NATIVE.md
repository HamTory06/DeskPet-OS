# 전용 화면과 실행 파일

전원을 켜면 Pi 펌웨어와 Linux가 Raspberry Pi OS를 올리고 DeskPet 전용 부팅 대상으로 진입합니다. Plymouth가 모모 부팅 그림을 표시합니다. systemd와 labwc가 전체 화면 Wayland 세션을 만들고 Rust 화면을 자동 실행합니다.

![모모의 얼굴과 독](evidence/rust-dock.png)

## 프로그램 경계

| 실행 파일 | 역할 |
|---|---|
| `/opt/deskpet/current/momo --service` | 대화·도구 실행, 수첩·알림, 승인, 네트워크·개인정보 설정 |
| `momo --session` 및 `--present` | 전용 compositor와 출력 장치 확인, 회전과 터치 입력 설정 |
| `momo --panel` | Wayland 화면, 자판·설정·수첩·독, 오디오 입력과 출력 |
| `deskpet-control` | systemd가 허용된 제어 요청마다 실행하는 보조 프로그램 |
| `deskpet-admin` | 기기 진단과 기존 OS 부팅 구성 보존·복구 |
| `deskpet-update` | 서명 검증, 앱 교체, 비정상 종료 복구 |
| `DeskPet-Simulator.exe` | 동일한 비서·화면을 한 Windows 프로세스에서 실행 |
| `/opt/deskpet-openbot/node` | OpenBot의 LangGraph를 불러와 기기 안의 모델에 요청을 전달 |
| `/opt/deskpet-model/llama-server` | CPU 전용 Qwen3 추론, 전용 Unix 소켓에서 요청 수신 |

모모는 Rust의 winit으로 입력과 창을 처리하고 tiny-skia, ab_glyph, softbuffer로 현재 출력의 픽셀 크기에 맞춰 그립니다. 800×480은 기본 레이아웃의 기준이며 글꼴과 벡터는 출력 배율에 맞춰 다시 그립니다. 설정과 앱, 달력, 자판은 화면 비율에 따라 영역을 확장합니다. 화면은 모델의 HTML이나 JavaScript를 실행하지 않습니다. Pi 패널은 Unix 도메인 소켓을 통해 별도 비서 프로세스에 연결하고 PC는 프로세스 내 채널을 사용합니다. 터치 좌표와 운영체제의 마이크 모듈을 제외하면 같은 UI 동작을 공유합니다.

## 언어 구성

DeskPet 비서 서비스·사용자 화면·수첩·MCP·AI 연결·기기 제어·업데이트와 PC 시뮬레이터는 Rust로 구현했습니다. 내장 AI를 사용하면 별도 계정에서 OpenBot의 TypeScript 에이전트를 묶은 Node.js 프로그램과 C++로 빌드한 llama.cpp가 실행됩니다. 화면은 Rust가 직접 그립니다. Raspberry Pi OS의 Linux 커널·펌웨어, systemd, Wayland, NetworkManager와 ALSA는 원래 시스템 구성 요소를 사용합니다. 기반 OS에는 cloud-init과 함께 쓰이는 시스템 Python 등 배포판 패키지가 있습니다.

이미지 조립·압축·시험·배포는 호스트의 Python 및 셸로 진행합니다. Windows에서 ARM64 이미지를 여는 선택형 VM 도구는 C# 시작 프로그램과 WSL용 호스트 도구를 사용합니다. 배포용 모모 실행에는 Python, PySide6, 웹 브라우저나 가상 머신이 필요하지 않습니다. [분리된 시뮬레이터](docs/SIMULATOR.md)와 [이미지 가상 부팅](docs/VM.md)의 차이를 확인하세요.

## 성능 비교 범위

[렌더링 시험](tests/performance/README.md)은 기존 배포판의 얼굴과 새 Rust 얼굴을 동일한 크기의 메모리 버퍼에 그립니다. 실제 LCD 프레임률·터치 지연·부팅·인터넷과 모델 추론 시간을 포함하지 않습니다. 수치와 조건은 [시험 보고서](TEST_REPORT.md)에 있습니다.
