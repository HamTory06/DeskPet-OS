# DeskPet OS 1.0 검증 보고서

**2026년 12월 28일 · 한국 시각 기준 · Raspberry Pi 5용 ARM64 1.0**

부팅 이미지 검증과 가상 ARM64 기동을 통과했다. Raspberry Pi 5용 커널도 별도로 실행했다. 실제 Pi 5와 R3.3 조립체에서의 부팅과 전기·기구·열 검증은 남아 있다. 실물 microSD 기록과 유료 OpenAI 추론은 수행하지 않았다. 검사 대상은 Qt 네이티브 버전이다.

## 배포 이미지와 원본

| 항목 | 실제 값 |
| --- | --- |
| 설치 파일 | DeskPet-OS-1.0-arm64.img.xz · 817,402,444바이트 |
| XZ SHA-256 | 1e8f3a5a9b84cf59776d37297914b0cc081eaace0e75ec6c9c415cfb9f4be6e7 |
| 해제 후 | 4,831,838,208바이트 · 4.5GiB |
| 원시 SHA-256 | 161317ac11996cb063b8f759bf8fc456aa524c075da6c4798c402f3599ef3e30 |
| 기준 이미지 | [공식 Raspberry Pi OS Lite 64비트](https://www.raspberrypi.com/software/operating-systems/) · 2026-12-24 · Debian 13 Trixie · pi-gen stage2 |
| 기준 XZ SHA-256 | 32c714792587ada27dc9fb56fce9fe6f5232705d2321635ee6866078427e8e34 |
| MBR | 0x22d631a0, 섹터 512바이트. 1번 FAT32 시작 16,384, 길이 1,048,576. 2번 ext4 시작 1,064,960, 길이 8,372,224 |

서명된 패키지 색인으로 고정한 ARM64 추가 패키지 129개와 VM용 입력 2개, Ubuntu 빌드 도구 27개, 원본 이미지 1개의 길이와 해시를 확인했다. 호스트 프로그램을 교체하지 않고 WSL 2 Ubuntu 24.04의 전용 작업 공간에서 QEMU로 실행했다. 1차 시험 뒤 세션이 중단됐을 때 메모리 임시 공간이 사라졌으나 보관한 원본과 캐시로 다시 만들었다.

## 파일 및 부팅 검사

| 대상 | 판정과 근거 |
| --- | --- |
| 파일시스템 | 통과. fsck.fat -n에서 파일 442개, e2fsck -fn 5단계에서 파일 77,787개를 확인했다. XZ를 다시 해제한 전체 스트림 해시가 원시 이미지와 일치한다. [기록](evidence/image-build.log) |
| 이미지 읽기 전용 감사 | 통과. [검사 결과](evidence/disk-audit.json)에 AArch64 실행 형식, kernel_2712.img, initramfs_2712, 파티션 ID, 자동 시작, 한국어, Asia/Seoul, 대조한 소스·설정 54개의 해시를 기록했다. 앱·설정 파일은 root 소유이고 그룹·기타 사용자가 쓸 수 없다. |
| 네이티브 구성 | [설치 패키지 764개](evidence/arm64-packages.json)에서 Chromium, Firefox, WebKit, Qt WebEngine 및 일반 데스크톱 로그인 관리자가 발견되지 않았다. 설치된 앱의 HTML·JS·CSS 파일 0개. 실행 중 Qt6Widgets와 Qt6Gui를 확인했다. 화면은 TCP를 열지 않고 권한 0660인 Unix 소켓을 사용한다. |
| 계정과 초기 상태 | root·pi·deskpet·deskpet-display 잠김. 초기 수첩, API 키, Wi-Fi 접속 프로필, 시험 서명키, SSH 호스트 키와 VM 시험 서비스가 없다. 별도의 D-Bus 기기 ID가 남지 않는다. 같은 디스크로 다시 부팅하면 식별자가 유지되고 별도 최초 기동에서는 달라졌다. |
| 기존 OS 설치와 복원 | 통과. 의존성을 미리 넣은 Lite 스냅샷에서 --skip-apt로 설치한 뒤 복구했다. user-data, network-config, config.txt, cmdline.txt, initramfs_2712, locale.conf, initramfs-tools/modules, plymouthd.conf의 8개 해시와 원래 부팅 대상이 일치했다. 임의의 사용자 OS에서 온라인 APT 설치까지 실행한 시험은 아니다. |
| 보드 데이터 | [장치 트리 3종](evidence/device-tree.json)에서 DSI1의 Waveshare 4인치·GT911과 CSI0의 IMX708·포커스 노드를 확인했다. 카메라 감지 이후를 가정해 해당 오버레이를 합쳤다. bcm2712-d-rpi-5-b.dtb에서 플랫폼 일치 경고가 1종 있었다. [검사 범위](docs/HARDWARE.md) |
| Imager | [2.0.12와 2.1.0 매니페스트 검증](evidence/imager-validation.json) 통과. [실제 Imager 2.1.0의 OS 선택 화면](evidence/imager-selection.png)에서 제품명·Pi 5·한국어·로컬 항목을 확인했다. 저장장치는 선택하지 않았다. NoCloud 시험에서는 잠긴 가상 사용자 UID 1000, 호스트명, 무선 프로필, cloud-init 오류 0건을 확인했다. 실사용 암호나 공유기는 사용하지 않았다. |

## ARM64 실행

### 실제 Pi용 커널

이미지에서 꺼낸 **6.18.65+rpt-rpi-2712**와 원본 initramfs를 QEMU virt의 Cortex-A76에서 실행했다. 게스트의 메모리 카드 사본, 가상 화면과 판정 코드를 위한 별도 초기 실행 파일을 붙였다. 그 뒤 원래 /init, 첫 부팅 파티션 확장과 systemd를 실행했다. 이 시험은 Pi 펌웨어의 디스크 탐색과 실제 하드웨어 초기화를 재현하지 않는다.

- 16,384바이트 페이지와 배포용 커널 해시 일치를 확인했다. 6GiB 가상 카드에서 루트 파티션이 8,372,224섹터에서 11,517,952섹터로 늘었다. 실제 루트 파일시스템 크기는 5,735,972,864바이트였다.
- 전용 타깃과 비서, Qt 패널이 기동했다. 800×480 화면을 읽고 메모 저장과 재조회를 확인했다. 실패한 systemd 단위는 0개였다.
- 가상 하드웨어에 watchdog이 없다는 경고와 종료 시 시험용 loop 장치 정리 경고가 있었다. 가상 머신은 종료됐으며 호스트 원본 해시는 동일하다. [커널 시험 결과](evidence/pi-kernel.json) · [화면](evidence/pi-kernel.png) · [경고](evidence/pi-kernel-notes.log)

### 서비스와 전원

임시 Debian 6.12.122 ARM64 가상 커널을 사용하는 [systemd 시험](evidence/arm64-checks.json)에서는 Pi용 루트 파일시스템과 전용 소프트웨어를 그대로 실행했다. 별도 오버레이에서만 가상 드라이버와 시험 서비스를 추가하고 EEPROM·스왑 등 해당 장치가 없는 작업을 제외했다.

- 로컬 DB에 항목과 알림을 만든 후 비서 프로세스를 강제 종료했다. systemd 재시작 뒤 6.29초와 6.30초에 데이터를 다시 확인했고 Qt 패널도 새 프로세스에 연결됐다. 이는 가상 환경의 두 관측값이다.
- [첫 설정](evidence/arm-initial.png)과 [다시 부팅한 화면](evidence/arm-after-reboot.png)에서 각각 90°와 270°의 800×480 표시를 확인했다. 저장한 메모, 미확인 알림, 음량과 회전 설정이 유지됐다. 재시작 거절과 실제 게스트 종료를 확인했다.
- 임시 Ed25519 키로 1.0.1 패키지를 만들고 서명 검증, 적용, 1.0 복귀와 변조 거부를 실행했다. 운영 공개키·자동 업데이트 서버는 들어 있지 않다.
- 가상 태블릿으로 [실제 독](evidence/vm/04-face.png), [수첩](evidence/vm/05-book.png), [한글 자판](evidence/vm/06-keyboard.png)을 조작해 ‘모모’를 저장했다. 가상 화면에서 재시작을 승인했고 [재부팅 후 다시 읽은 메모](evidence/vm/13-restored.png)와 서비스의 내용이 일치했다. 가상 태블릿 입력 29회, Esc 3회, 재시작 1회, 정상 종료 1회다. [전체 시험](evidence/vm/viewer.json) · [실행기 검사](evidence/vm-host.json)
- 최종 XZ를 대상으로 **Windows용 VM 실행기 검증을 반복**했다. [EXE](evidence/xz-boot/launcher-exe.json)와 [CMD](evidence/xz-boot/launcher-cmd.json)의 준비 검사가 각각 종료 코드 0을 반환했다. [배포된 이미지의 가상 부팅](evidence/xz-boot/xz-guest-verification.json)은 압축 해제부터 종료까지 258.19초, 최초 Qt 화면 확인까지는 가상 머신 시작 후 88.32초였다. [한글 메모 복원](evidence/xz-boot/13-restored.png)과 [17장 검증](evidence/xz-boot/viewer.json) 후 원본 및 실행기 파일 55개가 유지되고 시험 임시 공간이 반환됐다. SDL dummy에서 측정했으므로 실제 사용자 모니터의 WSLg 창 표시는 확인하지 않았다.
- 시험 도중 종료 요청이 중복되거나 밝은 알림을 예전 민트색 기준으로 판정하는 문제가 있었다. 검사기가 게스트 전원 동작과 경합하지 않도록 고쳤고 첫 화면과 알림 화면 각각의 배경·글자·실행 버튼을 구분해 같은 디스크에서 재시험했다.

### 주변장치 대역

| 구분 | 실행과 결과 | 남은 경계 |
| --- | --- | --- |
| [무선망](evidence/arm64-radio.json) | mac80211_hwsim 가상 장치 2개. 표시 계정 → 비서 → 제한된 기기 소켓 → 실제 NetworkManager 1.52.1 → DHCP를 사용했다. 가상 AP에 6.63초 만에 연결, AP 중단 17.32초 뒤 상태 해제, 재가동 14.97초 뒤 자동 복구. 별도 두 번째 부팅에서 같은 0600 프로필 1건과 DHCP 주소를 확인했다. | 외부 NIC 0개. Pi 무선 칩, 실물 공유기와 인터넷 회선은 이 시험에 포함되지 않았다. |
| [터치](evidence/touch/touch-summary.json) | 480×800 가상 스캔아웃에 실제 labwc·libinput·Qt를 사용했다. 4가지 조건을 2회씩 부팅해 40점을 대조했고 추가로 설치본을 9번 터치해 첫 설정부터 5점 검사까지 실행했다. 90° 최대 오차 1px, 270° 정수 좌표 최대 2.236px. | **270° 중앙 1점은 자체 목표 2px를 두 번 모두 초과**했다. 오차는 세분화한 가상 센서에서 0px였다. 보정을 빼면 외곽 4점이 빗나갔다. 실제 GT911의 리비전과 오차는 미측정이다. |
| [오디오](evidence/arm-unittest.log) | ARM64의 실제 arecord·aplay에 전용 ALSA file/null 입력을 연결했다. 7,680바이트 8묶음 일치, 승인 중 입력 0, 재생 중단과 입력 재연결, 320ms 출력 15,360바이트 확인. [x64 반복 10회](evidence/alsa-x64.jsonl)도 통과했다. | 실물 reSpeaker Lite, 팬 소음, 지연·에코·음량과 외부 AI 합성 품질은 측정하지 않았다. |
| 카메라·센서 | 권한 거절 시 촬영 요청 0회, 추가 승인 시 모의 사진 1회와 활성 표시, 로컬 미리 보기와 종료를 확인했다. 모의 정수리 터치와 BCM17 입력 처리 경로를 검사했다. | 실제 CSI, 렌즈 시야·초점, RP1 전기 신호, 온도·팬·전원과 케이스 끼움은 미측정이다. |

## PC와 UI 회귀

- Linux x64와 [배포 ARM64](evidence/arm-unittest.log)의 Python에서 각 **180건 통과**. [Windows 3.11](evidence/unit-windows-3.11.log)과 [3.13](evidence/unit-windows-3.13.log)은 각 180건 중 172건 통과, Linux 전용 검사 8건을 건너뛰었다. [Linux 기록](evidence/linux-unittest.log)
- [자체 Windows 실행 파일](evidence/windows-exe.json)을 별도로 시작해 Qt 라이브러리, 수첩·사용량 DB를 확인했다. 관측 시 TCP 연결과 브라우저 DLL 0개였다. 설치 폴더의 Python 3.14.11과 Qt 6.12.1로 [창 조작 764건](evidence/native-qt.json)을 실행했고 위젯 수는 세 번 모두 23개였다.
- Qt 터치 시험에서 버튼 최소 면적은 한 변 44px 이상, 좌우 중심 여백은 최소 43px였다. 공개 MCP 포함 427개 표본이다. 14개 표정, 글자 입력 중 알림, 접근성 설정과 7개 필드 복원, 슬라이더 반전과 세로 밀기, 창의 최소화·복원·확대·닫기, 빠른 중간 입력을 검사했다. [화면 시험 기록](evidence/qt-native.log)
- 수첩에서는 현대 한글 11,172자를 조합했다. 메모리 SQLite에 넣은 5천 행 조회와 표시 갱신 39.71ms, 검색 1.58ms는 Windows 한 차례의 관측값이다. 저장 중 프로세스 강제 종료와 무결성 검사, 손상 원본 보존, 반복·알림·동시 수정을 시험했다.

## 질문 네 개와 음성

[실제 Qt 창과 SQLite](evidence/qt-native.json)를 사용했다. 필요한 외부 대화와 날씨·뉴스는 로컬 모의 응답이었다. 실제 예보나 최신 뉴스의 정확성을 검증한 결과로 해석하면 안 된다.

| 순서 | 실행 결과 |
| --- | --- |
| 1. 내일 오후 3시 거래처 미팅 | 한국 시각의 다음 날 15시 일정 한 건을 저장하고 복창했다. |
| 2. 그거 30분 전에 | 같은 항목을 수정해 14시 30분 알림을 만들었다. [대화 결과](evidence/qt-meeting.png) |
| 3. 내일 성남에 비가 오면 우산 | [검색과 조건 확인](evidence/qt-rain-confirm.png) 후 현재 시험 예보를 근거로 다음 날 08시 한 번을 제안했다. 승인을 받고 [실제 DB 시각](evidence/qt-rain-receipt.png)으로 답했다. 실행 시각의 재검색은 하지 않는다. |
| 4. 오늘 일정과 주요 뉴스 | 수첩 공유와 검색을 따로 승인하고 [일정·공개 자료와 출처](evidence/qt-briefing.png)를 구분했다. |

모의 음성은 생성 토큰이 과금되지 않는 로컬 WebSocket 대역으로 2턴을 확인했다. 응답 취소와 300ms 지점 잘라내기, 동의 대기 및 검색 4.6초 지연 동안 추가 입력 차단과 재개를 검사했다. 상시 호출어는 [별도 합성 음성 실험](docs/WAKE_WORD.md)에서 오인식 문제가 있어 활성화하지 않았다.

## 실제 외부 연결

- [배포 프로그램 연결 결과](evidence/packaged-network.json)에서 OpenAI 모델 메타데이터는 인증 없이 401, Realtime은 WebSocket 연결 후 인증 요구 오류를 반환했다. API 키를 넣은 요청과 response.create는 0회다. 과금, 실시간 실제 한국어 음성, 실사용 계정의 모델 접근은 미검증이다.
- 공개 Tavily와 Exa의 도구 목록·인자 확인에는 성공했다. 실제 검색에서는 두 곳 모두 한도 응답을 받아 Firecrawl로 넘어갔다. 공개 Pi 5 사양 질의에 4.12초가 걸렸고 주소·본문 4건을 받았다. [공개 OpenAI 문서 MCP](evidence/qt-public-mcp.png)에서는 실제 문서 URL·본문 1건이 나왔다.
- [성남 실제 검색](evidence/mcp-app-sample.json)은 날짜와 지역이 불충분해 예보 판정을 보류했다. 실제 알람을 등록하지 않았다. 날짜 신호, 공공기관 도메인과 HTTPS는 사실성의 보증이 아니다. [회귀 범위와 도구 호환성](docs/MCP.md)
- 사용량·예약·경고·월 경계는 모의 토큰과 실제 SQLite 트랜잭션으로 시험했다. 기기별 100 USD 추정 보호는 외부 전체 계정 청구 상한을 강제하지 않는다.

## 배포본 교차 검사

[GitHub 릴리스](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0)에서 받은 이미지·실행 파일·빌더 등 [핵심 파일 9개](evidence/github-core-verification.json)를 바이트 스트림으로 다시 읽었다. 이미지 817,402,444바이트와 SHA-256이 일치한다. Windows용 Qt 31개 라이브러리는 원래 휠 해시와 개별 파일 해시로 대조했다. 일부 DLL에 기록된 Qt 공급자의 일반 빌드 폴더는 휠 원본과 같은 문자열이었다.

별도 빌드에서 [78,640개 경로를 대조](evidence/image-comparison.json)했다. 추가·누락 경로와 소유자·권한 차이는 0개였다. 764개 패키지와 배포 코드가 일치했다. 내용이 달랐던 11개 경로는 두 부팅 압축 파일, 글꼴과 동적 로더 캐시, dpkg 로그다. initramfs 안의 1,068개 경로 중에는 글꼴 캐시 4개가 달랐다. 이 재빌드 시작 후 가상 부팅 스크립트에 실행 환경 검사를 보완하고 오프라인 묶음 제작 도구를 추가했다. OS에 설치되는 소스는 변하지 않았다. **빌드별 원시 이미지 해시는 서로 다르다.**

## 연속 운전과 재빌드

2026-12-28 15:13 KST부터 배포된 Windows 런타임의 네이티브 패널을 22시간 목표로 관찰하고 있다. 15:31 KST부터 ARM64의 Qt와 비서 서비스를 12시간 목표로 관찰하고 있다. 진행 중인 시험은 완료 건수에 포함하지 않았다. 1.0 릴리스에 담긴 보고서 이후의 추가 결과는 [저장소의 최신 시험 보고서](https://github.com/HamTory06/DeskPet-OS/blob/main/TEST_REPORT.md)에 반영한다.

## 재현과 실기 확인

[빌더 사용법](builder/README.md)에서 기본 부팅과 시스템 검증, 원시 이미지 감사, Pi 전용 커널과 가상 카드 실험을 재현할 수 있다. [윈도우 가상 부팅](docs/VM.md), [Qt 시험](docs/UI.md), [음성 시험](docs/AUDIO.md)을 참고한다. tests/touch_qa와 tests/radio_qa는 전체 소스 ZIP에 절차가 들어 있다.

실물 검사 시 [R3.3 점검표](docs/HARDWARE.md)를 먼저 확인한다. 특히 LCD 뒤쪽과 H03·H04 간섭 후보, 전면창 한쪽의 가림, 마이크 홀과 USB-C 공간을 가조립으로 점검한다. 실물 카드의 부팅, 회전과 전기 접점, 온도·소비전력·팬, 마이크·스피커·카메라, BCM17, 실제 인터넷 복구와 실사용 AI의 결과를 이 가상 시험에서 추정하지 않는다.
