# 원본과 호환성

2026-12-28 기준 프로젝트의 이전 배포물에서 재사용할 코드를 골랐다. 원본은 수정하지 않았다. 아래 값은 실제 파일의 SHA-256이다.

| 파일 | SHA-256 |
| --- | --- |
| DeskPet-PC-0.4.0-Windows.zip | eae131e1b58be554ffa68e7f917cc8511fa1f0f19e43288740f56a2c06e6a025 |
| DeskPet-PC-0.4.0.pyz | 94f696063a5cbb049365e769967a1b62b9999c3e60b7ab7679378050da9701e7 |
| DeskPet-OS-0.2.zip | 59bcca1753820934ddaa04997d517b07c77480cb945bb430f9a695fd41657242 |
| DeskPet-R3.3.zip | ad764e4790d6dad0b8a6ac53379e609b8833201d9012c85e299bfaa7ff0390c1 |
| BOM.csv | 82df68dcb1d44891f97e104382acd9d7aeb5a540e7c590ef4690e1dd1420c144 |
| wiring.csv | c87b6d69c6f0cefe03a4cb5cd17ff7e4065de172cf6a4b5bd881422b3e399d9c |

ZIP CRC와 PC ZIP 내부 pyz 원본의 동일성, 5개 Python 모듈과 PC 작업본의 일치, R3.3 ZIP 내부 BOM·배선의 일치를 확인했다. 3D 제작 원본은 기존 R3.3 패키지에 두고 OS 소스에는 장치 검증용 표와 전면 창 형상만 복사했다.

