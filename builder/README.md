# 이미지 빌드 · DeskPet OS 1.0

이 빌더는 Raspberry Pi OS Lite 64비트 Trixie 공식 배포 이미지를 검증하고 일반 파일만 처리합니다. microSD와 실제 디스크를 인자로 받지 않습니다. 호스트에 ARM 에뮬레이터를 등록하거나 실제 파일시스템을 포맷하지 않습니다. 가상 장치 이름 /dev/vda는 격리된 QEMU 게스트 안에서만 사용합니다.

## Ubuntu 24.04 x86-64 또는 WSL2

전체 빌더 폴더의 최상위에서 실행합니다. source ZIP에는 같은 빌더와 해시 목록이 들어 있습니다. 대용량 캐시는 전체 배포 폴더에 별도로 뒀습니다. WSL 루트의 표시 용량이 실제 Windows 디스크 여유보다 클 수 있으므로 양쪽에서 공간을 확인하세요.

- 호스트에 Python 3.11 이상, curl, CA 인증서, dpkg-deb, xz, sfdisk, e2fsck, depmod, tar가 필요합니다. Ubuntu 패키지 이름은 python3, curl, ca-certificates, dpkg, xz-utils, fdisk, e2fsprogs, kmod, tar입니다.
- cache 폴더에는 공식 원본 .xz, Pi 패키지 129개, VM 전용 패키지 2개, host-noble/ 아래 Ubuntu amd64 패키지 27개가 들어 있습니다. 일반 소스 ZIP에서 새로 받을 때는 1.2GB 이상을 따로 확보합니다. 배포처에서 해당 버전이 내려가면 기존 검증 캐시를 사용합니다. 해시가 맞지 않으면 임의의 최신 버전으로 대체하지 않습니다.
- 작업 위치는 실행을 허용하는 Linux ext4 또는 tmpfs의 새 빈 디렉터리입니다. 실제 여유 16GiB 이상, 권장 20GiB입니다. 출력용으로 별도 2GiB 이상을 확보합니다. 메모리 기반 작업은 WSL에 여유 RAM이 충분할 때만 사용하세요. 운영 중인 WSL 배포의 VHDX를 옮기거나 줄일 필요가 없습니다.
- QEMU는 네트워크·호스트 장치 전달·호스트 디렉터리 공유를 사용하지 않습니다. CPU와 디스크 상황에 따라 여러 가상 부팅 및 압축에 수십 분 이상이 걸립니다.

~~~bash
# 현재 위치는 builder/, deskpet/, install/, vendor/가 함께 있는 폴더입니다.
bash builder/build.sh --check
bash builder/build.sh --work "$HOME/momo-work-01" --output "$HOME/momo-out-01" --threads 4 --test-existing
~~~

C 드라이브가 가득 찬 WSL에서 위의 홈 경로를 그대로 사용하면 C의 가상 디스크가 커질 수 있습니다. 이번 빌드에서는 24GiB의 임시 메모리 파일시스템 안에서 작업하고 E 드라이브에 출력했습니다. 아래는 전용 임시 위치가 필요할 때의 예시입니다. 충분한 여유 메모리와 별도 캐시를 먼저 준비합니다. WSL을 종료하면 작업 중인 원시 이미지와 로그가 사라집니다.

~~~bash
scratch=$(mktemp -d /run/user/$(id -u)/momo-build.XXXXXX)
sudo mount -t tmpfs -o size=18G,nosuid,nodev,uid=$(id -u),gid=$(id -g),mode=0700 tmpfs "$scratch"
TMPDIR="$scratch" bash builder/build.sh --cache ./cache --work "$scratch/image" --output /mnt/e/momo-out-02 --threads 6 --test-existing
~~~

출력과 보관할 로그를 확인한 다음에만 생성한 임시 마운트를 해제합니다. 빌드 작업 자체는 일반 계정으로 실행합니다. 기존 작업 폴더에 파일이 있는 경우에는 파일을 덮어쓰지 않고 중단합니다.

### 설치된 호스트 도구로 실행

이미 qemu-system-aarch64, qemu-img, fsck.fat와 위의 기본 도구가 있을 때는 아래 명령을 쓸 수 있습니다. Ubuntu 24.04 이외의 배포판에서는 이 경로를 권장합니다.

~~~bash
python3 -B -u builder/build.py --cache ./cache --work /work/momo-01 --output /results/momo-01 --threads 4 --test-existing
~~~

builder/Dockerfile은 새 Linux 개발 머신용 선택 사항입니다. 패키지 저장소의 새 버전을 설치하므로 고정된 호스트 재현에는 noble.py를 사용합니다. 이번 Windows 호스트에서는 Docker Desktop이 정지 상태여서 Docker 경로를 시험하지 않았습니다.

## 빌드와 검사 순서

