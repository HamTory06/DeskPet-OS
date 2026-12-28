# DeskPet OS 세로 패널 회전 시험

이 시험은 480 × 800 세로 패널의 네 귀퉁이와 중앙을 가상 손가락으로 누른 뒤, 가로 800 × 480 화면에서 Qt가 받은 다섯 좌표를 검사한다. 전체 OS 이미지를 다시 만든 뒤에도 같은 절차로 실행할 수 있다.

실제 장치에서 커널이 Goodix 접촉을 세로 패널 좌표로 바꿔 전달한 이후가 시험 범위다. 휴대폰이나 Windows 입력 장치를 연결하지 않는다. Pi 5의 DSI 배선과 센서 방향, GT911의 원시 축 교환·반전, 펌웨어 리비전, 인쇄 창 간섭과 터치 지연은 실물에서 확인한다.

## 시험 환경

- Ubuntu 24.04 x86-64의 일반 사용자로 실행한다. 가상 머신 한 대에 2 GiB를 할당한다. 전용 작업 폴더에서 한 대씩 낮은 우선순위로 실행한다.
- `vm-viewer/packages.json`에서 버전과 SHA-256을 고정한 패키지 43개를 준비한다. 시험은 패키지를 내려받지 않는다. QEMU 8.2.2와 Linux 6.12.122+deb13-arm64 가상 장치용 커널을 작업 폴더로 푼다.
- 원본 이미지의 MBR과 SHA-256을 먼저 검사한다. QEMU에는 임시 qcow2 볼륨 하나만 쓰기 가능하게 연결한다. 변경은 이 계층에만 남는다. 일반 디스크, 실제 장치, 공유 폴더, 호스트 입력, 소리, 네트워크 연결을 전달하지 않는다. 화면은 SDL dummy로 처리한다.
- 매 실행에 대해 별도 폴더를 쓴다. 정상 종료 후 qcow2의 무결성을 검사하고 시험 전후 원본 이미지의 SHA-256이 일치해야 결과를 인정한다. 사용자가 이미 보관한 실행 결과는 덮어쓰지 않는다.

## 실행

소스 ZIP을 푼 최상위 폴더에서 시작한다. 아래 명령은 단계별로 실행한다. 기존 270° 시험의 판정과 원인을 표로 정리했으므로 개별 종료 코드를 확인한다. 아래 예시의 이미지 파일은 배포한 `.img.xz`의 압축을 풀어 얻은 파일이다. `RAW_SHA256`은 같은 배포본의 Imager 매니페스트에 적힌 `extract_sha256`이다. 입력 이미지로 장치 파일을 사용하지 않는다.

~~~bash
WORK="$(mktemp -d)"
export WORK
BASE=/path/to/DeskPet-OS-1.0-arm64.img
CACHE=/path/to/vm-viewer/packages
MANIFEST=/path/to/DeskPet-OS-1.0.rpi-imager-manifest
RAW_SHA256="$(python3 -B -c 'import json,sys; print(json.load(open(sys.argv[1]))["os_list"][0]["extract_sha256"])' "$MANIFEST")"
nice -n 17 python3 -B tests/touch_qa/prepare.py --work "$WORK" --packages "$CACHE"
for ANGLE in 90 270; do
    nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
      --sha256 "$RAW_SHA256" --rotation "$ANGLE" --run "angle-$ANGLE"
done
nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
  --sha256 "$RAW_SHA256" --rotation 90 --identity-control --run control-90
nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
  --sha256 "$RAW_SHA256" --rotation 270 --subpixel --run comparison-270
nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
  --sha256 "$RAW_SHA256" --rotation 90 --os-flow --run appliance-90
~~~

호스트에서는 `prepare.py`로 준비하고 `run.py`로 실행한다. `guest-init.sh`, `guest_display.py`, `guest_contact.py`는 가상 머신 안에서만 작동한다.

같은 준비 폴더에서 `--run` 이름만 바꾸면 새 부팅 환경으로 재시험할 수 있다. 각 실행 폴더의 원본 해시, 회전값, 입력 해상도, 행렬과 패키지가 일치할 때만 `compare.py`로 좌표와 판정을 비교한다. 비교 성공은 **재현성**을 뜻한다. 정확성 기준 충족 여부는 각 실행의 `test_passed`에 별도로 기록된다.

~~~bash
nice -n 17 python3 -B tests/touch_qa/run.py --work "$WORK" --base "$BASE" \
  --sha256 "$RAW_SHA256" --rotation 90 --run angle-90-repeat
python3 -B tests/touch_qa/compare.py "$WORK/angle-90" "$WORK/angle-90-repeat"
~~~

## 판정 근거

