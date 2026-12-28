# DeskPet Model 1.0 · Linux arm64

Raspberry Pi 5에서 OpenBot 엔진이 기기 안의 Qwen3 모델을 이용하도록 준비하는 선택형 패키지입니다. 실행 파일과 모델, 원문 라이선스, 검증 목록을 담습니다. 이 폴더의 Python과 Bash는 개발 PC에서만 사용합니다.

| 배포 항목 | 검증 기준 |
|---|---|
| `DeskPet-Model-1.0-linux-arm64.tar.gz` | 617,128,855바이트 · SHA-256 `fa31a8b4e0a5c731f0e4e1d460a9c1d441b6aa1d0603aeb21cae53b7b0e82f3c` |
| `DeskPet-Model/llama-server` | 14,230,728바이트 · SHA-256 `163f86a8aeced2c5b2e702de5aaa91f8308adc0159aa48c9c86e23fb1aaa0185` |
| `DeskPet-Model/Qwen3-0.6B-Q8_0.gguf` | 639,446,688바이트 · SHA-256 `9465e63a22add5354d9bb4b99e90117043c7124007664907259bd16d043bb031` |
| 압축 해제 | 일반 파일 20개, 합계 653,725,408바이트. 서버는 0755, 나머지는 0644입니다. |

## 기기에서 사용하는 방식

[전용 서비스 설정](../../install/deskpet-model.service)은 일반 서비스 계정으로 서버를 실행하고 `/run/deskpet-model/model.sock` 유닉스 소켓을 사용합니다. 모모 패널의 OpenBot 엔진 주소와 이 모델 소켓은 서로 다른 연결입니다. 패널에 모델 소켓 주소를 입력할 필요가 없습니다.

시작 경로와 인수는 패키지의 `manifest.json`에서 확인할 수 있습니다. 이 빌드는 CPU 연산만 사용합니다. UI 빌드와 사전 빌드 UI 다운로드를 모두 끄고, 생성된 C++ 자산 표의 항목 수가 0인지 검사합니다. OpenSSL, RPC, 도구 서브프로세스 및 외부 연산 플러그인도 끕니다. 서비스는 `--offline --no-webui --no-ui-mcp-proxy --device none`과 `RestrictAddressFamilies=AF_UNIX`를 적용합니다. 모델은 가중치를 다시 배치하지 않고 K/V 캐시를 q8_0으로 설정합니다. 8,192 토큰 문맥과 1,536 MiB 서비스 메모리 상한을 적용합니다. `GGML_NO_BACKTRACE=1`은 비상 진단 시 외부 디버거 호출을 억제합니다.

