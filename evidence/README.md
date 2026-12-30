# 시험 자료 읽기

## 1.0.5

[현재 시험 보고서](../TEST_REPORT.md) · [조작 방법](../docs/AGENT.md) · [언어별 명령표](../docs/COMMANDS.md) · [설치 안내](../README.md)

설치 이미지의 압축 해제 SHA-256은 `18a869510641b96117d8d0b5ed5039b7284b4e96b912a6720e96691d388e55ed`입니다. 소스 루트에서 `python3 -I -B -S tests/agent_qa/check_reports.py`를 실행하면 아래의 설정·수첩·알림·로컬 연결 관측값을 다시 대조할 수 있습니다. [직접 부팅해 시험하는 방법](../tests/agent_qa/README.md)에는 필요한 입력 파일과 실행 조건이 있습니다.

| 확인할 내용 | 1.0.5 자료 |
|---|---|
| 설정과 동작 구분 | [등록 목록](os-catalog.json), [실행 범위와 소스 해시](1.0.5/agent/access.json), [4개 언어로 설정 요청 거부와 상태 조회](1.0.5/agent/permissions.json), [독립 반복 검사](1.0.5/agent/permissions-repeat.json) |
| 실제 앱 화면 | [기기에서 바꾼 음량 읽기](1.0.5/agent/work/06-volume-read.png), [메모 저장과 다시 열기](1.0.5/agent/work/receipt.json), [모모에게 요청](1.0.5/agent/alerts/05-unread.png), [취소와 재요청](1.0.5/agent/alerts/receipt.json) |
| 수첩과 알림 | [언어별 수첩 60건](1.0.5/agent/notebook/summary.json), [추가 대화와 화면 이동](1.0.5/agent/interaction/summary.json), [승인 중 새 알림](1.0.5/agent/interaction/alerts.json), [권한과 취소](1.0.5/agent/interaction/privacy.json), [세 번 부팅한 수첩](1.0.5/planner/receipt.json), [Windows 선알림](1.0.5/reminder/panel-1907.json), [ARM64 정시 표시](1.0.5/reminder/timed/result.json), [시각 경과 후 복구](1.0.5/reminder/late/catch-up.json) |
| AI 연결 | [내장 OpenBot](1.0.5/openbot/openbot-arm.json), [Windows 로컬 모델](1.0.5/openbot/agent-qwen.json), [3가지 연결 코드와 모의 서버](1.0.5/agent/adapter/summary.json), [공개 MCP 검색](1.0.5/openbot/public-search.json) |
| 해상도와 입력 | [처음부터 설치 이미지 사용](1.0.5/setup/receipt.json), [가상 기기 8종](1.0.5/vm/summary.json), [모드 적용과 조회](1.0.5/display/summary.json), [큰 화면 표시 응답 전후](1.0.5/display/response-times.json), [화면별 20분 반복](1.0.5/display/held.json), [다국어 터치](1.0.5/languages/summary.json), [Windows 세로 화면](1.0.5/resize/report.json), [가로 화면](1.0.5/resize/wide.json), [추가 크기 비교 96장](1.0.5/resize/observed-modes.json), [화면 2,076장](1.0.5/screens/render-summary.json), [VM 도구](vm-host.json) |
| 부팅과 복구 | [카드 구성](1.0.5/audit-final.json), [기기 식별과 재시작](1.0.5/boot/arm64-checks.json), [Pi 5용 커널](1.0.5/boot/pi-kernel.json), [Imager 선택 화면](1.0.5/boot/imager-public.png), [이전 버전에서 전환](1.0.5/boot/app-transition.json), [가상 전원 중단](1.0.5/boot/powercut.json) |
| 주변장치 시험 | [장치 트리](1.0.5/boot/device-tree.json), [ALSA 루프백 5회](1.0.5/boot/alsa-runs.json), [무선망 모의 장치 3회](1.0.5/boot/radio-runs.json) |
| 소스와 빌드 | [Windows](1.0.5/test-win/index.json), [ARM64](1.0.5/arm-tests.json), [Clippy](1.0.5/lint.json), [네이티브 재빌드](1.0.5/native-rebuild.json), [오프라인 재빌드](1.0.5/rebuild/offline-kit.json), [두 카드의 차이](1.0.5/rebuild/comparison.json), [소스와 서명](1.0.5/rebuild/source-verification.json) |
| 연속 실행 | [ARM64 241주기](1.0.5/endurance/arm64-analysis.json), [시계와 실제 경과 시간](1.0.5/endurance/clock.json), [Windows 가로 시작](1.0.5/endurance/windows/analysis.json), [세로 시작](1.0.5/endurance/windows-portrait/analysis.json) |

