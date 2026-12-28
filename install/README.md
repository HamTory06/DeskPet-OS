# 기존 Raspberry Pi OS에 설치하고 부팅 설정 복원하기

**이미 DeskPet OS 이미지를 기록했다면 이 패키지는 필요하지 않습니다.** 기존 Raspberry Pi OS Lite 64비트 Trixie를 사용하는 Raspberry Pi 5용 선택 절차입니다. 전용 화면은 Waveshare 21687을 CAM/DISP1에 연결한 구성을 기준으로 합니다.

## 내장 AI도 설치하려면

`DeskPet-OpenBot-1.0-linux-arm64.tar.xz`와 `DeskPet-Model-1.0-linux-arm64.tar.gz`를 풀지 않고 같은 버전의 설치 폴더 최상위에 놓으세요. 설치 스크립트가 `install/embedded-ai.txt`에 있는 검증값과 대조합니다. 어느 한쪽만 있거나 검증값이 다르면 설치를 중단합니다. 두 파일이 없으면 엔진과 모델을 생략하고 기존 AI 연결 및 별도 OpenBot 엔진을 사용할 수 있습니다.

설치 이미지에는 두 패키지를 모두 넣었습니다. [내장 AI 사용 방법](https://github.com/HamTory06/DeskPet-OS/blob/main/docs/OPENBOT.md)에서 최초 연결 과정을 확인하세요.

## 설치 전

- 사용 중인 카드의 백업을 보관하고, 재부팅 뒤에도 쓸 수 있는 관리 계정과 접근 방법을 먼저 확인하세요. 현재의 네트워크 및 SSH 설정은 유지됩니다.
- 같은 이름의 앱·서비스·계정, 다른 DSI 설정, 호환되지 않는 커널이 있으면 설치를 중단할 수 있습니다. 이전에 기록한 DeskPet 카드를 덮어쓰는 업그레이드 절차로 사용하지 마세요.
- 배포본의 **DeskPet-OS-1.0-install.tar.gz**를 검증하고 Linux 파일시스템에 풉니다. 설치 폴더 최상단에 `install/`과 `payload/`가 모두 있어야 합니다. 소스 사본에서 설치하려면 먼저 빌더의 Rust 빌드 단계를 완료하세요.

## 실행

~~~sh
cd DeskPet-OS-1.0-install
sudo bash install/install.sh
~~~

설치기는 APT로 labwc, Wayland, 글꼴, NetworkManager, ALSA, 카메라, 부팅 관련 의존성을 준비합니다. 종속 패키지가 이미 모두 있을 때만 `--skip-apt`를 사용하세요. 빌더가 가상 기기에서 사용하는 `--image`는 실물 기존 OS 설치용으로 쓰지 않습니다.

설치기는 기존 부팅 설정·지역 설정·Plymouth·initramfs와 관련 systemd 설정을 `/var/backups/deskpet-pre-install`에 보관합니다. 원래 커널과 초기 부팅 파일, 새 서비스 구성을 점검한 뒤 Rust 실행 파일과 계정을 설치합니다. 현재 세션은 유지됩니다. `DESKPET_INSTALLED`가 출력되고 설치기가 정상 종료되면 원하는 때 `sudo systemctl reboot`를 실행하세요. 이후 화면에서 언어, Wi-Fi, AI 연결 또는 오프라인 시작을 선택합니다.

## 점검

~~~sh
systemctl status deskpet.target deskpet.service deskpet-kiosk.service deskpet-control.socket
sudo /usr/local/lib/deskpet/deskpet-admin diagnose
~~~

진단기는 모델·온도·팬·저장 공간·오디오·카메라 열거·터치·서비스 상태를 읽습니다. 녹음이나 사진 촬영을 시작하지 않습니다. 마이크와 스피커의 실제 신호, 반향 제거와 배선 극성은 실물에서 따로 확인하세요.

## 부팅 설정 복원

기존 OS 설치 시 만든 백업과 같은 커널이 있어야 합니다. 설치 오류 후 백업이 생성됐다면 재부팅 전에 복원하세요.

~~~sh
sudo /usr/local/lib/deskpet/deskpet-admin restore-boot
~~~

설치된 관리 파일을 복사하기 전 실패했다면 실행 가능한 Linux 경로에 풀어 둔 설치 폴더에서 `sudo ./payload/deskpet-admin restore-boot`를 사용하세요. 성공 메시지가 나온 뒤 재부팅합니다. 이 절차는 원래 부팅 설정과 세션 구성을 복원합니다. 추가 설치한 패키지와 잠긴 서비스 계정, `/opt/deskpet` 앱과 `/var/lib/deskpet` 사용자 자료를 남깁니다. 서명된 새 앱 버전의 배치와 직전 버전 복귀는 배포본 `docs/OTA.md`를 참고하세요.
