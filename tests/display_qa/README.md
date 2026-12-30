# ARM64 화면과 해상도 전환 검사

`momo --session`에서 Wayland 출력을 고르고, 설정을 바꾼 뒤 실제 화면과 서비스가 보고하는 값이 일치하는지 확인한다. OS 이미지와 같은 ARM64 실행 파일을 QEMU에서 구동한다. 호스트의 모니터나 터치 장치, 네트워크, 음향 장치는 연결하지 않는다.

## 준비

- Ubuntu x86-64 일반 계정, Python 3.11 이상, `dpkg-deb`, QEMU 8.2.2의 `qemu-system-aarch64`, `qemu-img`, VirtIO GPU 모듈이 필요하다. 남은 메모리가 10 GiB를 초과할 때 한 번에 한 대씩 2 GiB로 실행한다.
- 이미지와 함께 배포된 매니페스트의 압축 해제 SHA-256을 사용한다. 초기 설정 전의 일반 파일만 사용한다. USB 저장 장치와 실제 시스템 파티션은 지원하지 않는다.
- `vm-viewer/packages.json`에 고정된 게스트용 커널과 BusyBox 패키지 두 개를 미리 준비한다. 검사는 이 파일의 크기와 해시를 확인하고 읽기 전용 QA 자료와 임시 initramfs를 만든다.
- WSL에서는 일반 사용자가 소유한 0700 Linux 폴더를 임시 경로로 선택한다. `QEMU_MODULE_DIR`를 사용하는 경우 해당 QEMU 설치의 `usr/lib/x86_64-linux-gnu/qemu`를 지정한다.

## 재현

소스 폴더에서 아래 명령을 실행한다. `IMAGE`, `MANIFEST`, `PACKAGES`는 검증할 파일 위치로 지정한다.

~~~bash
WORK="$(mktemp -d)"
IMAGE=/path/to/DeskPet-OS-arm64.img
MANIFEST=/path/to/DeskPet-OS.rpi-imager-manifest
PACKAGES=/path/to/vm-viewer/packages
DIGEST="$(python3 -B -c 'import json,sys; print(json.load(open(sys.argv[1]))["os_list"][0]["extract_sha256"])' "$MANIFEST")"

display_check() {
    name="$1"
    shift
    nice -n 19 python3 -IBu tests/display_qa/run.py --work "$WORK" \
        --image "$IMAGE" --packages "$PACKAGES" --sha256 "$DIGEST" \
        --report "$WORK/$name.json" "$@"
}
display_check kms --check kms --viewport 1280x720 --capture
display_check fallback --check kms --viewport 1234x678 --kms-native 1280x800 --capture
display_check vertical --check kms --viewport 720x1280 --capture
display_check ultrawide --check kms --viewport 2560x1080 --capture
display_check portrait --check headless
display_check connectors --check routes
display_check menu --check tap --capture
display_check ratios --check aspect --capture
display_check command --check aspect-agent --capture
~~~

각 호출은 새 qcow2에서만 설정을 바꾼다. 게스트가 종료된 뒤 qcow2와 원본 이미지 SHA-256을 다시 검사한다. 보고서에는 연결 이름, 모드, 회전, 보정 행렬, 프레임 크기와 해시 등 판정에 필요한 값만 담는다. 기존 보고서를 덮어쓰지 않는다.

브라우저와 가상 머신 없이 검사 코드의 면적 계산, 비율 분류, 팝업 좌표, PPM 판독과 설정 변경 차단과 저장값 유지 규칙만 확인하려면 `python3 -IB tests/display_qa/test_logic.py`를 실행한다. 이 검사 결과는 실제 화면 검증과 별도로 기록한다.

## 판정 범위

