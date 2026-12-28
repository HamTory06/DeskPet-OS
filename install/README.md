# 기존 Raspberry Pi OS에 설치하거나 원래 부팅으로 복원하기

대상은 **Raspberry Pi 5와 Raspberry Pi OS Trixie 64비트 Lite**입니다. 이 패키지는 기본 부팅 경로를 모모 전용 서비스와 네이티브 Qt 화면으로 전환합니다. 이미 DeskPet OS 이미지를 기록했다면 필요하지 않습니다. 기존 Pi 0.2 앱이 개인 데스크톱에서 자동 시작되도록 되어 있다면 해당 레거시 세션을 따로 관리하세요. 예전 앱 폴더나 데이터는 자동 삭제·가져오기하지 않습니다.

## 설치

사용하던 microSD는 먼저 별도로 백업하세요. 관리 계정 접근과 충분한 저장 공간을 확인합니다. 기존 설정에 다른 DSI 오버레이, 동명 서비스나 계정이 있으면 설치기가 중단됩니다. 충분한 전원과 정상 네트워크가 필요합니다.

압축 해제한 DeskPet-OS-1.0-install 폴더의 최상위에서 실행합니다. 소스 ZIP에도 같은 경로가 있습니다.

~~~bash
sudo bash install/install.sh
~~~

기본 경로는 apt로 Qt 6·PySide6·labwc·한글 글꼴·ALSA·카메라·GPIO 패키지 등을 설치합니다. 필요한 패키지가 전부 이미 있는 경우에만 sudo bash install/install.sh --skip-apt로 설치할 수 있습니다. 이미지 빌더 전용 --image 인자는 일반 기기에서 쓰지 마세요.

설치기는 기존 부팅 설정, locale, Plymouth·initramfs 및 관련 systemd 설정의 사본을 /var/backups/deskpet-pre-install에 보관하고 전용 계정과 서비스를 설치합니다. 현 세션을 강제로 종료하지 않습니다. 기존 계정, Wi-Fi와 SSH 설정을 유지합니다. 화면이 DSI 21687이고 배선과 설치 로그가 정상임을 확인한 다음 원하는 시점에 sudo systemctl reboot로 재부팅합니다. 이후 설정은 화면에서 진행합니다.

## 복원

기존 OS에 설치할 때 만든 사본이 있는 장치에서만 실행합니다. 원래 커널과 같은 버전인지 확인하세요. 설치 중 오류가 발생했고 복구 사본이 생성됐다면 재부팅 전에 이 절차를 확인합니다.

~~~bash
sudo python3 -IB /usr/local/lib/deskpet/restore.py restore-boot
~~~

설치기 복사 단계 전 실패했다면 압축을 푼 폴더에서 sudo python3 -IB install/restore.py restore-boot를 사용합니다. 복원 성공을 확인하고 재부팅하면 이전 부팅 설정을 사용합니다. 커널 목록이 바뀌었으면 옛 initramfs를 새 커널에 덮어쓰지 않고 중단합니다.

이 절차는 부팅과 세션 설정의 복원입니다. 설치한 APT 패키지, 잠긴 전용 계정, /opt/deskpet의 앱과 /var/lib/deskpet의 데이터는 남습니다. 기존 설치 위에 임의로 다시 덮어쓰지 않습니다. 서명된 앱 버전 교체는 docs/OTA.md에서 안내합니다.

## 점검

~~~bash
systemctl status deskpet.target deskpet.service deskpet-kiosk.service deskpet-control.socket
sudo python3 -IB /usr/local/lib/deskpet/doctor.py
~~~

진단기는 모델·온도·팬·남은 공간·오디오·카메라 열거·터치·서비스 상태를 읽습니다. 마이크를 녹음하거나 카메라 사진을 저장하지 않습니다. USB 오디오가 감지됐더라도 반향 제거와 음량·배선 극성은 실물에서 별도 확인합니다. 배포판에서 계정이 없는 경우 microSD 백업과 복원용 접근 방법을 먼저 마련합니다.
