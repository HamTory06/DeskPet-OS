# DeskPet OS 1.0 이미지 빌드

**실행 환경은 Ubuntu 24.04 x86-64 또는 WSL2입니다.** 이미지 빌더는 일반 사용자로 동작합니다. 실제 디스크나 SD 카드에 기록하지 않습니다. 결과물은 4.5 GiB 원시 이미지와 압축한 `.img.xz`, SHA-256 파일, Raspberry Pi Imager 매니페스트입니다.

## 배포용 빌더에서 재현하기

1. **DeskPet-OS-1.0-builder-offline.zip**을 풀면 `DeskPet-OS-1.0-builder` 폴더에 검증된 캐시와 ARM64 실행 파일이 있습니다. 작은 **builder.zip**은 배포판과 시스템 패키지를 내려받습니다. 이 경우 동일 릴리스의 `DeskPet-OpenBot-1.0-linux-arm64.tar.xz`와 `DeskPet-Model-1.0-linux-arm64.tar.gz`를 풀지 않고 `cache/`에 넣으세요. 소스에서 시작할 때도 두 묶음이 필요합니다. 소스 ZIP에는 실행 파일과 전체 캐시가 없으므로 아래의 Rust 빌드부터 시작하세요.
2. Python 3.11 이상, curl, sudo가 필요 없는 dpkg-deb, xz, sfdisk, e2fsck, depmod, tar와 CA 인증서가 필요합니다. Ubuntu에서는 `python3 curl ca-certificates dpkg xz-utils fdisk e2fsprogs kmod tar` 패키지를 확인하세요.
3. `work`는 기존 자료가 없는 새 Linux 디렉터리로 지정합니다. WSL의 Windows 공유 경로는 캐시와 최종 출력에만 사용하세요. 작업 공간은 16 GiB 이상, 출력 위치는 2 GiB 이상 여유를 권장합니다. 메모리 디스크를 쓰면 가상 머신과 압축 프로그램이 쓸 RAM도 별도로 필요합니다.
4. 압축을 푼 폴더 최상단에서 다음 명령을 실행합니다. 동일한 작업 폴더나 기존 출력 이미지를 덮어쓰지 않습니다.

~~~bash
bash builder/build.sh --cache "$PWD/cache" --check
bash builder/build.sh --cache "$PWD/cache" \
  --work "$HOME/deskpet-build-01" --output "$HOME/deskpet-output-01" \
  --threads 4 --test-existing
~~~

`--check`는 캐시 크기와 해시, QEMU 실행 가능 여부를 점검합니다. 일반 빌드는 공식 Pi OS Lite 원본 1개, 추가 ARM64 패키지 77개, 가상 머신용 2개, 격리된 Ubuntu 호스트 도구 27개를 사용합니다. 여기에 ARM64 엔진과 모델 묶음 2개를 추가하여 총 109개 파일을 검사합니다. 버전과 SHA-256은 `builder/lock.json`, `builder/host-noble.json`, `install/embedded-ai.txt`에 고정돼 있습니다. 빌드할 때는 임시 폴더에 필요한 호스트 도구를 풉니다. 배포처에 고정한 버전이 없다면 기존 검증 캐시를 사용합니다.

원본과 패키지 목록을 고정해도 파일시스템·initramfs 작성 시각과 압축 환경에 따라 이미지 전체 해시가 달라질 수 있습니다. Rust 빌드 디렉터리와 링커의 출력 배치가 달라지면 재컴파일한 앱의 바이트도 달라질 수 있습니다. 새로 만든 배포 파일은 그 빌드가 생성한 해시로 검증하세요. 입력과 산출물은 다음과 같이 구분합니다.

| 단계 | 확인하는 내용 |
|---|---|
| 원본과 파티션 | 압축본과 해제본의 크기·SHA-256, MBR 식별자, FAT32 및 ext4 위치 |
| 준비 | 기기용 패키지 설치, 최소 Wayland·폰트·ALSA·카메라 환경, 별도 VM 커널 |
| `--test-existing` | 기존 OS에 설치 후 원래 부팅 설정·서비스·initramfs 복원 및 비교 |
| 전용 설치 | 설정, 부팅 테마, 장치 계정, 네이티브 실행 파일, 원래 Pi 커널용 initramfs |
| 첫 부팅과 재부팅 | 서비스·화면, 4개 언어, 기기 명령, 승인, 저장과 강제 종료 복구, 업데이트와 복귀, 기기 ID |
| 초기 설정 | 별도 부팅에서 Imager의 테스트 계정과 네트워크 설정 감지, 별도 기기 ID |
| 내보내기 | 읽기 전용 FAT32 및 ext4 검사, XZ 압축과 전체 역변환 SHA-256, 로컬 매니페스트 |

빌더에 있는 `fixtures/next-momo`는 시험 전용 1.0.5 후보입니다. 실제 설치 대상의 `payload/`에는 포함하지 않습니다. 서명 키와 업데이트 패키지는 일회용 가상 기기의 메모리에서 생성됩니다. 시험용 ARM 커널, 서비스, 이더넷·USB·입력 장치와 사용자 데이터는 배포 이미지로 복사하지 않습니다.

## 소스에서 Rust 바이너리 만들기

소스 ZIP 또는 Git 체크아웃의 루트에 `rust/`, `builder/`, `install/`이 있어야 합니다. 각 패키지에는 Cargo.lock이 있습니다. 이번 배포는 Rust 1.101.0, AArch64 GNU/Linux 대상, x86-64 MSVC Windows 대상, Zig 0.14.1을 사용했습니다. Rust 표준 라이브러리의 고지 파일이 들어 있는 rust-docs 구성 요소도 필요합니다.

### Windows에서 ARM64와 PC를 함께 빌드

