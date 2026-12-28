# 대기 표정 렌더링 비교

동일한 호스트 또는 같은 ARM64 가상 환경에서 직전 v1.0의 Qt 대기 얼굴과 현재 Rust 대기 얼굴을 교대로 그립니다. 프로그램 전체 성능, 실물 디스플레이의 FPS, 네트워크 지연이나 CPU 절전율을 측정하는 도구는 아닙니다.

- 800×480 메모리 버퍼와 단일 렌더 스레드, 일정한 시계와 고정 시선으로 위아래 호흡 동작을 재현합니다. 무작위 눈 깜빡임은 끕니다.
- 매 회 30프레임을 준비하고 300프레임을 기록합니다. 순서는 매번 Qt·Rust와 Rust·Qt를 교대합니다. 시작 시간과 창 표시, 화면 전송, 파일 처리와 글꼴 로드는 측정에서 제외합니다.
- 기존 `v1.0` 태그 소스와 PySide6는 비교 대상을 실행하는 경우에만 사용합니다. 새 이미지에 이전 앱을 설치할 필요가 없습니다.

~~~bash
cargo build --manifest-path rust/panel/Cargo.toml --locked --release --example face_bench
python3 -B tests/performance/compare_faces.py \
  --rust rust/panel/target/release/examples/face_bench \
  --reference ../checkout-v1.0 --output ./face-timing.json --rounds 16
~~~

환경 변수 `CARGO_TARGET_DIR`가 있다면 실행 파일 경로를 그 디렉터리로 바꾸세요. Windows에서는 파일 이름에 `.exe`가 붙습니다. ARM64 측정은 두 렌더러가 같은 에뮬레이터와 CPU 조건을 사용하도록 기존 v1.0의 일회용 가상 기기에서 실행했습니다. [1.0.2 PC 결과](../../evidence/rust-face-1.0.2.json)는 현재 패널을 측정했습니다. [1.0.1 PC 기록](../../evidence/rust-face-benchmark.json)과 [이전 ARM64 가상 실험](../../evidence/arm-compare.json)은 이전 구현의 비교 기록입니다.
