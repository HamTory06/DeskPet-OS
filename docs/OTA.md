# 서명된 앱 업데이트와 복구

이 기능은 로컬 관리자가 장치에 전달한 **앱 릴리스**를 교체한다. 다운로드 서버, 원격 배포, 예약 설치, 커널·펌웨어·루트 파티션 교체는 포함하지 않는다. 업데이트 중 `deskpet.service`가 재시작되므로 대화나 검색이 진행 중일 때는 적용을 미룬다.

## 장치에서 유지하는 경계

| 경로 | 역할 |
|---|---|
| `/usr/local/lib/deskpet/ota.py` | root가 관리하는 업데이트 도구. 서명된 앱 안의 설치 스크립트를 실행하지 않는다. |
| `/etc/deskpet/update-public.pem` | 배포자가 신뢰 경로를 통해 별도 등록한 Ed25519 공개키. 없으면 `verify`·`apply`를 거절한다. |
| `/opt/deskpet/releases/1.0/` | 초기 앱. 각 버전의 최상위에는 `deskpet/`과 `vendor/` 두 디렉터리만 둔다. |
| `/opt/deskpet/current` | `releases/1.0`과 같은 현재 버전의 심볼릭 링크. 전환 때 한 번에 교체한다. |
| `/opt/deskpet/.ota/` | root 전용 0700 디렉터리. 독점 잠금, 임시 사본과 `state.json` 전환 상태를 보관한다. |
| `/var/lib/deskpet/` | 장치별 수첩, 설정 등 사용자 데이터. 업데이터가 수정하거나 버전과 함께 되돌리지 않는다. |

앱과 릴리스 디렉터리, 공개키, 업데이터는 root가 소유하고 그룹과 다른 사용자의 쓰기를 금지한다. 앱 계정에 업데이트 명령을 실행할 권한을 주지 않는다. `current`와 `releases`, `.ota`를 같은 Linux 파일시스템에 둔다. 기존 데이터와 호환되는 릴리스만 배포한다. 되돌릴 수 없는 DB 변경에는 별도의 마이그레이션·복원 계획이 필요하다.

## 배포자 작업

배포 이미지와 소스에는 운영용 공개키나 개인키를 넣지 않는다. 신뢰할 수 있는 오프라인 서명 컴퓨터에서 운영자가 관리하는 Ed25519 개인키를 사용한다. 개인키와 출력 파일은 `deskpet/`, `vendor/` 밖에 둔다. Linux에서 개인키 파일은 소유자만 읽도록 설정한다. 아래 경로와 `1.1`은 향후 릴리스 예시다.

1. `deskpet/__init__.py`의 `VERSION`을 `"1.1"` 같은 문자열 상수로 지정한다. 버전은 두 자리 또는 세 자리 정수 조합이며, `1.10`이 `1.9`보다 높다. `1.0.0`과 `1.0`은 같은 순서다.
2. 배포할 두 디렉터리만 검토한다. 캐시, 개인키, 운영 로그, 사용자 데이터베이스, 개인 설정과 API 키가 없어야 한다. 빌더는 Python 캐시를 제외하고 여러 민감 파일 확장자와 PEM 개인키 표시를 거부한다. 모든 형식의 기밀을 검출하는 도구로 사용하지 않는다.
3. 다음 명령은 `./release`에서 두 디렉터리를 읽어 새 ZIP과 그 옆의 `.zip.sig` 파일을 만든다. 같은 이름의 파일이 있으면 중단한다.

```sh
python3 -I install/ota.py build ./release 1.1 ./deskpet-1.1.zip --key /secure/offline/signing.pem
```

장치에는 ZIP, 분리 서명, 사전에 신뢰를 확인한 공개키만 전달한다. 공개키는 처음 한 번 관리자가 신뢰할 수 있는 별도 경로로 확인해 등록한다. 받은 업데이트와 함께 온 공개키를 자동으로 신뢰하지 않는다. 장치에 개인키를 넣지 않는다. 운영 키가 등록되지 않은 초기 상태에서도 앱과 부팅 복구는 동작한다.

## 로컬 관리자 작업

별도 정비 환경에서 공개키 소유자와 권한을 확인한 후 다음 순서로 진행한다. `verify`는 서명과 내용 검증만 수행한다. `apply`는 동일한 확인을 새 사본에 다시 수행하고, 현재까지 정상 적용한 최고 버전보다 높을 때만 릴리스를 전환한다. 검증 성공만으로 적용 가능한 버전인지 결정하지 않는다.

```sh
sudo /usr/bin/python3 -I /usr/local/lib/deskpet/ota.py status
sudo /usr/bin/python3 -I /usr/local/lib/deskpet/ota.py verify /media/update/deskpet-1.1.zip
sudo /usr/bin/python3 -I /usr/local/lib/deskpet/ota.py apply /media/update/deskpet-1.1.zip
sudo /usr/bin/python3 -I /usr/local/lib/deskpet/ota.py status
```

다른 이름의 서명 파일은 `verify`나 `apply`에 `--signature /경로/파일.sig`로 지정한다. 성공 시 표준 출력의 JSON에 `ok=true`와 결과가 나온다. 실패 시 종료 코드는 1이고 키 내용이나 OpenSSL의 원문 오류는 출력하지 않는다. 확인 명령에서 `key_present`는 공개키 파일 유무만 나타낸다. 실제 서명은 `verify` 또는 `apply`로 검사한다.

