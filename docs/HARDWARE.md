# 모모 R3.3 하드웨어 대조와 실물 검사

2026-12-28 · DeskPet OS 1.0 · Raspberry Pi 5 4GB

**도면상 높이는 발 패드를 포함해 168.28mm다. LCD와 고정 바는 가조립으로 확인한 뒤 제작을 확정해야 한다.** R3.3이 가정한 화면 두께와 제조사 STEP의 후면 돌출부가 다르다. 가로 두 방향 모두 고정 바 안에 들어오는 돌출부 꼭짓점이 발견됐다. 원본 도면과 부품표는 변경하지 않았다. 이번 검사는 파일과 제조사 자료를 대조한 결과이며 실물 전원·온도·조립 판정은 남아 있다.

## 먼저 확인할 차이

| 대상 | R3.3 설계 | 제조사 자료 대조 | 가조립할 때 |
|---|---|---|---|
| L01 화면 외곽 | 104.37 × 65.44 × 13mm 직육면체 | [Waveshare SKU 21687 STEP](https://docs.waveshare.net/4inch_DSI_LCD/Resources-And-Documents/) 꼭짓점 범위 약 104.37 × 65.44 × 15.775mm. 가장 깊은 부분에서 2.775mm 차이 | 유리 전면부터 기판 뒤 각 돌출부까지 측정한다. H03·H04와 FFC를 배치하고 커넥터와 기판이 눌리는지 확인한다. |
| V01 표시창 | 폭 88.2mm 투명창과 폭 87mm 표시부의 중심이 같다고 가정 | 제조사 유리 안쪽 사각형의 가로 중심은 외곽 기준 2.185mm 치우친다. 중앙 정렬 시 한쪽이 약 1.585mm, 800픽셀 환산 약 15픽셀 가릴 수 있다. | 인쇄 전에 1:1 종이 마스크와 테두리 격자로 실제 활성 영역을 확인한다. 화면 방향에 따라 가림 방향도 바뀐다. |
| A01 USB 오디오 | 86 × 35 × 10mm, 마이크 타공군 중심 간격 64mm | [Seeed reSpeaker Lite v1.1 모델](https://wiki.seeedstudio.com/respeaker_lite_faq/#step-mechanical-file)에서 부품 포함 꼭짓점 범위 약 83.60 × 34.01 × 10.93mm. 마이크 패키지 중심 간격 71mm | 타공군 중심과 패키지 중심이 한쪽당 약 3.5mm 다를 수 있다. 실제 음향 포트 위치, 연결 후 플러그 높이와 진동 여유를 확인한다. |
| P05·P06 쿨러 | 방열부 57 × 37 × 10mm와 팬을 별도 단순 형상으로 표현 | [공식 외형도](https://pip-assets.raspberrypi.com/categories/993-raspberry-pi-active-cooler/documents/RP-008187-DS-1-raspberry-pi-active-cooler-mechanical-drawing.pdf)의 참고 치수는 약 63.5 × 42.5 × 13.7mm | 핀·팬·케이블의 실물 외곽을 맞춰 보고, 흡기와 배기 방향 및 잠금 핀 아래 공간을 확인한다. |

### LCD 간섭을 찾은 방법

제조사 ZIP 안의 4inch-dsi-lcd_SKU21687.stp에서 조립 변환을 적용해 7개 형상, 730개 꼭짓점을 읽었다. 머리 좌표계 기준 R3.3 화면 유리 전면은 Y = −34.15mm, 외곽 중심은 X = 0, Z = −10.35mm로 맞췄다. 두 가지 가로 배치에서 전체 꼭짓점을 H01·H03·H04 STL과 비교했다. H01 내부로 분류된 점은 두 방향 모두 0개였다.

| 가로 배치별 고정 바 | 검사한 꼭짓점 | 바 내부로 분류된 점 | 머리 좌표계의 대표점 (mm) |
|---|---:|---:|---|
| H03 측 | 730 | 4 | (−46.25, −18.875, 12.16) |
| H04 측 | 730 | 2 | (46.25, −18.875, −32.86) |

각 점에서 +Y 방향으로 뻗은 반직선과 STL 삼각형의 서로 다른 교차 깊이를 세었다. 홀수 번 통과하면 형상 내부로 판정했다. 두 행은 서로 다른 장착 방향이다. 꼭짓점 사이의 곡면이나 모서리 교차까지 검사한 것은 아니며, 실제 부품 리비전, 장착 위치와 접착층에 따라 결과가 바뀐다. 화면을 억지로 조이거나 돌출물을 임의로 제거하지 않는다. 실물에 접촉이 있으면 해당 고정 바와 마스크 치수를 다시 설계한 뒤 검사한다.

표시창 수치는 폭 87mm인 제조사 유리 내측 사각형을 기준으로 계산했다. R3.3 전면창의 한쪽 여유는 (88.2 − 87) / 2 = 0.6mm이므로, 2.185 − 0.6 = 1.585mm의 차이가 난다. 두 레일 사이 명목 폭 105.4mm에서 패널을 좌우로 옮길 수 있는 거리는 중앙 기준 한쪽 0.515mm에 불과하다. 실제 화소 시작점, 인쇄 정합과 시야각은 실측이 필요하다. [face.svg](../hardware/face.svg)의 외곽 119 × 87mm, 투명 사각형 88.2 × 53.6mm와 카메라 투명 원 지름 15.3mm를 확인했다. 파란 표시 영역은 인쇄를 비우는 부분이다.

## 배선과 제품 사양

[BOM 28행](../hardware/BOM.csv)과 [배선표 7행](../hardware/wiring.csv)을 원본과 해시로 대조했다. 귀와 구동 모터가 없는 고정형이고 팬은 냉각용으로 유지한다. [Pi 5](https://www.raspberrypi.com/products/raspberry-pi-5/)의 4GB 모델과 [공식 32GB A2 microSD](https://www.raspberrypi.com/products/sd-cards/)를 기준으로 한다. Pi 기판의 85 × 56mm와 체결 구멍 중심 간격 58 × 49mm는 [공식 참고도](https://datasheets.raspberrypi.com/rpi5/raspberry-pi-5-mechanical-drawing.pdf) 기준이다.

| 경로 | 연결 | 사용 전 확인 |
|---|---|---|
| IN | 공식 27W 어댑터 → Pi 5 후면 USB-C | 외부 전원은 이 입력 한 개다. 20V 트리거와 다른 기판의 추가 외부 전원은 사용하지 않는다. |
| FAN | Pi 5 4핀 FAN → Active Cooler | 정품 팬 헤더를 사용한다. PWM·회전수 신호를 유지하고 배선이 날개와 흡입구에 닿지 않게 한다. |
| DSI | CAM/DISP1 → L01 일반형 21687 | 22핀 Mini ↔ 15핀 Standard **Display** FPC. 기본 I2C-0 설정이면 DSI 케이블로 통신과 전원을 함께 공급한다. |
| CSI | CAM/DISP0 → Camera Module 3 Standard | 22핀 Mini ↔ 15핀 Standard **Camera** FPC. 일반 화각 IMX708 모델이다. |
| AUDIO | Pi USB-A → reSpeaker Lite XMOS USB-C | 내부 데이터 케이블을 사용한다. 보드에 별도 5V를 동시에 연결하지 않는다. |
| SPK | reSpeaker Lite 스피커 출력 두 단자 → Adafruit 3968 두 단자 | 실물 커넥터와 극성을 확인한 뒤 연결한다. 스피커 음극은 GND와 연결하지 않는다. |
| TOUCH | 헤더 1번 3.3V, 6번 GND, 11번 BCM17 → AT42QT1010 전원, 접지, OUT | 3.3V로 구동하고 GPIO는 입력으로 사용한다. 터치할 때 HIGH로 바뀌는 순간식 센서다. |

### 전원과 냉각

[공식 27W 전원](https://www.raspberrypi.com/products/27w-power-supply/)의 Pi용 5.1V × 5A 출력은 25.5W다. [Pi 5 전원 안내](https://www.raspberrypi.com/documentation/computers/raspberry-pi.html)에 따르면 5V·5A 전원이 인식되면 USB 기기와 팬 헤더가 합계 1.6A 전류 예산을 공유한다. 3A 전원에서는 600mA로 제한된다. 1.6A를 reSpeaker 단독으로 할당하지 않는다. 디스플레이·카메라·CPU까지 가동한 상태에서 부하와 전압을 실측해야 한다.

[Active Cooler](https://www.raspberrypi.com/products/active-cooler/)는 온도 제어식이다. [공식 팬 제어 안내](https://www.raspberrypi.com/documentation/computers/raspberry-pi.html) 기준 기본 설정에서 50°C 아래의 팬 정지는 정상일 수 있다. 팬 단선 여부는 고온에서의 회전과 PWM·회전수 피드백까지 보고 판정한다. 냉각 패드와 고정 핀 손상을 막기 위해 장착 후 반복 탈착을 피한다.

### 화면·카메라·터치

- [Waveshare 제품 정의](https://docs.waveshare.net/4inch_DSI_LCD/)와 [Trixie·Bookworm 연결 안내](https://docs.waveshare.net/4inch_DSI_LCD/Instructions-For-Use/)의 일반형은 480 × 800 세로 패널이다. 설치 설정에서 KMS와 **vc4-kms-dsi-waveshare-panel,4_0_inch**를 사용하며 시스템의 DSI 출력을 가로 800 × 480으로 회전한다. 720 × 720인 C형 설정과 구분한다. [오버레이 명세](https://github.com/raspberrypi/firmware/blob/master/boot/overlays/README)는 패널마다 터치 기본 반전이 설정됨을 명시한다. 화면 회전 후 네 모서리와 중앙을 확인하고 터치가 맞으면 축을 다시 반전하지 않는다.
- [Waveshare 급전 FAQ](https://docs.waveshare.net/4inch_DSI_LCD/FAQ/)에 따라 보드의 DIP가 I2C-0인지 먼저 확인한다. 제조사 예시는 12cm DSI 케이블이며 R3.3은 [Pi Display Cable](https://www.raspberrypi.com/products/display-cable/) 300mm를 선정했다. 실제 보드의 접점 면, 래치, 리비전과 핀 배치를 확인하고 전원이 분리된 상태에서 연결한다.
- [Camera Module 3 Standard](https://www.raspberrypi.com/products/camera-module-3/)는 25 × 24 × 11.5mm, 대각선 화각 75°의 자동초점 카메라다. [공식 카메라 연결 절차](https://www.raspberrypi.com/documentation/accessories/camera-software.html)에 따라 Pi에서 금속 접점은 래치 덮개 반대쪽, 카메라에서 접점은 기판 쪽을 향하게 한다. [Pi Camera Cable](https://www.raspberrypi.com/products/camera-cable/) 300mm를 사용한다. 카메라와 화면용 변환 케이블을 따로 표시한다.
- 설치 설정은 camera_auto_detect=1이다. Pi 5는 정품 카메라 자동 인식이 가능하다. 수동 오버레이가 꼭 필요한 환경에서는 별도 정비 절차에서 자동 인식을 끄고 dtoverlay=imx708,cam0으로 CAM/DISP0을 지정한다. 두 방식이 중복되지 않게 한다. 카메라 목록 확인과 실제 촬영을 구분하고 촬영 전 사용자 허용을 받는다.
- [Adafruit 1374](https://www.adafruit.com/product/1374)는 20 × 28mm AT42QT1010 보드다. [Pi GPIO 문서](https://www.raspberrypi.com/documentation/computers/raspberry-pi.html) 기준 GP17은 물리 11번이며 3.3V 논리를 사용한다. 정수리 안쪽의 실제 수지·도막·접착층과 긴 리드선이 감도에 미치는 영향은 시험해야 한다.

### 오디오·에코

[Seeed 사양과 펌웨어 절차](https://wiki.seeedstudio.com/reSpeaker_usb_v3/)는 USB UAC2, 2마이크, 16kHz, 잡음 억제와 음향 에코 제거(AEC)를 명시한다. [공식 펌웨어 저장소](https://github.com/respeaker/ReSpeaker_Lite)에는 USB v2.0.7이 기재돼 있고 USB 펌웨어로 동시 녹음과 재생이 가능하다. 실제 설치 버전은 확인하지 않았다. XIAO용 I2S 모드와 구분한다. 마이크와 재생 기기를 같은 reSpeaker 보드로 선택하고 음성 재생 중 발화, 끼어들기, 무음, 팬 소음을 따로 시험한다. AEC 지원만으로 케이스 안에서의 에코 억제 성능을 보장할 수 없다.

[Adafruit 3968](https://www.adafruit.com/product/3968)은 40 × 20mm, 4Ω이고 2024-01-22 변경 이력의 신형은 최대 5W로 기재돼 있다. 구형 3W와 리드선 유무를 실물에서 구분한다. [Seeed의 출력 설명](https://wiki.seeedstudio.com/respeaker_lite_faq/#speaker-output-options)은 5W 증폭 스피커 경로와 3.5mm 단자를 구분하며 3.5mm를 꽂으면 JST 출력이 음소거된다. 이 자료만으로 특정 4Ω 부하에서의 연속 허용 출력이나 제3자 스피커 핀 배열을 확정할 수 없다. 보드 리비전별 허용 임피던스·커넥터·극성부터 확인한다. R3.3의 3W 이하는 보수적 사용 목표다. 음량 백분율만으로 실제 출력 전력을 판정하지 않는다.

Seeed v1.1 STEP의 6,178개 꼭짓점 참조를 모두 따라가고 반복 배치된 부품까지 15,948개 점을 조립 좌표로 변환했다. 공식 문서의 86 × 35mm와 모델 꼭짓점 범위는 차이가 난다. 곡면 극값과 실물 공차, 별도 USB·스피커 플러그 외형은 포함되지 않는다. 71mm는 마이크 **패키지** 중심 간격이다. 실제 음향 구멍을 가리는지는 양쪽에 각각 소리를 내며 확인한다.

**기기 안의 USB-C 플러그도 따로 맞춰 봐야 한다.** W2 경로에 맞춰 USB-C 소켓을 왼쪽에 두고 PCB 외곽과 부품 포함 두께의 중심을 A01 기준에 맞췄다. 기판 앞뒤 두 방향에서 H02 안으로 들어가는 보드 꼭짓점은 없었다. 그러나 소켓 끝에서 H02 측면 가이드까지 X축 명목 여유가 약 1.88mm이고, 소켓 외곽 단면을 직선으로 연장하면 두 방향 모두 가이드와 겹쳤다. 이 검사는 플러그 공간을 가늠하기 위한 가정이다. 아래의 Pi 쪽 USB-A 플러그 검사와 구분해 실제 USB-C 외피와 선 꺾임, 후면 정비 공간을 확인한다.

## R3.3 원본 연산 결과

검사 대상은 인수인계의 outputs/R33 폴더다. 보관한 작업본과 배포본의 CSV 및 Python 설계 소스 9개가 일치했다. 원본 코드를 실행하거나 모델을 다시 쓰지 않고 [검사 도구](../hardware/check_r33.py)에서 수치를 대조했다.

| 항목 | 결과 | 범위 |
|---|---|---|
| 시각화 GLB | 86개 부품, 꼭짓점 817,038개, 삼각형 1,620,492개 | 실제 위치 배열과 인덱스 범위 검사. 좌표를 mm로 환산한 조립 범위 약 140.957 × 102.988 × 168.263mm |
| 출력 STL | 본품 8개와 시험편 T00, 삼각형 합계 4,897,096개 | 각각 꼭짓점 기준 연결체 1개. 모든 모서리가 반대 방향으로 한 번씩 짝을 이룸. 체적과 각 축 크기를 mesh.csv 및 audit.csv와 대조 |
| 조립 크기 | **140.965 × 102.998 × 168.277mm** | 머리의 12°·6° 회전과 Z 방향 107mm 이동을 적용해 GLB 출력 부품을 정밀 STL로 교체한 계산. 발 패드 1mm 포함, 시험편과 전원선 제외. 170mm까지 약 1.72mm |
| 조립 간섭 표 | 28개 주요 형상 378쌍. 경계상 분리 324쌍, 기존 표면 표본 검사 54쌍 | GLB로 각 경계 분류를 재확인했다. fit.csv의 표본 침범 최댓값은 0mm다. 기존 54쌍의 표본 거리 함수를 재실행하지 않았다. |
| 이동 경로 | LCD 177개 위치와 M2.5 축 4개, USB 오디오·전원 플러그 각각 41개 위치 | insertion.csv 및 plug-fit.csv에서 좌표·완전성·침범 기록을 대조했다. LCD와 플러그는 아래 별도 연속 경로 시험도 수행했다. |
| SCAD·소스 | 부품 선택 9종, 회전 5곳, 타공 중심·지름·개수와 공용 통로, 전원 베젤 | model.py, geom.py, assembly.py, fit.py, pathcheck.py, air.py, export3.py의 좌표·검사 방식을 대조했다. OpenSCAD F6는 실행하지 않았다. |

### 삽입 경로

직선 이동하는 상자의 시작부터 끝까지 차지하는 전체 영역과 STL 삼각형을 분리축으로 대조했다. 아래 여유는 상자를 각 축의 양쪽으로 같은 값만큼 늘렸을 때 첫 접촉에 이르는 거리다. 출력 오차와 도막, 조립 오정렬을 반영하지 않았다.

| 움직이는 가정 형상 | 상대 형상 | 최소 여유 |
|---|---|---:|
| LCD 104.37 × 13 × 65.44mm, 후면에서 넣기 | H01 | 0.569mm |
| 같은 LCD를 아래로 10.35mm 이동 | H01 | 0.838mm |
| 같은 LCD를 표시창 쪽으로 밀기 | H01 | 0.240mm |
| 전원 외피 15 × 25 × 9mm | B02와 B03 | 0.305mm |
| USB 오디오 ㄱ자 외피 9.3 × 14 × 10mm | B02 | 0.821mm |

LCD 결과는 두께 13mm 상자와 H01에만 해당한다. 조립 마지막에 붙이는 H03·H04와 실제 돌출부의 간섭 가능성은 문서 앞부분에서 별도로 다뤘다. B03 개구부 17.4 × 11.4mm는 모서리가 둥글어 폭·높이의 단순 차이보다 삽입 여유가 작다.

### 케이블

assembly.py의 W0~W4는 배선 중심선이다. 실제 핀과 굽힘 곡선의 위치를 보증하지 않는다. 머리와 몸통 사이의 공용 통로는 36 × 15mm, 모서리 반경 5mm이다. 아래 통로 여유는 머리 좌표계 Z = −52mm 단면에서 **중심선부터 가장 가까운 벽까지**의 거리다.

| 경로 | 중심선 길이 | 부품표 후보 길이 | 통로 여유 |
|---|---:|---:|---:|
| W0 DSI | 109.6mm | 300mm | 5.46mm |
| W1 CSI | 151.6mm | 300mm | 4.43mm |
| W2 USB 오디오 | 156.3mm | 약 200mm | 4.89mm |
| W3 GPIO | 143.0mm | 실측 | 5.46mm |
| W4 스피커 | 21.7mm | 실측 | 머리 안에서 연결 |

그려진 원형 선의 반지름은 0.91mm다. 실제 FPC의 폭·보강판·회전과 플러그 크기는 훨씬 큰 영향을 준다. [공식 200mm Display Cable 참고도](https://pip-assets.raspberrypi.com/categories/903-flexible-printed-circuit-fpc-cable-for-display-and-camera/documents/RP-008145-DS-1-mini-display-cable-200mm-reference-drawing.pdf)는 15핀 단부 폭 16mm, 22핀 단부 폭 11.5mm를 표시한다. **선정한 300mm 실물은 별도 측정**한다. 중심선 차이만큼 남는 길이는 조립·정비 여유와 굽힘에 분산하고 날카로운 접힘, 팬 흡입구 침범, 나사에 눌리는 구간이 없는지 확인한다.

### 타공과 열

SCAD의 각 홀 중심과 지름을 대조하고 몸통 B02·B03, 머리 H01·H02·H05 STL을 원본의 후면 영역 조건으로 투영했다. 0.05mm 격자의 유효 개구 면적은 open_area.csv와 0.01mm² 이내에서 일치했다.

| 위치 | 개수 × 지름 | 설계 면적 | 다시 계산한 투영 면적 |
|---|---:|---:|---:|
| 몸통 통풍 | 183 × 2.3mm | 760.32mm² | 729.373mm² |
| 머리 통풍 | 142 × 2.2mm | 539.79mm² | 532.197mm² |
| 마이크 | 90 × 2.1mm | 311.72mm² | 306.933mm² |
| 스피커 | 109 × 2.2mm | 414.34mm² | 407.993mm² |

도막, 실내 공기 흐름, 실제 배선과 부품의 가림, 소음은 이 표에서 알 수 없다.

## 검사 재현

Python 3.11 이상에서 프로젝트 루트를 기준으로 실행한다. 첫 명령은 동봉한 BOM·배선·전면창만 읽는다. 두 번째부터는 인수인계의 원본 위치에 맞춰 경로를 바꾼다.

~~~sh
python -B -X utf8 hardware/check_r33.py
python -B -X utf8 hardware/check_r33.py "../outputs/R33"
python -B -X utf8 hardware/check_r33.py "../outputs/R33" --panel-zip official --audio-step official --strict-fit
~~~

- 전체 검사 시 원본 파일 32개의 상대경로와 SHA-256으로 만든 집합 해시를 먼저 확인한다. 원본의 압축 파일이나 CAD는 소스 패키지에 중복 수록하지 않는다. --quick은 STL 위상·통풍 투영·연속 삽입 재계산을 생략한다.
- official을 명시하면 [Waveshare ZIP](https://www.waveshare.net/w/upload/a/a5/4inch_DSI_LCD_3D.zip)과 [Seeed v1.1 STEP](https://files.seeedstudio.com/wiki/respeakerv3/ReSpeakerLitev1.1.step)을 메모리에서만 읽고 해시를 확인한다. 오프라인에서는 official 자리에 해당 파일의 로컬 경로를 지정한다. 다른 버전은 자동으로 해석하지 않는다.
- 결과는 표준 출력 JSON으로 제공한다. 기본 종료 코드 0은 지정한 계산이 완료됐다는 뜻이다. 파일 손상과 검사 오류는 1이다. --strict-fit은 LCD 간섭 후보나 마스크 가림이 있으면 2로 끝난다. **이번 제조사 비교 결과는 2, 기구 검토 필요**다. 실제 조립 합격은 별도로 판정한다.

## 실물 인수 순서

1. 전원을 분리하고 실제 리비전·방향과 단자 표기를 대조한다. T00 시험편, 인서트, 저두 나사, 5mm 스페이서, 수지와 도막을 시험한다. 원본의 저상 플러그보다 크면 억지로 끼우지 않는다.
2. H01과 LCD, H03·H04, FPC 및 가림판을 접착 없이 가조립한다. 앞면 유리·고정 바·렌즈·돌출부 사이 간격과 양쪽 조립 방향을 실측한다. 카메라 투명창 가장자리에는 약 0.85mm만 남는다. 간섭이 있으면 통전 전에 해소한다.
3. H02·H05, 스피커, 마이크, GPIO 센서를 임시 배치한다. USB-A·USB-C 플러그를 끝까지 끼울 수 있는지, 전원선과 SD카드, 팬 헤더의 정비 공간이 있는지 확인한다. 전원 극성·단락과 내부 이중 급전 여부를 점검한다.
4. 확인된 단일 전원으로 기동해 흰색·검정·민트색과 800 × 480 격자, 모서리·중앙 터치, GPIO 터치, 동의 후 카메라 시야·초점·반사, 스피커 저음량과 마이크 동시 녹음을 점검한다. 네트워크 비연결 기동과 재연결을 따로 확인한다.
5. 덮개를 닫은 채 냉간 부팅부터 30분 이상 온도가 안정될 때까지 화면·음성·네트워크 및 동의한 카메라 부하를 함께 시험한다. 실내 온도, CPU 온도, 팬 상태, 저전압과 클록 제한 이력, 외장과 전원 커넥터 온도를 기록한다. 정비 시 vcgencmd measure_temp와 vcgencmd get_throttled를 함께 본다. 이상 발열·변형·저전압·재부팅·열 제한이 있으면 사용을 멈추고 원인을 확인한다.
6. 도장과 패드를 포함한 최종 높이 170mm 이하, 흔들림·들뜸·통풍구 막힘이 없음을 확인한 후 마감한다. 배선을 바꿀 때는 정상 종료 후 전원을 분리한다.

## Raspberry Pi OS 장치 트리 대조

1.0.3의 [장치 트리 검사 기록](../evidence/1.0.3/boot/device-tree.json)은 Pi OS에 든 ARM64 dtmerge와 fdtget으로 Pi 5 보드 파일을 읽은 결과다. 이미지의 overlay_map.dtb에서 bcm2712에 대한 vc4-kms-v3d가 vc4-kms-v3d-pi5로 매핑됨을 확인하고 일반형 4_0_inch를 합쳤다. Camera Module 3을 자동 감지했을 때를 확인하기 위해 imx708,cam0 오버레이를 **검사용 복사본**에만 더했다. 배포 config.txt는 camera_auto_detect=1을 유지한다.

| 파일 | 병합 결과 |
| --- | --- |
| bcm2712-rpi-5-b.dtb | 경고 없이 DSI1과 CSI0 활성, 두 제어 버스 구분 |
| bcm2712d0-rpi-5-b.dtb | 경고 없이 같은 연결 확인 |
| bcm2712-d-rpi-5-b.dtb | 공급된 DTB의 호환 문자열은 brcm,bcm2712-d0다. dtmerge가 no matching platform found 경고를 반환했고 종료 코드는 0이었다. 병합 결과의 노드는 동일했다. 실제 펌웨어가 선택한 보드 파일과 화면 동작은 실기에서 재확인한다. |

세 결과 모두 DSI1의 waveshare,4.0inch-panel과 goodix,gt911, CSI0의 sony,imx708 및 dw9817 포커스 드라이버 연결을 확인했다. Goodix 입력의 원시 규격은 800×480이고 오버레이에 축 교환과 X축 반전이 있다. 여기에 labwc의 90° 또는 270° 표시 회전과 대응하는 libinput 행렬만 사용한다. 제조사 리비전이 다르면 실제 모서리 오차를 먼저 확인한다.

빌더의 가상 디스크가 남아 있는 Linux 환경에서 아래 선택 검사를 사용한다. 실제 카메라와 디스플레이를 감지하는 검사는 별도로 진행해야 한다.

~~~bash
python3 -B builder/device_tree.py --work /work/momo-01 --output dt-verified.json
~~~
