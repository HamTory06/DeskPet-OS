# DeskPet OS 1.0 · 배포 파일과 원본 찾기

DeskPet OS는 Raspberry Pi OS Lite를 기반으로 한 사용자 제작 배포판입니다. Raspberry Pi Ltd, CopilotKit, AI 모델 공급자가 제작하거나 인증한 제품으로 표시하지 않습니다. 설치 이미지와 함께 제공하는 자료는 기기에 포함된 소프트웨어와 별도 PC 도구를 구분합니다.

## 내려받을 파일

같은 GitHub 릴리스에서 필요한 파일을 선택하세요. `SHA256SUMS`로 검증할 수 있습니다.

| 파일 | 내용 |
|---|---|
| `DeskPet-OS-1.0-source.zip` | 모모의 Rust 소스, 제어 서비스, 패널, 설치·빌드 스크립트, 설정 및 테스트, OpenBot 수정 부분과 잠금 파일 |
| `DeskPet-OS-1.0-notices.zip` | 소프트웨어 고지, 라이선스 원문, 설치 및 빌드 패키지별 출처, 서명된 저장소 목록과 검증값 |
| `DeskPet-OS-1.0-sources-debian.zip` | Debian 및 Debian 보안 저장소에서 제공한 원본 소스 패키지와 서명 자료 |
| `DeskPet-OS-1.0-sources-pi-ubuntu.zip` | Raspberry Pi 및 Ubuntu에서 제공한 원본 소스 패키지와 서명 자료 |

마지막 두 ZIP은 패키지 저장소의 경로를 보존합니다. 파일명은 배포판 계열별로 공통입니다. 원하는 태그의 파일을 함께 받으세요. 카드 기록에는 이미지와 검증값만 필요합니다.

## 패키지별 확인

1. 고지 ZIP에서 `notice-map.json`을 열고 `binary`와 `version`을 찾으세요. `operating-system`은 설치된 OS의 패키지 712개입니다. `builder`, `viewer`, `image-cache`는 각각 빌드 호스트 27개, 가상 부팅 43개, 대상 및 빌드 시험용 79개 참조입니다. 같은 파일을 여러 묶음에서 사용할 수 있습니다.
2. `copyrightSha256` 또는 `copyrightTexts`에 표시된 해시의 원문은 `copyright/<해시>.txt`에 있습니다. 이미지의 각 패키지에서 추출한 712개 원문을 확인했습니다. 개별 캐시에서 같은 소스의 문서를 공유하는 경우 `noticeOrigin`에 표시합니다. Debian 공통 라이선스는 `common-licenses`에 있습니다. 원문과 이미지 내부 `/usr/share/doc/<패키지>/copyright`의 조건이 우선합니다.
3. `source`와 `sourceVersion`으로 `source-map.json`에서 `name`과 `version`이 같은 항목을 찾습니다. `asset`은 필요한 ZIP 이름이고 `member`는 그 안의 파일입니다. `built-using.json`에는 서명된 커널을 만드는 Linux 소스 등 패키지의 추가 빌드 의존성이 들어 있습니다.
4. 소스 항목에는 공식 다운로드 URL, 바이트 수와 SHA-256이 있습니다. 같은 디렉터리의 `.dsc`와 이 파일에서 참조하는 압축 파일을 함께 둡니다. Debian 계열에서는 `dpkg-source -x 해당파일.dsc`로 필요한 소스를 풀 수 있습니다. 일부 원본 묶음에는 하드웨어용 펌웨어와 같은 바이너리 구성 요소가 들어 있습니다.
5. 각 ZIP 안의 `SHA256SUMS`는 그 ZIP에 포함된 파일을 검증합니다. 고지 ZIP의 `indexes`에는 수집 시점의 서명된 InRelease 문서와 소스 목록을 보존했습니다. 신뢰하는 별도 배포판 키링으로 InRelease 서명을 검증한 뒤 소스 목록과 파일 해시를 차례로 확인할 수 있습니다.