## 1.0.4

[1.0.4 시험 보고서](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/TEST_REPORT.md) · [1.0.4 설치 안내](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/README.md) · [당시 설정 명령 목록](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/evidence/os-catalog.json) · [VM 도구](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/evidence/vm-host.json) · [고지와 원본](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.4/docs/SOURCES.md)

1.0.4의 원시 이미지 SHA-256은 `69c31c8a0c8d295111fbf4543cf7162739a731b4bb788cc6d89801a7815cbd6e`입니다.

| 범위 | 확인 자료 |
|---|---|
| 새 화면 크기 | [가로와 세로](1.0.4/display/summary.json), [세로 반복 검사](1.0.4/display/tall-repeat.json), [가상 기기 8개](1.0.4/vm/summary.json), [실제 Windows 앱 창](1.0.4/resize/report.json) |
| 5120픽셀 경계와 회귀 | [그린 화면 2,076장](1.0.4/screens/render-summary.json), [이전 화면과 비교](1.0.4/matched-frames.json), [추가 크기 96장](1.0.4/resize/observed-modes.json) |
| 카드 구성과 복구 | [공개 설치 목록](1.0.4/boot/imager-public.png), [실제 커널](1.0.4/boot/pi-kernel.json), [원시 카드](1.0.4/audit-final.json), [업데이트와 복귀](1.0.4/boot/app-transition.json), [전원 차단 모의](1.0.4/boot/powercut.json) |
| OpenBot과 외부 검색 | [내장 엔진](1.0.4/openbot/openbot-arm.json), [공개 MCP 전환](1.0.4/openbot/public-search.json), [고지와 서명된 소스 검사](1.0.4/rebuild/source-verification.json) |
| 오프라인 사용 | [한글 자판·내장 모델](1.0.4/setup/receipt.json), [일정](1.0.4/planner/receipt.json), [언어별 실행](1.0.4/languages/summary.json), [선알림](1.0.4/reminder/quick/result.json), [화면 재시험](1.0.4/reminder/buffered/result.json), [Windows 알림](1.0.4/reminder/windows.json) |
| Windows 자판과 연속 입력 | [가상 클릭 순서](1.0.4/resize/pointer-input.json), [비율 재시험](1.0.4/resize/regression.json), [15시 25분](1.0.4/reminder/panel-1525.json), [15시 30분](1.0.4/reminder/panel-1530.json) |
| 검증 자료 | [독립 빌드](1.0.4/native-rebuild.json), [오프라인 재빌드](1.0.4/rebuild/offline-kit.json), [공개용 고지 변경](1.0.4/rebuild/public-notices.json), [카드별 차이](1.0.4/rebuild/comparison.json), [ARM64 시험](1.0.4/arm-tests.json) |
| 장시간 실행 | [가상 ARM64](1.0.4/endurance/arm64-analysis.json), [Windows](1.0.4/endurance/windows/analysis.json), [첫 고정 크기 중단](1.0.4/endurance/windows-first.json) |

## 1.0.3

[1.0.3 시험 보고서](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.3/TEST_REPORT.md)와 [설치 안내](../README.md)에서 대상 버전과 조건을 확인하세요. 화면은 전용 프로그램에서 캡처했습니다. 강제 중단과 복구를 포함한 ARM64 검사는 가상 환경에서 진행했습니다.

[패키지별 고지와 원본](../docs/SOURCES.md)은 [소스 지도](distribution/source-map.json)와 [원본 묶음 명세](distribution/all-assets.json)에서 확인할 수 있습니다.

공개 후 [다시 받은 파일의 검증 요약](1.0.3/public/summary.json)과 [원본 해시](1.0.3/public/downloads.json), [가상 부팅](1.0.3/public/vm.json)은 1.0.4 소스에 추가했습니다.