Windows용 Rust MSVC, Visual Studio C++ 빌드 도구와 Windows SDK, Python 3.13, Zig 0.14.1을 준비합니다. Cargo가 크레이트를 내려받을 수 있어야 합니다. 이전에 모두 받은 환경에서는 마지막 명령에 `-Offline`을 추가할 수 있습니다. 예시의 Zig 경로를 실제 경로에 맞추세요.

~~~powershell
rustup target add aarch64-unknown-linux-gnu
rustup component add rust-docs
.\builder\Build-Rust.ps1 -Zig 'D:\tools\zig\zig.exe' -WithWindows -WithFixture
~~~

`payload/`에 ARM64 서비스와 세 가지 관리 도구·고지가 생깁니다. `dist/DeskPet-Simulator.exe`와 별도 시험용 `fixtures/next-momo`도 생성됩니다. 보조 프로그램은 PowerShell 프로세스의 빌드 환경 변수를 사용한 뒤 복원합니다. Zig 어댑터는 GNU 응답 파일을 처리하고 대상의 glibc 기준을 2.36으로 설정합니다. Cargo의 검증된 의존성 캐시는 OS 빌더용 APT 캐시와 별개입니다.

### Linux에서 ARM64만 빌드

AArch64 GNU 링커와 C 컴파일러, Rust 대상, 표준 라이브러리 고지 자료가 필요합니다. 다음은 x86-64 Ubuntu에서 GNU 도구를 쓰는 경로입니다. 실제 배포 바이너리는 위 Windows·Zig 경로로 만들었습니다.

~~~bash
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
python3 -B builder/rust_payload.py --only arm --fixture
~~~

완료 후 첫 절의 이미지 빌드로 진행합니다. 별도 컨테이너 도구는 `builder/Dockerfile`에 있습니다. 루트에서 준비한 payload와 fixtures가 필요합니다. 기존 Docker 서비스는 일반 빌드에서 사용하지 않습니다.

## 추가 검사

~~~bash
work="$HOME/deskpet-build-01"
python3 -B builder/evidence.py "$work" "$HOME/deskpet-evidence-01"
python3 -B builder/arm_tests.py --work "$work"
python3 -B builder/device_tree.py --work "$work" --output "$HOME/deskpet-tree-01.json"
python3 -B builder/powercut.py --work "$work" --report "$HOME/deskpet-recovery-01.json"
python3 -B builder/soak_vm.py --work "$work" --seconds 3600 --interval 300 \
  --report "$HOME/deskpet-long-01.json"
~~~

이 독립 스크립트들은 PATH에서 동작하는 qemu-system-aarch64와 qemu-img 등 호스트 도구가 필요합니다. `noble.py`가 사용한 임시 경로는 빌드가 끝나면 사라집니다. `arm_tests.py`의 기본 검사는 실제 바이너리와 6개 화면입니다. 전체 단위 시험을 실행할 때는 소스에서 `builder/test_rust.py --arm --output <새 폴더>`로 ARM64 검사용 프로그램을 컴파일한 뒤 `arm_tests.py`에 `--tests <해당 폴더>`를 추가합니다. 다른 폴더에서 동일한 Rust 소스를 빌드한 경우 `--compare <재빌드한 ARM64 momo>`로 비교 대상을 지정하면 6개 화면을 PNG 단위로도 대조합니다. Windows 기본 시험은 `--arm`을 생략하며 개발 도구의 OpenSSL이 필요합니다.

`powercut.py`는 직접 만든 가상 머신에서만 업데이트 전환과 미커밋 DB 쓰기 중에 게스트 프로세스를 중단합니다. 베이스 이미지 해시와 재부팅한 오버레이를 다시 검사합니다. `soak_vm.py`는 무선 장치와 외부 접속 없이 기기 상태 조회·타이머·알림 확인·삭제 승인·DB 검사를 반복합니다.

선택 검사인 `audit_image.py`와 `pi_kernel.py stage`는 신뢰하는 로컬 이미지 일반 파일에 한해 Linux의 읽기 전용 루프 마운트가 필요합니다. 원본이 확실한 파일만 사용하고 물리 장치 경로를 지정하지 마세요. `pi_kernel.py run`은 일반 사용자로 Pi의 원본 커널과 RAM 기반 가상 카드를 사용합니다. cpio, zstd와 여유 메모리가 필요합니다. 이 시험에서도 Pi 전용 EEPROM, DSI, 카메라, 팬과 전원은 가상화하지 않습니다.

## 실제 Raspberry Pi Imager 표시 확인

`imager_preview.py`는 별도 시험용 ARM64 가상 기기에서 공식 Imager 2.1.0을 실행합니다. 이미지와 로컬 매니페스트를 읽고 기종을 선택한 뒤 OS 목록만 확인합니다. 실물 디스크나 카드에 접근하지 않습니다. 호스트에 네트워크를 연결하지 않는 가상 NIC를 사용하며 첫 실행에서는 호스트가 Imager AppImage, 키 입력 도구와 `imager-qa.json`에 고정한 실행 보조 라이브러리를 내려받습니다. 이 추가 캐시는 이미지 조립용 오프라인 빌더에 필요하지 않습니다.

~~~bash
python3 -B builder/imager_preview.py --work "$HOME/deskpet-build-01" \
  --release "$HOME/deskpet-output-01" --qa-cache "$HOME/deskpet-imager-qa" \
  --screenshot "$HOME/deskpet-imager-check.png"
~~~

가상 부팅용 일회성 오버레이의 `/run`에만 추가 라이브러리를 풀고 Imager 프로세스에만 경로를 지정합니다. 확인 후 출력 PNG의 제품명, 버전과 로컬 파일 표시를 직접 확인하세요.
