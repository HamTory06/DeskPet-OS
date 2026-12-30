# 시험 자료 읽기

[1.0.2 시험 보고서](../TEST_REPORT.md)에서 각 시험의 조건과 한계를 확인할 수 있습니다. 원본 이미지의 압축 해제 SHA-256은 `287e63f52020178a772cdfc4a3d8d5f0ebc6db16dc2e423dd8a5f3e1745abf78`입니다. 가상 ARM64 실행은 실물 하드웨어 확인과 구분합니다.

## 1.0.2

| 확인할 내용 | 권장 자료 |
|---|---|
| 카드 내부의 파일·계정·권한 | [이미지 검사](audit-final.json), [패키지 목록](packages-final.json), [Imager 선택 화면](imager-2.1.png) |
| 부팅·재부팅과 복구 | [ARM64 전체 흐름](arm64-checks.json), [Pi 5 커널](pi-kernel.json), [정전 실험](arm64-powercut.json) |
| 배포 XZ의 동작 | [세 크기별 부팅과 재부팅](vm/vm-release.json), [처음 세 화면의 실행기 검사](vm-host-suite.json), [현재 검사 도구](vm-host.json), [부팅 로고 확인](vm/splash-recheck.json), [세로형](vm/vm-720x1280-viewer.json), [울트라와이드](vm/vm-2560x1080-viewer.json) |
| 로컬 모델 | [ARM64 설치본](openbot/arm64-installed.json), [Windows 배포 ZIP](openbot/windows-package.json), [권한 처리](openbot/windows-private-desktop.json) |
| Rust 회귀 시험 | [Windows](rust-windows-tests.json), [ARM64](rust-arm-tests.json), [두 경로의 빌드 비교](rust-rebuild.json), [오프라인 재빌드](rebuild/offline-kit.json) |
| 모니터 크기 | [Windows 실제 창](screens/windows-resize.json), [1시간 대조](screens/windows-control-1h.json), [정적 렌더 측정](screens/render-summary.json), [KMS와 가상 터치](display/aspect-final-summary.json) |
| 모모와 화면 비율 | [기기 내부 전환 및 추론](display/with-openbot.json), [명령과 비율 검사](screens/ratio-tests.json) |
| 네트워크와 오디오 | [가상 무선](arm64-radio.json), [오디오 루프백](arm64-alsa.json), [공개 검색](public-search-1.0.2.json), [공개 검색 반복](public-search-repeat.json) |
| 대기 얼굴 속도 | [Windows 메모리 렌더](rust-face-1.0.2.json) |

`screens/files.jsonl`은 검사에 쓴 원본 PNG 전체의 측정 기록입니다. 저장소에는 대표 화면만 포함합니다. 정적 렌더로 확인한 배치와 실제 게스트에서 터치하고 전환한 결과는 별도로 읽으세요. 모델 시험의 질문과 보존된 메모·설정은 모두 시험용 데이터입니다.

## 배포 후 확인

[장시간 시험 보고서](../docs/ENDURANCE.md)에서 Windows 창 응답과 ARM64 반복 작업, GitHub 배포본을 새로 내려받은 시험의 조건과 수치를 확인하세요. [기본 파일 15개](endurance/release-downloads.json)의 검증값과 다운로드한 파일을 이용한 [가상 재부팅 기록](endurance/vm-1280x720.json)도 보존했습니다.

## 이전 시험과 공통 자료

- `xz-boot/`와 `touch/`는 앞선 버전의 부팅과 터치 기록입니다. 이번 배포본의 검증은 위 표의 `vm/`과 `display/`를 사용합니다.
- `arm-compare.json`, `rust-face-benchmark.json`, `rust-public-mcp.json`, `rust-llm-*.json`, `rust-local-llm.json`, `ota-guard-stress.log`는 이전 빌드의 비교 자료입니다. 해당 파일의 소스·실행 파일 검증값을 이번 빌드에 적용하지 마세요.
- `audio/`의 사전 시험 및 `wake-measurements.json`은 초기 오디오 검토와 합성 호출어 시험입니다. 카메라·센서와 실제 목소리의 동작은 확인하지 않았습니다.
- `r33.json`은 변경하지 않은 R3.3 설계에 대한 검토입니다. `device-tree.json`은 동일한 기반 시스템에서의 장치 트리 분석입니다. 둘 모두 실물 조립을 대신하지 않습니다.