| 검사 | 확인하는 동작 |
|---|---|
| `--check kms` | 가상 GPU가 제시한 실제 타이밍에서 수동 선택과 자동 복귀를 시험한다. 표시 장치, 실행 중인 패널의 `DESKPET_DISPLAY_INFO`, 서비스의 `displayInfo`, `grim` 캡처 크기를 대조한다. 지원하지 않는 설정은 거부해야 한다. HDMI처럼 사용하는 KMS 출력에서 DSI 회전 변경은 패널을 재시작하지 않아야 한다. |
| `--kms-native` | 초기 요청과 가상 EDID를 다르게 지정한다. 요청한 크기가 목록에 없으면 실제 선호 모드를 사용하고 `fallback`이 참이어야 한다. |
| `--check headless` | 합성 출력을 원시 480×800, 논리 800×480으로 시작하고 90°→270°→90° 회전과 터치 보정 설정을 확인한다. `--viewport`를 주면 다른 논리 크기로 시험할 수 있다. |
| `--check routes` | `connectors.py`가 하나의 실제 가상 GPU 위에서 DSI-1과 HDMI-A-2, 선호 순서, 케이블 상태 및 모드 거절을 모의한다. 실제 KMS 타이밍만 사용하고, 자동 외부 전환과 분리·재연결, 한 번 거절된 모드의 선호 해상도 복귀, DSI 강제 선택, 회전 변경을 확인한다. |
| `--check tap` | 입력 장치가 없는 격리 게스트 내부에서만 가상 손가락 한 개를 만든다. 800×480으로 시작해 오프라인 시작, Dock 설정, 화면과 소리, 화면 해상도, 1920×1080 항목을 차례대로 누른다. 설정 작성 API를 직접 호출하지 않고 실제 모드, 화면 크기와 패널 재실행을 대조한다. |
| `--check aspect` | 화면과 소리의 비율 버튼을 눌러 4:3을 고른다. 처음 800×480에서 지원하는 4:3 모드 중 픽셀 수가 가장 가까운 크기를 독립 계산하고, 저장된 해상도와 실제 출력·패널·서비스·캡처를 비교한다. |
| `--check aspect-agent` | 모모에게 16:9 변경을 요청한 뒤 승인창도 설정 쓰기도 없었는지 확인합니다. 이어 가상 손가락으로 설정을 직접 열고 16:9를 선택합니다. 실제로 표시된 크기와 모모의 조회 값을 비교합니다. |
| `--check unit --device-tests 파일` | ARM64용 `cargo test --release --target aarch64-unknown-linux-gnu --lib --no-run`으로 만든 `deskpet-device` 검사 실행 파일에서 `session::` 항목을 실행한다. 이미지 파티션은 읽기 전용으로 사용한다. |
| `--inventory-only` | 기존 이미지의 `wlr-randr --json` 형식과 캡처 크기만 확인한다. 설정 변경을 시험하지 않는다. |
| `--preview 파일` | 개발 중인 ARM64 `momo`를 임시 쓰기 계층에만 넣어 시험한다. `--preview-sha256`으로 신뢰하는 빌드 해시를 함께 지정한다. 보고서의 `preview` 및 `momo_sha256`으로 구별한다. 출시본 최종 검사는 이 옵션을 생략한다. |
| `--capture` | 초기 설정과 사용 이력이 비어 있는 시험용 게스트의 해상도별 환영 화면을 PNG로 보관한다. `tap`은 직접 오프라인 설정을 끝낸 직후의 선택 메뉴와 전환 결과도 저장한다. `kms.json` 옆의 `kms.frames`처럼 보고서별 새 폴더에 저장하고 크기와 SHA-256을 대조한다. |

비율 검사는 가로세로 방향을 반영한 `displayInfo.aspectRatio`와 `supportedRatios`를 실제 출력의 해상도 목록에서 독립 계산한 결과와 비교한다. 같은 그룹에서는 현재 화면과 픽셀 수 차이가 가장 작은 모드를 선택하며 동률이면 먼저 나온 크기를 선택한다. 1360×768은 16:9, 1280×800은 16:10, 2560×1080은 21:9로 분류한다. 비율 선택 후 별도 설정 키 없이 `displayMode` 한 개만 저장되는지 확인한다.

채팅 검사는 로컬 Rust 명령과 패널의 전환을 확인합니다. 설정 요청이 확인창으로 넘어가거나 사용자 전용 안내가 누락되면 실패합니다. `--capture`를 사용하더라도 합성 프로필의 첫 차단 안내 이후 대화 내용은 보관하지 않습니다.

실제 출력에서 같은 해상도의 여러 주사율은 한 항목으로 합치고, 방향을 반영한 뒤 320~5120 × 240~5120 범위에서 8,847,360 화소를 넘지 않는 모드만 비교한다. 지원 모드는 중복 없이 현재 크기가 첫 항목이며 최대 256개다. 환영 화면의 색상 변화와 설정 완료 후 어두운 홈 화면의 양쪽 눈 위치를 각각 확인해 빈 초기 프레임을 구분한다. 이 픽셀 기준은 시험 화면에 한정한다.

화면 기록이 바뀌어야 할 때만 패널 프로세스가 교체되어야 한다. 변경 전후 비서 서비스, `--present` 감독 프로세스, labwc의 프로세스 번호와 서비스 인스턴스는 유지되어야 한다. 실제 기기의 DSI 배선, HDMI 핫플러그 신호, EDID의 전기적 특성, 드라이버별 모드 적용 가능성, 전력과 발열은 이 검사에서 확인할 수 없다. 가상 손가락의 실제 Wayland 좌표 검사는 [touch_qa](../touch_qa/README.md)에서 별도로 실행한다.