1. VirtIO GPU가 세로 480 × 800 화면 하나를 제공한다. 설치본의 `kiosk.py`가 labwc의 설정을 작성한다. 시험에서는 출력 이름을 DSI에서 가상 커넥터로 바꾸고 회전값을 지정한 뒤 설치본의 Qt `TouchCheck`를 전체 화면에 띄운다. [labwc의 터치 보정 설정](https://labwc.github.io/labwc-config.5.html)과 [libinput의 절대 좌표 보정](https://wayland.freedesktop.org/libinput/doc/latest/absolute-axes.html#calibration-of-absolute-devices)을 참고했다.
2. 별도 프로그램이 가상 머신 내부에서 [Linux uinput](https://docs.kernel.org/input/uinput.html)과 [libevdev](https://www.freedesktop.org/software/libevdev/doc/latest/group__uinput.html)를 사용해 직접 터치 장치를 임시로 구성한다. 장치 유형을 udev가 터치스크린으로 분류하는지 먼저 확인한다. [슬롯 방식 멀티터치](https://docs.kernel.org/input/multi-touch-protocol.html)에 맞춰 손가락 하나를 순서대로 다섯 번 댄다.
3. 매번 손가락을 대기 전에 QMP의 `screendump`로 실제 가상 GPU 출력에 표시된 활성 표적을 읽는다. 480 × 800 좌표에서 표시점의 중심과 입력점 간 거리가 2px 이내여야 한다. 이 과정에서는 QMP로 입력을 전송하지 않는다.
4. Qt Wayland가 터치 시작 이벤트 5건을 받고 설치된 위치 검사 화면이 입력 5건을 모두 인식해야 한다. 화면에 기록된 각 점과 해당 표적 사이의 거리를 계산한다. **2px는 가상 시험 도구가 자체적으로 정한 정확성 지표**다. 실물에는 이 값을 합격 기준으로 적용하지 않는다. 실물의 보정 허용치는 패널과 조립 상태를 확인해 판단한다.
5. 별도의 대조 시험에서는 90° 회전을 그대로 두고 보정값만 단위행렬로 바꾼다. 중앙을 제외한 네 귀퉁이의 위치가 50px보다 크게 벗어나야 보정 누락을 검출할 수 있다고 판정한다.

세로 패널 자체의 출력은 `portrait.png`, 가로로 회전한 화면은 `touch-check.png`, 원시 좌표와 측정값은 `result.json`에 남는다. 두 화면은 각기 QEMU와 Wayland에서 직접 캡처한다.

## 기본 앱 경로와 비교

`--os-flow`에서는 시험용 Qt 창을 거치지 않고 설치본의 `/usr/bin/python3 -B -s -m deskpet --panel`이 실행된다. 출력 포트만 가상 GPU에 맞추고 기본 90° 설정을 보존한다. 시험용 손가락으로 **오프라인으로 시작 → Dock의 설정 → 화면과 소리 → 검사**를 누른 뒤 표적 다섯 개를 누른다. 각 화면을 Wayland에서 확인한 다음에만 다음 접촉을 보내며, 상태 조회는 진행 여부와 개인정보 설정 확인에만 사용한다. 일정·키·개인정보가 없는 새 부팅 상태만 허용한다. 화면의 주황색 표시점 중심은 화면 픽셀에서 읽은 값이며 Qt 내부 이벤트 좌표와 구분한다.

`--subpixel`에서는 화소당 좌표 수를 1개에서 10개로 늘리고 입력 해상도도 같은 비율로 높인다. 표적, 화면 해상도, 회전과 행렬은 동일하다. 센서 좌표를 정수화하는 단계의 영향을 구분하는 전용 비교이며 실제 Goodix 부품의 사양으로 간주할 수 없다.

## 2026년 12월 28일 가상 시험

| 가상 터치 조건 | Qt 터치 시작 최대 오차 | 위치 검사 화면 최대 오차 | 결과 |
|---|---:|---:|---|
| 90° · 기본 좌표 | 1.3902px | 1px | 5점 통과 |
| 270° · 기본 좌표 | 1.7733px | 2.236px | 4점 통과. 중앙이 2px 기준을 초과 |
| 270° · 좌표 10배 세분화 | 0.059px | 0px | 비교용 5점 통과 |
| 90° · 보정 제거 | 645.7489px | 645.41px | 대조 시험에서 네 귀퉁이의 오차 검출 |

네 조건을 각각 새 qcow2로 두 번 부팅했다. 8회 부팅에서 총 40개 접촉을 기록했다. 같은 조건의 두 실행을 비교했을 때 GPU의 표적 중심, Qt가 기록한 터치 시작점, 검사 결과 화면 좌표의 차이는 모두 0px였다. 네 쌍 모두 결과 PNG의 SHA-256까지 일치했다. 270° 기본 좌표의 중앙 오차도 두 번 모두 재현됐다.

270° 기본 좌표의 중앙 표적 (400, 240)에 대한 터치 시작 좌표는 (398.332, 239.398)이었다. Qt가 마우스 해제 이벤트로 전달한 정수 좌표는 (398, 239)여서 위치 검사 화면의 거리는 √5px다. 방향은 일치하지만 `angle-270` 실행은 이 오차를 기록하고 엄격한 2px 기준으로 실패 코드를 반환한다. 이 결과만으로 보정값에 일괄 이동을 더하지 않는다. 실물에서는 설정의 **터치 위치 확인**으로 중앙과 네 모서리를 다시 확인한다.

기본 앱 시험은 90°에서 가상 터치 9건을 전달했다. 모모의 첫 설정과 Dock, 설정 창을 거쳐 터치 검사에 들어갔고, 주황색 표시점 중심 오차는 평균 0.4px·최대 1px였다. 앱은 모의 PC 모드가 꺼진 상태로 실행했으며 모델 요청은 0건이었다. 시험에 사용한 원본 SHA-256과 개별 측정값은 배포 폴더 내 `touch-summary.json`에 기록했다.