ggml CPU 커널에는 Armv8.2-A의 DOTPROD와 FP16 벡터 연산이 필요합니다. [Pi 5의 Cortex-A76](https://www.raspberrypi.com/products/raspberry-pi-5/)용으로 조정했습니다. [ELF 검사](inspect_elf.py)는 AArch64 PIE, 64 KiB 세그먼트 정렬, 4 KiB·16 KiB·64 KiB 페이지별 파일 오프셋과 가상 주소 대응, 인터프리터와 동적 라이브러리 목록을 확인합니다. 실제 보드에서 각 커널 페이지 크기로 가동하는 시험은 별도로 필요합니다.

운영체제가 제공하는 동적 라이브러리는 아래와 같습니다.

| Debian 패키지 | 파일과 필요한 심볼 버전 |
|---|---|
| libc6 | `/lib/ld-linux-aarch64.so.1`, `libc.so.6`, `libm.so.6` · GLIBC 2.38 |
| [libstdc++6](https://packages.debian.org/trixie/libstdc%2B%2B6) | `libstdc++.so.6` · GLIBCXX 3.4.30, CXXABI 1.3.13 |
| libgcc-s1 | `libgcc_s.so.1` · GCC 3.0 |
| [libgomp1](https://packages.debian.org/trixie/libgomp1) | `libgomp.so.1` · GOMP 4.5, OMP 1.0 |

## 입력과 원문 고지

* [Qwen3-0.6B-GGUF의 Q8_0 원본](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/blob/23749fefcc72300e3a2ad315e1317431b06b590a/Qwen3-0.6B-Q8_0.gguf)을 그대로 넣습니다. [Alibaba Cloud의 Apache 2.0 원문](https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/blob/23749fefcc72300e3a2ad315e1317431b06b590a/LICENSE)과 원본 파일의 Git LFS SHA-256을 기준으로 확인합니다.
* [llama.cpp b13743](https://github.com/ggml-org/llama.cpp/releases/tag/b13743)의 [고정 커밋](https://github.com/ggml-org/llama.cpp/commit/7635c1fd4ea1183536bbefe7bf1f2d5aafafdad9)에서 서버만 빌드합니다. GitHub 소스 압축본 SHA-256을 먼저 확인한 후 추적 파일 5,349개의 내용과 실행 비트로 Git 트리 `b9ff0c23fce9c176eb6b81abe88bfce8fdc335e7`을 대조합니다. 공식 사전 빌드 서버와 UI 파일을 패키지에 넣지 않습니다.
* [llama.cpp MIT](https://github.com/ggml-org/llama.cpp/blob/7635c1fd4ea1183536bbefe7bf1f2d5aafafdad9/LICENSE)와 실제 컴파일에 쓰이는 공급자들의 원문은 같은 소스에서 가져옵니다. [notices](notices)의 별도 원문은 [입력 목록](inputs.lock.json)에 기록한 Git 객체 ID와 SHA-256으로 확인합니다. 배포본의 `licenses/NOTICE.txt`와 `licenses/additional-notices.txt`를 관련 라이선스와 함께 보관하세요.
* 호스트 도구는 Ubuntu Noble의 서명된 원본 InRelease와 main·universe의 amd64 패키지 색인에서 얻은 SHA-256 및 크기로 고정합니다. [입력 목록](inputs.lock.json)에 서명 키 지문과 두 색인 해시, 22개 패키지의 공식 경로·버전·해시가 있습니다. `dpkg-deb --extract`로 전용 임시 폴더에만 풀고 설치 스크립트를 실행하지 않습니다.

## 재현

Ubuntu 24.04 x86-64 일반 계정에서 이 폴더로 이동합니다. Python 3.11 이상, Bash, `dpkg-deb`, 기본 배포판 런타임 라이브러리가 필요합니다. 검증 환경은 GCC 13.2.0, binutils 2.42, CMake 3.28.3, Ninja 1.11.1을 사용했습니다. 작업 폴더의 상위 경로는 실행 가능한 Linux 파일시스템에 두고, 아래 예시의 새 폴더가 기존 자료와 겹치지 않는지 확인하세요.

~~~bash
cache="$HOME/deskpet-model-inputs"
work="$HOME/deskpet-model-build"
out="$HOME/deskpet-model-distribution"
model="$cache/Qwen3-0.6B-Q8_0.gguf"
python3 -E -s -S -B inputs.py fetch --cache "$cache" --with-model
python3 -E -s -S -B inputs.py verify --cache "$cache" --model "$model"
bash cross-build.sh "$cache" "$work" 6
python3 -E -s -S -B bundle.py pack --cache "$cache" --server "$work/llama-server" --model "$model" --out "$out"
python3 -E -s -S -B bundle.py verify --cache "$cache" --out "$out"
~~~

이미 GGUF가 있으면 `model`에 해당 경로를 넣고 `--with-model`을 생략합니다. 캐시가 온전하면 `fetch`를 생략해 전 과정을 오프라인에서 수행합니다. 앱 실행과 설치는 이 명령에 포함되지 않습니다. 일반 사용자 소유의 새 작업 폴더를 만들며 배포 파일 이름이 이미 존재하면 쓰기를 중단합니다.

`cross-build.sh`는 이 문서의 DeskPet용 ARM64 실행 파일과 SHA-256이 같은 빌드만 통과시킵니다. 빌드 후 `readelf.txt`와 `verified-elf.json`을 작업 폴더에 남깁니다. 묶음은 USTAR 정규 파일, 고정 순서·모드·시각으로 조립하고 gzip 헤더 시각을 0으로 설정합니다. gzip 구현에 따라 압축 바이트가 달라질 수 있어 서버, GGUF, 고지와 내부 검증 목록도 각각 대조합니다.

배포 폴더에 생성하는 `.sha256`은 압축본 한 개의 손상 확인용이고, `.manifest.json`은 내부 모든 파일의 크기·권한·해시 목록입니다. 압축을 푼 뒤 `DeskPet-Model` 안에서 `sha256sum -c --strict SHA256SUMS`로 내용을 확인할 수 있습니다. 배포 출처 확인에는 신뢰할 수 있는 경로로 받은 기준 해시를 사용하세요.