## 내장 OpenBot을 켠 상태에서 비율 바꾸기

`--check aspect-agent --with-openbot`은 내장 AI를 설치한 최종 이미지와 3,584MiB의 게스트 RAM을 사용합니다. 별도 실행 파일을 주입하는 `--preview`와 캡처 옵션은 함께 쓸 수 없습니다. 외부 네트워크, 실물 마이크, 사용자 계정과 기본 키가 없는 기존 게스트 검사를 먼저 통과해야 합니다.

같은 가상 기기에서 사용자 설정으로 내장 OpenBot을 연결합니다. 화면 비율 변경 요청을 보내도 저장값이 달라지지 않고 모델이 시작되지 않아야 합니다. 사용자가 직접 16:9를 선택하면 새 크기와 조회 결과를 대조합니다. 이어 내장 AI의 한국어 인사 응답을 확인하고 대화 전송을 끕니다. 대화에서 자동 비율로 바꾸라는 요청 역시 차단하고, 시험 장치에서 직접 자동 모드를 선택해 원래 크기로 돌아갑니다.

## 32:9 및 9:32 상태 조회와 수동 전환

새 1.0.5 원시 이미지와 이 릴리스의 가상 부팅용 패키지 폴더를 선택하고 앞의 `display_check` 함수를 사용한다.

~~~sh
display_check landscape --check kms --viewport 5120x1440
display_check portrait --check kms --viewport 1440x5120
~~~

가상 출력에서 실제 제공하는 모드를 읽는다. 선택하지 않은 크기는 거부하고, 보통 해상도 두 개와 자동 모드를 거치며 설정·출력·화면이 일치하는지 검사한다. 패널 교체를 기다리는 동안에는 단계가 바뀐 시점만 기록한다. `panel_wait`에 프로세스 번호나 원본 환경 변수는 넣지 않는다.

임시 화면을 1920×1080 등 다른 지원 모드로 옮겨 설정을 마칩니다. “화면 비율을 32:9로 바꿔줘” 또는 “화면 비율을 9:32로 바꿔줘”를 보내면 사용자 전용 안내가 표시되고 실제 크기와 설정의 수정 번호는 이전 값이 유지돼야 합니다. 이후 사용자 설정 경로로 해당 모드를 저장하고 실제 크기와 모모의 상태 조회 결과를 비교합니다.

가로와 세로는 각각 5120픽셀까지 허용한다. 총 8,847,360픽셀 제한은 유지하므로 5120×1729와 5120×2880은 입력 단계에서 거부된다. 사용 중인 호스트의 실행 속도에 따라 가상 장치가 부팅이나 모드 전환 대기 시간을 넘길 수 있다. 실패한 측정은 별도 기록하고 매번 새 결과 경로와 새 쓰기 계층으로 재검사한다.

## 같은 5120픽셀 화면에서 일상 명령 반복하기

Windows의 모니터 구성이 바뀌는 상황과 독립적으로 측정할 수 있습니다. 앞서 정의한 `display_check` 함수에서 서로 다른 새 결과 파일을 지정하세요.

~~~sh
display_check wide20 --check kms --viewport 5120x1440 --hold-minutes 20
display_check tall20 --check kms --viewport 1440x5120 --hold-minutes 20
~~~

`--hold-minutes`는 1~30 사이의 정수를 받습니다. 기본값 0에서는 반복 검사가 실행되지 않습니다. 배포 프로그램을 바꾸지 않고 가상 KMS 출력 하나로 시작한 32:9와 9:32 시험에 적용됩니다. 기존 모드 전환과 설정 보호 검사 후 시간을 측정합니다.

시작할 때 한 번, 이후 매분 오늘·할 일·기능 목록·메모·대화·타이머를 번갈아 요청합니다. 각 화면의 표시 응답을 받은 뒤 모모가 현재 비율을 정확히 보고하는지, 16:9로 변경해 달라는 요청에는 사용자 전용 안내가 나오는지 확인합니다. 저장 파일과 실행 설정, 화면 변경 번호, 패널 프로세스와 실제 가상 출력의 크기를 대조합니다. `hold_observation`은 해당 회차의 마지막 화면을 읽어 얻은 RGB 바이트 해시와 시각입니다. `hold_end`에 실제 경과 시간과 표본 수, 서로 다른 화면 수를 기록합니다. 20분이면 21개 표본이 필요합니다.