- PC 0.4.0의 한국어 요청 규칙, 수첩 DB·도구 계약, 대화 참조, 마이크 입력과 검색 오류 사례를 재사용했습니다. 이전 앱의 임의 사용자 폴더나 키를 수집하지 않습니다. 같은 프로필에서 발견한 호환 수첩은 스키마와 무결성을 확인합니다.
- Pi 0.2의 rpicam-still 메모리 출력과 BCM17 기준 배선을 새 하드웨어 계층에 적용했습니다. 시스템 서비스와 독립 화면 세션을 분리했고 Pi의 ALSA와 Windows의 WinMM을 각각 사용합니다. Rust의 winit, tiny-skia, softbuffer가 Wayland와 Win32 창을 그립니다.
- 한국어 수첩과 모의 음성·MCP 회귀 입력은 새 Rust 테스트로 옮겼습니다. 화면의 터치 대상, 짧은 상태 변화, 사용자가 줄일 수 있는 효과, 실제 동작하는 창 제어는 [디자인 참고 자료](https://github.com/emilkowalski/skills)를 확인하고 800×480 화면에 맞게 설계했습니다.
- 공식 [Raspberry Pi OS 64비트 배포](https://www.raspberrypi.com/software/operating-systems/) 및 [Imager 목록](https://downloads.raspberrypi.com/os_list_imagingutility_v4.json)의 2026-12-24 Raspberry Pi OS Lite 64비트 Trixie, 커널 6.18을 기준으로 한다. 원본 압축 및 해제 파일의 해시는 빌더에 고정한다.
- [OpenAI Realtime 모델](https://developers.openai.com/api/docs/models/gpt-realtime-2.1-mini), [클라이언트 이벤트](https://developers.openai.com/api/reference/resources/realtime/client-events), [서버 이벤트](https://developers.openai.com/api/reference/resources/realtime/server-events), [발화 감지](https://developers.openai.com/api/docs/guides/realtime-vad) 자료와 전사·도구 호출 스키마를 대조했습니다. 실제 계정의 모델 접근 권한과 서버 동작은 계정과 모델 버전에 따라 달라집니다.
- [Claude Messages](https://platform.claude.com/docs/en/api/messages/create), [Gemini](https://ai.google.dev/gemini-api/docs/openai), [LM Studio](https://lmstudio.ai/docs/developer/openai-compat), [Ollama](https://docs.ollama.com/api/openai-compatibility)와 [OAuth 2.0 기기 인증](https://www.rfc-editor.org/rfc/rfc8628.html)의 연결 형식은 [AI 연결 안내](CONNECTIONS.md)에 정리했습니다.

추가 인수인계 파일 DeskPet-AI-Handoff-R3.3.zip(SHA-256 948851223aa8a83cf4df45a5e60c61a139b0702fad2ae5013cea7408e96e2d9a)의 00_START_HERE.md, 01_PROMPT_KO.md를 순서대로 읽었다. SHA256SUMS.txt에 실린 118건이 모두 맞았다. 내장 R3.3 항목 37개, Pi 0.2 항목 10개, PC pyz 항목 60개는 각각 초기 원본과 일치한다.

빌드 원본의 /boot/firmware/issue.txt에는 [공식 pi-gen 커밋 ac7da68](https://github.com/RPi-Distro/pi-gen/commit/ac7da68984dee90bee0e581a3dd2af067ec824bd)의 stage2가 명시돼 있다. 이미 부팅 구조가 담긴 이 결과물을 고정하고 서명 검증된 Raspberry Pi·Debian ARM64 패키지를 더했다. 원본 펌웨어와 커널을 유지하고 공식 raspi-firmware 후크로 initramfs_2712를 다시 생성한다. Pi 사용자를 위한 [Imager 매니페스트 안내](https://www.raspberrypi.com/news/how-to-add-your-own-images-to-imager/)와 [로컬 저장소 설명](https://github.com/raspberrypi/rpi-imager/blob/main/doc/local_json/README.md)을 따른다.

음성 자막은 [gpt-transcribe](https://developers.openai.com/api/docs/models/gpt-transcribe)를 사용한다. [Realtime Client Events](https://developers.openai.com/api/reference/resources/realtime/client-events)에 따라 한국어는 languages 목록으로 지정하고 서버가 자동으로 확정한 각 발화를 처리한다. 음성 인식 결과와 모델이 이해한 음성이 언제나 일치한다고 가정하지 않는다.

### Imager 호환성

공식 이미지 목록은 점검 시 Imager 2.0.12를 가리켰고 GitHub에는 [Imager 2.1.0](https://github.com/raspberrypi/rpi-imager/releases/tag/v2.1.0)이 공개돼 있었다. 두 버전의 [선택 항목 변환 코드](https://github.com/raspberrypi/rpi-imager/blob/v2.1.0/src/customization_generator.cpp)와 [NoCloud 명령행 처리](https://github.com/raspberrypi/rpi-imager/blob/v2.1.0/src/cmdline_params.h)를 대조했다. 시험에서는 계정 암호 없이 잠긴 가짜 계정, 개방형 가상 SSID와 동일한 instance-id를 사용했다. 실제 비밀번호 설정과 무선 연결은 확인하지 않았다.

일반 사용자용 ARM64 Imager 2.1.0은 공식 릴리스의 SHA-256 8556e8d9b2f1699752c36d6e97fa1f66ad171aacdc80583befc867ad99c299e3과 대조했다. 가상화된 로컬 NIC는 외부 접근을 차단했다. 네트워크 인터페이스를 모두 없앤 비교 시험에서는 로컬 저장소를 지정해도 Imager에 오프라인 배너가 뜨고 목록이 표시되지 않았다. Imager의 [네트워크 감지와 목록 처리](https://github.com/raspberrypi/rpi-imager/blob/v2.1.0/src/imagewriter.cpp)와 일치한다. 인터넷에 게시하거나 파일을 원격으로 보낼 필요는 없다.

### 1.0.2, 1.0.3, 1.0.4에서 공통으로 사용한 모모 에이전트와 모델

[CopilotKit OpenBot 3fb50d6](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a)에서 가져온 MIT 공개 소스 파일 59개와 사용 조건을 [엔진 소스](../openbot/engine/README.md)와 함께 보존했습니다. [Rust 이식 안내](../rust/agent/OPENBOT.md)에 개인 비서 지침과 모델 응답 처리의 범위를 기록했습니다. 비공개 구성 요소와 범용 터미널 도구는 배포하지 않습니다.

[Qwen3 0.6B GGUF](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF)의 Q8_0 파일과 llama.cpp의 ARM64용 CPU 빌드를 함께 사용합니다. 고정 버전, 원본과 실행 파일의 SHA-256, 라이선스 사본, 다시 만드는 과정은 [모델 패키지 안내](../openbot/model/README.md)에서 확인할 수 있습니다.

ARM64용 엔진과 모델은 [설치 시 대조하는 검증 목록](../install/embedded-ai.txt)에 고정했습니다. [실행 엔진 점검](../evidence/openbot/engine.json)과 [설치된 이미지에서의 추론](../evidence/openbot/arm64-installed.json)은 서로 다른 시험입니다. 전자는 소스와 번들을, 후자는 실제 가상 기기의 권한·추론·기기 조작 결과를 확인합니다.