1.0.3의 원시 이미지 SHA-256은 `145ee684262f5878a87f1e0015f103c641d766b0280615ee367295322176238b`입니다. 1.0.3의 자료는 아래 전용 폴더를 기준으로 읽으세요. 공통 명령 목록과 가상 부팅 도구는 같은 버전의 소스 트리에 있습니다.

| 확인할 내용 | 자료 |
|---|---|
| 카드와 부팅 | [파티션·파일](1.0.3/audit-final.json), [부팅 검사](1.0.3/boot/arm64-checks.json), [Pi 5 커널](1.0.3/boot/pi-kernel.json), [장치 트리](1.0.3/boot/device-tree.json), [Imager](1.0.3/boot/imager-2.1.png) |
| 첫 설정과 내장 대화 | [화면 입력](1.0.3/setup/receipt.json), [ARM64 모델](1.0.3/openbot/openbot-arm.json), [Windows 모델](1.0.3/openbot/agent-qwen.json), [승인과 거부](1.0.3/openbot/agent-qa.json) |
| 일정과 타이머 | [한글 입력과 재시작](1.0.3/planner/receipt.json), [시간 변경](1.0.3/planner/08-move.png), [알림](1.0.3/planner/16-alert.png) |
| 모니터와 터치 | [회전과 모드 변경](1.0.3/display/summary.json), [모델과 화면 비율](1.0.3/display/combined.json), [가상 기기 여섯 크기](1.0.3/vm/summary.json), [1.0.3 VM 도구](https://github.com/HamTory06/DeskPet-OS/blob/v1.0.3/evidence/vm-host.json), [Windows 창](1.0.3/resize/report.json) |
| 이미지 복구와 입출력 | [정전 모의](1.0.3/boot/powercut.json), [가상 Wi-Fi](1.0.3/boot/radio.json), [가상 ALSA](1.0.3/boot/alsa.json), [공개 MCP](1.0.3/openbot/public-search.json) |
| 빌드와 회귀 시험 | [네이티브 빌드 비교](1.0.3/native-rebuild.json), [ARM64](1.0.3/arm-tests.json), [Windows](1.0.3/test-win/index.json), [화면 렌더](1.0.3/screens/render-summary.json), [다국어](1.0.3/local-ui/measurements.json) |

[압축 이미지에서 재현한 입력](1.0.3/setup/xz-receipt.json)과 [원시 이미지와의 화면 비교](1.0.3/setup/paired-checks.json), [네 언어 추천 명령](1.0.3/languages/summary.json), [1.0.2에서 갱신하고 복귀한 기록](1.0.3/boot/app-transition.json)을 함께 볼 수 있습니다. [별도 빌드](1.0.3/rebuild/offline-kit.json)와 [77,125개 항목 대조](1.0.3/rebuild/comparison.json), [패키지 혼합 거부](1.0.3/rebuild/mixed-packages.json)도 공개합니다.

1.0.3의 [20시간 Windows 응답](1.0.3/endurance/windows/analysis.json), [ARM64 주기별 확인](1.0.3/endurance/arm64-analysis.json), [가상 시계와 호스트 시간 대조](1.0.3/endurance/clock.json), [반복 작업과 대기 비교](1.0.3/endurance/memory/pair.json)와 [계측 결과](1.0.3/endurance/memory/trace-analysis.json)를 분리했습니다. [간격을 줄인 선알림 확인](1.0.3/reminder/quick/result.json)은 시계 조작 없이 가상 카드를 네 번 부팅한 결과입니다.

[전날 등록한 알림](1.0.3/reminder/overnight/catch-up.json)은 다음 날 부팅했을 때 복원됐습니다. [정시 화면 측정 중단](1.0.3/reminder/overnight/timing-attempt.json)은 이 결과와 분리합니다.

## 1.0.2

[1.0.2 시험 보고서](https://github.com/HamTory06/DeskPet-OS/blob/2fac84a7b64346f93daf6f1d1ed635a1bc652f51/TEST_REPORT.md)에서 각 시험의 조건과 한계를 확인할 수 있습니다. 원본 이미지의 압축 해제 SHA-256은 `287e63f52020178a772cdfc4a3d8d5f0ebc6db16dc2e423dd8a5f3e1745abf78`입니다. 가상 ARM64 실행은 실물 하드웨어 확인과 구분합니다.

| 확인할 내용 | 권장 자료 |
|---|---|
| 카드 내부의 파일·계정·권한 | [이미지 검사](audit-final.json), [패키지 목록](packages-final.json), [Imager 선택 화면](imager-2.1.png) |
| 부팅·재부팅과 복구 | [ARM64 전체 흐름](arm64-checks.json), [Pi 5 커널](pi-kernel.json), [정전 실험](arm64-powercut.json) |
| 배포 XZ의 동작 | [세 크기별 부팅과 재부팅](vm/vm-release.json), [처음 세 화면의 실행기 검사](vm-host-suite.json), [1.0.2 후속 검사 도구](https://github.com/HamTory06/DeskPet-OS/blob/2fac84a7b64346f93daf6f1d1ed635a1bc652f51/evidence/vm-host.json), [부팅 로고 확인](vm/splash-recheck.json), [세로형](vm/vm-720x1280-viewer.json), [울트라와이드](vm/vm-2560x1080-viewer.json) |
| 로컬 모델 | [ARM64 설치본](openbot/arm64-installed.json), [Windows 배포 ZIP](openbot/windows-package.json), [권한 처리](openbot/windows-private-desktop.json) |
| Rust 회귀 시험 | [Windows](rust-windows-tests.json), [ARM64](rust-arm-tests.json), [두 경로의 빌드 비교](rust-rebuild.json), [오프라인 재빌드](rebuild/offline-kit.json) |
| 모니터 크기 | [Windows 실제 창](screens/windows-resize.json), [1시간 대조](screens/windows-control-1h.json), [정적 렌더 측정](screens/render-summary.json), [KMS와 가상 터치](display/aspect-final-summary.json) |
| 모모와 화면 비율 | [기기 내부 전환 및 추론](display/with-openbot.json), [명령과 비율 검사](screens/ratio-tests.json) |
| 네트워크와 오디오 | [가상 무선](arm64-radio.json), [오디오 루프백](arm64-alsa.json), [공개 검색](public-search-1.0.2.json), [공개 검색 반복](public-search-repeat.json) |
| 대기 얼굴 속도 | [Windows 메모리 렌더](rust-face-1.0.2.json) |

`screens/files.jsonl`은 검사에 쓴 원본 PNG 전체의 측정 기록입니다. 저장소에는 대표 화면만 포함합니다. 정적 렌더로 확인한 배치와 실제 게스트에서 터치하고 전환한 결과는 별도로 읽으세요. 모델 시험의 질문과 보존된 메모·설정은 모두 시험용 데이터입니다.

## 1.0.2 배포 후 확인

[장시간 시험 보고서](../docs/ENDURANCE.md)에서 Windows 창 응답과 ARM64 반복 작업, GitHub 배포본을 새로 내려받은 시험의 조건과 수치를 확인하세요. [기본 파일 15개](endurance/release-downloads.json)의 검증값과 다운로드한 파일을 이용한 [가상 재부팅 기록](endurance/vm-1280x720.json)도 보존했습니다.

## 이전 시험과 공통 자료

- `xz-boot/`와 `touch/`는 앞선 버전의 부팅과 터치 기록입니다. 현재 배포본은 위 1.0.5 표의 `1.0.5/vm/`과 `1.0.5/display/`를 참조하세요.
- `arm-compare.json`, `rust-face-benchmark.json`, `rust-public-mcp.json`, `rust-llm-*.json`, `rust-local-llm.json`, `ota-guard-stress.log`는 이전 빌드의 비교 자료입니다. 해당 파일의 소스·실행 파일 검증값을 이번 빌드에 적용하지 마세요.
- `audio/`의 사전 시험 및 `wake-measurements.json`은 초기 오디오 검토와 합성 호출어 시험입니다. 카메라·센서와 실제 목소리의 동작은 확인하지 않았습니다.
- `r33.json`은 변경하지 않은 R3.3 설계에 대한 검토입니다. `device-tree.json`은 동일한 기반 시스템에서의 장치 트리 분석입니다. 둘 모두 실물 조립을 대신하지 않습니다.
