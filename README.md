# DeskPet OS 1.0

**모모 전용 Raspberry Pi OS 64비트 배포판** · 모모 1.0.5 · Rust 네이티브 앱 · 내장 OpenBot · DSI 및 HDMI

[한국어로 시작](docs/FIRST_RUN.md) · [English](docs/QUICK_START.md#english) · [日本語](docs/QUICK_START.md#日本語) · [简体中文](docs/QUICK_START.md#简体中文)

[설치 이미지와 Windows 실행 파일](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0.5) · [화면 사용법](docs/UI.md) · [내장 OpenBot](docs/OPENBOT.md) · [AI 연결](docs/CONNECTIONS.md) · [시험 결과](TEST_REPORT.md)

![DeskPet OS 첫 설정 화면](evidence/1.0.5/screens/800x480-welcome.png)

전원을 켜면 모모가 전체 화면으로 시작합니다. 한글 화면 자판으로 일정을 입력하거나, 모모의 얼굴을 눌러 대화와 수첩, 설정을 열 수 있습니다. 일정과 타이머는 계정 없이 사용할 수 있습니다.

## 1.0.5에서 바뀐 점

**조회와 일상 기능은 모모에게 맡기고 설정은 직접 관리합니다.** “현재 음량 알려줘”라고 하면 기기에 저장된 값을 알려 줍니다. “음량 30%로 설정해줘”와 “설정 열어줘”를 보내면 사용자 전용 안내가 나옵니다. 승인 절차로 이 제한을 풀 수 없습니다. 입력한 말, 음성과 사용 중인 AI 모델에 동일한 제한을 적용합니다.

| 50%로 둔 음량을 조회한 화면 | 모모가 열어 준 새 메모 창 |
|---|---|
| ![직접 조절한 음량이 그대로 유지됨](evidence/1.0.5/agent/work/06-volume-read.png) | ![화면 자판으로 요청해 새 메모 편집기를 연 결과](evidence/1.0.5/agent/work/10-new-note.png) |

수첩의 날짜·제목·번호로 항목을 찾고, 반복·선알림이나 완료 상태를 바꿀 수 있습니다. 미확인 알림의 **모모에게 요청**을 누르면 알림을 그대로 둔 채 대화할 수 있습니다. 처리 요청을 취소하면 미확인 상태가 유지됩니다. 여러 알림을 처리할 때 승인 전 목록이 바뀌면 기존 요청은 중단합니다. [실행 범위와 예시](docs/AGENT.md)를 확인하세요.

모니터를 바꿨다면 **설정 → 화면과 소리 → 비율**을 직접 여세요. 가로·세로 최대 5120픽셀, 전체 8,847,360픽셀 범위에서 장치가 제공하는 모드를 사용합니다. [32:9](evidence/1.0.5/vm/5120x1440-08d-aspect.png)와 [9:32](evidence/1.0.5/vm/1440x5120-08d-aspect.png)는 가상 기기로 시험하는 모드입니다.

## 내장 AI와 대화하기

Wi-Fi를 설정하지 않아도 기기에서 글을 주고받을 수 있습니다. 내장 모델 선택을 저장하고 대화를 허용하면 모모가 평소 표정을 짓습니다. 원격 서버에 연결할 때는 그 연결의 주소와 전송 권한을 확인하세요.

![내장 AI를 허용한 뒤의 오프라인 홈](evidence/1.0.5/local-ui/800x480-local-home.png)

## 기기에서 바로 시작하기

**계정 없이 대화하려면** 첫 설정에서 **내장 AI**를 누르고 적용한 뒤 **내장 AI와 대화**를 켜세요. 이미 설정을 마쳤다면 **설정 → AI 연결 → OpenBot → 이 기기**에서 선택할 수 있습니다. 내장 모델은 CPU에서 구동하는 Qwen3 0.6B입니다. 처음 답할 때는 모델을 불러오는 시간이 필요합니다. 연결을 바꾸면 마이크와 대화 전송이 꺼지므로 다시 확인하세요.

**다른 모니터를 쓰려면** **설정 → 화면과 소리**를 여세요. 맨 위에는 실제 크기와 화면 비율이 표시됩니다. **비율**을 누르면 해당 화면에서 사용할 수 있는 비율과 추천 해상도가 함께 보입니다. 넓은 화면에서는 창을 좌우로 넓히고 세로 화면에서는 설정과 수첩 메뉴를 아래로 옮깁니다. PC에서는 창을 드래그해 조정하거나 F11로 전체 화면을 사용할 수 있습니다.

| 내장 모델 선택 | 지원 해상도와 비율 |
|---|---|
| ![모모와 기기에서 대화](evidence/1.0.5/screens/800x480-ai-local-ready.png) | ![비율별 추천 해상도](evidence/1.0.5/screens/800x480-aspect.png) |

설치 이미지로 부팅한 ARM64 가상 기기에서 [4:3 비율 선택](evidence/1.0.5/vm/1024x768-08d-aspect.png), [16:9 첫 설정](evidence/1.0.5/vm/1280x720-01-welcome.png), [세로 모니터](evidence/1.0.5/vm/720x1280-01-welcome.png), [울트라와이드](evidence/1.0.5/vm/2560x1080-01-welcome.png) 화면을 확인할 수 있습니다.

## 시작 방법

첫 설치에는 **[설치 이미지 1.44 GB](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz)**와 [SHA-256 검증 파일](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz.sha256)만 있으면 됩니다. 이미지에 모모와 내장 모델이 들어 있습니다. [microSD 기록 순서](#microsd에-기록하기)를 확인하고 저장 장치를 선택하세요.

| 하고 싶은 일 | 받을 파일 |
|---|---|
| microSD에 DeskPet OS 설치 | [DeskPet-OS-1.0-arm64.img.xz](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz), [검증 파일](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-arm64.img.xz.sha256) |
| PC에서 빠르게 체험 | [DeskPet-Simulator.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-Simulator.zip) |
| Windows에서 OpenBot과 내 로컬 모델 연결 | [DeskPet-OpenBot-1.0-win-x64.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OpenBot-1.0-win-x64.zip) 및 로컬 모델 서버 |
| Windows에서 ARM64 이미지 자체 부팅 | 위 이미지와 `.sha256`, [DeskPet-VM-Windows.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-VM-Windows.zip) |
| 기존 Pi OS Lite에 전용 세션 추가 | [DeskPet-OS-1.0-install.tar.gz](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-install.tar.gz) 및 필요 시 [ARM64 AI 팩 두 개](install/README.md) |
| 소스 확인 및 수정 | [DeskPet-OS-1.0-source.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-source.zip) |
| 이미지 재빌드 | [DeskPet-OS-1.0-builder.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-builder.zip) 또는 캐시 포함 [DeskPet-OS-1.0-builder-offline.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-builder-offline.zip) |

같은 제품명을 사용하는 이전 릴리스와 파일을 섞지 마세요. 이번 Rust 릴리스 태그는 **v1.0.5**입니다. [배포 파일](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0.5)은 로그인 없이 받을 수 있는 공개 릴리스로 제공합니다.

### Windows에서 먼저 써 보기

`DeskPet-Simulator.zip`을 풀고 `DeskPet-Simulator.exe`를 여세요. PC가 실제로 꺼지거나 Wi-Fi 설정이 바뀌지는 않습니다. 저장한 메모와 수첩은 PC 사용자 프로필에 남습니다. 자세한 내용은 [Windows 시뮬레이터](docs/SIMULATOR.md)와 [가상 부팅](docs/VM.md)을 참고하세요.

### microSD에 기록하기

1. [R3.3 배선과 조립 주의 사항](docs/HARDWARE.md)을 먼저 확인하세요. 대상은 Raspberry Pi 5, 4GB, Active Cooler, 32GB 이상 A2 microSD, 공식 27W USB-C 전원과 Waveshare 21687입니다. 화면은 CAM/DISP1, Camera Module 3 Standard는 CAM/DISP0, 터치 센서는 BCM17입니다.
2. 압축 이미지와 검증 파일을 같은 폴더에 둡니다. `Get-FileHash -Algorithm SHA256 .\DeskPet-OS-1.0-arm64.img.xz` 결과를 `.sha256`의 첫 값과 비교합니다. Linux에서는 `sha256sum -c DeskPet-OS-1.0-arm64.img.xz.sha256`을 쓸 수 있습니다.
3. [Raspberry Pi Imager](https://www.raspberrypi.com/software/)에서 Pi 5와 **사용자 지정 이미지**를 고르고 `.img.xz`를 선택하세요. **선택한 카드의 기존 데이터가 지워집니다.** 백업과 대상 카드의 용량·이름을 확인한 뒤 기록하고 검증합니다.
4. 카드를 장착하고 전원을 연결한 뒤 초기 파일시스템 확장과 첫 부팅을 기다립니다. 첫 화면에서 언어를 고르고 **설정 시작** 또는 **오프라인으로 시작**을 선택하세요. 한국어와 서울 시간대가 기본값입니다.

### Imager에서 공개 목록 사용하기

파일을 먼저 받지 않고 [Raspberry Pi Imager의 사용자 지정 저장소 옵션](https://github.com/raspberrypi/rpi-imager#custom-repository)으로 시작할 수 있습니다. 실행 파일을 찾을 수 있는 환경에서 다음과 같이 엽니다.

~~~sh
rpi-imager --repo https://raw.githubusercontent.com/HamTory06/DeskPet-OS/v1.0.5/docs/imager.json
~~~

**Raspberry Pi 5 → DeskPet OS 1.0**을 선택하고 설명에 **Momo 1.0.5**가 표시되는지 확인하세요. [공개 목록](docs/imager.json)은 해당 버전의 압축 이미지, 크기와 검증값을 지정합니다. 이 목록은 DeskPet 프로젝트가 관리합니다. 선택 화면의 추천 표시는 단일 제품 목록에서 Imager가 표시하는 순서입니다. 메뉴가 열리지 않으면 위의 이미지 직접 선택 방법을 사용하세요.

### 이미 파일을 받은 경우

[Imager 2.1.0의 전용 목록](evidence/1.0.5/boot/imager-2.1.png)과 초기 설정을 사용하려면 이미지, `DeskPet-OS-1.0.rpi-imager-manifest`, `New-LocalManifest.ps1`을 같은 위치에 두세요. Windows에서 `.\New-LocalManifest.ps1`을 실행하면 검증 후 현재 폴더용 `DeskPet-OS-1.0-local.rpi-imager-manifest`를 만듭니다. Imager에서 이 로컬 저장소를 사용하세요. 이미지만 직접 골라도 첫 설정을 진행할 수 있습니다. 기본 이미지에는 고정 암호나 SSH 원격 로그인 경로가 없습니다.

기존 Raspberry Pi OS Lite에 앱과 부팅 경로를 추가하려면 [기존 OS 설치 및 복원](install/README.md)을 먼저 읽으세요. 새 이미지를 기록한 경우 이 단계를 건너뜁니다.

**이미 DeskPet을 사용하고 있다면** 현재 수첩이 든 카드를 보존하세요. 다른 microSD에 새 이미지를 기록하면 기존 카드로 돌아갈 수 있습니다. 앱만 갱신하려면 관리자가 준비한 [서명된 업데이트](docs/OTA.md)가 필요합니다. 1.0.4에서 1.0.5로 전환하고 복귀하는 과정은 [격리된 가상 기기](tests/update_qa/README.md)에서 시험했습니다. 배포용 설치 패키지를 기존 DeskPet 위에 덮어쓰지 마세요.

## 모모에게 부탁하기

![제어 센터](evidence/1.0.5/vm/800x480-04a-control.png)

**제어 센터 → 모모가 할 수 있는 일**에서 명령을 찾으세요. **오늘 · 할 일 · 기기 상태 · 메모 · 알림**을 누르면 대화창에 초안이 생깁니다. 내용을 확인하고 보내세요. 화면을 열 때는 실제로 표시한 뒤, 수첩을 수정할 때는 저장을 확인한 뒤 결과를 알려 드립니다.

| 이렇게 말하거나 입력하세요 | 동작 |
|---|---|
| 기기 상태 알려줘 | 현재 온도·메모리·저장 공간과 팬 정보를 확인합니다. 읽을 수 없는 값은 비워 둡니다. |
| 오늘 수첩 열어줘 | 오늘 할 일과 일정을 표시합니다. |
| 수첩에서 우유 찾아줘 | 해당 제목을 포함하는 항목을 찾습니다. |
| 수첩 창 크게 해줘 | 수첩을 넓혀서 보여 줍니다. |
| 메모 작성 창 열어줘 | 새 메모를 쓸 수 있는 편집기를 엽니다. |
| 현재 화면 비율 알려줘 | 현재 표시 중인 해상도와 비율을 읽습니다. |
| 지금 알림 확인 처리해줘 | 미확인 알림이 하나라면 확인을 요청합니다. |
| 현재 음량 알려줘 | 현재 값과 소리 상태를 읽습니다. 변경은 직접 하세요. |
| 내일 오후 3시에 거래처 미팅 등록해줘 | 수첩에 일정을 저장합니다. |
| 그거 30분 전에 알려줘 | 앞서 등록한 일정을 찾아 14시 30분 알림을 설정합니다. |
| 오늘 일정이랑 주요 뉴스 브리핑해줘 | 수첩 공유와 공개 검색을 각각 확인한 뒤 출처와 일정을 묶습니다. |

[모모가 할 수 있는 일](docs/AGENT.md)은 상태 조회 15개, 일상 동작 35개, 화면 바로가기 22개, 수첩 도구 6개와 검색 도구 2개를 포함합니다. [총 116개 항목](docs/COMMANDS.md) 중 나머지 36개는 사용자가 직접 처리합니다. 기기와 연결에 따라 쓸 수 있는 기능은 달라집니다. 키·암호·인증은 기기 화면에서만 입력합니다.

## AI와 오프라인 기능

- **기본 기능**으로 일정·할 일·메모·기억·타이머·알람·반복·선알림을 기기에 저장합니다. [수첩 사용법](docs/PLANNER.md)에서 로컬 명령과 복합 요청의 차이를 확인하세요.
- **설정 → AI 연결**에서 OpenAI Realtime, Claude, Gemini, Gateway, LM Studio, Ollama, OpenBot을 선택합니다. 기기 코드 방식 OAuth는 이를 제공하는 호환 서버가 필요합니다. [계정·모델 설정](docs/CONNECTIONS.md)을 참고하세요.
- **음성 대화**는 OpenAI Realtime 연결, 전송 동의와 마이크 권한이 필요합니다. 다른 연결은 글로 대화하고 모델이 지원하는 도구를 사용할 수 있습니다. 상시 호출어 감지는 기본 제공하지 않습니다. [오디오](docs/AUDIO.md)와 [호출어 검토](docs/WAKE_WORD.md)에 근거가 있습니다.
- **공개 검색**은 [MCP 연결](docs/MCP.md)을 사용합니다. 알림에 필요한 근거가 부족한 경우 조건을 사실로 단정하지 않습니다. 실제 외부 연결에는 제공자의 요금과 정책이 적용됩니다.

## 검증 범위와 개발

PC 실행 파일과 ARM64 가상 부팅으로 시험했습니다. 실제 Pi 보드·SD 카드·패널, 실물 마이크·카메라·발열과 개인 유료 계정은 별도 실기 확인이 필요합니다. R3.3의 화면 두께, 전면 유리 가림과 커넥터 간섭도 조립 전에 확인하세요.

[시스템 구조](ARCHITECTURE.md) · [실행 구성](NATIVE.md) · [빌더](builder/README.md) · [권한과 보관](docs/SECURITY.md) · [업데이트와 복귀](docs/OTA.md) · [개발 기록](PROGRESS.md) · [고지](NOTICE.md)

배포 파일 전체를 받은 경우 `SHA256SUMS`와 `Verify-Release.ps1`을 같은 폴더에 놓고 `.\Verify-Release.ps1`로 확인할 수 있습니다. 로컬 전체 배포 폴더는 `.\Verify-Release.ps1 -All`로 압축을 푼 모든 파일과 캐시까지 추가 검사합니다.

이전 배포판의 [1.0.4 검증 기록](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/TEST_REPORT.md), [1.0.3의 20시간 시험](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.3/TEST_REPORT.md)과 [1.0.2의 장시간 시험](docs/ENDURANCE.md)도 보관합니다.

## 공개 배포 자료

[소스와 라이선스 안내](docs/SOURCES.md) · [버전별 원본 목록](evidence/distribution/source-map.json) · [패키지별 고지 색인](evidence/distribution/notice-map.json)

같은 릴리스의 [DeskPet-OS-1.0-notices.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-notices.zip)과 [DeskPet-OS-1.0-sources-debian.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-sources-debian.zip), [DeskPet-OS-1.0-sources-pi-ubuntu.zip](https://github.com/HamTory06/DeskPet-OS/releases/download/v1.0.5/DeskPet-OS-1.0-sources-pi-ubuntu.zip)에 저작권 고지, 사용 조건, 대응 소스와 저장소 검증 자료를 제공합니다. 고유 소스·버전 조합 690개 중 689개를 서명된 목록에서 찾았습니다. `rpi-connect-lite 2.16.0`의 소스는 해당 색인에 없어서 설치된 라이선스·저작권 고지를 포함했습니다.

Raspberry Pi OS 기반의 사용자 제작 배포판입니다. Raspberry Pi Ltd나 AI 서비스 공급자가 제작하거나 인증한 제품으로 표시하지 않습니다. 각 구성 요소의 사용 조건은 [고지](NOTICE.md)를 확인하세요.