대상과 추가 빌드 참조를 합친 고유 소스·버전 조합 690개 중 689개를 서명된 목록에서 대조했습니다. 중복을 제외하면 원본 파일은 2,126개입니다. **예외**인 `rpi-connect-lite 2.16.0`에는 원본 배포판의 BSD-3-Clause 및 포함 라이브러리 고지가 있습니다. 해당 버전의 소스는 확인한 저장소 목록에 없어 두 소스 ZIP에 포함하지 않았습니다. 전체 고지는 `copyright/71054f09894a287c1214f6bc15f99b219faf54d7ed2fba6db1e2ae4e5042340a.txt`입니다. [공식 구성 요소 설명](https://www.raspberrypi.com/documentation/services/connect.html)을 참고하세요.

## 모모와 구성 요소

- 애플리케이션에 사용한 Rust 의존성은 고지 ZIP의 `app` 폴더와 설치본의 `/opt/deskpet/current/licenses`에서 확인할 수 있습니다. 소스에서 각 크레이트의 `Cargo.lock`으로 버전과 원본 해시를 추적합니다.
- [CopilotKit OpenBot](https://github.com/CopilotKit/OpenBot/tree/3fb50d6596a6653005b478826d34a9babacee55a)의 공개 엔진을 모모에 맞게 수정했습니다. 원본 고지와 변경 범위, 원본 파일 검증값은 소스 ZIP의 `openbot/engine`과 `rust/agent`에 있습니다. Node.js 및 실행 엔진의 고지는 `engine`에 있습니다.
- 내장 모델은 [Qwen3 0.6B GGUF](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/23749fefcc72300e3a2ad315e1317431b06b590a)의 Q8_0 가중치입니다. 가중치와 llama.cpp 관련 고지는 `model`에, 버전과 재현 절차는 소스 ZIP의 `openbot/model`에 있습니다. 가중치는 OS 이미지·별도 모델 팩·오프라인 빌더에만 들어 있습니다.
- 하드웨어 자료는 기존 R3.3의 호환성 확인용입니다. 원본 CAD, 실제 계정과 개인 수첩, API 키, 개인 서명키와 원본 가상 카드 쓰기 계층을 배포하지 않습니다. 시험 화면은 합성 데이터로 생성했습니다.
- 각 구성 요소에 원래의 조건을 적용합니다. 공개 저장소에 올라갔다는 사실만으로 DeskPet 자체 코드, 제3자 상표, 하드웨어 자료와 펌웨어를 동일한 라이선스로 간주하지 마세요. 공식 출처는 [Raspberry Pi 소프트웨어 소스](https://www.raspberrypi.com/documentation/computers/software-sources.html)와 [Debian 배포 저장소](https://www.debian.org/doc/manuals/debian-faq/ftparchives.en.html)에서 확인할 수 있습니다.

## Source access

The notices ZIP maps each installed component to its version, license texts and available source package. Use the `asset` and `member` fields of `source-map.json` to locate the original source files in the two companion archives published with this release. The `.dsc` and adjacent files belong together. See `built-using.json` for additional build inputs. No matching source archive for `rpi-connect-lite 2.16.0` was listed in the verified indexes. Its full binary-package notices are included. The source ZIP contains DeskPet changes and build instructions. Individual firmware, software, model and third-party data terms remain applicable.

## 서명된 목록에서 내려받은 원본까지 대조하기

1.0.5 소스에 포함된 `tests/verify_package_sources.py`는 고지와 소스 ZIP 세 개만 사용합니다. 1.0.5의 설치 패키지 명세는 1.0.3 및 1.0.4와 같습니다. 두 소스 ZIP은 기존과 같고, 고지 ZIP의 대상 버전과 안내 문서를 갱신했습니다. 검증할 태그에서 세 파일을 함께 받으세요. Linux에 Python 3.11 이상과 `gpgv`가 필요합니다. 신뢰하는 경로에서 확보한 Debian, Raspberry Pi, Ubuntu의 배포판 아카이브 공개키 모음을 각각 지정하세요. 프로그램은 키를 내려받거나 시스템 키 목록에 추가하지 않습니다.

아래 예시는 현재 디렉터리가 1.0.5 소스 루트이고, `DOWNLOADS`는 ZIP 폴더, `KEYS`는 공개키 폴더인 경우입니다. 공개키 파일 이름은 준비한 파일에 맞춰 바꾸세요.

~~~bash
python3 -B tests/verify_package_sources.py "$DOWNLOADS" \
  --debian "$KEYS/debian-archive-keyring.pgp" \
  --raspberrypi "$KEYS/raspberrypi-archive-keyring.pgp" \
  --ubuntu "$KEYS/ubuntu-archive-keyring.gpg"
~~~

검사기는 ZIP과 내부 파일의 크기·해시, 세 버전의 설치 패키지 목록, 서명된 InRelease의 배포판과 소스 색인 해시를 확인합니다. 색인에 등록된 파일과 ZIP의 대응 파일을 대조한 뒤 각 `.dsc`에 적힌 소스 이름·버전과 나머지 파일의 SHA-256도 확인합니다. `rpi-connect-lite` 예외는 결과에 별도로 출력됩니다. 검사 대상은 배포 당시 보관한 목록입니다. 보관한 자료를 현재 시스템의 패키지 업데이트 경로로 사용하지 마세요. 이 절차는 패키지의 라이선스 해석이나 최종 제품의 인증을 대신하지 않습니다.