1. [공식 OS](https://www.raspberrypi.com/software/operating-systems/) 2026-12-24 ARM64 Lite과 [Imager 목록](https://downloads.raspberrypi.com/os_list_imagingutility_v4.json)의 압축·원시 SHA-256을 확인합니다. 원본은 pi-gen stage2 커밋 ac7da68984dee90bee0e581a3dd2af067ec824bd입니다.
2. builder/lock.json과 builder/host-noble.json에서 파일명·용량·해시를 확인합니다. 서명된 APT 인덱스에서 버전과 파일 해시를 대조해 고정한 값입니다. 파일이 없으면 HTTPS로 받습니다. Windows용 내장 Python은 Pi 이미지에 들어가지 않습니다.
3. MBR ID와 두 파티션의 시작 위치를 유지한 채 두 번째 파티션만 확장합니다. QEMU virt 머신의 임시 ARM64 커널로 부팅해 ARM64 resize2fs와 dpkg로 처리합니다. guest.sh가 한글 글꼴, Qt, ALSA와 필수 모듈을 확인하고 브라우저나 데스크톱 패키지가 포함되면 중지합니다.
4. --test-existing은 의존성이 갖춰진 별도 쓰기 오버레이에 기존 OS 설치 경로를 실행하고 이전 부팅 파일의 해시를 비교합니다.
5. 동일한 설치기를 --image로 부르고 Pi 5의 6.18 커널용 initramfs_2712를 다시 만듭니다. 공식 raspi-firmware 후크를 사용합니다. 패키지 설치 과정에 생긴 D-Bus 별도 ID는 /etc/machine-id를 가리키는 링크로 바꿔 장치별 초기화를 유지합니다. 가상 머신용 6.12 커널은 빌드·시험 전용입니다.
6. 가상 디스플레이만 덧씌운 임시 디스크에 실제 systemd의 deskpet.target, labwc, Qt 6 Widgets와 비서 서비스를 실행합니다. 계정·포트·서비스·화면·알림·강제 재시작·임시 서명 업데이트와 복귀를 확인합니다. 같은 qcow2를 다시 부팅해 데이터, 회전과 전원 제어를 확인합니다. 별도 스냅샷에서 Imager 형식의 잠긴 시험 계정과 개방형 시험 네트워크를 검사합니다. 같은 디스크의 두 부팅에서는 기기 ID가 유지되며 새 오버레이에는 다른 ID가 생겨야 통과합니다. 시험 계정·화면 모의 설정·임시 키는 배포 이미지에 쓰지 않습니다.
7. 파일 범위를 별도 임시 파일로 읽어 fsck.fat -n, e2fsck -fn을 실행합니다. XZ CRC64로 압축하고 다시 해제한 스트림의 SHA-256을 대조합니다. 같은 이름의 출력 파일이 있으면 중단합니다.

완료 후 원시 pi.img, prepare.log, check.log(선택), install.log, probe.log, reboot.log, imager.log가 작업 폴더에 남습니다. 이미지를 소스로부터 다시 만들 수 있지만, 파일시스템 시각·배치와 initramfs 생성 시각 때문에 재빌드마다 최종 해시가 같다고 보장하지 않습니다. 공식 원본, 패키지 구성과 배포 앱 해시를 별도로 대조합니다.

### 추가 읽기 전용 감사

자신이 생성한 신뢰할 수 있는 원시 이미지에만 사용합니다. 일반 빌드는 마운트를 사용하지 않지만 아래 선택 검사는 Linux의 읽기 전용 루프 마운트 권한이 필요합니다.

~~~bash
sudo python3 -B builder/audit_image.py /work/momo-01/pi.img
~~~

Linux에서 만든 로컬 Imager 매니페스트는 Linux 경로를 사용합니다. Windows에서 기록할 때는 이미지·매니페스트와 builder/New-LocalManifest.ps1을 한 폴더에 두고 그 스크립트를 실행해 Windows용 로컬 경로를 생성하세요. 기록 전 원본 이미지 해시를 재검증합니다.

### 추가 가상 검증

전체 소스 ZIP에 있는 tests/를 유지하고 호스트의 qemu-system-aarch64와 qemu-img를 사용할 수 있는 환경에서, 위 빌드가 끝난 작업 디렉터리의 원시 이미지와 VM 커널로 재검사할 수 있습니다. 아래 시험은 서로 다른 시점에 실행합니다. 작업 디렉터리와 원시 이미지는 같은 Linux 파일시스템에 두세요.

~~~bash
python3 -B builder/arm_tests.py --work /work/momo-01
python3 -B builder/soak_vm.py --work /work/momo-01 --seconds 3600 --interval 300 --report /results/native-soak.json
python3 -B builder/evidence.py /work/momo-01 /results/momo-qa
~~~

첫 번째는 설치된 ARM64 모듈과 별도 루프백 테스트를 사용합니다. 두 번째는 임시 VM에서 Qt 패널과 비서 서비스의 메모리·CPU, 타이머 저장·발생·확인·삭제, SQLite 무결성, 재시작 횟수를 관찰합니다. 마지막 명령은 시험용 화면과 상태 행을 새 결과 디렉터리에 모읍니다. 개인 데이터를 넣은 시스템 이미지를 시험에 사용하지 마세요.

### 선택 사항 · Imager에서 목록 열기

완성한 로컬 매니페스트가 실제 [Imager 2.1.0](https://github.com/raspberrypi/rpi-imager/releases/tag/v2.1.0)에서 어떻게 보이는지 확인하는 Linux 시험입니다. 실물 저장장치에 접근하지 않고 VM에 놓은 사본을 사용합니다. 처음 실행하면 별도 QA 캐시에 공식 ARM64 Imager AppImage와 가상 키 입력 도구 wtype을 받고 고정 해시를 검사합니다. QEMU 호스트 도구가 PATH에 있고 작업 디렉터리에 3GiB 이상 여유가 있어야 합니다. 일반 빌드에는 이 추가 다운로드가 필요 없습니다.

~~~bash
python3 -B builder/imager_preview.py --work /work/momo-01 --release /results/momo-01 --qa-cache /work/qa-tools --screenshot /results/imager.png
~~~

시험용 가상 NIC는 QEMU의 restrict=on으로 외부와 격리됩니다. 사용자 권한으로 실행한 Imager가 목록을 읽으면 시험용 Raspberry Pi 5 모델만 선택해 OS 목록 화면을 캡처합니다. 화면에서 실제 표시된 제품 이름과 버전을 확인하세요. 저장장치를 선택하거나 기록하지 않습니다. --no-interface를 더하면 모든 NIC가 없는 경우를 별도로 비교할 수 있습니다.


## Pi 5 커널과 초기 확장 검증

출력한 이미지에 들어 있는 **kernel_2712.img와 initramfs_2712**를 별도로 시험합니다. ARM64 전용 커널에 VirtIO 블록 드라이버가 없으므로 QEMU virt에 호스트 저장 장치를 붙이지 않습니다. 게스트의 메모리에 카드 사본을 만들고 커널의 loop 장치로 제공한 후 원래 initramfs의 /init을 실행합니다. 원본을 변경하지 않으며 실제 Pi 5의 EEPROM·DSI·실물 컨트롤러는 작동하지 않습니다.

- 한 번에 8GiB의 가상 RAM을 사용합니다. 호스트에는 별도의 여유 RAM 12GiB 이상, 파일 공간 4GiB 이상, qemu-system-aarch64, cpio, zstd와 dpkg 도구가 필요합니다.
- 신뢰할 수 있는 자체 빌드의 일반 이미지 파일만 사용합니다. 관리자 권한은 읽기 전용 loop 마운트로 펌웨어와 동적 라이브러리를 꺼낼 때 사용합니다. 준비 폴더는 존재하지 않는 새 경로를 지정하고, QEMU는 일반 사용자로 실행합니다.
- 추출된 Pi 커널과 초기 부팅 파일은 원본을 유지합니다. 시험용 경로만 뒤에 붙여 메모리 사본을 6GiB로 늘리고 가상 출력과 검증 단위를 켭니다. 첫 실행에 루트 파티션 끝과 실제 ext4 크기, 기기 전용 타깃, Qt 표시 및 수첩 쓰기·다시 읽기 여부를 검증합니다.

~~~bash
sudo python3 -B builder/pi_kernel.py stage --image /work/momo-01/pi.img --firmware /work/trusted-momo-01
python3 -B builder/pi_kernel.py run --image /work/momo-01/pi.img --firmware /work/trusted-momo-01 --work /work/virtual-ram-01
~~~

검증을 마치면 pi-kernel.json, pi-kernel.png, qa.log가 시험 폴더에 남습니다. 부팅 문제를 추적하기 위한 임시 시험용 initrd는 설치에 사용하지 않습니다. 일반 빌드에는 시험용 경로가 포함되지 않습니다.

## 장치 트리와 일치성

- python3 -B builder/device_tree.py --work /work/momo-01 --output /work/trees.json으로 공식 DTB와 DSI, 카메라 오버레이의 결합을 확인합니다.
- sudo python3 -B builder/audit_image.py /work/momo-01/pi.img --inventory /work/installed.json으로 설치된 패키지 버전까지 기록할 수 있습니다. 기존 목록 파일을 덮어쓰지 않습니다.
- 동일한 캐시로 별도의 작업 폴더와 출력 폴더를 지정해 다시 만들었다면 sudo python3 -B builder/compare_images.py /work/momo-01/pi.img /work/momo-02/pi.img로 앱·패키지·개별 파일·권한을 대조합니다. unmkinitramfs와 cpio, zstd가 있으면 부팅 파일 내부도 비교합니다.
- 모니터·오디오·네트워크 등 물리 장치가 없는 상태에서 전용 화면을 확인할 때는 전체 소스 ZIP의 tests/qt_portable.py를 사용할 수 있습니다. 배포본에 들어 있는 모듈의 위치를 --app에 지정합니다. tests/radio_qa와 tests/touch_qa의 추가 검사는 임시 가상 하드웨어에만 한정됩니다.