직전 정상 버전으로 돌아가려면 아래 명령을 실행한다. 해당 버전의 파일 해시가 기록과 일치해야 하며 다시 상태를 확인한다. 성공 후 이전 포인터를 비우므로 반복 명령으로 버전을 앞뒤로 전환할 수 없다. 최고 적용 버전은 유지되며 재배포하려면 그보다 높은 새 버전을 사용한다.

```sh
sudo /usr/bin/python3 -I /usr/local/lib/deskpet/ota.py rollback
```

## 검증과 전원 중단 처리

1. 다른 업데이트가 실행 중이면 잠금 단계에서 멈춘다. 입력 파일을 root 전용 디렉터리에 복사하고 그 사본에 대해 분리 서명을 검증한다. 검증을 통과한 바로 그 사본만 연다.
2. [OpenSSL Ed25519](https://docs.openssl.org/3.0/man1/openssl-pkeyutl/)의 `pkeyutl -rawin`으로 ZIP 전체를 서명·검증한다. 원문 전체를 메모리에 읽는 특성을 고려해 ZIP은 64 MiB, 서명은 64바이트, 개별 파일은 32 MiB, 해제 총량은 128 MiB, 파일 수는 4,096개까지 받는다. 공간이 부족하면 전환 전에 멈춘다.
3. [Python ZIP 처리 주의사항](https://docs.python.org/3/library/zipfile.html#decompression-pitfalls)에 따라 `extractall`을 쓰지 않는다. 절대 경로, 상위 이동, 심볼릭 링크, 허용하지 않은 루트 경로, 중복 이름, 암호화된 항목을 거절한다. `manifest.json`의 파일 목록·크기·SHA-256과 패키지 버전을 검사한다.
4. 새 버전을 `pending`으로 먼저 기록하고 디스크에 반영한다. 파일과 디렉터리를 동기화한 뒤 [os.replace](https://docs.python.org/3/library/os.html#os.replace)로 `current`를 교체한다. 기존 버전은 덮어쓰지 않는다. 중단으로 같은 버전 디렉터리가 남았다면 검증한 새 사본과 파일별 해시가 모두 일치할 때만 재사용한다.
5. `deskpet.service`를 재시작한다. `/run/deskpet-session/momo.sock`에 `{"op":"health"}`와 줄바꿈을 보낸다. 반환된 JSON의 `ok`가 참이고 `version`이 목표 버전과 일치해야 정상 버전으로 기록한다. 재시작 제한은 60초, 확인 대기는 약 35초다. 화면은 새 인스턴스를 감지해 다시 연결한다. 앱 상태 검사는 실제 DSI 화면의 픽셀을 확인하지 않으므로 업데이트 뒤 기기 화면도 점검한다.
6. 전환이 실패하면 직전 정상 앱의 해시를 확인하고 링크·서비스를 복귀시킨다. 복귀까지 확인하지 못하면 복구 기록을 남긴다. 전원 중단으로 `pending`이 남은 경우 다음 부팅에서 마지막으로 확인한 버전으로 복귀한다. 운영자가 서명을 적용하지 않은 과거 버전으로 임의 이동하는 명령은 제공하지 않는다.

부팅 복구 명령은 `/usr/bin/python3 -I /usr/local/lib/deskpet/ota.py recover`다. [systemd oneshot](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)의 `RemainAfterExit=yes`로 앱 시작 전에 한 번 실행한다. 일반 앱 재시작마다 복구 명령을 실행하면 진행 중인 업데이트와 충돌한다. 복구 자체에서 서비스 재시작을 호출하지 않는다. 중단 기록이 없으면 아무 것도 바꾸지 않는다.

발생한 오류 때문에 부팅 복구가 멈추면 정상 버전의 무결성, 전환 기록 및 파일 권한을 정비 환경에서 확인한다. 앱을 계속 사용하는 동안 임의로 `state.json`을 삭제하거나 링크를 바꾸지 않는다. 예전 릴리스와 전원 중단 후 남은 임시 디렉터리는 자동 정리하지 않으므로 저장 공간을 정기적으로 확인한다. 이전 앱 파일로 돌아가도 같은 데이터베이스를 쓰며, 앱 전환만으로 잘못된 데이터 변경까지 취소되지는 않는다.

## 테스트 경계

```sh
python3 -B -m unittest discover -s tests -p "test_ota*.py" -v
```

임시 저장소와 일회용 Ed25519 키를 사용한다. 실제 장치의 systemd나 사용자 데이터, 배포 키에 접근하지 않는다. 서명·잘못된 키·변조·위험한 경로·디스크 제한·같은 버전 재사용·재생 방지·서비스 상태 불일치·롤백·전원 중단 지점을 검사한다. Windows에서는 권한 제약으로 링크 교체만 임시 포인터 파일로 모의 처리하고 Linux에서는 실제 링크와 디렉터리 동기화를 사용한다. 재시작과 상태 응답은 양쪽에서 시험 대역을 사용한다. 실제 전원을 차단하거나 Pi 5의 운영 릴리스를 변경한 검사는 별도다.
