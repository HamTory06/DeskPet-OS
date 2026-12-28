# DeskPet OS 1.0 구성물과 라이선스

기존 모모 PC 0.4.0, Pi 0.2, R3.3은 사용자가 제공한 개발 자료다. 이 문서는 원본의 소유권이나 외부 배포 권한을 변경하지 않는다. 재배포 전에 각 구성물의 라이선스와 소스 제공 조건을 검토해야 한다.

| 구성물 | 버전과 출처 | 동봉 범위와 조건 |
| --- | --- | --- |
| Qt for Python | [PySide6 Essentials](https://pypi.org/project/PySide6-Essentials/6.12.1/), [Shiboken6](https://pypi.org/project/shiboken6/6.12.1/) 및 Qt | PC는 6.12.1에서 QtCore·QtGui·QtWidgets·QtSvg와 사용 플러그인을 선택했다. Pi는 Debian Trixie 6.8.2 계열 패키지를 사용한다. 라이브러리와 바인딩은 앱과 독립적인 동적 링크로 사용하고 독점 정적 링크로 결합하지 않았다. |
| Python | [Windows용 CPython 3.14.11](https://www.python.org/downloads/release/python-31411/) | PC용 격리 배포판. runtime/LICENSE.txt의 PSF와 개별 구성 요소 조건이 적용된다. python314._pth에서 앱 경로를 추가했다. |
| 웹소켓 클라이언트 | [websockets 17.1](https://github.com/python-websockets/websockets), BSD 3-Clause | 원본 PC 앱에 동봉된 순수 Python 코드. vendor/websockets-17.1.zip, vendor/websockets-LICENSE.txt를 보존했다. 외부 Realtime API에 연결할 때 사용한다. |
| 화면 아이콘 | [Phosphor Icons 2.1.1](https://github.com/phosphor-icons/core), MIT | 네이티브 화면에서 사용하는 벡터 경로와 MIT 전문은 deskpet/native_icons.py에 있다. |
| Raspberry Pi OS Lite | [공식 이미지](https://www.raspberrypi.com/software/operating-systems/), [pi-gen](https://github.com/RPi-Distro/pi-gen), [Linux 소스](https://github.com/raspberrypi/linux) | 펌웨어와 기본 OS의 별도 조건은 부팅 파티션 LICENCE.broadcom 및 /usr/share/doc 아래 패키지 저작권 고지를 확인한다. |
| Debian · Pi · Ubuntu | [Debian 소스](https://sources.debian.org/), [Pi 패키지](https://archive.raspberrypi.com/debian/pool/), [Ubuntu 소스](https://launchpad.net/ubuntu) | 고정된 버전, 패키지 주소와 해시는 builder 디렉터리의 JSON 파일에 있다. 호스트 도구와 Pi 패키지의 저작권 고지는 각 패키지 안에 있다. |

## Qt 공개 라이선스

이 앱은 Qt 및 Qt for Python을 사용한다. 저작자는 The Qt Company 및 각 기여자다. 공개 라이선스 중 [LGPL v3](https://www.gnu.org/licenses/lgpl-3.0.html)를 선택한 동적 라이브러리를 사용한다. 라이선스 전문은 vendor/licenses/LGPL-3.0.txt와 vendor/licenses/GPL-3.0.txt에 있다. 라이브러리는 독립 파일이며 수정·교체할 수 있다. 수정된 라이브러리를 디버깅하기 위한 역공학을 제한하지 않는다. 피배포 라이브러리 소스는 [Qt 6 소스 아카이브](https://download.qt.io/archive/qt/), [Qt for Python 소스](https://code.qt.io/cgit/pyside/pyside-setup.git/) 및 Debian의 해당 패키지에서 확인한다. Windows 휠의 메타데이터·원본 고지도 함께 보존했다. 외부에 배포할 때는 [Qt의 공개 라이선스 의무](https://www.qt.io/development/open-source-lgpl-obligations)에 따라 대응하는 라이브러리 소스와 고지를 함께 제공하는 절차를 별도로 확인한다.

제공한 소스 ZIP의 대상은 DeskPet 앱, 네이티브 화면, 설치, 빌더와 검증 코드다. 운영체제와 Qt의 전체 소스 미러는 포함하지 않았다. 운영 키, API 키, Wi-Fi 암호, 실사용 수첩, 녹음·사진, 합성 음성 원본, 호출어 실험 모델은 배포하지 않는다.
