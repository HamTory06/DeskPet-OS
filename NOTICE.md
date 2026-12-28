# 구성 요소 고지

DeskPet OS 1.0은 Raspberry Pi OS Lite 64비트를 바탕으로 만든 사용자 맞춤 이미지입니다. 하드웨어 및 제품 이름은 호환 대상을 식별하기 위한 표기입니다. 보드·화면·AI 서비스 사업자와의 제휴나 공식 인증을 의미하지 않습니다.

- 이미지 안에 배포판이 제공하는 패키지별 저작권·라이선스 자료를 유지했습니다. 설치된 구성은 `/usr/share/doc`에서, 원본 이미지와 추가 패키지의 주소·버전·검증값은 빌더의 `lock.json`, `host-noble.json`에서 확인할 수 있습니다. VM 도구의 패키지 목록은 `vm-viewer/packages.json`에 있습니다.
- 모모에 포함한 Rust 크레이트는 `licenses/components.json`에 대상과 라이선스 표기를 기록합니다. `THIRD_PARTY.txt`에 해당 원문을 모았고 같은 원문은 해시로 연결했습니다. `RUST-LIBRARY.txt`는 Rust 표준 라이브러리 고지 원문입니다. Pi에서는 `/opt/deskpet/current/licenses`, Windows에서는 시뮬레이터 옆의 `licenses`에서 확인하세요. 소스 빌드 시 Cargo가 받아 검증한 크레이트와 rust-docs에서 다시 만듭니다.
- Phosphor Icons 2.1.1의 일부 경로를 화면에 맞춰 사용했습니다. 아이콘과 중국어 입력용 Pinyin 데이터의 MIT 고지 원문은 각각 `Phosphor-LICENSE.txt`, `Pinyin-LICENSE.txt`, `Pinyin-data-LICENSE.txt`입니다. 소스에는 `rust/panel` 아래에 동봉합니다.
- SQLite는 [공개 도메인 고지](https://sqlite.org/copyright.html)를 따릅니다. OpenSSL, Linux, labwc, ALSA, NetworkManager와 Qt를 사용하는 별도 Imager 등은 각 프로젝트의 조건을 따릅니다. Imager와 성능 비교에 사용한 과거 UI 구현은 새 모모 프로그램에 내장하지 않았습니다.
- [CopilotKit OpenBot](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a)의 공개 LangGraph 엔진과 개인 비서 역할을 수정해 사용합니다. MIT 원문은 `rust/agent/OPENBOT-LICENSE.txt` 및 앱의 라이선스 폴더에 있습니다. 엔진과 Node.js의 고지, 고정 소스 목록 및 의존성 저작권 표기는 이미지의 `/opt/deskpet-openbot`에 따로 보관합니다. CopilotKit Intelligence와 기업용 관리 서비스는 배포하지 않습니다.
- [Qwen3 0.6B GGUF](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/23749fefcc72300e3a2ad315e1317431b06b590a)의 Q8_0 가중치는 Apache-2.0입니다. [llama.cpp](https://github.com/ggml-org/llama.cpp/releases/tag/b13743)에서 CPU 전용 서버를 빌드했습니다. 모델과 런타임의 고지는 이미지의 `/opt/deskpet-model/licenses`와 모델 압축 파일에 들어 있습니다. 모델 가중치는 설치 이미지, 별도 모델 팩 및 오프라인 재빌드 묶음에만 포함합니다.
- 사용자 제공 DeskPet R3.3 CAD 원본, 기존 사용자 자료, 실계정 자격증명, 음성·사진은 별도 보관 대상입니다. 기능 설명용 화면과 가상 시험 자료는 시험 프로필에서 생성했습니다.
- 출시용 Windows 실행 파일에는 별도 상업용 코드 서명 인증서를 적용하지 않았습니다. 릴리스 해시 확인과 장치의 Ed25519 앱 업데이트 서명은 별개입니다.

개인 보관을 위해 만든 비공개 배포물입니다. 외부에 재배포하려면 해당 패키지의 라이선스, 소스 제공 조건과 하드웨어 자료의 사용 범위를 먼저 검토하세요.
