# DeskPet OS 1.0.3 Rust 패널의 세로 화면과 터치 검사

가상 Raspberry Pi OS 사용자 공간에서 설치된 모모를 첫 설정부터 터치 검사까지 직접 구동한다. ARM64 가상 머신의 GPU와 가상 터치스크린은 세로 480 × 800, 모모 화면은 가로 800 × 480이다. 모든 접촉은 가상 머신 안에서만 생성한다. Windows 입력 장치, 마이크, 카메라와 디스크 등은 연결하지 않는다.

실제 하드웨어에서는 커널이 컨트롤러의 원시 데이터를 패널 좌표로 변환한다. 이 시험은 그 다음 단계부터 확인한다. Pi 5의 DSI 배선과 펌웨어, Goodix GT911의 원시 축 교환·반전, 실제 인쇄 창의 간섭과 터치 지연은 실물에서 따로 점검해야 한다.

## 시험 환경과 보호 범위

- Ubuntu 24.04 x86-64에서 일반 사용자로 실행한다. 전용 작업 폴더와 가상 머신 RAM 2GiB를 사용한다. 아래 예시는 낮은 우선순위로 한 대씩 실행한다.
- `vm-viewer/packages.json`에 고정된 패키지 43개를 준비한다. 준비 도구는 각 패키지의 크기와 SHA-256을 검증하고 QEMU 8.2.2, Debian 6.12.122+deb13-arm64 커널과 필요한 모듈을 임시 폴더에 푼다. 추가 다운로드는 하지 않는다.
- 이미지 파일의 MBR, 파일 종류와 SHA-256을 검사한다. 일반 파일만 허용하며 장치 파일을 거부한다. 이미지 위에 새 qcow2를 만들고 가상 머신의 쓰기를 이 계층으로 제한한다. 시험 이후 원본 SHA-256을 다시 확인한다.
- SDL dummy, `-nic none`, 음향 장치 없음, 호스트 파일 공유 없음으로 실행한다. QMP는 가상 GPU의 픽셀을 읽는 `screendump`에만 사용한다. 게스트가 실제 장치가 없는 QEMU인지 확인한 후 [Linux uinput](https://docs.kernel.org/input/uinput.html)과 [libevdev](https://www.freedesktop.org/software/libevdev/doc/latest/group__uinput.html)로 터치스크린을 한 개 만든다. [슬롯 방식 멀티터치](https://docs.kernel.org/input/multi-touch-protocol.html)의 한 손가락 누름과 해제를 사용한다.
- 호스트에서는 `prepare.py`, `run.py`, `compare.py`를 사용한다. `guest-init.sh`와 `guest_contact.py`는 가상 머신 내부에서만 동작한다. 기본 출시 이미지 검사는 제품의 모모 실행 파일을 그대로 사용한다.

## 재현

소스 패키지의 최상위 폴더에서 아래 명령을 실행한다. BASE는 배포된 `.img.xz`의 압축을 풀어 얻은 파일이다. CACHE에는 VM 뷰어 패키지의 고정 입력 파일이 있어야 한다. MANIFEST는 해당 이미지와 함께 배포한 Imager 매니페스트다. 실행마다 새로운 이름을 사용하므로 이전 결과가 보존된다.

~~~bash
WORK="$(mktemp -d)"
BASE=/path/to/DeskPet-OS-1.0-arm64.img
CACHE=/path/to/vm-viewer/packages
MANIFEST=/path/to/DeskPet-OS-1.0.rpi-imager-manifest
RAW_SHA256="$(python3 -B -c 'import json,sys; print(json.load(open(sys.argv[1]))["os_list"][0]["extract_sha256"])' "$MANIFEST")"
nice -n 17 python3 -B tests/touch_qa/prepare.py --work "$WORK" --packages "$CACHE"
for TURN in first repeat; do
    for ANGLE in 90 270; do
        nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
          --sha256 "$RAW_SHA256" --rotation "$ANGLE" --run "angle-$ANGLE-$TURN"
    done
    nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
      --sha256 "$RAW_SHA256" --rotation 90 --identity-control --run "control-$TURN"
    nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
      --sha256 "$RAW_SHA256" --rotation 270 --subpixel --run "fine-$TURN"
done
for NAME in angle-90 angle-270 control fine; do
    python3 -B tests/touch_qa/compare.py "$WORK/$NAME-first" "$WORK/$NAME-repeat"
done
~~~

개발 중인 ARM64 실행 파일만 별도로 확인하려면 `run.py`에 `--preview /path/to/momo --preview-sha256 "$BINARY_SHA256"`를 함께 지정한다. 지정한 빌드의 해시와 ARM64 형식을 확인한 뒤 게스트의 임시 쓰기 계층에만 복사한다. 이 경우 1.0.1 기본 이미지도 사용할 수 있으며 보고서의 `preview_sha256`과 실제 실행 파일의 해시가 같아야 한다. 정식 출시 이미지 검사에서는 두 옵션을 모두 생략한다.

게스트의 임시 로그와 결과물을 분리하려면 `--evidence 새폴더`를 사용한다. 새 폴더에는 수치 결과와 검사 화면만 남는다. 이 옵션을 사용할 때는 `compare.py`에도 해당 결과 폴더 경로를 전달한다.

## 동작과 판정

1. 가상 블록 장치의 새 부팅 상태에서 비서 서비스에 수첩·자격증명·촬영 동의가 없음을 확인한다. 기본값은 90°다. 270° 실험만 별도 부팅 환경에서 설정 API로 기동 각도를 바꾼다.
2. 시험용 어댑터는 VirtIO의 실제 480 × 800 모드를 `wlr-randr --json`에서 읽어 가상 DSI-1로 노출한다. 설치본이 선택한 모드·회전·위치·배율을 실제 가상 KMS로 전달하고 서비스에서 읽은 화면 이름, 적용 각도와 크기도 대조한다. 회전 뒤 실측 비율과 지원 목록은 모두 5:3이어야 한다. 비율·해상도 메뉴와 대화 승인 경로는 [display_qa](../display_qa/README.md)에서 별도로 확인한다. 설치된 `momo --session`이 [labwc](https://labwc.github.io/labwc-config.5.html) 설정을 쓰고, `--present`와 `--panel`이 동작한다. 서비스·세션 감독·패널의 실행 경로와 로드한 라이브러리를 확인한다.
3. 가상 손가락으로 **오프라인으로 시작 → Dock의 설정 → 화면과 소리 → 검사**를 차례대로 선택한다. 이후 표적 다섯 개가 표시될 때마다 원시 가상 GPU 화면에서 실제 표시 위치를 확인하고 해당 터치를 보낸다. 한 번 부팅할 때 총 9번 접촉한다.
4. 세로 화면의 입력점과 파란 표적 중심, Wayland가 전달한 `wl_touch.down` 좌표와 가로 화면의 목표점, 그리고 모모가 실제로 그린 주황색 표시점 중심을 서로 대조한다. [grim](https://manpages.debian.org/trixie/grim/grim.1.en.html)으로 캡처한 픽셀과 Wayland의 소수점 입력 좌표를 구분해 기록한다.
5. **2px는 가상 시험 도구의 자체 정확성 지표다. 실제 제품의 합격 기준으로 사용하지 않는다.** 가상 접점과 GPU 표적, Wayland 좌표와 목표점의 유클리드 거리를 계산한다. 부동소수점 좌표를 관측한 뒤 화면에 그린 표시점이 같은 위치에 있는지 별도로 검사한다.
6. 대조 시험에서는 검사 화면이 열린 후 시험용 보정값을 단위행렬로 바꾸고 labwc의 설정을 다시 읽는다. 중앙 이외의 네 표적이 각각 50px보다 크게 빗나갈 때 회전 보정 누락을 검출했다고 판단한다. 다른 비교 실험인 `--subpixel`에서는 가상 입력 좌표의 단위만 화소당 10개로 세분화한다. 두 경우 모두 새로운 임시 환경을 사용한다.
7. `compare.py`는 같은 원본·커널·실행 파일·앱 설정·가상 센서 조건에서 개별 좌표가 정확히 재현됐는지 확인한다. **재현성**과 **정확성**은 별개다. 두 실행 모두 같은 좌표를 냈더라도 개별 `test_passed` 필드를 확인한다.

실행 결과 폴더에 `result.json`, 원시 세로 GPU 출력 `portrait.png`, 가로 화면의 `dock.png`, `display.png`, `touch-check.png`가 남는다.
